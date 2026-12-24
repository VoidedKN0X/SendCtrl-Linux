// SPDX-License-Identifier: GPL-3.0-only
//! This device's certificate (the LocalSend device ID is its SHA-256). The certificate is kept in
//! ~/.config/sendctrl/identity.json; its private key next to it, encrypted with the data key that
//! lives in the keyring, so a copy of the files alone can't pose as this phone.

use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::data::keys;
use crate::net::tls::Identity;

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Stored {
    cert: String,
    key_sealed: String,
}

fn path() -> std::path::PathBuf {
    crate::data::prefs::dir().join("identity.json")
}

/// What the start found.
pub enum Loaded {
    /// The saved identity, or a new one. `false`: a new one that couldn't be saved, so it only lasts
    /// until SendCtrl quits.
    Ready(Identity, bool),
    /// There is a saved one, but the keyring didn't answer: asked again, and never replaced.
    Silent,
}

/// Loads the identity, off the main thread. When the keyring takes longer than two seconds this
/// returns None and `later` gets it on the main thread as soon as the keyring does answer (asked
/// again after 5 seconds, then ever less often, up to once a minute).
pub fn start(later: impl FnOnce(Identity, bool) + Send + 'static) -> Option<(Identity, bool)> {
    use std::sync::{Arc, Condvar, Mutex};
    /// What came, and whether the start still waits for it.
    struct Hand(Option<(Identity, bool)>, bool);
    let hand = Arc::new((Mutex::new(Hand(None, true)), Condvar::new()));
    let h = hand.clone();
    std::thread::spawn(move || {
        let mut wait = 5;
        let got = loop {
            match load_or_create() {
                Loaded::Ready(id, saved) => break (id, saved),
                Loaded::Silent => {
                    std::thread::sleep(std::time::Duration::from_secs(wait));
                    wait = (wait * 2).min(60);
                }
            }
        };
        let mut s = h.0.lock().unwrap_or_else(|e| e.into_inner());
        if s.1 {
            s.0 = Some(got);
            h.1.notify_all();
        } else {
            gtk::glib::MainContext::default().invoke(move || later(got.0, got.1));
        }
    });
    let s = hand.0.lock().unwrap_or_else(|e| e.into_inner());
    let (mut s, _) = hand.1.wait_timeout_while(s, std::time::Duration::from_secs(2), |s| s.0.is_none()).unwrap_or_else(|e| e.into_inner());
    s.1 = false;
    s.0.take()
}

pub fn load_or_create() -> Loaded {
    from_file(&path(), |create| keys::get(keys::DATA, create))
}

fn from_file(path: &std::path::Path, key: impl Fn(bool) -> Result<Option<[u8; 32]>, ()>) -> Loaded {
    let b64 = base64::engine::general_purpose::STANDARD;
    if let Some(s) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Stored>(&b).ok()) {
        let Ok(found) = key(false) else { return Loaded::Silent };
        let k = found.and_then(|key| keys::unb64(&s.key_sealed).and_then(|d| keys::open(&key, &d)));
        if let (Ok(cert), Some(k)) = (b64.decode(&s.cert), k) {
            return Loaded::Ready(Identity { cert_der: cert, key_der: k }, true);
        }
        // The keyring answered and its key doesn't open this one: kept aside.
        let _ = std::fs::rename(path, path.with_extension("json.unreadable"));
    }
    let id = Identity::generate().expect("certificate");
    let Ok(Some(key)) = key(true) else { return Loaded::Ready(id, false) };
    let s = Stored { cert: b64.encode(&id.cert_der), key_sealed: keys::b64(&keys::seal(&key, &id.key_der)) };
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let ok = serde_json::to_vec_pretty(&s).ok().map(|j| crate::data::write_private(path, &j).is_ok()).unwrap_or(false);
    Loaded::Ready(id, ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_keyring_keeps_the_identity() {
        let p = std::env::temp_dir().join(format!("sendctrl-identity-{}", std::process::id())).join("identity.json");
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
        let Loaded::Ready(first, true) = from_file(&p, |_| Ok(Some([5; 32]))) else { panic!() };
        let disk = std::fs::read(&p).unwrap();
        assert!(matches!(from_file(&p, |_| Err(())), Loaded::Silent));
        // Silent for the read, back for whatever would come next.
        assert!(matches!(from_file(&p, |create| if create { Ok(Some([6; 32])) } else { Err(()) }), Loaded::Silent));
        assert_eq!(std::fs::read(&p).unwrap(), disk);
        let Loaded::Ready(again, true) = from_file(&p, |_| Ok(Some([5; 32]))) else { panic!() };
        assert_eq!(again.key_der, first.key_der);
        // The key is really gone: a new identity, and the old one is kept aside.
        let Loaded::Ready(new, true) = from_file(&p, |_| Ok(Some([7; 32]))) else { panic!() };
        assert_ne!(new.key_der, first.key_der);
        assert_eq!(std::fs::read(p.with_extension("json.unreadable")).unwrap(), disk);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}
