// SPDX-License-Identifier: GPL-3.0-only
//! Send: pick files, a folder, a text or the clipboard, then tap a nearby device (or pick several
//! in "Multiple" mode). Refresh announces again; Scan asks every address of the network (the
//! HTTP fallback, only when you tap it); "By address" adds a device by its IP.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use tokio::sync::oneshot;

use crate::data::prefs;
use crate::i18n::{f, t};
use crate::net::{Device, send::Item};
use crate::ui::widgets::{self, section};
use crate::ui::window::{Changed, Window};

fn pick_tile(icon: &str, label: &str) -> gtk::Button {
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).valign(gtk::Align::Center).build();
    b.append(&gtk::Image::from_icon_name(icon));
    let l = gtk::Label::builder().label(label).ellipsize(gtk::pango::EllipsizeMode::End).build();
    // (Four beside each other, 8 between them.)
    crate::ui::widgets::share_fits(&l, 4, 40 + 3 * 8 + 4 * 10);
    b.append(&l);
    gtk::Button::builder().child(&b).css_classes(["ctrl-pick"]).hexpand(true).tooltip_text(label).build()
}

pub fn pick_files(win: &Window) {
    crate::ui::lock::expect_return();
    let d = gtk::FileDialog::builder().title(t("Pick files to send")).modal(true).build();
    let w = win.clone();
    d.open_multiple(Some(win.widget()), None::<&gio::Cancellable>, move |r| {
        if let Ok(files) = r {
            let paths: Vec<_> = (0..files.n_items()).filter_map(|i| files.item(i).and_downcast::<gio::File>()).filter_map(|f| f.path()).collect();
            w.add_paths(paths);
        }
    });
}

pub fn pick_folder(win: &Window) {
    crate::ui::lock::expect_return();
    let d = gtk::FileDialog::builder().title(t("Pick a folder to send")).modal(true).build();
    let w = win.clone();
    d.select_folder(Some(win.widget()), None::<&gio::Cancellable>, move |r| {
        if let Some(p) = r.ok().and_then(|f| f.path()) {
            w.add_paths(vec![p]);
        }
    });
}

/// Text to send: shown as a message on the other device (a .txt file when it's long).
pub fn compose_text(win: &Window, initial: &str, to: Option<Device>) {
    let view = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).top_margin(12).bottom_margin(12).left_margin(12).right_margin(12).accepts_tab(false).build();
    view.buffer().set_text(initial);
    let sw = gtk::ScrolledWindow::builder().child(&view).min_content_height(160).max_content_height(320).propagate_natural_height(true).css_classes(["text-box"]).build();
    crate::ui::widgets::follows_width(&view);
    let d = adw::AlertDialog::new(Some(if to.is_some() { t("Reply") } else { t("Text") }), Some(t("Shown as a message on the other device. Long text arrives as a .txt file.")));
    d.set_extra_child(Some(&sw));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", if to.is_some() { t("Send") } else { t("Add") })]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("ok"));
    let w = win.clone();
    let v2 = view.clone();
    d.connect_response(None, move |_, r| {
        let b = v2.buffer();
        let text = b.text(&b.start_iter(), &b.end_iter(), false).to_string();
        if r != "ok" || text.trim().is_empty() {
            return;
        }
        match &to {
            Some(dev) => {
                let id = w.engine().send(dev.clone(), vec![Item::text(&text)]);
                w.push(&crate::ui::transfer::page(&w, &id));
            }
            None => w.add_items(vec![Item::text(&text)]),
        }
    });
    d.present(Some(win.widget()));
    view.grab_focus();
}

