// SPDX-License-Identifier: GPL-3.0-only
//! Settings, grouped as in the official LocalSend apps (receive, send, network) plus what the Ctrl
//! series adds (background, app lock, look).

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::backup::{self, BackupError};
use crate::data::{integration, keys, lock, prefs};
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::lock as lock_ui;
use crate::ui::widgets::{self, choice_row, entry_row, group, row, switch_row};
use crate::ui::window::{Changed, Window};

const REPO_URL: &str = "https://github.com/VoidedKN0X/SendCtrl-Linux";
const ISSUES_URL: &str = "https://github.com/VoidedKN0X/SendCtrl-Linux/issues";
const LICENCE_URL: &str = "https://github.com/VoidedKN0X/SendCtrl-Linux/blob/main/LICENSE";
const SPONSOR_URL: &str = "https://github.com/sponsors/VoidedKN0X";

fn open_page(win: &Window, url: &str) {
    lock_ui::expect_return();
    gtk::UriLauncher::new(url).launch(Some(win.widget()), gio::Cancellable::NONE, |_| {});
}

fn changed(win: &Window) {
    win.changed(Changed::Prefs);
    win.changed(Changed::Server);
}

/// A change of the receive PIN; false (and everything as it was) when it couldn't be saved.
fn change_pin(win: &Window, f: impl FnOnce(&mut prefs::Prefs)) -> bool {
    let ok = prefs::change_if_saved(f);
    changed(win);
    if !ok {
        // The switch goes back to what the file says: not before its own tap is dealt with, that would undo it.
        let w = win.clone();
        glib::idle_add_local_once(move || w.changed(Changed::Prefs));
    }
    ok
}

/// Asks for the PIN other devices must enter to send to you.
pub fn set_receive_pin(win: &Window, done: impl Fn(bool) + 'static) {
    let entry = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build();
    crate::ui::widgets::said_as(&entry, t("Receive PIN"));
    entry.add_css_class("card");
    let d = adw::AlertDialog::new(Some(t("Receive PIN")), Some(t("Devices that send to you must enter this PIN first. Use letters or digits.")));
    d.set_extra_child(Some(&entry));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Save"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("ok"));
    let w = win.clone();
    let e2 = entry.clone();
    let done = std::rc::Rc::new(done);
    d.connect_response(None, move |_, r| {
        let pin = entry.text().trim().to_string();
        if r != "ok" || pin.is_empty() {
            done(false);
            return;
        }
        let (w, done) = (w.clone(), done.clone());
        // (On a thread: a keyring that says nothing is waited for.)
        rt::spawn_local(async move {
            match gio::spawn_blocking(move || keys::encrypt_secret(&pin).map_err(|e| e.to_string())).await {
                Ok(Ok(sealed)) => {
                    let ok = change_pin(&w, move |p| {
                        p.pin_sealed = sealed;
                        p.require_pin = true;
                    });
                    done(ok);
                }
                Ok(Err(e)) => {
                    w.toast(&e);
                    done(false);
                }
                Err(_) => done(false),
            }
        });
    });
    d.present(Some(win.widget()));
    gtk::glib::idle_add_local_once(move || {
        e2.grab_focus();
    });
}

/// The text under "Require PIN".
fn pin_note(win: &Window) -> &'static str {
    match prefs::receive_pin_state(&prefs::load()) {
        prefs::ReceivePin::Lost if !win.engine().held() => t("The PIN you chose can't be read any more, so nobody can send to you. Turn this off and on to choose a new one"),
        prefs::ReceivePin::NotYet => t(prefs::PIN_NOT_YET),
        _ => t("Senders must enter a PIN you choose"),
    }
}

