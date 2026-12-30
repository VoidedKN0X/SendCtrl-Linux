// SPDX-License-Identifier: GPL-3.0-only
//! Favourite devices: send to them by their last address (also when they don't show up nearby),
//! rename, remove. With Quick save set to Favourites their requests are accepted by themselves.

use adw::prelude::*;

use crate::data::prefs::{self, Favorite};
use crate::i18n::{f, t};
use crate::net::DeviceType;
use crate::ui::widgets;
use crate::ui::window::{Changed, Window};

fn send_to(win: &Window, fav: &Favorite) {
    if win.i().selection.borrow().is_empty() {
        win.toast(t("Pick something to send first"));
        return;
    }
    // Nearby right now: send there. Otherwise ask its last address.
    if let Some(d) = win.i().devices.borrow().iter().find(|d| d.fingerprint == fav.fingerprint).cloned() {
        win.send_to(vec![d]);
        return;
    }
    let (w, fav) = (win.clone(), fav.clone());
    let e = w.engine();
    w.toast(&f("Looking for {name}…", &[("name", &fav.alias)]));
    crate::rt::spawn_local(async move {
        match crate::rt::run(e.probe(fav.ip.clone(), fav.port)).await {
            Ok(d) if d.fingerprint == fav.fingerprint => w.send_to(vec![d]),
            Ok(_) => w.toast(&f("Another device answers at {name}'s address now", &[("name", &fav.alias)])),
            Err(_) => w.toast(&f("{name} isn't reachable", &[("name", &fav.alias)])),
        }
    });
}

fn rename(win: &Window, fav: &Favorite) {
    let entry = adw::EntryRow::builder().title(t("Name")).text(&fav.alias).build();
    crate::ui::hint::fits(&entry);
    let lb = widgets::list();
    lb.append(&entry);
    let d = adw::AlertDialog::new(Some(t("Rename")), None);
    d.set_extra_child(Some(&lb));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Save"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    let (w, fp) = (win.clone(), fav.fingerprint.clone());
    d.connect_response(None, move |_, r| {
        let name = entry.text().trim().to_string();
        if r == "ok" && !name.is_empty() {
            prefs::update(|p| {
                if let Some(x) = p.favorites.iter_mut().find(|x| x.fingerprint == fp) {
                    x.alias = name.clone();
                }
            });
            w.favorites_changed();
        }
    });
    d.present(Some(win.widget()));
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let (sw, col) = widgets::page_column();
    col.set_margin_top(8);
    let list = widgets::list();
    col.append(&list);
    let note = gtk::Label::builder()
        .label(t("Tap the heart next to a nearby device to add it. With Quick save set to Favourites, what your favourites send is saved without asking."))
        .wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .css_classes(["dim-label", "caption"])
        .margin_start(16)
        .margin_end(16)
        .margin_top(10)
        .build();
    col.append(&note);
    let fill = {
        let (w, list) = (win.clone(), list.clone());
        move || {
            list.remove_all();
            let favs = prefs::load().favorites;
            if favs.is_empty() {
                list.append(&widgets::row(Some("emblem-favorite-symbolic"), t("No favourites yet"), None));
            }
            for fav in favs {
                let nearby = w.i().devices.borrow().iter().any(|d| d.fingerprint == fav.fingerprint);
                let sub = format!("{}:{}{}", fav.ip, fav.port, if nearby { format!(" · {}", t("nearby")) } else { String::new() });
                let r = widgets::row(Some(DeviceType::parse(Some(&fav.kind)).icon()), &fav.alias, Some(&sub));
                r.set_activatable(true);
                {
                    let (w, fav) = (w.clone(), fav.clone());
                    r.connect_activated(move |_| send_to(&w, &fav));
                }
                let edit = gtk::Button::builder().icon_name("document-edit-symbolic").tooltip_text(t("Rename")).css_classes(["flat", "circular"]).valign(gtk::Align::Center).build();
                {
                    let (w, fav) = (w.clone(), fav.clone());
                    edit.connect_clicked(move |_| rename(&w, &fav));
                }
                let del = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text(t("Remove")).css_classes(["flat", "circular"]).valign(gtk::Align::Center).build();
                {
                    let (w, fp) = (w.clone(), fav.fingerprint.clone());
                    del.connect_clicked(move |_| {
                        prefs::update(|p| p.favorites.retain(|x| x.fingerprint != fp));
                        w.favorites_changed();
                    });
                }
                r.add_suffix(&edit);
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
            if matches!(c, Changed::Favorites | Changed::Devices) {
                fill();
            }
            true
        });
    }
    widgets::sub_page(t("Favourites"), "favorites", &sw, &[])
}