/// The clipboard: files copied in a file manager, or text.
pub fn paste(win: &Window) {
    let cb = win.widget().clipboard();
    let w = win.clone();
    if cb.formats().contains_type(gdk::FileList::static_type()) {
        cb.read_value_async(gdk::FileList::static_type(), glib::Priority::DEFAULT, None::<&gio::Cancellable>, move |r| {
            let paths: Vec<_> = r.ok().and_then(|v| v.get::<gdk::FileList>().ok()).map(|l| l.files().iter().filter_map(|f| f.path()).collect()).unwrap_or_default();
            if paths.is_empty() {
                w.toast(t("The clipboard is empty"));
            } else {
                w.add_paths(paths);
            }
        });
        return;
    }
    cb.read_text_async(None::<&gio::Cancellable>, move |r| match r.ok().flatten() {
        Some(s) if !s.trim().is_empty() => w.add_items(vec![Item::text(&s)]),
        _ => w.toast(t("The clipboard is empty")),
    });
}

/// A receiver wants a PIN.
pub fn ask_pin(win: &Window, peer: &str, wrong: bool, reply: oneshot::Sender<Option<String>>) {
    let entry = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build();
    crate::ui::widgets::said_as(&entry, t("PIN"));
    entry.add_css_class("card");
    let body = if wrong { f("Wrong PIN. Enter the PIN {name} shows.", &[("name", &peer)]) } else { f("{name} asks for a PIN. Enter the PIN it shows.", &[("name", &peer)]) };
    let d = adw::AlertDialog::new(Some(t("PIN")), Some(&body));
    d.set_extra_child(Some(&entry));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Send"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("ok"));
    let reply = Rc::new(RefCell::new(Some(reply)));
    let e2 = entry.clone();
    d.connect_response(None, move |_, r| {
        let pin = entry.text().to_string();
        if let Some(tx) = reply.borrow_mut().take() {
            let _ = tx.send((r == "ok" && !pin.is_empty()).then_some(pin));
        }
    });
    if !win.visible() {
        win.present();
    }
    d.present(Some(win.widget()));
    gtk::glib::idle_add_local_once(move || {
        e2.grab_focus();
    });
}

fn port_number(text: &str) -> Option<u16> {
    text.trim().parse::<u16>().ok().filter(|p| *p > 0)
}

/// The address and the port to look at: a port behind the address ("10.0.0.5:53318") goes before the one in its own
/// field. None when there is no address or a port is wrong.
fn address(host: &str, port: &str) -> Option<(String, u16)> {
    let (host, port) = (host.trim(), port_number(port)?);
    let (host, port) = match host.rsplit_once(':').filter(|(h, _)| !h.contains(':')) {
        Some((h, p)) => (h.trim(), port_number(p)?),
        None => (host, port),
    };
    (!host.is_empty()).then(|| (host.to_string(), port))
}

/// Adds a device by address (IP, or IP:port).
pub fn by_address(win: &Window) {
    let entry = adw::EntryRow::builder().title(t("IP address")).build();
    crate::ui::hint::fits(&entry);
    let port = adw::EntryRow::builder().title(t("Port")).text(win.engine().config().port.to_string()).input_purpose(gtk::InputPurpose::Digits).build();
    crate::ui::hint::fits(&port);
    let lb = widgets::list();
    lb.append(&entry);
    lb.append(&port);
    let d = adw::AlertDialog::new(Some(t("Add by address")), Some(t("When a device doesn't show up by itself, enter the address it shows on its Receive screen.")));
    d.set_extra_child(Some(&lb));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Add"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("ok"));
    d.set_response_enabled("ok", false);
    // Off until there is an address and a right port; a wrong text is marked.
    for e in [&entry, &port] {
        let (d2, entry, port) = (d.downgrade(), entry.downgrade(), port.downgrade());
        e.connect_changed(move |_| {
            let (Some(d), Some(entry), Some(port)) = (d2.upgrade(), entry.upgrade(), port.upgrade()) else { return };
            let host = entry.text();
            let mark = |e: &adw::EntryRow, wrong: bool| if wrong { e.add_css_class("error") } else { e.remove_css_class("error") };
            mark(&port, port_number(&port.text()).is_none());
            mark(&entry, !host.trim().is_empty() && address(&host, "1").is_none());
            d.set_response_enabled("ok", address(&host, &port.text()).is_some());
        });
    }
    let w = win.clone();
    d.connect_response(None, move |_, r| {
        if r != "ok" {
            return;
        }
        let Some((host, p)) = address(&entry.text(), &port.text()) else { return };
        let w = w.clone();
        w.toast(&f("Looking for {address}…", &[("address", &host)]));
        let e = w.engine();
        crate::rt::spawn_local(async move {
            match crate::rt::run(e.probe(host.clone(), p)).await {
                Ok(d) => w.toast(&f("Found {name}", &[("name", &d.alias)])),
                Err(_) => w.toast(&f("No LocalSend device answered at {address}", &[("address", &format!("{host}:{p}"))])),
            }
        });
    });
    d.present(Some(win.widget()));
}