fn receive_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let g = group(Some(t("Receive")), None);
    let w = win.clone();
    g.add(&switch_row(t("Receive files"), Some(t("Other devices can find this phone and send to it")), Some("network-transmit-receive-symbolic"), p.receive, move |on| {
        prefs::update(|p| p.receive = on);
        changed(&w);
    }));
    let w = win.clone();
    g.add(&switch_row(t("Visible only while Receive is open"), Some(t("Other devices can find this phone and send to it only while the Receive tab is on screen. When off: whenever SendCtrl runs")), Some("view-reveal-symbolic"), p.visible_only_open, move |on| {
        prefs::update(|p| p.visible_only_open = on);
        // Background receiving has nothing to do while this is on: no autostart, no staying behind.
        let p = prefs::load();
        if !crate::test_mode() {
            prefs::set_autostart(p.background && !on);
        }
        set_hold(w.app(), p.background && !on);
        prefs::apply(&w.engine(), &p);
        changed(&w);
    }));
    let w = win.clone();
    g.add(&choice_row(
        win.widget(),
        t("Quick save"),
        Some("folder-download-symbolic"),
        vec![("off".into(), t("Off").into()), ("favorites".into(), t("From favourites").into()), ("on".into(), t("On").into())],
        &p.quick_save,
        move |v| {
            let v = v.to_string();
            prefs::update(|p| p.quick_save = v.clone());
            changed(&w);
        },
    ));
    let w = win.clone();
    let pin_row = switch_row(t("Require PIN"), Some(pin_note(win)), Some("dialog-password-symbolic"), p.require_pin, move |on| {
        let cur = prefs::load().require_pin;
        if on == cur {
            return;
        }
        if on {
            let w2 = w.clone();
            set_receive_pin(&w, move |ok| {
                if !ok {
                    w2.changed(Changed::Prefs);
                }
            });
        } else {
            change_pin(&w, |p| {
                p.require_pin = false;
                p.pin_sealed.clear();
            });
        }
    });
    {
        let weak = pin_row.downgrade();
        let w = win.clone();
        win.subscribe(&pin_row, move |c| {
            let Some(r) = weak.upgrade() else { return false };
            r.set_subtitle(&widgets::glib_escape(pin_note(&w)));
            if *c == Changed::Prefs {
                let on = prefs::load().require_pin;
                if r.is_active() != on {
                    r.set_active(on);
                }
            }
            true
        });
    }
    g.add(&pin_row);
    // Destination
    let dest = row(Some("folder-symbolic"), t("Save to"), Some(&p.destination));
    dest.set_activatable(true);
    dest.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    {
        let (w, dest) = (win.clone(), dest.clone());
        dest.clone().connect_activated(move |_| {
            lock_ui::expect_return();
            let d = gtk::FileDialog::builder().title(t("Save to")).modal(true).initial_folder(&gio::File::for_path(prefs::load().destination)).build();
            let (w, dest) = (w.clone(), dest.clone());
            let parent = w.widget().clone();
            d.select_folder(Some(&parent), None::<&gio::Cancellable>, move |r| {
                if let Some(p) = r.ok().and_then(|f| f.path()) {
                    let s = p.display().to_string();
                    dest.set_subtitle(&widgets::glib_escape(&s));
                    prefs::update(|x| x.destination = s.clone());
                    changed(&w);
                }
            });
        });
    }
    let reset = gtk::Button::builder().icon_name("edit-undo-symbolic").tooltip_text(t("Back to Downloads/SendCtrl")).css_classes(["flat", "circular"]).valign(gtk::Align::Center).build();
    {
        let (w, dest) = (win.clone(), dest.clone());
        reset.connect_clicked(move |_| {
            let s = prefs::default_destination().display().to_string();
            dest.set_subtitle(&widgets::glib_escape(&s));
            prefs::update(|x| x.destination = s.clone());
            changed(&w);
        });
    }
    dest.add_suffix(&reset);
    g.add(&dest);
    let w = win.clone();
    g.add(&switch_row(t("Save to history"), Some(t("Keep a list of what you received")), Some("document-open-recent-symbolic"), p.save_history, move |on| {
        prefs::update(|p| p.save_history = on);
        changed(&w);
    }));
    let w = win.clone();
    g.add(&switch_row(t("Verify checksums"), Some(t("Check each file against the SHA-256 the sender gives")), Some("security-high-symbolic"), p.verify_checksums, move |on| {
        prefs::update(|p| p.verify_checksums = on);
        changed(&w);
    }));
    g.add(&switch_row(t("Auto finish"), Some(t("Close the progress screen when everything has arrived")), Some("object-select-symbolic"), p.auto_finish, |on| {
        prefs::update(|p| p.auto_finish = on);
    }));
    g
}

