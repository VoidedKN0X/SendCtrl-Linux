// SPDX-License-Identifier: GPL-3.0-only
//! The receive history: open a file, show it in its folder, copy a message, delete.

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::history::{self, Entry};
use crate::i18n::{f, t};
use crate::ui::widgets;
use crate::ui::window::{Changed, Window};

pub fn open_file(win: &Window, path: &std::path::Path) {
    if !path.exists() {
        win.toast(t("The file isn't there any more"));
        return;
    }
    crate::ui::lock::expect_return();
    let uri = gio::File::for_path(path).uri();
    let w = win.clone();
    gio::AppInfo::launch_default_for_uri_async(&uri, None::<&gio::AppLaunchContext>, None::<&gio::Cancellable>, move |r| {
        if r.is_err() {
            w.toast(t("No app can open this file"));
        }
    });
}

/// Shows the file in the file manager (FileManager1.ShowItems), or opens its folder.
pub fn open_folder(win: &Window, path: &std::path::Path) {
    crate::ui::lock::expect_return();
    let uri = gio::File::for_path(path).uri().to_string();
    let folder = path.parent().map(|p| gio::File::for_path(p).uri().to_string()).unwrap_or_default();
    let w = win.clone();
    gio::bus_get(gio::BusType::Session, None::<&gio::Cancellable>, move |c| {
        let Ok(c) = c else { return };
        let folder = folder.clone();
        let w = w.clone();
        c.call(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1",
            "ShowItems",
            Some(&(vec![uri.clone()], "").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            3000,
            None::<&gio::Cancellable>,
            move |r| {
                if r.is_err() {
                    let w = w.clone();
                    gio::AppInfo::launch_default_for_uri_async(&folder, None::<&gio::AppLaunchContext>, None::<&gio::Cancellable>, move |r| {
                        if r.is_err() {
                            w.toast(t("No file manager to show the folder"));
                        }
                    });
                }
            },
        );
    });
}

pub fn copy_text(win: &Window, text: &str) {
    win.widget().clipboard().set_text(text);
    win.toast(t("Copied"));
}

fn menu_item(label: &str, pop: &gtk::Popover, f: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::builder().label(label).css_classes(["flat"]).build();
    if let Some(l) = b.child().and_downcast::<gtk::Label>() {
        l.set_xalign(0.0);
    }
    let pop = pop.clone();
    b.connect_clicked(move |_| {
        pop.popdown();
        f();
    });
    b
}

pub fn entry_row(win: &Window, e: &Entry) -> adw::ActionRow {
    let (icon, title) = if e.is_message() { ("mail-send-symbolic", e.text.lines().next().unwrap_or("").chars().take(80).collect::<String>()) } else { (widgets::mime_icon(&e.mime), e.name.clone()) };
    let sub = if e.is_message() { format!("{} · {}", e.sender, widgets::when(e.time)) } else { format!("{} · {} · {}", e.sender, widgets::bytes(e.size), widgets::when(e.time)) };
    let r = widgets::row(Some(icon), &title, Some(&sub));
    r.set_title_lines(3);
    r.set_activatable(true);
    {
        let (w, e) = (win.clone(), e.clone());
        r.connect_activated(move |_| {
            if e.is_message() {
                crate::ui::request::message_view(&w, &e.sender, &e.text);
            } else if let Some(p) = e.path() {
                open_file(&w, &p);
            }
        });
    }
    let pop = gtk::Popover::new();
    let menu = gtk::Box::new(gtk::Orientation::Vertical, 0);
    if e.is_message() {
        let (w, text) = (win.clone(), e.text.clone());
        menu.append(&menu_item(t("Copy"), &pop, move || copy_text(&w, &text)));
    } else if let Some(p) = e.path() {
        let (w, p1) = (win.clone(), p.clone());
        menu.append(&menu_item(t("Open"), &pop, move || open_file(&w, &p1)));
        let (w, p2) = (win.clone(), p.clone());
        menu.append(&menu_item(t("Show in folder"), &pop, move || open_folder(&w, &p2)));
    }
    {
        let (w, e) = (win.clone(), e.clone());
        menu.append(&menu_item(t("Delete"), &pop, move || delete(&w, &e)));
    }
    pop.set_child(Some(&menu));
    let mb = gtk::MenuButton::builder().icon_name("view-more-symbolic").popover(&pop).css_classes(["flat", "circular"]).valign(gtk::Align::Center).tooltip_text(t("More")).build();
    r.add_suffix(&mb);
    r
}

/// Takes the [entry_row]s out of a list to fill it anew.
pub fn clear_rows(list: &gtk::ListBox) {
    while let Some(r) = list.first_child() {
        list.remove(&r);
        crate::ui::release::removed(&r);
    }
}

fn delete(win: &Window, e: &Entry) {
    if e.is_message() || e.path().is_none_or(|p| !p.exists()) {
        history::remove(&e.id, false);
        win.changed(Changed::History);
        return;
    }
    let d = adw::AlertDialog::new(Some(t("Delete from history?")), Some(&f("Also delete \"{name}\" from this phone?", &[("name", &e.name)])));
    d.add_responses(&[("cancel", t("Cancel")), ("entry", t("History only")), ("file", t("Delete file too"))]);
    d.set_response_appearance("file", adw::ResponseAppearance::Destructive);
    d.set_default_response(Some("cancel"));
    let (w, id) = (win.clone(), e.id.clone());
    d.connect_response(None, move |_, r| {
        if r == "entry" || r == "file" {
            history::remove(&id, r == "file");
            w.changed(Changed::History);
        }
    });
    d.connect_map(|d| widgets::whole_buttons(d.upcast_ref()));
    d.present(Some(win.widget()));
}

thread_local! {
    static AGAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The keyring didn't answer: the history is asked for again in a while, as long as it is on the screen.
pub fn again(win: &Window, shown: &impl IsA<gtk::Widget>) {
    if AGAIN.replace(true) {
        return;
    }
    let (w, l) = (win.clone(), shown.upcast_ref::<gtk::Widget>().downgrade());
    glib::timeout_add_seconds_local_once(5, move || {
        AGAIN.set(false);
        if l.upgrade().is_some_and(|l| l.is_mapped()) {
            w.changed(Changed::History);
        }
    });
}

/// So long without an answer, and the screen says what it waits for: the question about the keyring's password can stay up
/// for minutes.
pub const SOON: std::time::Duration = std::time::Duration::from_millis(800);

fn waits(empty: &adw::StatusPage) {
    empty.set_title(t("Waiting for the keyring"));
    empty.set_description(Some(t("Your history can't be read yet, because this phone's keyring isn't answering.")));
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let (sw, col) = widgets::page_column();
    col.set_margin_top(8);
    let list = widgets::list();
    col.append(&list);
    let empty = adw::StatusPage::builder().icon_name("document-open-recent-symbolic").title(t("Nothing received yet")).description(t("Files and messages sent to you show up here.")).vexpand(true).build();
    let stack = gtk::Stack::new();
    stack.add_named(&sw, Some("list"));
    stack.add_named(&empty, Some("empty"));
    let clear = widgets::square("user-trash-symbolic", t("Clear history"));
    {
        let w = win.clone();
        clear.connect_clicked(move |_| {
            let w2 = w.clone();
            widgets::confirm(w.widget(), t("Clear the history?"), Some(t("The received files stay where they are.")), t("Clear"), true, move || {
                history::clear();
                w2.changed(Changed::History);
            });
        });
    }
    let fill = {
        let (w, list, stack, clear, empty) = (win.clone(), list.clone(), stack.clone(), clear.clone(), empty.clone());
        let nr = std::rc::Rc::new(std::cell::Cell::new(0u32));
        move || {
            let (w, list, stack, clear, empty, nr) = (w.clone(), list.clone(), stack.clone(), clear.clone(), empty.clone(), nr.clone());
            nr.set(nr.get() + 1);
            let this = nr.get();
            let done = std::rc::Rc::new(std::cell::Cell::new(false));
            if list.first_child().is_none() {
                let (stack, empty, clear, nr, done) = (stack.clone(), empty.clone(), clear.clone(), nr.clone(), done.clone());
                glib::timeout_add_local_once(SOON, move || {
                    if nr.get() == this && !done.get() {
                        waits(&empty);
                        stack.set_visible_child_name("empty");
                        clear.set_sensitive(false);
                    }
                });
            }
            crate::rt::spawn_local(async move {
                let (items, read) = history::load().await;
                done.set(true);
                if nr.get() != this {
                    return;
                }
                clear_rows(&list);
                if read {
                    empty.set_title(t("Nothing received yet"));
                    empty.set_description(Some(t("Files and messages sent to you show up here.")));
                } else {
                    waits(&empty);
                    again(&w, &stack);
                }
                stack.set_visible_child_name(if items.is_empty() { "empty" } else { "list" });
                clear.set_sensitive(read && !items.is_empty());
                for e in items {
                    list.append(&entry_row(&w, &e));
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
            if *c == Changed::History {
                fill();
            }
            true
        });
    }
    let _ = glib::MainContext::default();
    widgets::sub_page(t("History"), "history", &stack, &[clear.upcast_ref()])
}