fn device_row(win: &Window, d: &Device, multiple: bool) -> adw::ActionRow {
    let mut sub = vec![];
    if let Some(m) = &d.model {
        sub.push(m.clone());
    }
    sub.push(d.ip.clone());
    let r = widgets::row(Some(d.kind.icon()), &d.alias, Some(&sub.join(" · ")));
    r.set_activatable(true);
    let heart = gtk::ToggleButton::builder().icon_name("emblem-favorite-symbolic").active(win.is_favorite(&d.fingerprint)).css_classes(["flat", "circular", "heart"]).valign(gtk::Align::Center).tooltip_text(t("Favourite")).build();
    {
        let (w, d) = (win.clone(), d.clone());
        heart.connect_clicked(move |_| w.toggle_favorite(&d));
    }
    r.add_suffix(&heart);
    if multiple {
        let cb = gtk::CheckButton::builder().active(win.i().picked.borrow().contains(&d.fingerprint)).valign(gtk::Align::Center).build();
        let (w, fp) = (win.clone(), d.fingerprint.clone());
        cb.connect_toggled(move |cb| {
            if cb.is_active() {
                w.i().picked.borrow_mut().insert(fp.clone());
            } else {
                w.i().picked.borrow_mut().remove(&fp);
            }
            w.changed(Changed::Selection);
        });
        r.add_prefix(&cb);
        crate::ui::widgets::activates(&r, &cb);
    } else {
        let (w, d) = (win.clone(), d.clone());
        r.connect_activated(move |_| w.send_to(vec![d.clone()]));
    }
    r
}