fn send_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let g = group(Some(t("Send")), None);
    let w = win.clone();
    g.add(&switch_row(t("Create checksums"), Some(t("Send the SHA-256 of each file so the receiver can check it. Takes a moment for big files")), Some("security-high-symbolic"), p.create_checksums, move |on| {
        prefs::update(|p| p.create_checksums = on);
        changed(&w);
    }));
    g
}

/// A port this phone can receive on.
fn own_port(text: &str) -> Option<u16> {
    text.trim().parse::<u16>().ok().filter(|n| *n >= 1024)
}

fn multicast(text: &str) -> Option<std::net::Ipv4Addr> {
    text.trim().parse::<std::net::Ipv4Addr>().ok().filter(|a| a.is_multicast())
}

/// Marks a text in `e` that won't be saved.
fn marked(e: &adw::EntryRow, right: fn(&str) -> bool) {
    e.connect_changed(move |e| if right(&e.text()) { e.remove_css_class("error") } else { e.add_css_class("error") });
}

fn network_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let g = group(Some(t("Network")), Some(t("Changes to the port, encryption and multicast address restart receiving.")));
    let w = win.clone();
    g.add(&entry_row(t("Device name"), &p.alias, move |v| {
        let v = v.trim().to_string();
        if !v.is_empty() {
            prefs::update(|p| p.alias = v.clone());
            changed(&w);
            w.engine().announce();
        }
    }));
    let w = win.clone();
    g.add(&entry_row(t("Device model"), &p.device_model, move |v| {
        let v = v.trim().to_string();
        prefs::update(|p| p.device_model = v.clone());
        changed(&w);
    }));
    let w = win.clone();
    g.add(&choice_row(
        win.widget(),
        t("Device type"),
        Some("phone-symbolic"),
        vec![("mobile".into(), t("Mobile").into()), ("desktop".into(), t("Desktop").into()), ("web".into(), t("Web").into()), ("headless".into(), t("Headless").into()), ("server".into(), t("Server").into())],
        &p.device_type,
        move |v| {
            let v = v.to_string();
            prefs::update(|p| p.device_type = v.clone());
            changed(&w);
        },
    ));
    let w = win.clone();
    let port = entry_row(t("Port"), &p.port.to_string(), move |v| match own_port(v) {
        Some(n) => {
            prefs::update(|p| p.port = n);
            changed(&w);
            if n != 53317 {
                if packaged() {
                    w.toast(&f("postmarketOS' firewall only opens 53317. To receive on {port}, run: sudo sendctrl-firewall open {port}", &[("port", &n)]));
                } else {
                    w.toast(&f("postmarketOS' firewall only opens 53317. To receive on {port}, run: sudo sh install.sh --open-port {port}", &[("port", &n)]));
                }
            }
        }
        _ => w.toast(t("Use a port from 1024 to 65535")),
    });
    port.set_input_purpose(gtk::InputPurpose::Digits);
    marked(&port, |v| own_port(v).is_some());
    g.add(&port);
    let w = win.clone();
    g.add(&switch_row(t("Encryption"), Some(t("HTTPS with this phone's own certificate. Every LocalSend app has it on")), Some("channel-secure-symbolic"), p.https, move |on| {
        prefs::update(|p| p.https = on);
        changed(&w);
        if !on {
            w.toast(t("Without encryption, files travel readable by anyone on the network"));
        }
    }));
    let w = win.clone();
    let group_row = entry_row(t("Multicast address"), &p.multicast_group, move |v| match multicast(v) {
        Some(a) => {
            prefs::update(|p| p.multicast_group = a.to_string());
            changed(&w);
        }
        None => w.toast(t("Use a multicast address such as 224.0.0.167")),
    });
    marked(&group_row, |v| multicast(v).is_some());
    g.add(&group_row);
    let w = win.clone();
    g.add(&choice_row(
        win.widget(),
        t("Discovery timeout"),
        Some("content-loading-symbolic"),
        vec![("500".into(), "500 ms".into()), ("1000".into(), "1 s".into()), ("2000".into(), "2 s".into()), ("5000".into(), "5 s".into())],
        &p.discovery_timeout_ms.to_string(),
        move |v| {
            let n = v.parse().unwrap_or(500);
            prefs::update(|p| p.discovery_timeout_ms = n);
            changed(&w);
        },
    ));
    g
}

