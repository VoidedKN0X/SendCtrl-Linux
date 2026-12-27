// SPDX-License-Identifier: GPL-3.0-only
//! A transfer's progress, either way: the big percentage, speed and time left, every file with its
//! state, Cancel while it runs and Done (or Open folder) when it's over.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use adw::prelude::*;

use crate::i18n::{f, t};
use crate::net::{FileState, Transfer, TransferState};
use crate::ui::widgets;
use crate::ui::window::{Changed, Window};

pub fn showing(win: &Window, id: &str) -> bool {
    win.nav().visible_page().and_then(|p| p.tag()).as_deref() == Some(&format!("transfer-{id}"))
}

fn state_text(tr: &Transfer) -> String {
    match tr.state {
        TransferState::Waiting if tr.incoming => t("Waiting…").into(),
        TransferState::Waiting => f("Waiting for {name} to accept…", &[("name", &tr.peer.alias)]),
        TransferState::Running => if tr.incoming { t("Receiving…") } else { t("Sending…") }.into(),
        TransferState::Finished if tr.message.is_some() => t("Message delivered").into(),
        TransferState::Finished => t("Done").into(),
        TransferState::Declined => f("{name} declined", &[("name", &tr.peer.alias)]),
        TransferState::Cancelled => t("Cancelled").into(),
        TransferState::CancelledByPeer => f("{name} cancelled", &[("name", &tr.peer.alias)]),
        TransferState::Failed => match tr.error.as_deref() {
            Some("busy") => f("{name} is busy with another transfer", &[("name", &tr.peer.alias)]),
            Some("too-many-pins") => t("Too many wrong PINs. Try again later.").into(),
            Some(e) if !e.is_empty() => f("Failed: {error}", &[("error", &e)]),
            _ => t("Some files failed").into(),
        },
    }
}

fn file_icon(s: FileState) -> &'static str {
    match s {
        FileState::Done => "object-select-symbolic",
        FileState::Failed => "dialog-warning-symbolic",
        FileState::Skipped => "action-unavailable-symbolic",
        FileState::Running => "network-transmit-receive-symbolic",
        FileState::Waiting => "content-loading-symbolic",
    }
}

