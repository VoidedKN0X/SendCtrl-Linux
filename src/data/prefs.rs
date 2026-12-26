// SPDX-License-Identifier: GPL-3.0-only
//! The settings: a JSON file in ~/.config/sendctrl (or sendctrl-test for test instances).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::intact::{self, State};
use crate::net::{self, DeviceType, QuickSave};

/// A device you starred: requests from it can be accepted by themselves (Quick save: favourites).
#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Favorite {
    pub fingerprint: String,
    pub alias: String,
    pub ip: String,
    pub port: u16,
    pub https: bool,
    pub kind: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    // Appearance
    /// "system", "light", "dark" or "black".
    pub theme: String,
    /// "Colour from wallpaper": the phone's accent colour instead of SendCtrl's lime (on by default, as on Android).
    pub system_accent: bool,
    pub reduce_transparency: bool,
    // This device
    pub alias: String,
    pub device_model: String,
    /// mobile, desktop, web, headless or server.
    pub device_type: String,
    pub port: u16,
    /// HTTPS with this device's certificate (on in every official app).
    pub https: bool,
    pub multicast_group: String,
    pub discovery_timeout_ms: u64,
    // Receive
    /// The server is on: others can find you and send to you.
    pub receive: bool,
    /// "off", "favorites" or "on".
    pub quick_save: String,
    /// Listen and answer other devices' searches only while the Receive tab is on screen.
    pub visible_only_open: bool,
    /// The one-time offer of a receive PIN on the Receive tab was answered (either way).
    pub pin_offer_done: bool,
    pub require_pin: bool,
    /// The receive PIN, encrypted with the keyring's data key.
    pub pin_sealed: String,
    pub destination: String,
    pub save_history: bool,
    pub verify_checksums: bool,
    /// Close the progress screen by itself when everything arrived.
    pub auto_finish: bool,
    // Send
    pub create_checksums: bool,
    /// "single" (tap a device to send) or "multiple" (pick several, then send).
    pub send_mode: String,
    pub favorites: Vec<Favorite>,
    /// Share via link: let every browser download without asking.
    pub web_auto_accept: bool,
    // Background
    /// Keep receiving with the window closed, and start at login.
    pub background: bool,
    /// List SendCtrl in other apps' "Open with" and share menus.
    pub open_with: bool,
    // Privacy
    /// IMMEDIATELY, MINUTE_1, MINUTES_5, MINUTES_15, HOUR_1 or RESTART (as on Android).
    pub lock_timeout: String,
    /// The fingerprint sent in plain HTTP mode.
    pub http_token: String,
}

fn random_alias() -> String {
    use rand::seq::SliceRandom;
    let (adj, fruit): (&[&str], &[&str]) = match crate::i18n::language() {
        "nl" => (&["Blije", "Snelle", "Slimme", "Rustige", "Stoere", "Zonnige", "Vrolijke", "Dappere"], &["Appel", "Peer", "Kiwi", "Mango", "Banaan", "Druif", "Pruim", "Citroen"]),
        "fr" => (&["Pomme", "Poire", "Mangue", "Banane", "Prune", "Cerise", "Figue", "Pêche"], &["Rapide", "Joyeuse", "Calme", "Brillante", "Douce", "Sage", "Vive", "Fière"]),
        "de" => (&["Flinke", "Kluge", "Ruhige", "Mutige", "Sonnige", "Fröhliche", "Schnelle", "Wache"], &["Birne", "Kiwi", "Mango", "Banane", "Traube", "Pflaume", "Zitrone", "Feige"]),
        _ => (&["Nice", "Swift", "Smart", "Calm", "Brave", "Sunny", "Happy", "Bold"], &["Apple", "Pear", "Kiwi", "Mango", "Banana", "Grape", "Plum", "Lemon"]),
    };
    let mut r = rand::thread_rng();
    format!("{} {}", adj.choose(&mut r).unwrap(), fruit.choose(&mut r).unwrap())
}