thread_local! {
    static HOLD: std::cell::RefCell<Option<gio::ApplicationHoldGuard>> = const { std::cell::RefCell::new(None) };
}

/// Background mode keeps the app (and so the receiver) running with the window closed.
pub fn set_hold(app: &adw::Application, on: bool) {
    HOLD.with(|h| {
        let mut h = h.borrow_mut();
        if on && h.is_none() {
            *h = Some(app.hold());
        } else if !on {
            h.take();
        }
    });
}

fn background_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let g = group(Some(t("Background")), None);
    let w = win.clone();
    g.add(&switch_row(t("Run in the background"), Some(t("Keep receiving with the window closed, and start at login. Requests show as notifications with Accept and Decline. When off, SendCtrl only receives while it's open")), Some("folder-download-symbolic"), p.background, move |on| {
        prefs::update(|p| p.background = on);
        set_hold(w.app(), on && !prefs::load().visible_only_open);
    }));
    g.add(&switch_row(t("Show in \"Open with\" and share menus"), Some(t("Other apps and the file manager can send files with SendCtrl")), Some("document-send-symbolic"), integration::is_on() || p.open_with && crate::test_mode(), |on| {
        prefs::update(|p| p.open_with = on);
    }));
    let quit = row(Some("system-shutdown-symbolic"), t("Stop SendCtrl"), Some(t("Until you open it again or log in")));
    quit.set_activatable(true);
    {
        let w = win.clone();
        quit.connect_activated(move |_| {
            w.engine().shutdown();
            w.app().quit();
        });
    }
    g.add(&quit);
    g
}