pub fn view(win: &Window) -> gtk::ScrolledWindow {
    let (sw, col) = widgets::page_column();

    // Selection
    col.append(&section(t("Selection"), &[]));
    let tiles = gtk::Box::builder().spacing(8).homogeneous(true).build();
    let (file, folder, text, clip) = (pick_tile("text-x-generic-symbolic", t("File")), pick_tile("folder-symbolic", t("Folder")), pick_tile("document-edit-symbolic", t("Text")), pick_tile("edit-paste-symbolic", t("Paste")));
    {
        let w = win.clone();
        file.connect_clicked(move |_| pick_files(&w));
        let w = win.clone();
        folder.connect_clicked(move |_| pick_folder(&w));
        let w = win.clone();
        text.connect_clicked(move |_| compose_text(&w, "", None));
        let w = win.clone();
        clip.connect_clicked(move |_| paste(&w));
    }
    for b in [&file, &folder, &text, &clip] {
        tiles.append(b);
    }
    col.append(&tiles);
    let sel_card = widgets::list();
    sel_card.set_margin_top(10);
    col.append(&sel_card);

    // Nearby devices
    let refresh = widgets::icon_button("view-refresh-symbolic", t("Refresh"));
    let scan = widgets::icon_button("network-workgroup-symbolic", t("Scan the network"));
    let add = widgets::icon_button("list-add-symbolic", t("Add by address"));
    {
        let w = win.clone();
        refresh.connect_clicked(move |_| {
            crate::app::haptic(crate::haptic::TOUCH);
            w.engine().refresh();
        });
        let w = win.clone();
        scan.connect_clicked(move |_| {
            w.engine().scan();
            w.toast(t("Asking every address on this network…"));
        });
        let w = win.clone();
        add.connect_clicked(move |_| by_address(&w));
    }
    let spinner = adw::Spinner::builder().visible(false).build();
    col.append(&section(t("Nearby devices"), &[spinner.upcast_ref(), refresh.upcast_ref(), scan.upcast_ref(), add.upcast_ref()]));
    let mode = prefs::load().send_mode;
    let seg = widgets::segment(&[("single", t("Single").to_string()), ("multiple", t("Multiple").to_string()), ("link", t("Link").to_string())], &mode, {
        let w = win.clone();
        move |k| {
            let k = k.to_string();
            prefs::update(|p| p.send_mode = k.clone());
            w.i().picked.borrow_mut().clear();
            w.changed(Changed::Devices);
        }
    });
    seg.set_margin_bottom(10);
    col.append(&seg);
    let devices = widgets::list();
    col.append(&devices);
    // Link mode: share by a web address for devices without LocalSend.
    let link = widgets::list();
    let lrow = widgets::row(Some("web-browser-symbolic"), t("Share via link"), Some(t("Devices without LocalSend open a web address on this network and download what you picked")));
    lrow.set_subtitle_lines(0);
    lrow.set_activatable(true);
    lrow.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    {
        let w = win.clone();
        lrow.connect_activated(move |_| crate::ui::webshare::start(&w));
    }
    link.append(&lrow);
    col.append(&link);
    let send_many = widgets::primary("");
    send_many.set_margin_top(14);
    col.append(&send_many);
    {
        let w = win.clone();
        send_many.connect_clicked(move |_| {
            let picked = w.i().picked.borrow().clone();
            let list: Vec<Device> = w.i().devices.borrow().iter().filter(|d| picked.contains(&d.fingerprint)).cloned().collect();
            w.send_to(list);
        });
    }

    let fill_selection = {
        let (w, sel_card) = (win.clone(), sel_card.clone());
        move || {
            sel_card.remove_all();
            let items = w.i().selection.borrow().clone();
            sel_card.set_visible(!items.is_empty());
            if items.is_empty() {
                return;
            }
            let total: u64 = items.iter().map(|i| i.size).sum();
            let head = widgets::row(Some("view-list-symbolic"), &if items.len() == 1 { t("1 item").to_string() } else { f("{n} items", &[("n", &items.len())]) }, Some(&widgets::bytes(total)));
            let edit = gtk::Button::builder().label(t("Edit")).css_classes(["flat"]).valign(gtk::Align::Center).build();
            let clear = gtk::Button::builder().icon_name("edit-clear-all-symbolic").tooltip_text(t("Clear")).css_classes(["flat", "circular"]).valign(gtk::Align::Center).build();
            {
                let w2 = w.clone();
                edit.connect_clicked(move |_| w2.push(&selection_page(&w2)));
                let w2 = w.clone();
                clear.connect_clicked(move |_| w2.clear_selection());
            }
            head.add_suffix(&edit);
            head.add_suffix(&clear);
            sel_card.append(&head);
            for it in items.iter().take(3) {
                let name = if it.is_text() { it.preview.clone().unwrap_or_else(|| it.name.clone()).lines().next().unwrap_or("").chars().take(60).collect() } else { it.name.clone() };
                let r = widgets::row(Some(if it.is_text() { "document-edit-symbolic" } else { widgets::mime_icon(&it.mime) }), &name, Some(&widgets::bytes(it.size)));
                r.set_title_lines(3);
                sel_card.append(&r);
            }
            if items.len() > 3 {
                let more = adw::ActionRow::builder().title(f("and {n} more", &[("n", &(items.len() - 3))])).build();
                sel_card.append(&more);
            }
        }
    };
    let fill_devices = {
        let (w, devices, send_many, link) = (win.clone(), devices.clone(), send_many.clone(), link.clone());
        move || {
            devices.remove_all();
            let mode = prefs::load().send_mode;
            let multiple = mode == "multiple";
            devices.set_visible(mode != "link");
            link.set_visible(mode == "link");
            let list = w.i().devices.borrow().clone();
            if list.is_empty() {
                let r = widgets::row(Some("network-wireless-symbolic"), t("Looking for devices…"), Some(t("Open LocalSend or SendCtrl on the other device, on the same Wi-Fi. If it doesn't show up, tap Scan or add it by address.")));
                r.set_subtitle_lines(0);
                devices.append(&r);
            }
            for d in &list {
                devices.append(&device_row(&w, d, multiple));
            }
            let n = w.i().picked.borrow().iter().filter(|fp| list.iter().any(|d| &d.fingerprint == *fp)).count();
            send_many.set_visible(multiple);
            send_many.set_sensitive(n > 0 && !w.i().selection.borrow().is_empty());
            send_many.set_label(&if n == 1 { t("Send to 1 device").to_string() } else { f("Send to {n} devices", &[("n", &n)]) });
        }
    };
    fill_selection();
    fill_devices();
    {
        let weak = devices.downgrade();
        let spinner = spinner.clone();
        let w = win.clone();
        win.subscribe(&devices, move |c| {
            if weak.upgrade().is_none() {
                return false;
            }
            match c {
                Changed::Selection => {
                    fill_selection();
                    fill_devices();
                }
                Changed::Devices | Changed::Favorites => fill_devices(),
                Changed::Scanning => spinner.set_visible(w.i().scanning.get()),
                _ => {}
            }
            true
        });
    }
    sw
}