fn eta(secs: f64) -> String {
    let s = secs.round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn page(win: &Window, id: &str) -> adw::NavigationPage {
    let (sw, col) = widgets::page_column();
    col.set_margin_bottom(24);
    let percent = gtk::Label::builder().label("0%").css_classes(["ctrl-big-number"]).margin_top(16).xalign(0.0).build();
    let status = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).build();
    let bar = gtk::ProgressBar::builder().margin_top(14).build();
    let numbers = gtk::Label::builder().css_classes(["ctrl-meta"]).xalign(0.0).margin_top(8).wrap(true).build();
    col.append(&percent);
    col.append(&status);
    col.append(&bar);
    col.append(&numbers);
    col.append(&widgets::section(t("Files"), &[]));
    let list = widgets::list();
    col.append(&list);
    let buttons = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).margin_top(22).build();
    let cancel = widgets::secondary(t("Cancel"));
    let folder = widgets::secondary(t("Open folder"));
    let done = widgets::primary(t("Done"));
    buttons.append(&folder);
    buttons.append(&done);
    buttons.append(&cancel);
    col.append(&buttons);
    let title_of = |tr: &Transfer| if tr.incoming { f("From {name}", &[("name", &tr.peer.alias)]) } else { f("To {name}", &[("name", &tr.peer.alias)]) };
    let title = win.transfer(id).map(|tr| title_of(&tr)).unwrap_or_else(|| t("Transfer").into());
    let (page, title_label, sub) = widgets::sub_page_with(&title, Some(""), &format!("transfer-{id}"), &sw, &[]);
    {
        let (w, tid) = (win.clone(), id.to_string());
        cancel.connect_clicked(move |_| w.engine().cancel(&tid));
        let w = win.clone();
        done.connect_clicked(move |_| w.pop());
        let (w, id) = (win.clone(), id.to_string());
        folder.connect_clicked(move |_| {
            let p = w.transfer(&id).and_then(|tr| tr.files.iter().find_map(|f| f.path.clone()));
            if let Some(p) = p {
                crate::ui::history::open_folder(&w, &p);
            }
        });
    }
    let rows: Rc<RefCell<Vec<(adw::ActionRow, gtk::Image)>>> = Rc::new(RefCell::new(vec![]));
    let speed = Rc::new(Cell::new((Instant::now(), 0u64, 0f64)));
    let closed = Rc::new(Cell::new(false));
    let update = {
        let (w, id, rows, list, page) = (win.clone(), id.to_string(), rows.clone(), list.clone(), page.clone());
        move || {
            let Some(tr) = w.transfer(&id) else { return };
            let (total, sent) = (tr.total(), tr.done());
            let frac = if total == 0 { if tr.state == TransferState::Finished { 1.0 } else { 0.0 } } else { sent as f64 / total as f64 };
            percent.set_label(&format!("{}%", (frac * 100.0).floor() as u32));
            bar.set_fraction(frac);
            status.set_label(&state_text(&tr));
            if tr.state.ended() && !matches!(tr.state, TransferState::Finished) {
                status.add_css_class("error-text");
            }
            // Speed over the last second or so, smoothed.
            let (t0, b0, avg) = speed.get();
            let dt = t0.elapsed().as_secs_f64();
            if dt >= 0.8 {
                let inst = (sent.saturating_sub(b0)) as f64 / dt;
                let avg = if avg == 0.0 { inst } else { avg * 0.6 + inst * 0.4 };
                speed.set((Instant::now(), sent, avg));
            }
            let avg = speed.get().2;
            let mut parts = vec![format!("{} / {}", widgets::bytes(sent), widgets::bytes(total))];
            if tr.state == TransferState::Running && avg > 0.0 {
                parts.push(format!("{}/s", widgets::bytes(avg as u64)));
                parts.push(f("{time} left", &[("time", &eta(total.saturating_sub(sent) as f64 / avg))]));
            }
            if tr.state.ended() {
                let secs = tr.started.elapsed().as_secs_f64().max(0.001);
                parts.push(f("took {time}", &[("time", &eta(secs))]));
            }
            numbers.set_label(&parts.join(" · "));
            sub.set_label(&format!("{}:{}", tr.peer.ip, tr.peer.port));
            title_label.set_label(&title_of(&tr));
            sub.set_visible(true);
            if rows.borrow().len() != tr.files.len() {
                list.remove_all();
                rows.borrow_mut().clear();
                for file in &tr.files {
                    // A message travels as a file named after a random id: show its text.
                    let text = tr.message.as_deref().map(|m| m.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|m| !m.is_empty());
                    let r = widgets::row(Some(widgets::mime_icon(&file.mime)), text.as_deref().unwrap_or(&file.name), None);
                    r.set_title_lines(1);
                    let st = gtk::Image::from_icon_name(file_icon(file.state));
                    r.add_suffix(&st);
                    list.append(&r);
                    rows.borrow_mut().push((r, st));
                }
            }
            for (file, (r, st)) in tr.files.iter().zip(rows.borrow().iter()) {
                let detail = match file.state {
                    FileState::Running => format!("{} / {}", widgets::bytes(file.done), widgets::bytes(file.size)),
                    FileState::Skipped => t("Skipped").into(),
                    FileState::Failed => t("Failed").into(),
                    _ => widgets::bytes(file.size),
                };
                r.set_subtitle(&detail);
                st.set_icon_name(Some(file_icon(file.state)));
            }
            let ended = tr.state.ended();
            cancel.set_visible(!ended);
            done.set_visible(ended);
            folder.set_visible(ended && tr.incoming && tr.files.iter().any(|f| f.path.is_some()));
            page.set_can_pop(true);
        }
    };
    update();
    // Auto finish: close by itself when everything arrived.
    {
        let weak = page.downgrade();
        let (w, id) = (win.clone(), id.to_string());
        let ticker = update.clone();
        win.subscribe(&page, move |c| {
            let Some(page) = weak.upgrade() else { return false };
            if *c == Changed::Transfer(id.clone()) {
                ticker();
                if let Some(tr) = w.transfer(&id)
                    && tr.incoming && tr.state == TransferState::Finished && crate::data::prefs::load().auto_finish && !closed.replace(true) {
                        let (w, page) = (w.clone(), page.clone());
                        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1200), move || {
                            if w.nav().visible_page().as_ref() == Some(&page) {
                                w.pop();
                            }
                        });
                    }
            }
            true
        });
    }
    page
}
