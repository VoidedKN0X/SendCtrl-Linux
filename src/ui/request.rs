// SPDX-License-Identifier: GPL-3.0-only
//! An incoming request (accept, decline, pick which files and where to), and a received message.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use crate::i18n::{f, t};
use crate::net::{self, Decision, Device};
use crate::ui::widgets;
use crate::ui::window::Window;

struct Pending {
    request: net::Request,
    checked: Rc<RefCell<HashSet<String>>>,
    dest: Rc<RefCell<Option<PathBuf>>>,
}

thread_local! {
    static PENDING: RefCell<HashMap<String, Pending>> = RefCell::new(HashMap::new());
}

pub fn showing(win: &Window, session: &str) -> bool {
    win.nav().visible_page().and_then(|p| p.tag()).as_deref() == Some(&format!("request-{session}"))
}

fn header(d: &Device, line: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
    b.set_margin_top(12);
    let icon = gtk::Image::builder().icon_name(d.kind.icon()).css_classes(["ctrl-tile-big", "ctrl-tile-accent"]).halign(gtk::Align::Center).build();
    icon.set_size_request(72, 72);
    icon.set_pixel_size(30);
    b.append(&icon);
    b.append(&gtk::Label::builder().label(&d.alias).css_classes(["page-title"]).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).margin_top(8).build());
    let mut meta = vec![];
    if let Some(m) = &d.model {
        meta.push(m.clone());
    }
    meta.push(d.ip.clone());
    b.append(&gtk::Label::builder().label(meta.join(" · ")).css_classes(["ctrl-meta"]).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).build());
    if !line.is_empty() {
        b.append(&gtk::Label::builder().label(line).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).margin_top(6).build());
    }
    b
}

/// Shows the request (from the engine, or a tapped notification).
pub fn page(win: &Window, r: &net::Request) {
    let tag = format!("request-{}", r.session);
    if win.nav().find_page(&tag).is_some() {
        return;
    }
    let checked = Rc::new(RefCell::new(r.files.iter().map(|f| f.id.clone()).collect::<HashSet<_>>()));
    let dest = Rc::new(RefCell::new(None::<PathBuf>));
    PENDING.with(|p| p.borrow_mut().insert(r.session.clone(), Pending { request: r.clone(), checked: checked.clone(), dest: dest.clone() }));

    let (sw, col) = widgets::page_column();
    col.set_margin_bottom(24);
    let total: u64 = r.files.iter().map(|f| f.size).sum();
    let line = if r.files.len() == 1 { f("wants to send you a file ({size})", &[("size", &widgets::bytes(total))]) } else { f("wants to send you {n} files ({size})", &[("n", &r.files.len()), ("size", &widgets::bytes(total))]) };
    col.append(&header(&r.sender, &line));
    if !r.verified {
        let warn = gtk::Label::builder().label(t("Not verified: this device didn't prove who it is")).css_classes(["ctrl-chip", "warn"]).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).halign(gtk::Align::Center).margin_top(10).build();
        col.append(&warn);
    }
    col.append(&widgets::section(t("Files"), &[]));
    let list = widgets::list();
    for file in &r.files {
        let row = widgets::row(Some(widgets::mime_icon(&file.file_type)), &file.file_name, Some(&widgets::bytes(file.size)));
        row.set_title_lines(3);
        let cb = gtk::CheckButton::builder().active(true).valign(gtk::Align::Center).build();
        let (checked, id) = (checked.clone(), file.id.clone());
        cb.connect_toggled(move |cb| {
            if cb.is_active() {
                checked.borrow_mut().insert(id.clone());
            } else {
                checked.borrow_mut().remove(&id);
            }
        });
        row.add_suffix(&cb);
        crate::ui::widgets::activates(&row, &cb);
        list.append(&row);
    }
    col.append(&list);
    col.append(&widgets::section(t("Save to"), &[]));
    let dl = widgets::list();
    let folder = win.engine().config().destination.display().to_string();
    let drow = widgets::row(Some("folder-symbolic"), &folder, None);
    drow.set_activatable(true);
    drow.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    {
        let (w, dest, drow) = (win.clone(), dest.clone(), drow.clone());
        drow.clone().connect_activated(move |_| {
            crate::ui::lock::expect_return();
            let d = gtk::FileDialog::builder().title(t("Save to")).modal(true).build();
            let (dest, drow) = (dest.clone(), drow.clone());
            d.select_folder(Some(w.widget()), None::<&gio::Cancellable>, move |r| {
                if let Some(p) = r.ok().and_then(|f| f.path()) {
                    drow.set_title(&widgets::glib_escape(&p.display().to_string()));
                    dest.replace(Some(p));
                }
            });
        });
    }
    dl.append(&drow);
    col.append(&dl);

    let buttons = gtk::Box::builder().spacing(10).homogeneous(true).margin_top(22).build();
    let decline = widgets::secondary(t("Decline"));
    let accept = widgets::primary(t("Accept"));
    buttons.append(&decline);
    buttons.append(&accept);
    col.append(&buttons);
    {
        let (w, s) = (win.clone(), r.session.clone());
        decline.connect_clicked(move |_| answer(&w, &s, false));
        let (w, s) = (win.clone(), r.session.clone());
        accept.connect_clicked(move |_| answer(&w, &s, true));
    }
    let page = widgets::sub_page(t("Incoming request"), &tag, &sw, &[]);
    win.push(&page);
}