fn privacy_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let lock_on = lock::enabled();
    let g = group(Some(t("Privacy and security")), Some(t("SendCtrl has no analytics or tracking. It only talks to devices on your own network.")));
    let w = win.clone();
    let sw = switch_row(t("App lock"), Some(t("Ask for an app PIN (and optionally your fingerprint) when opening SendCtrl. Receiving in the background keeps working")), Some("system-lock-screen-symbolic"), lock_on, move |on| {
        if on == lock::enabled() {
            return;
        }
        let w2 = w.clone();
        lock_ui::pin_request(&w, if on { lock_ui::Request::Enable } else { lock_ui::Request::Disable }, move || w2.changed(Changed::Prefs));
    });
    sw.connect_map(|r| r.set_active(lock::enabled()));
    g.add(&sw);
    let w = win.clone();
    let change = row(Some("dialog-password-symbolic"), t("Change app PIN"), Some(&f("At least {a0} digits, separate from your phone's PIN", &[("a0", &lock::PIN_MIN)])));
    change.set_activatable(true);
    change.connect_activated(move |_| lock_ui::pin_request(&w, lock_ui::Request::Change, || {}));
    sw.bind_property("active", &change, "visible").sync_create().build();
    g.add(&change);
    let w = win.clone();
    let bio = switch_row(t("Unlock with fingerprint"), Some(t("The PIN is still needed after a restart and every 72 hours.")), Some("auth-fingerprint-symbolic"), lock::biometric_enabled(), move |on| {
        if on == lock::biometric_enabled() {
            return;
        }
        if !on {
            lock::disable_biometric();
            return;
        }
        let w = w.clone();
        rt::spawn_local(async move {
            if !crate::data::fprint::available().await {
                w.toast(t("Set up a fingerprint on this phone first"));
                return w.changed(Changed::Prefs);
            }
            // (Left without the PIN: the row is right again when this page shows, below.)
            let w2 = w.clone();
            lock_ui::pin_request(&w, lock_ui::Request::Fingerprint, move || {
                let (w, at) = (w2.clone(), lock::locks());
                w.toast(t("Touch the fingerprint sensor"));
                rt::spawn_local(async move {
                    let ok = lock_ui::turn_on_finger(&w, at).await;
                    if !ok && lock::locks() == at {
                        w.toast(t("Couldn't set up fingerprint unlock"));
                    }
                    w.changed(Changed::Prefs);
                });
            });
        });
    });
    bio.connect_map(|r| r.set_active(lock::biometric_enabled()));
    let weak = bio.downgrade();
    win.subscribe(&bio, move |c| {
        if let (Changed::Prefs, Some(r)) = (c, weak.upgrade()) {
            r.set_active(lock::biometric_enabled());
        }
        weak.upgrade().is_some()
    });
    sw.bind_property("active", &bio, "visible").sync_create().build();
    g.add(&bio);
    let again = choice_row(
        win.widget(),
        t("Lock again"),
        Some("alarm-symbolic"),
        vec![
            ("IMMEDIATELY".to_string(), t("As soon as you leave the app").to_string()),
            ("MINUTE_1".into(), t("After 1 minute away").into()),
            ("MINUTES_5".into(), t("After 5 minutes away").into()),
            ("MINUTES_15".into(), t("After 15 minutes away").into()),
            ("HOUR_1".into(), t("After 1 hour away").into()),
            ("RESTART".into(), t("Only when the app restarts").into()),
        ],
        &p.lock_timeout,
        |v| {
            let v = v.to_string();
            prefs::update(|p| p.lock_timeout = v.clone());
        },
    );
    g.add(&again);
    // These three only show while the lock is on. They stay in the group, so that the page doesn't jump when that changes.
    let rows: [gtk::Widget; 3] = [change.upcast(), bio.upcast(), again.upcast()];
    rows.iter().for_each(|r| r.set_visible(lock_on));
    let weak = rows.map(|r| r.downgrade());
    win.subscribe(&g, move |c| {
        if *c == Changed::Prefs {
            weak.iter().filter_map(|r| r.upgrade()).for_each(|r| r.set_visible(lock::enabled()));
        }
        weak[0].upgrade().is_some()
    });
    // As on Android: the look's two switches at the end of Privacy and security.
    g.add(&switch_row(t("Colour from wallpaper"), Some(t("Use your phone's accent colour instead of SendCtrl's own")), Some("preferences-color-symbolic"), p.system_accent, |on| {
        let p = prefs::update(|p| p.system_accent = on);
        crate::theme::set_options(p.system_accent, p.reduce_transparency);
    }));
    g.add(&switch_row(t("Reduce transparency"), Some(t("A solid tab bar instead of a see-through one")), Some("view-reveal-symbolic"), p.reduce_transparency, |on| {
        let p = prefs::update(|p| p.reduce_transparency = on);
        crate::theme::set_options(p.system_accent, p.reduce_transparency);
    }));
    g
}

fn appearance_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let g = group(Some(t("Appearance")), None);
    g.add(&choice_row(
        win.widget(),
        t("Theme"),
        Some("weather-clear-symbolic"),
        vec![("system".into(), t("System").into()), ("light".into(), t("Light").into()), ("dark".into(), t("Dark").into()), ("black".into(), t("Black").into())],
        &p.theme,
        |v| {
            let v = v.to_string();
            prefs::update(|p| p.theme = v.clone());
            crate::theme::apply(&v);
        },
    ));
    g
}