/// The phone's model from the device tree ("Fairphone 6"), else "Linux".
pub fn system_model() -> String {
    std::fs::read_to_string("/sys/firmware/devicetree/base/model")
        .ok()
        .map(|s| s.trim_matches(char::from(0)).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Linux".into())
}

/// "mobile" on phones and tablets, "desktop" otherwise.
pub fn system_type() -> String {
    let chassis = std::fs::read_to_string("/sys/firmware/devicetree/base/chassis-type").unwrap_or_default();
    let chassis = chassis.trim_matches(char::from(0)).trim();
    if matches!(chassis, "handset" | "tablet") || (chassis.is_empty() && std::path::Path::new("/sys/firmware/devicetree/base").exists()) {
        "mobile".into()
    } else {
        "desktop".into()
    }
}

pub fn default_destination() -> PathBuf {
    gtk::glib::user_special_dir(gtk::glib::UserDirectory::Downloads).unwrap_or_else(|| gtk::glib::home_dir().join("Downloads")).join("SendCtrl")
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            system_accent: true,
            reduce_transparency: false,
            alias: random_alias(),
            device_model: system_model(),
            device_type: system_type(),
            port: 53317,
            https: true,
            multicast_group: "224.0.0.167".into(),
            discovery_timeout_ms: 500,
            receive: true,
            quick_save: "off".into(),
            visible_only_open: false,
            pin_offer_done: false,
            require_pin: false,
            pin_sealed: String::new(),
            destination: default_destination().display().to_string(),
            save_history: true,
            verify_checksums: true,
            auto_finish: false,
            create_checksums: false,
            send_mode: "single".into(),
            favorites: vec![],
            web_auto_accept: false,
            background: false,
            open_with: false,
            lock_timeout: "IMMEDIATELY".into(),
            http_token: uuid::Uuid::new_v4().to_string(),
        }
    }
}

impl Prefs {
    /// Seconds away before the app lock locks again; None: only when the app restarts.
    pub fn lock_timeout_secs(&self) -> Option<i64> {
        match self.lock_timeout.as_str() {
            "MINUTE_1" => Some(60),
            "MINUTES_5" => Some(300),
            "MINUTES_15" => Some(900),
            "HOUR_1" => Some(3600),
            "RESTART" => None,
            _ => Some(0),
        }
    }
}

pub fn dir() -> PathBuf {
    gtk::glib::user_config_dir().join(if crate::test_mode() { "sendctrl-test" } else { "sendctrl" })
}

pub fn data_dir() -> PathBuf {
    gtk::glib::user_data_dir().join(if crate::test_mode() { "sendctrl-test" } else { "sendctrl" })
}

fn path() -> PathBuf {
    dir().join("settings.json")
}

pub fn load() -> Prefs {
    let (mut p, state) = intact::load_checked::<Prefs>(&path());
    match state {
        State::Good => {}
        // Keep the first random alias and token.
        State::Missing => {
            save_file(&p);
        }
        _ => {
            // Who may see this phone, and the receive PIN, can be what couldn't be read: the stricter choice.
            p.visible_only_open = true;
            p.quick_save = "off".into();
            p.web_auto_accept = false;
            p.require_pin |= !p.pin_sealed.is_empty();
            save_file(&p);
        }
    }
    p
}

/// False: not saved, and that is said (saved.rs).
fn save_file(p: &Prefs) -> bool {
    crate::saved::json(p, |b| intact::write(&path(), b))
}

/// Saves, updates the running engine, autostart and the "Open with" entry.
/// False: it couldn't be saved.
pub fn save(p: &Prefs) -> bool {
    let ok = save_file(p);
    announce(p);
    ok
}

/// [change] for what decides who may send here: the engine only hears of it once it is saved. False: nothing
/// changed.
pub fn change_if_saved(f: impl FnOnce(&mut Prefs)) -> bool {
    let mut p = load();
    f(&mut p);
    saved_then(&p, save_file, announce)
}

fn saved_then(p: &Prefs, save: impl FnOnce(&Prefs) -> bool, tell: impl FnOnce(&Prefs)) -> bool {
    let ok = save(p);
    if ok {
        tell(p);
    }
    ok
}

/// The running engine, autostart and the "Open with" entry follow the settings.
fn announce(p: &Prefs) {
    if let Some(e) = net::engine() {
        apply(&e, p);
    }
    if !crate::test_mode() {
        set_autostart(p.background && !p.visible_only_open);
        crate::data::integration::set_open_with(p.open_with);
    }
}

pub fn update(f: impl FnOnce(&mut Prefs)) -> Prefs {
    change(f).0
}

/// As [update], and whether it was saved.
pub fn change(f: impl FnOnce(&mut Prefs)) -> (Prefs, bool) {
    let mut p = load();
    f(&mut p);
    let ok = save(&p);
    (p, ok)
}