/// Leaving a request page with Back declines it, as in the official apps.
pub fn install(win: &Window) {
    let w = win.clone();
    win.nav().connect_popped(move |_, page| {
        if page.tag().as_deref() == Some("webshare") {
            w.engine().stop_web_share();
            return;
        }
        if let Some(s) = page.tag().and_then(|t| t.strip_prefix("request-").map(str::to_string))
            && PENDING.with(|p| p.borrow().contains_key(&s)) {
                answer(&w, &s, false);
            }
    });
}

/// Accept (with the files ticked on the page, or all) or decline.
pub fn answer(win: &Window, session: &str, accept: bool) {
    let Some(p) = PENDING.with(|p| p.borrow_mut().remove(session)) else {
        // From a notification before the page was built.
        win.engine().decide(session, Decision { accept: HashSet::new(), destination: None });
        return;
    };
    win.app().withdraw_notification(&format!("request-{session}"));
    let ids = if accept { p.checked.borrow().clone() } else { HashSet::new() };
    let none = ids.is_empty();
    win.engine().decide(session, Decision { accept: ids, destination: p.dest.borrow().clone() });
    if showing(win, session) {
        win.pop();
    }
    if accept && !none && win.visible() {
        win.push(&crate::ui::transfer::page(win, session));
    }
    let _ = p.request;
}

/// The sender withdrew the request (or it timed out).
pub fn gone(win: &Window, session: &str) {
    let Some(p) = PENDING.with(|p| p.borrow_mut().remove(session)) else { return };
    if showing(win, session) {
        win.pop();
    }
    win.toast(&f("{name} withdrew the request", &[("name", &p.request.sender.alias)]));
}

fn message(win: &Window, alias: &str, text: &str, from: Option<Device>) {
    let (sw, col) = widgets::page_column();
    col.set_margin_bottom(24);
    if let Some(d) = &from {
        col.append(&header(d, t("sent you a message")));
    } else {
        col.append(&gtk::Label::builder().label(alias).css_classes(["page-title"]).margin_top(12).wrap(true).build());
    }
    let msg = gtk::Label::builder().label(text).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).xalign(0.0).selectable(true).css_classes(["ctrl-message"]).margin_top(18).build();
    col.append(&msg);
    let buttons = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).margin_top(22).build();
    let copy = widgets::primary(t("Copy"));
    {
        let (w, text) = (win.clone(), text.to_string());
        copy.connect_clicked(move |_| crate::ui::history::copy_text(&w, &text));
    }
    buttons.append(&copy);
    if let Some(link) = widgets::first_link(text) {
        let open = widgets::secondary(t("Open link"));
        let w = win.clone();
        open.connect_clicked(move |_| {
            crate::ui::lock::expect_return();
            let w = w.clone();
            gio::AppInfo::launch_default_for_uri_async(&link, None::<&gio::AppLaunchContext>, None::<&gio::Cancellable>, move |r| {
                if r.is_err() {
                    w.toast(t("No app can open this link"));
                }
            });
        });
        buttons.append(&open);
    }
    if let Some(d) = from {
        let reply = widgets::secondary(t("Reply"));
        let w = win.clone();
        reply.connect_clicked(move |_| crate::ui::send::compose_text(&w, "", Some(d.clone())));
        buttons.append(&reply);
    }
    col.append(&buttons);
    win.push(&widgets::sub_page(t("Message"), "message", &sw, &[]));
}

/// A message that just arrived (you can reply to its sender).
pub fn message_page(win: &Window, sender: &Device, text: &str) {
    message(win, &sender.alias, text, Some(sender.clone()));
}

/// A message from the history.
pub fn message_view(win: &Window, alias: &str, text: &str) {
    message(win, alias, text, None);
}