fn backup_group(win: &Window) -> adw::PreferencesGroup {
    let g = group(Some(t("Backup")), Some(t("Only the settings: not the PINs, this phone's certificate, the history or the folder you picked, which belong to this phone.")));
    let save = row(Some("sendctrl-download-symbolic"), t("Save settings to a file"), Some(t("Also opens in SendCtrl for Android")));
    save.set_activatable(true);
    let w = win.clone();
    save.connect_activated(move |_| {
        lock_ui::expect_return();
        let now = glib::DateTime::now_local().ok();
        let part = |f: &str| now.as_ref().and_then(|d| d.format(f).ok()).map(|s| s.to_string()).unwrap_or_default();
        let (day, stamp) = (part("%Y-%m-%d"), part("%Y-%m-%dT%H:%M:%S%:z"));
        let d = gtk::FileDialog::builder().initial_name(format!("sendctrl-settings-{day}.json")).modal(true).build();
        let w2 = w.clone();
        d.save(Some(w.widget()), gio::Cancellable::NONE, move |r| {
            let Ok(file) = r else { return };
            let text = backup::export(&prefs::load(), &stamp);
            let ok = file.replace_contents(text.as_bytes(), None, false, gio::FileCreateFlags::REPLACE_DESTINATION, gio::Cancellable::NONE).is_ok();
            w2.toast(if ok { t("Settings saved") } else { t("Couldn't save the file") });
        });
    });
    g.add(&save);
    let open = row(Some("sendctrl-upload-symbolic"), t("Restore settings from a file"), Some(t("Shows what will be replaced first")));
    open.set_activatable(true);
    let w = win.clone();
    open.connect_activated(move |r| {
        lock_ui::expect_return();
        let (w2, r) = (w.clone(), r.downgrade());
        gtk::FileDialog::builder().modal(true).build().open(Some(w.widget()), gio::Cancellable::NONE, move |res| {
            let Ok(file) = res else { return };
            restore_question(&w2, &file, r);
        });
    });
    g.add(&open);
    g
}

fn restore_question(win: &Window, file: &gio::File, anchor: glib::WeakRef<adw::ActionRow>) {
    let size = file.query_info("standard::size", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE).map(|i| i.size()).unwrap_or(i64::MAX);
    let text = if size > backup::MAX_BYTES as i64 { None } else { file.load_contents(gio::Cancellable::NONE).ok().map(|(b, _)| String::from_utf8_lossy(&b).into_owned()) };
    let b = match text.ok_or(BackupError::NotValid).and_then(|s| backup::parse(&s)) {
        Ok(b) => b,
        Err(BackupError::TooNew) => return win.toast(t("This file is from a newer SendCtrl. Update the app first.")),
        Err(BackupError::NotValid) => return win.toast(t("This isn't a SendCtrl settings file")),
    };
    let when: String = b.created_at.as_deref().unwrap_or("?").chars().take(10).collect();
    let body = f(
        "Saved on {date}.\n\nYour settings will be replaced by the ones in the file. The PINs, the folder you picked and the app lock stay as they are.\n\nPrivacy settings can only get stricter: the file can turn encryption on, make Quick save ask more, make Lock again sooner and turn hiding on, never the other way round.",
        &[("date", &when)],
    );
    let w = win.clone();
    widgets::confirm(win.widget(), t("Replace your settings?"), Some(&body), t("Replace"), false, move || {
        let p = backup::apply(&b, &prefs::load());
        let ok = prefs::save(&p);
        crate::theme::apply(&p.theme);
        crate::theme::set_options(p.system_accent, p.reduce_transparency);
        set_hold(w.app(), p.background && !p.visible_only_open);
        changed(&w);
        w.changed(Changed::Favorites);
        // The rows show the new values.
        if let Some(col) = anchor.upgrade().and_then(|a| a.ancestor(adw::PreferencesGroup::static_type())).and_then(|g| g.parent()).and_downcast::<gtk::Box>() {
            fill(&w, &col);
        }
        if ok {
            w.toast(t("Settings restored"));
        }
    });
}

