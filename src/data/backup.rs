// SPDX-License-Identifier: GPL-3.0-only
//! Saving SendCtrl's settings to a file and restoring them (data/settings/SettingsBackup.kt): the
//! same fields as on Android, so files move both ways, and a settings.json restores too. Never in
//! the file: the PINs, keys, this phone's certificate and token, the history or the folder you
//! picked. Every field is optional; privacy only gets stricter.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::data::prefs::{Favorite, Prefs};

const FORMAT: &str = "sendctrl-settings";
const VERSION: i64 = 1;
pub const MAX_BYTES: usize = 256 * 1024;
const LOCK_ORDER: [&str; 6] = ["IMMEDIATELY", "MINUTE_1", "MINUTES_5", "MINUTES_15", "HOUR_1", "RESTART"];
/// From asking the most to asking the least.
const QUICK_SAVE: [&str; 3] = ["off", "favorites", "on"];

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Backup {
    pub format: String,
    pub version: i64,
    #[serde(rename = "appVersion")]
    pub app_version: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: Option<String>,
    pub alias: Option<String>,
    pub device_model: Option<String>,
    pub device_type: Option<String>,
    pub port: Option<i64>,
    pub https: Option<bool>,
    pub multicast_group: Option<String>,
    pub discovery_timeout_ms: Option<u64>,
    pub receive: Option<bool>,
    pub quick_save: Option<String>,
    pub save_history: Option<bool>,
    pub verify_checksums: Option<bool>,
    pub auto_finish: Option<bool>,
    pub create_checksums: Option<bool>,
    pub send_mode: Option<String>,
    pub favorites: Option<Vec<Favorite>>,
    pub web_auto_accept: Option<bool>,
    pub background: Option<bool>,
    pub lock_timeout: Option<String>,
    pub system_accent: Option<bool>,
    pub reduce_transparency: Option<bool>,
    // Only SendCtrl for Linux has these (Android leaves them alone).
    pub theme: Option<String>,
    pub visible_only_open: Option<bool>,
    pub open_with: Option<bool>,
}

#[derive(Debug, PartialEq)]
pub enum BackupError {
    NotValid,
    TooNew,
}

pub fn export(p: &Prefs, now: &str) -> String {
    let b = Backup {
        format: FORMAT.into(),
        version: VERSION,
        app_version: Some(env!("CARGO_PKG_VERSION").into()),
        created_at: Some(now.into()),
        alias: Some(p.alias.clone()),
        device_model: Some(p.device_model.clone()),
        device_type: Some(p.device_type.clone()),
        port: Some(p.port as i64),
        https: Some(p.https),
        multicast_group: Some(p.multicast_group.clone()),
        discovery_timeout_ms: Some(p.discovery_timeout_ms),
        receive: Some(p.receive),
        quick_save: Some(p.quick_save.clone()),
        save_history: Some(p.save_history),
        verify_checksums: Some(p.verify_checksums),
        auto_finish: Some(p.auto_finish),
        create_checksums: Some(p.create_checksums),
        send_mode: Some(p.send_mode.clone()),
        favorites: Some(p.favorites.clone()),
        web_auto_accept: Some(p.web_auto_accept),
        background: Some(p.background),
        lock_timeout: Some(p.lock_timeout.clone()),
        system_accent: Some(p.system_accent),
        reduce_transparency: Some(p.reduce_transparency),
        theme: Some(p.theme.clone()),
        visible_only_open: Some(p.visible_only_open),
        open_with: Some(p.open_with),
    };
    serde_json::to_string_pretty(&b).unwrap_or_default()
}

pub fn parse(text: &str) -> Result<Backup, BackupError> {
    let v: Value = serde_json::from_str(text).map_err(|_| BackupError::NotValid)?;
    let o = v.as_object().ok_or(BackupError::NotValid)?;
    // A settings.json (no format, but its own fields) counts too.
    let own = !o.contains_key("format") && o.contains_key("quick_save") && o.contains_key("http_token");
    if !own {
        if o.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(BackupError::NotValid);
        }
        match o.get("version").map(Value::as_i64) {
            None => {}
            Some(Some(n)) if n <= VERSION => {}
            Some(Some(_)) => return Err(BackupError::TooNew),
            Some(None) => return Err(BackupError::NotValid),
        }
    }
    serde_json::from_value(v).map_err(|_| BackupError::NotValid)
}

