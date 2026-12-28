// SPDX-License-Identifier: GPL-3.0-only
//! SendCtrl for Linux phones: LocalSend-compatible file and text sharing on GTK4/libadwaita.
//!
//!   sendctrl                    open the app
//!   sendctrl --send FILE…       open Send with these files (also from "Open with" and share menus)
//!   sendctrl --background       start at login without a window and receive (background mode)

/// A test or debug hook from the environment (`SENDCTRL_TAB`, …): only in builds with the
/// `testhooks` feature (and unit tests); release builds don't read (or contain) them.
#[macro_export]
macro_rules! hook {
    ($name:literal) => {{
        #[cfg(any(test, feature = "testhooks"))]
        let v = std::env::var($name);
        #[cfg(not(any(test, feature = "testhooks")))]
        let v: Result<String, std::env::VarError> = Err(std::env::VarError::NotPresent);
        v
    }};
}

mod plain;
mod app;
mod data;
#[cfg(feature = "testhooks")]
mod headless;
mod haptic;
mod i18n;
#[allow(dead_code)]
mod intact;
mod net;
mod rt;
mod saved;
mod theme;
mod ui;

use std::sync::atomic::{AtomicBool, Ordering};

use adw::prelude::*;
use gtk::{gio, glib};

static BACKGROUND: AtomicBool = AtomicBool::new(false);

/// SENDCTRL_TEST=1: a separate instance for testing, with its own app ID, keyring items, settings
/// folder (sendctrl-test), port, multicast port and name (SENDCTRL_TEST_PORT, _MCAST_PORT, _ALIAS),
/// bound to 127.0.0.1. It never talks to the SendCtrl you use or to your network.
pub fn test_mode() -> bool {
    if !cfg!(any(test, feature = "testhooks")) {
        return false;
    }
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| crate::hook!("SENDCTRL_TEST").ok().is_some())
}

/// The application ID (also the keyring items' "application" attribute).
pub fn app_id() -> &'static str {
    if test_mode() { "com.vknxworks.SendCtrl.Test" } else { "com.vknxworks.SendCtrl" }
}

const RES: &str = "/com/vknxworks/SendCtrl";

fn action(app: &adw::Application, name: &str, f: impl Fn(&ui::window::Window, String) + 'static) {
    let a = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
    a.connect_activate(move |_, v| {
        let s = v.and_then(|v| v.get::<String>()).unwrap_or_default();
        if let Some(w) = ui::window::Window::current() {
            f(&w, s);
        }
    });
    app.add_action(&a);
}