fn about_group(win: &Window) -> adw::PreferencesGroup {
    let g = group(Some(t("About")), Some(t("SendCtrl speaks the LocalSend protocol (v2.2, and v1 for old apps), so it works with the official LocalSend apps on Android, iOS, Windows, macOS and Linux. It is not made by or affiliated with the LocalSend project.")));
    g.add(&row(Some("help-about-symbolic"), t("Version"), Some(env!("CARGO_PKG_VERSION"))));
    let fp = win.engine().fingerprint();
    let id = row(Some("channel-secure-symbolic"), t("Device ID"), Some(&fp));
    id.set_subtitle_lines(3);
    id.set_subtitle_selectable(true);
    let copy = gtk::Button::builder().icon_name("edit-copy-symbolic").tooltip_text(t("Copy")).css_classes(["flat", "circular"]).valign(gtk::Align::Center).build();
    {
        let w = win.clone();
        copy.connect_clicked(move |_| crate::ui::history::copy_text(&w, &w.engine().fingerprint()));
    }
    id.add_suffix(&copy);
    g.add(&id);
    if !win.i().identity_saved.get() {
        g.add(&row(Some("dialog-warning-symbolic"), t("The keyring isn't available"), Some(t("This phone gets a new device ID every time SendCtrl starts, so favourites on other devices won't recognise it."))));
    }
    g.add(&row(Some("network-wired-symbolic"), t("Firewall"), Some(if packaged() { t("postmarketOS opens port 53317 (UDP and TCP) for LocalSend. A different port needs: sudo sendctrl-firewall open PORT") } else { t("postmarketOS opens port 53317 (UDP and TCP) for LocalSend. A different port needs: sudo sh install.sh --open-port PORT") })));
    for (icon, title, sub, url) in [
        ("sendctrl-bug-symbolic", t("Report a bug"), t("Found a problem or have an idea? Open an issue on GitHub"), ISSUES_URL),
        ("sendctrl-code-symbolic", t("Source code"), "github.com/VoidedKN0X/SendCtrl-Linux", REPO_URL),
        ("sendctrl-gavel-symbolic", t("Licence"), t("GNU General Public License v3.0"), LICENCE_URL),
    ] {
        let r = row(Some(icon), title, Some(sub));
        r.set_activatable(true);
        let w = win.clone();
        r.connect_activated(move |_| open_page(&w, url));
        g.add(&r);
    }
    g
}

/// Supporting SendCtrl, and the version, at the end of the tab.
fn footer(win: &Window) -> gtk::Box {
    let foot = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let b = gtk::Button::builder().child(&widgets::wraps(adw::ButtonContent::builder().icon_name("sendctrl-heart-symbolic").label(t("Support SendCtrl")).build())).css_classes(["accent-button", "support-button"]).build();
    let w = win.clone();
    b.connect_clicked(move |_| open_page(&w, SPONSOR_URL));
    foot.append(&b);
    foot.append(&gtk::Label::builder().label(t("GOOGLE-FREE · TELEMETRY-FREE · ARM64")).justify(gtk::Justification::Center).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["footer-badges"]).build());
    foot.append(&gtk::Label::builder().label(f("SendCtrl {version} · VKNXWorks", &[("version", &env!("CARGO_PKG_VERSION"))])).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).css_classes(["dim-label", "caption"]).build());
    foot
}

fn fill(win: &Window, col: &gtk::Box) {
    while let Some(c) = col.first_child() {
        col.remove(&c);
        crate::ui::release::removed(&c);
    }
    let p = prefs::load();
    let title = gtk::Label::builder().label(t("Settings")).css_classes(["page-title"]).xalign(0.0).margin_start(4).margin_top(4).margin_bottom(4).build();
    widgets::fit_title(&title, 44);
    col.append(&title);
    for g in [receive_group(win, &p), send_group(win, &p), network_group(win, &p), background_group(win, &p), backup_group(win), appearance_group(win, &p), privacy_group(win, &p), about_group(win)] {
        g.set_margin_top(14);
        col.append(&g);
    }
    let foot = footer(win);
    foot.set_margin_top(18);
    col.append(&foot);
}

pub fn view(win: &Window) -> gtk::ScrolledWindow {
    let (sw, col) = widgets::page_column();
    fill(win, &col);
    sw
}

/// Installed from the sendctrl package (in /usr) rather than with install.sh.
fn packaged() -> bool {
    std::env::current_exe().is_ok_and(|p| p.starts_with("/usr/"))
}