/// A test instance's port from the environment (only in builds with the `testhooks` feature).
fn env_u16(name: &str) -> Option<u16> {
    #[cfg(any(test, feature = "testhooks"))]
    return std::env::var(name).ok().and_then(|v| v.parse().ok());
    #[cfg(not(any(test, feature = "testhooks")))]
    {
        let _ = name;
        None
    }
}

/// What the engine needs. Test instances (SENDCTRL_TEST=1) take their port, alias and multicast
/// port from SENDCTRL_TEST_PORT / _ALIAS / _MCAST_PORT and stay on 127.0.0.1, unless
/// SENDCTRL_TEST_NETNS=1 says they run in a private network namespace.
/// The Receive tab is on screen right now (kept by the window; background runs have none).
static RECEIVE_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn receive_open() -> bool {
    RECEIVE_OPEN.load(std::sync::atomic::Ordering::SeqCst)
}

/// Returns true when this changed it.
pub fn set_receive_open(open: bool) -> bool {
    RECEIVE_OPEN.swap(open, std::sync::atomic::Ordering::SeqCst) != open
}

pub fn engine_config(p: &Prefs) -> net::Config {
    let pin = if p.require_pin {
        // A PIN that can't be read still asks for one, and none is right: never "no PIN needed".
        Some(receive_pin(p).unwrap_or_else(no_pin))
    } else {
        None
    };
    config_with(p, pin)
}

/// The receive PIN; None when it can't be read (the keyring doesn't answer, or its key is gone).
pub fn receive_pin(p: &Prefs) -> Option<String> {
    crate::data::keys::decrypt_secret(&p.pin_sealed).ok().flatten().filter(|s| !s.is_empty())
}

/// What is known about the receive PIN.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ReceivePin {
    Off,
    Ready,
    /// The keyring hasn't answered yet: no PIN is right until it does.
    NotYet,
    /// The key that opens it is gone.
    Lost,
}

pub const PIN_NOT_YET: &str = "The PIN can't be read yet, because this phone's keyring isn't answering. Until then nobody can send to you.";

/// The keyring answered that it has no key.
static NO_KEY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Never waits for the keyring.
pub fn receive_pin_state(p: &Prefs) -> ReceivePin {
    let known = crate::data::keys::known(crate::data::keys::DATA).is_some();
    pin_state(p.require_pin, known, NO_KEY.load(std::sync::atomic::Ordering::SeqCst), || receive_pin(p).is_some())
}

fn pin_state(required: bool, key: bool, no_key: bool, opens: impl FnOnce() -> bool) -> ReceivePin {
    match (required, key) {
        (false, _) => ReceivePin::Off,
        (true, true) if opens() => ReceivePin::Ready,
        (true, true) => ReceivePin::Lost,
        (true, false) if no_key => ReceivePin::Lost,
        (true, false) => ReceivePin::NotYet,
    }
}

/// The window came to the front, or the Receive page opened: asks for a PIN that couldn't be read yet again.
pub fn ask_pin_again() {
    if let Some(e) = net::engine().filter(|e| !e.held()) {
        let p = load();
        if receive_pin_state(&p) == ReceivePin::NotYet {
            apply(&e, &p);
        }
    }
}

/// Gives the engine these settings, from the main thread: never waits for the keyring. While that hasn't
/// answered no PIN is right; it is asked on a thread, and the engine gets the PIN when it answers.
pub fn apply(e: &std::sync::Arc<net::Engine>, p: &Prefs) {
    use crate::data::keys;
    use std::sync::atomic::{AtomicBool, Ordering};
    static ASKING: AtomicBool = AtomicBool::new(false);
    if !p.require_pin || keys::known(keys::DATA).is_some() {
        e.set_config(engine_config(p));
        return;
    }
    e.set_config(closed_config(p));
    if !ASKING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| {
            let answer = keys::get(keys::DATA, false);
            NO_KEY.store(answer == Ok(None), Ordering::SeqCst);
            ASKING.store(false, Ordering::SeqCst);
            if let Ok(key) = answer {
                gtk::glib::MainContext::default().invoke(move || {
                    if let Some(e) = net::engine().filter(|_| key.is_some()) {
                        e.set_config(engine_config(&load()));
                    }
                    // The pages say what is known now.
                    if let Some(w) = crate::ui::window::Window::current() {
                        w.changed(crate::ui::window::Changed::Server);
                    }
                });
            }
        });
    }
}

/// [engine_config] without asking the keyring (it isn't answering).
pub fn closed_config(p: &Prefs) -> net::Config {
    config_with(p, p.require_pin.then(no_pin))
}