/// The whole selection, to take things out.
pub fn selection_page(win: &Window) -> adw::NavigationPage {
    let (sw, col) = widgets::page_column();
    col.set_margin_top(8);
    let list = widgets::list();
    col.append(&list);
    let fill = {
        let (w, list) = (win.clone(), list.clone());
        move || {
            list.remove_all();
            let items = w.i().selection.borrow().clone();
            if items.is_empty() {
                list.append(&widgets::row(Some("view-list-symbolic"), t("Nothing picked"), None));
            }
            for (i, it) in items.iter().enumerate() {
                let name = if it.is_text() { it.preview.clone().unwrap_or_else(|| it.name.clone()) } else { it.name.clone() };
                let r = widgets::row(Some(if it.is_text() { "document-edit-symbolic" } else { widgets::mime_icon(&it.mime) }), &name.chars().take(200).collect::<String>(), Some(&widgets::bytes(it.size)));
                r.set_title_lines(3);
                let del = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text(t("Remove")).css_classes(["flat", "circular"]).valign(gtk::Align::Center).build();
                let w2 = w.clone();
                del.connect_clicked(move |_| {
                    let mut s = w2.i().selection.borrow_mut();
                    if i < s.len() {
                        s.remove(i);
                    }
                    drop(s);
                    w2.changed(Changed::Selection);
                });
                r.add_suffix(&del);
                list.append(&r);
            }
        }
    };
    fill();
    {
        let weak = list.downgrade();
        win.subscribe(&list, move |c| {
            if weak.upgrade().is_none() {
                return false;
            }
            if *c == Changed::Selection {
                fill();
            }
            true
        });
    }
    let add = widgets::square("list-add-symbolic", t("Add files"));
    {
        let w = win.clone();
        add.connect_clicked(move |_| pick_files(&w));
    }
    widgets::sub_page(t("Selection"), "selection", &sw, &[add.upcast_ref()])
}

#[cfg(test)]
mod address_tests {
    use super::address;

    #[test]
    fn a_wrong_port_is_not_another_port() {
        assert_eq!(address(" 10.0.0.5 ", "53317"), Some(("10.0.0.5".into(), 53317)));
        assert_eq!(address("10.0.0.5:4000", "53317"), Some(("10.0.0.5".into(), 4000)));
        assert_eq!(address("fe80::1", "53317"), Some(("fe80::1".into(), 53317)));
        for (host, port) in [("", "53317"), ("10.0.0.5", "x"), ("10.0.0.5", ""), ("10.0.0.5", "70000"), ("10.0.0.5", "0"), ("10.0.0.5:4x", "53317")] {
            assert_eq!(address(host, port), None, "{host} {port}");
        }
    }
}