/// `b` applied to `cur`: the file can turn encryption on, make Quick save ask more, stop shared links
/// from downloading without asking and make "Lock again" sooner, never the other way round.
pub fn apply(b: &Backup, cur: &Prefs) -> Prefs {
    let mut p = cur.clone();
    let text = |s: &Option<String>| s.as_deref().map(|s| s.trim().chars().take(64).collect::<String>());
    if let Some(a) = text(&b.alias).filter(|a| !a.is_empty()) {
        p.alias = a;
    }
    p.device_model = text(&b.device_model).unwrap_or(p.device_model);
    if let Some(k) = b.device_type.as_deref().filter(|k| ["mobile", "desktop", "web", "headless", "server"].contains(k)) {
        p.device_type = k.into();
    }
    if let Some(n) = b.port.filter(|n| (1024..=65535).contains(n)) {
        p.port = n as u16;
    }
    p.https |= b.https == Some(true);
    if let Some(g) = b.multicast_group.as_deref().and_then(|g| g.trim().parse::<std::net::Ipv4Addr>().ok()).filter(|g| g.is_multicast()) {
        p.multicast_group = g.to_string();
    }
    p.discovery_timeout_ms = b.discovery_timeout_ms.filter(|n| [500, 1000, 2000, 5000].contains(n)).unwrap_or(p.discovery_timeout_ms);
    p.receive = b.receive.unwrap_or(p.receive);
    let sooner = |order: &[&str], new: &Option<String>, old: &str| -> Option<String> {
        let at = |k: &str| order.iter().position(|x| *x == k);
        let new = new.as_deref()?;
        (at(new)? < at(old).unwrap_or(0)).then(|| new.to_string())
    };
    if let Some(q) = sooner(&QUICK_SAVE, &b.quick_save, &cur.quick_save) {
        p.quick_save = q;
    }
    if let Some(l) = sooner(&LOCK_ORDER, &b.lock_timeout, &cur.lock_timeout) {
        p.lock_timeout = l;
    }
    p.save_history = b.save_history.unwrap_or(p.save_history);
    p.verify_checksums = b.verify_checksums.unwrap_or(p.verify_checksums);
    p.auto_finish = b.auto_finish.unwrap_or(p.auto_finish);
    p.create_checksums = b.create_checksums.unwrap_or(p.create_checksums);
    if let Some(m) = b.send_mode.as_deref().filter(|m| ["single", "multiple"].contains(m)) {
        p.send_mode = m.into();
    }
    if let Some(f) = &b.favorites {
        let mut seen = std::collections::HashSet::new();
        p.favorites = f.iter().filter(|x| !x.fingerprint.trim().is_empty() && seen.insert(x.fingerprint.clone())).cloned().collect();
    }
    p.web_auto_accept &= b.web_auto_accept != Some(false);
    p.background = b.background.unwrap_or(p.background);
    p.visible_only_open |= b.visible_only_open == Some(true);
    p.open_with = b.open_with.unwrap_or(p.open_with);
    p.system_accent = b.system_accent.unwrap_or(p.system_accent);
    p.reduce_transparency = b.reduce_transparency.unwrap_or(p.reduce_transparency);
    if let Some(v) = b.theme.as_deref().filter(|v| ["system", "light", "dark", "black"].contains(v)) {
        p.theme = v.into();
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Prefs {
        Prefs { pin_sealed: "sealed-secret".into(), http_token: "token-secret".into(), destination: "/folder-secret".into(), require_pin: true, ..Prefs::default() }
    }

    #[test]
    fn no_secrets_in_the_file() {
        let text = export(&some(), "2026-01-01T00:00:00+01:00");
        assert!(!text.contains("secret"), "{text}");
        let v: Value = serde_json::from_str(&text).unwrap();
        for k in v.as_object().unwrap().keys() {
            assert!(!["pin_sealed", "http_token", "destination", "require_pin", "pin_offer_done"].contains(&k.as_str()), "{k}");
        }
    }

    #[test]
    fn comes_back_and_leaves_the_rest() {
        let from = Prefs { alias: "Kitchen phone".into(), port: 40000, theme: "dark".into(), save_history: false, favorites: vec![Favorite { fingerprint: "AB".into(), alias: "Laptop".into(), ..Default::default() }], ..Prefs::default() };
        let cur = some();
        let p = apply(&parse(&export(&from, "x")).unwrap(), &cur);
        assert_eq!((p.alias.as_str(), p.port, p.theme.as_str(), p.save_history, p.favorites.len()), ("Kitchen phone", 40000, "dark", false, 1));
        assert_eq!((p.pin_sealed, p.http_token, p.destination, p.require_pin), (cur.pin_sealed, cur.http_token, cur.destination, true));
    }

    #[test]
    fn privacy_only_gets_stricter() {
        let loose = parse(r#"{"format":"sendctrl-settings","version":1,"https":false,"quick_save":"on","lock_timeout":"RESTART","web_auto_accept":true,"visible_only_open":false}"#).unwrap();
        let strict = Prefs { https: true, quick_save: "favorites".into(), lock_timeout: "MINUTE_1".into(), web_auto_accept: false, visible_only_open: true, ..Prefs::default() };
        let p = apply(&loose, &strict);
        assert!(p.https && !p.web_auto_accept && p.visible_only_open);
        assert_eq!((p.quick_save.as_str(), p.lock_timeout.as_str()), ("favorites", "MINUTE_1"));
        let p = apply(&parse(r#"{"format":"sendctrl-settings","quick_save":"off","lock_timeout":"IMMEDIATELY"}"#).unwrap(), &strict);
        assert_eq!((p.quick_save.as_str(), p.lock_timeout.as_str()), ("off", "IMMEDIATELY"));
    }

    #[test]
    fn other_files() {
        assert_eq!(parse("hello").err(), Some(BackupError::NotValid));
        assert_eq!(parse(r#"{"format":"other"}"#).err(), Some(BackupError::NotValid));
        assert_eq!(parse(r#"{"format":"sendctrl-settings","version":2}"#).err(), Some(BackupError::TooNew));
        assert!(parse(&serde_json::to_string(&Prefs::default()).unwrap()).is_ok());
        let p = apply(&parse(r#"{"format":"sendctrl-settings","port":80,"multicast_group":"10.0.0.1","send_mode":"x","theme":"x"}"#).unwrap(), &some());
        assert_eq!((p.port, p.multicast_group.as_str(), p.send_mode.as_str(), p.theme.as_str()), (53317, "224.0.0.167", "single", "system"));
    }
}