/// Long and random: nobody's PIN.
fn no_pin() -> String {
    use rand::RngCore;
    let mut b = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut b);
    crate::data::keys::b64(&b)
}

fn config_with(p: &Prefs, pin: Option<String>) -> net::Config {
    let test = crate::test_mode();
    let mut c = net::Config {
        alias: if p.alias.trim().is_empty() { "SendCtrl".into() } else { p.alias.trim().to_string() },
        model: Some(p.device_model.trim().to_string()).filter(|s| !s.is_empty()),
        kind: DeviceType::parse(Some(&p.device_type)),
        port: p.port,
        https: p.https,
        group: p.multicast_group.parse().unwrap_or([224, 0, 0, 167].into()),
        mcast_port: 53317,
        pin,
        destination: PathBuf::from(&p.destination),
        quick_save: match p.quick_save.as_str() {
            "on" => QuickSave::On,
            "favorites" => QuickSave::Favorites,
            _ => QuickSave::Off,
        },
        favorites: p.favorites.iter().map(|f| f.fingerprint.clone()).collect(),
        verify_checksums: p.verify_checksums,
        create_checksums: p.create_checksums,
        save_history: p.save_history,
        timeout_ms: p.discovery_timeout_ms,
        receive: p.receive && (!p.visible_only_open || receive_open()),
        loopback_only: false,
        test_peer_port: None,
    };
    // Without the PIN (keyring locked or gone), refuse rather than receive without it.
    if p.require_pin && c.pin.is_none() {
        c.pin = Some(uuid::Uuid::new_v4().to_string());
    }
    if test {
        c.port = env_u16("SENDCTRL_TEST_PORT").unwrap_or(53391);
        c.mcast_port = env_u16("SENDCTRL_TEST_MCAST_PORT").unwrap_or(53390);
        c.test_peer_port = env_u16("SENDCTRL_TEST_PEER_PORT");
        c.loopback_only = crate::hook!("SENDCTRL_TEST_NETNS").ok().is_none();
        if let Ok(a) = crate::hook!("SENDCTRL_TEST_ALIAS") {
            c.alias = a;
        }
        if let Ok(pin) = crate::hook!("SENDCTRL_TEST_RECEIVE_PIN") {
            c.pin = Some(pin);
        }
        if let Ok(d) = crate::hook!("SENDCTRL_TEST_DEST") {
            c.destination = PathBuf::from(d);
        }
    }
    c
}

pub fn set_autostart(on: bool) {
    let dir = gtk::glib::user_config_dir().join("autostart");
    let file = dir.join("com.vknxworks.SendCtrl.Background.desktop");
    if !on {
        let _ = std::fs::remove_file(file);
        return;
    }
    let exe = crate::exe_path();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(
        file,
        format!("[Desktop Entry]\nType=Application\nName=SendCtrl (receive)\nComment=Receives files and messages from nearby devices\nExec={exe} --background\nIcon=com.vknxworks.SendCtrl\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receive_pin_change_is_saved_before_the_engine_hears_of_it() {
        let steps = std::cell::RefCell::new(vec![]);
        let run = |saves: bool| {
            steps.borrow_mut().clear();
            let ok = saved_then(
                &Prefs::default(),
                |_| {
                    steps.borrow_mut().push("save");
                    saves
                },
                |_| steps.borrow_mut().push("engine"),
            );
            (ok, steps.borrow().clone())
        };
        assert_eq!(run(true), (true, vec!["save", "engine"]));
        // Not saved: the engine keeps asking for the PIN, not even for a moment without.
        assert_eq!(run(false), (false, vec!["save"]));
    }

    #[test]
    fn a_pin_that_cannot_be_read_yet_is_not_a_lost_one() {
        use ReceivePin::*;
        assert_eq!(pin_state(false, false, false, || panic!("asked")), Off);
        assert_eq!(pin_state(true, false, false, || panic!("asked")), NotYet);
        assert_eq!(pin_state(true, false, true, || panic!("asked")), Lost);
        assert_eq!((pin_state(true, true, false, || true), pin_state(true, true, false, || false)), (Ready, Lost));
        // Until then a PIN is asked for that nobody has.
        let p = Prefs { require_pin: true, pin_sealed: "x".into(), ..Default::default() };
        let (a, b) = (closed_config(&p).pin.unwrap(), closed_config(&p).pin.unwrap());
        assert!(a.len() > 30 && a != b);
    }
}
