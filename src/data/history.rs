// SPDX-License-Identifier: GPL-3.0-only
//! The receive history: files and messages that arrived, newest first (a JSON file in
//! ~/.local/share/sendctrl). Written by the engine, also while the window is closed.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

const MAX: usize = 500;
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    /// "file" or "message".
    pub kind: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub mime: String,
    pub sender: String,
    /// Unix seconds.
    pub time: i64,
    pub text: String,
}

impl Entry {
    pub fn is_message(&self) -> bool {
        self.kind == "message"
    }
    pub fn path(&self) -> Option<PathBuf> {
        (!self.path.is_empty()).then(|| PathBuf::from(&self.path))
    }
}

fn file() -> PathBuf {
    crate::data::prefs::data_dir().join("history.json")
}

pub fn list() -> Vec<Entry> {
    let _l = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    read()
}

fn read() -> Vec<Entry> {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(v: &[Entry]) {
    let p = file();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(j) = serde_json::to_vec(v) {
        let tmp = p.with_extension("json.tmp");
        if crate::data::write_private(&tmp, &j).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

fn add(e: Entry) {
    let _l = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = read();
    v.insert(0, e);
    v.truncate(MAX);
    write(&v);
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn add_file(sender: &str, path: &Path, size: u64, mime: &str) {
    add(Entry {
        id: uuid::Uuid::new_v4().to_string(),
        kind: "file".into(),
        name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        path: path.display().to_string(),
        size,
        mime: mime.into(),
        sender: sender.into(),
        time: now(),
        text: String::new(),
    });
}

pub fn add_message(sender: &str, text: &str) {
    add(Entry { id: uuid::Uuid::new_v4().to_string(), kind: "message".into(), sender: sender.into(), time: now(), text: text.into(), size: text.len() as u64, mime: "text/plain".into(), ..Default::default() });
}

/// Removes the entry; with `delete_file` the received file too.
pub fn remove(id: &str, delete_file: bool) {
    let _l = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = read();
    if let Some(i) = v.iter().position(|e| e.id == id) {
        let e = v.remove(i);
        if delete_file
            && let Some(p) = e.path() {
                let _ = std::fs::remove_file(p);
            }
        write(&v);
    }
}

/// Forgets the history (the files stay).
pub fn clear() {
    let _l = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    write(&[]);
}
