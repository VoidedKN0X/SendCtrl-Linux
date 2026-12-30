// SPDX-License-Identifier: GPL-3.0-only
//! Receive: who you are to other devices (name, address), whether SendCtrl is listening, Quick
//! save (off, favourites, on) and the latest of what arrived.

use adw::prelude::*;

use crate::data::{history, identity, prefs};
use crate::i18n::{f, t};
use crate::ui::widgets::{self, section};
use crate::ui::window::{Changed, Window};

fn waits() -> adw::ActionRow {
    widgets::row(Some("system-lock-screen-symbolic"), t("Waiting for the keyring"), Some(t("Your history can't be read yet, because this phone's keyring isn't answering.")))
}

pub fn view(win: &Window) -> gtk::ScrolledWindow {
    let (sw, col) = widgets::page_column();

    // The hero: a radar disc in a soft ring, the name, the address and the status.
    let ring = gtk::Box::builder().halign(gtk::Align::Center).margin_top(20).css_classes(["ctrl-ring"]).build();
    let radar = gtk::Image::builder().icon_name("network-transmit-receive-symbolic").css_classes(["ctrl-radar"]).build();
    ring.append(&radar);
    col.append(&ring);
    let alias = gtk::Label::builder().css_classes(["ctrl-alias"]).margin_top(18).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).build();
    col.append(&alias);
    let meta = gtk::Label::builder().css_classes(["ctrl-meta"]).margin_top(6).wrap(true).justify(gtk::Justification::Center).selectable(false).build();
    col.append(&meta);
    let status_box = gtk::Box::builder().halign(gtk::Align::Center).margin_top(12).build();
    col.append(&status_box);
    let hint = gtk::Label::builder().css_classes(["dim-label"]).margin_top(10).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).build();
    col.append(&hint);

    // The saved identity can't be used: it's only replaced when you choose that.
    let broken = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).css_classes(["card", "pin-offer"]).margin_top(16).margin_start(16).margin_end(16).visible(false).build();
    broken.append(&gtk::Label::builder().label(t("This phone's identity can't be read")).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["heading"]).build());
    broken.append(&gtk::Label::builder().label(t("Other devices know this phone by it, so SendCtrl doesn't replace it by itself. Until it can be read again, nothing can be sent or received. Nothing was deleted.")).xalign(0.0).wrap(true).css_classes(["dim-label"]).build());
    let again = gtk::Button::builder().label(t("Try again")).css_classes(["suggested-action"]).build();
    let fresh = gtk::Button::builder().label(t("New identity")).build();
    let tried = std::rc::Rc::new(std::cell::Cell::new(false));
    {
        let tried = tried.clone();
        again.connect_clicked(move |b| {
            b.set_sensitive(false);
            tried.set(true);
            crate::data::guard::ask_again();
            identity::choose(identity::Choice::TryAgain);
        });
        let w = win.clone();
        fresh.connect_clicked(move |_| {
            widgets::confirm(w.widget(), t("Make a new identity?"), Some(t("Other devices then see this phone as a new one. Where it was a favourite, it has to be added again. The old file is kept.")), t("New identity"), true, || identity::choose(identity::Choice::New));
        });
    }
    let buttons = gtk::Box::builder().spacing(8).homogeneous(true).build();
    for b in [&again, &fresh] {
        widgets::wrap_name(b);
        buttons.append(b);
    }
    broken.append(&buttons);
    col.append(&broken);

    let refresh_hero = {
        let (w, alias, meta, status_box, ring, radar, hint) = (win.clone(), alias.clone(), meta.clone(), status_box.clone(), ring.clone(), radar.clone(), hint.clone());
        let (broken, again, tried) = (broken.clone(), again.clone(), tried.clone());
        move || {
            let lost = w.engine().held() && identity::broken();
            broken.set_visible(lost);
            hint.set_visible(!lost);
            again.set_sensitive(true);
            if tried.replace(false) && lost {
                w.toast(t("It still can't be read"));
            }
            let c = w.engine().config();
            alias.set_label(&c.alias);
            let ips: Vec<String> = crate::net::iface::ipv4(c.loopback_only).iter().map(|i| i.addr.to_string()).collect();
            let addr = if ips.is_empty() { t("No network").to_string() } else { ips.join(" · ") };
            let fp = w.engine().fingerprint();
            meta.set_label(&format!("{addr} · {} {} · #{}", t("port"), c.port, &fp[..fp.len().min(4)]));
            while let Some(c) = status_box.first_child() {
                status_box.remove(&c);
            }
            let not_yet = prefs::receive_pin_state(&prefs::load()) == prefs::ReceivePin::NotYet;
            let on = w.i().server_running.get() && !not_yet;
            status_box.append(&widgets::status(if on { t("Ready to receive") } else { t("Not receiving") }, on));
            for x in [ring.upcast_ref::<gtk::Widget>(), radar.upcast_ref()] {
                if on {
                    x.remove_css_class("off");
                } else {
                    x.add_css_class("off");
                }
            }
            if on {
                ring.add_css_class("pulse");
            } else {
                ring.remove_css_class("pulse");
            }
            let err = w.i().server_error.borrow().clone();
            let text = if w.engine().held() {
                t("This phone's keyring isn't answering, so SendCtrl can't receive yet. It goes on by itself when the keyring answers.").to_string()
            } else if let Some(e) = err {
                f("Couldn't listen on port {port}: {error}", &[("port", &c.port), ("error", &e)])
            } else if !prefs::load().receive {
                t("Receiving is off in Settings.").to_string()
            } else if !c.receive {
                t("Visible only while this screen is open.").to_string()
            } else if not_yet {
                t(prefs::PIN_NOT_YET).to_string()
            } else if !w.i().multicast_ok.get() {
                t("Not connected to a network. Others can't find this phone until it joins Wi-Fi or a hotspot.").to_string()
            } else if prefs::load().visible_only_open {
                format!("{} {}", t("Open LocalSend or SendCtrl on the other device, on the same network."), t("Visible only while this screen is open."))
            } else {
                t("Open LocalSend or SendCtrl on the other device, on the same network.").to_string()
            };
            hint.set_label(&text);
        }
    };
    refresh_hero();
    {
        let weak = alias.downgrade();
        win.subscribe(&alias, move |c| {
            if weak.upgrade().is_none() {
                return false;
            }
            if matches!(c, Changed::Server | Changed::Prefs) {
                refresh_hero();
            }
            true
        });
    }

    // Once: the offer of a receive PIN (anyone on the same network can otherwise send a request).
    {
        let p = prefs::load();
        if !p.pin_offer_done && !p.require_pin {
            let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).margin_top(18).margin_start(16).margin_end(16).css_classes(["card", "pin-offer"]).build();
            let title = gtk::Label::builder().label(t("Ask senders for a PIN?")).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["heading"]).build();
            let body = gtk::Label::builder().label(t("Anyone on the same network can send you a request. With a receive PIN, only people you gave it to can. You can change this in Settings at any time.")).xalign(0.0).wrap(true).css_classes(["dim-label"]).build();
            let buttons = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).homogeneous(true).build();
            let later = gtk::Button::builder().label(t("Not now")).build();
            let set = gtk::Button::builder().label(t("Set a PIN")).css_classes(["suggested-action"]).build();
            crate::ui::widgets::wrap_name(&later);
            crate::ui::widgets::wrap_name(&set);
            for l in [&later, &set].into_iter().filter_map(|b| b.child().and_downcast::<gtk::Label>()) {
                crate::ui::widgets::share_fits(&l, 2, 40 + 32 + 32 + 8 + 2 * 24);
            }
            buttons.append(&later);
            buttons.append(&set);
            card.append(&title);
            card.append(&body);
            card.append(&buttons);
            col.append(&card);
            let c2 = card.clone();
            later.connect_clicked(move |_| {
                prefs::update(|p| p.pin_offer_done = true);
                c2.set_visible(false);
            });
            let (w, c2) = (win.clone(), card.clone());
            set.connect_clicked(move |_| {
                let (w2, c3) = (w.clone(), c2.clone());
                crate::ui::settings::set_receive_pin(&w, move |ok| {
                    if ok {
                        prefs::update(|p| p.pin_offer_done = true);
                        c3.set_visible(false);
                        w2.changed(Changed::Prefs);
                        w2.changed(Changed::Server);
                    }
                });
            });
        }
    }

    // Quick save
    col.append(&section(t("Quick save"), &[]));
    let qs = prefs::load().quick_save;
    let seg = widgets::segment(&[("off", t("Off").to_string()), ("favorites", t("Favourites").to_string()), ("on", t("On").to_string())], &qs, {
        let w = win.clone();
        move |k| {
            let k = k.to_string();
            prefs::update(|p| p.quick_save = k.clone());
            w.changed(Changed::Prefs);
            if k == "on" {
                w.toast(t("Everything sent to you is saved without asking"));
            }
        }
    });
    col.append(&seg);
    let qs_note = gtk::Label::builder()
        .label(t("Off: you accept every request. Favourites: requests from your favourite devices are saved by themselves. On: everything is saved without asking."))
        .wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .css_classes(["dim-label", "caption"])
        .margin_start(16)
        .margin_end(16)
        .margin_top(8)
        .build();
    col.append(&qs_note);

    // The latest received
    let all = gtk::Button::builder().label(t("See all")).css_classes(["flat"]).build();
    {
        let w = win.clone();
        all.connect_clicked(move |_| w.push(&crate::ui::history::page(&w)));
    }
    col.append(&section(t("Recently received"), &[all.upcast_ref()]));
    let list = widgets::list();
    col.append(&list);
    let fill = {
        let (w, list) = (win.clone(), list.clone());
        let nr = std::rc::Rc::new(std::cell::Cell::new(0u32));
        move || {
            let (w, list, nr) = (w.clone(), list.clone(), nr.clone());
            nr.set(nr.get() + 1);
            let this = nr.get();
            let done = std::rc::Rc::new(std::cell::Cell::new(false));
            if list.first_child().is_none() {
                let (list, nr, done) = (list.clone(), nr.clone(), done.clone());
                gtk::glib::timeout_add_local_once(crate::ui::history::SOON, move || {
                    if nr.get() == this && !done.get() {
                        list.append(&waits());
                    }
                });
            }
            crate::rt::spawn_local(async move {
                let (items, read) = history::load().await;
                done.set(true);
                if nr.get() != this {
                    return;
                }
                crate::ui::history::clear_rows(&list);
                if !read {
                    crate::ui::history::again(&w, &list);
                }
                if items.is_empty() && !read {
                    list.append(&waits());
                    return;
                }
                if items.is_empty() {
                    let r = widgets::row(Some("folder-download-symbolic"), t("Nothing received yet"), Some(&f("Files are saved in {folder}", &[("folder", &w.engine().config().destination.display())])));
                    list.append(&r);
                    return;
                }
                for e in items.into_iter().take(5) {
                    list.append(&crate::ui::history::entry_row(&w, &e));
                }
            });
        }
    };
    fill();
    {
        let weak = list.downgrade();
        win.subscribe(&list, move |c| {
            if weak.upgrade().is_none() {
                return false;
            }
            if matches!(c, Changed::History | Changed::Prefs) {
                fill();
            }
            true
        });
    }
    sw
}