fn startup(app: &adw::Application) {
    // The phone locks its screen or goes to sleep: SendCtrl locks with it.
    data::guard::on_screen_lock(|| {
        if data::lock::enabled() && data::lock::is_open() {
            ui::lock::lock_now();
        }
    });
    app::set(app);
    let p = data::prefs::load();
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::IconTheme::for_display(&display).add_resource_path(&format!("{RES}/icons"));
    }
    theme::init(RES, &p.theme, p.system_accent, p.reduce_transparency);
    #[cfg(feature = "testhooks")]
    ui::soak::font("SENDCTRL_TEST_FONT");
    // Test instances leave these alone, unless SENDCTRL_TEST_AUTOSTART says to (with a temp HOME).
    if !test_mode() || crate::hook!("SENDCTRL_TEST_AUTOSTART").is_ok() {
        data::integration::set_open_with(p.open_with);
        data::prefs::set_autostart(p.background && !p.visible_only_open);
    }

    // The engine runs from the start: receiving doesn't wait for the window.
    // Until the keyring has given this phone's identity, nothing goes on the network.
    let identity = data::identity::start(
        |id, saved| {
            if let Some(w) = ui::window::Window::current() {
                w.i().identity_saved.set(saved);
                w.engine().go_on(id);
                // The receive PIN can be read now, too.
                data::prefs::apply(&w.engine(), &data::prefs::load());
                w.changed(ui::window::Changed::Server);
                w.changed(ui::window::Changed::Prefs);
            }
        },
        || {
            if let Some(w) = ui::window::Window::current() {
                w.changed(ui::window::Changed::Server);
            }
        },
    );
    let saved = identity.as_ref().is_none_or(|(_, saved)| *saved);
    let (tx, rx) = async_channel::unbounded();
    let engine = match identity {
        Some((id, _)) if p.require_pin && data::keys::known(data::keys::DATA).is_none() => {
            // A new identity, and a keyring that says nothing: no PIN is right until it answers.
            let e = net::Engine::start(data::prefs::closed_config(&p), id, p.http_token.clone(), tx);
            data::prefs::apply(&e, &p);
            e
        }
        Some((id, _)) => net::Engine::start(data::prefs::engine_config(&p), id, p.http_token.clone(), tx),
        None => {
            let stand_in = net::tls::Identity::generate().expect("certificate");
            net::Engine::hold(data::prefs::closed_config(&p), stand_in, p.http_token.clone(), tx)
        }
    };
    let win = ui::window::Window::new(app, engine, saved);
    rt::spawn_local(async move {
        while let Ok(ev) = rx.recv().await {
            if let Some(w) = ui::window::Window::current() {
                w.handle(ev);
            }
        }
    });
    if data::lock::enabled() && !data::lock::is_open() {
        ui::lock::lock_screen(&win);
    }
    ui::window::tell_unreadable(win.widget());
    saved::on_failure(|| {
        let Some(w) = ui::window::Window::current() else { return false };
        let now = w.widget().is_visible() && !w.locked();
        if now {
            w.toast(i18n::t("This couldn't be saved. Is this phone's storage full?"));
        }
        now
    });
    saved::later();
    // "Visible only while Receive is open" leaves nothing to do without a window.
    if p.background && !p.visible_only_open {
        ui::settings::set_hold(app, true);
    }

    let quit = gio::SimpleAction::new("quit", None);
    let a = app.clone();
    quit.connect_activate(move |_, _| a.quit());
    app.add_action(&quit);
    action(app, "accept", |w, s| w.accept(&s));
    action(app, "decline", |w, s| w.decline(&s));
    action(app, "show-request", |w, s| {
        w.present();
        if w.locked() {
            ui::lock::open_after_unlock(&format!("request:{s}"));
        } else {
            ui::open_target(w, &format!("request:{s}"));
        }
    });
    action(app, "copy-text", |w, s| {
        if let Ok(text) = String::from_utf8(glib::base64_decode(&s)) {
            w.widget().clipboard().set_text(&text);
        }
    });
    let hist = gio::SimpleAction::new("show-history", None);
    hist.connect_activate(|_, _| {
        if let Some(w) = ui::window::Window::current() {
            w.present();
            if w.locked() {
                ui::lock::open_after_unlock("history");
            } else {
                ui::open_target(&w, "history");
            }
        }
    });
    app.add_action(&hist);
    app.connect_shutdown(|_| {
        if let Some(w) = ui::window::Window::current() {
            w.engine().shutdown();
        }
    });
}

