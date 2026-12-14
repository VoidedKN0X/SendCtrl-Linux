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

/// The saved identity, or a new one. `false` when the keyring couldn't be used: then the identity
/// only lasts until SendCtrl quits (other devices see a new device next time).
pub fn load_or_create() -> (Identity, bool) {
    let b64 = base64::engine::general_purpose::STANDARD;
    if let Some(s) = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice::<Stored>(&b).ok()) {
        if let (Ok(cert), Some(key)) = (b64.decode(&s.cert), keys::get(keys::DATA, false)) {
            if let Some(k) = keys::unb64(&s.key_sealed).and_then(|d| keys::open(&key, &d)) {
                return (Identity { cert_der: cert, key_der: k }, true);
            }
        }
    }
    let id = Identity::generate().expect("certificate");
    let Some(key) = keys::get(keys::DATA, true) else { return (id, false) };
    let s = Stored { cert: b64.encode(&id.cert_der), key_sealed: keys::b64(&keys::seal(&key, &id.key_der)) };
    let p = path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let ok = serde_json::to_vec_pretty(&s).ok().map(|j| std::fs::write(&p, j).is_ok()).unwrap_or(false);
    (id, ok)
}