fn activate(app: &adw::Application) {
    let Some(w) = ui::window::Window::current() else { return };
    if BACKGROUND.swap(false, Ordering::SeqCst) {
        // Started at login: only stays when "Run in the background" is on (not from a stale entry).
        if !data::prefs::load().background || data::prefs::load().visible_only_open {
            app.quit();
        }
        return;
    }
    w.present();
    // For checking screens on a device: SENDCTRL_PAGE=history|favorites|selection|lock|pin|…
    if let Ok(p) = crate::hook!("SENDCTRL_PAGE") {
        let w = w.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || ui::open_target(&w, &p));
    }
    // SENDCTRL_TEST_CLOSE=<s>: closes the window after <s> seconds, as the close button would.
    #[cfg(feature = "testhooks")]
    if let Some(secs) = crate::hook!("SENDCTRL_TEST_CLOSE").ok().and_then(|v| v.parse::<u32>().ok()) {
        let win = w.widget().clone();
        glib::timeout_add_seconds_local_once(secs, move || win.close());
    }
    // Long runs and large text (SENDCTRL_TEST_SOAK, SENDCTRL_TEST_FONT / CTRL_FONT_SCALE).
    #[cfg(feature = "testhooks")]
    {
        let mut steps: Vec<ui::soak::Step> = vec![];
        for tab in ["receive", "send", "settings"] {
            steps.push((tab, std::rc::Rc::new(move || ui::home::select_tab(tab))));
        }
        for page in ["history", "favorites", "selection", "text", "address", "pin", "request", "message", "transfer", "sending"] {
            let w = w.clone();
            steps.push((page, std::rc::Rc::new(move || ui::open_target(&w, page))));
        }
        ui::soak::start(w.widget(), "SENDCTRL_TEST_SOAK", "SENDCTRL_TEST_FONT", steps);
    }
    // Test instances: SENDCTRL_TEST_SEND="HOST:PORT|FILE|FILE…" picks the files and sends them, as
    // tapping the device would.
    if let Some(spec) = crate::hook!("SENDCTRL_TEST_SEND").ok().filter(|_| test_mode()) {
        let mut parts = spec.split('|');
        let (host, port) = parts.next().and_then(|a| a.rsplit_once(':')).map(|(h, p)| (h.to_string(), p.parse().unwrap_or(53317))).unwrap_or_default();
        let items = net::send::items_from_paths(&parts.map(std::path::PathBuf::from).collect::<Vec<_>>());
        w.add_items(items);
        let w = w.clone();
        rt::spawn_local(async move {
            match rt::run(w.engine().probe(host, port)).await {
                Ok(d) => w.send_to(vec![d]),
                Err(e) => eprintln!("SENDCTRL-TEST probe failed: {e:#}"),
            }
        });
    }
}


/// This program's path for desktop entries (autostart, "Open with"): the installed
/// ~/.local/bin/sendctrl when it is there, otherwise the running file, never with the " (deleted)"
/// that /proc/self/exe shows while an update replaces it.
pub fn exe_path() -> String {
    let installed = gtk::glib::home_dir().join(".local/bin/sendctrl");
    let cur = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let cur = cur.strip_suffix(" (deleted)").unwrap_or(&cur).to_string();
    if installed.is_file() && (cur.is_empty() || !std::path::Path::new(&cur).is_file() || cur.ends_with("/.local/bin/sendctrl")) {
        return installed.to_string_lossy().to_string();
    }
    if cur.is_empty() { "sendctrl".to_string() } else { cur }
}

fn main() -> glib::ExitCode {
    // The main thread owns the main context from here on: a thread that is ready before run() starts would take it otherwise, and the app
    // wouldn't open.
    let context = gtk::glib::MainContext::default();
    let _main = context.acquire();
    let mut args: Vec<String> = std::env::args().collect();
    #[cfg(feature = "testhooks")]
    if let Some(i) = args.iter().position(|a| a == "--headless") {
        std::process::exit(headless::run(&args[i + 1..]));
    }
    data::guard::harden_process();
    let _ = rt::rt();
    // How the lock's file is, before anything is written.
    data::lock::init();
    // "Forgot PIN?" that was cut off is finished before anything shows.
    if data::reset::pending() {
        data::reset::run();
    }
    // The app lock's state in the keyring and in the app's files are brought in line, off the start
    // path (it asks the keyring). A lock that was taken off by deleting a file comes back on.
    std::thread::spawn(|| {
        let turned_on = data::lock::reconcile();
        gtk::glib::MainContext::default().invoke(move || ui::lock::settled(turned_on));
    });
    gio::resources_register_include!("sendctrl.gresource").expect("bundled resources");
    let app = adw::Application::builder().application_id(app_id()).flags(gio::ApplicationFlags::HANDLES_OPEN).build();
    app.connect_startup(startup);
    app.connect_activate(activate);
    // Files to send ("Open with", share menus, `sendctrl --send FILE…`).
    app.connect_open(|app, files, _| {
        BACKGROUND.store(false, Ordering::SeqCst);
        let paths: Vec<_> = files.iter().filter_map(|f| f.path()).collect();
        activate(app);
        if let Some(w) = ui::window::Window::current() {
            ui::home::select_tab("send");
            if !w.locked() {
                w.nav().pop_to_tag("home");
            }
            w.add_paths(paths);
        }
    });
    if let Some(i) = args.iter().position(|a| a == "--background") {
        args.remove(i);
        BACKGROUND.store(true, Ordering::SeqCst);
    }
    args.retain(|a| a != "--send");
    app.run_with_args(&args)
}
