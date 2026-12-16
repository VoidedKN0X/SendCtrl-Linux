// SPDX-License-Identifier: GPL-3.0-only
//! The receive history: files and messages that arrived, newest first (a JSON file in
//! ~/.local/share/sendctrl, encrypted at rest as on Android: [crate::data::sealed]). Written by
//! the engine, also while the window is closed.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::data::sealed;

const MAX: usize = 500;
/// One reader or writer at a time. Holds what arrived while the file couldn't be opened (sealed,
/// and the keyring out of reach): it joins the history as soon as it opens again.
static LOCK: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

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

#[cfg(test)]
thread_local! {
    static TEST_FILE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn file() -> PathBuf {
    #[cfg(test)]
    if let Some(f) = TEST_FILE.with(|f| f.borrow().clone()) {
        return f;
    }
    crate::data::prefs::data_dir().join("history.json")
}

pub fn list() -> Vec<Entry> {
    let mut waiting = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    read(&mut waiting).unwrap_or_else(|| waiting.clone())
}

/// The history; None while its file can't be opened (then nothing is written).
fn read(waiting: &mut Vec<Entry>) -> Option<Vec<Entry>> {
    let mut v: Vec<Entry> = match sealed::read(&file()) {
        sealed::Read::Data(b) => serde_json::from_slice(&b).unwrap_or_default(),
        sealed::Read::Missing => vec![],
        sealed::Read::Locked => return None,
    };
    if !waiting.is_empty() {
        v.splice(0..0, waiting.drain(..));
        v.truncate(MAX);
        write(&v);
    }
    Some(v)
}

fn write(v: &[Entry]) {
    if let Ok(j) = serde_json::to_vec(v) {
        let _ = sealed::write(&file(), &j);
    }
}

fn add(e: Entry) {
    let mut waiting = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match read(&mut waiting) {
        Some(mut v) => {
            v.insert(0, e);
            v.truncate(MAX);
            write(&v);
        }
        None => {
            waiting.insert(0, e);
            waiting.truncate(MAX);
        }
    }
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
    let mut waiting = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let gone = match read(&mut waiting) {
        Some(mut v) => v.iter().position(|e| e.id == id).map(|i| {
            let e = v.remove(i);
            write(&v);
            e
        }),
        None => waiting.iter().position(|e| e.id == id).map(|i| waiting.remove(i)),
    };
    if delete_file
        && let Some(p) = gone.and_then(|e| e.path()) {
            let _ = std::fs::remove_file(p);
        }
}

/// Forgets the history (the files stay).
pub fn clear() {
    let mut waiting = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    waiting.clear();
    sealed::delete(&file());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_on_disk_moved_from_plain_and_kept_while_locked() {
        let d = std::env::temp_dir().join(format!("sendctrl-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        TEST_FILE.with(|f| f.replace(Some(d.join("history.json"))));
        // A history from before encryption: read, and sealed in place.
        std::fs::write(file(), br#"[{"id":"1","kind":"message","sender":"Alex's laptop","time":5,"text":"a private note"}]"#).unwrap();
        assert_eq!(list().len(), 1);
        let disk = std::fs::read(file()).unwrap();
        assert!(sealed::is_sealed(&disk));
        assert!(!disk.windows(7).any(|w| w == b"private"));
        // New entries are written sealed, newest first.
        add_message("Sam's phone", "another secret");
        add_file("Sam's phone", Path::new("/tmp/none/holiday.jpg"), 12, "image/jpeg");
        let disk = std::fs::read(file()).unwrap();
        assert!(sealed::is_sealed(&disk) && !disk.windows(6).any(|w| w == b"secret") && !disk.windows(7).any(|w| w == b"holiday"));
        let l = list();
        assert_eq!(l.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["file", "message", "message"]);
        assert_eq!(l[1].text, "another secret");
        // The keyring can't be reached: the file stays, what arrives waits in memory.
        sealed::TEST_KEY.with(|k| k.set(None));
        assert!(list().is_empty());
        add_message("Alex's laptop", "while locked");
        assert_eq!(list().len(), 1);
        assert_eq!(std::fs::read(file()).unwrap(), disk);
        // It answers again: everything is there, and on disk.
        sealed::TEST_KEY.with(|k| k.set(Some([7; 32])));
        let l = list();
        assert_eq!(l.len(), 4);
        assert_eq!(l[0].text, "while locked");
        assert!(LOCK.lock().unwrap().is_empty());
        let id = l[0].id.clone();
        remove(&id, false);
        assert_eq!(list().len(), 3);
        clear();
        assert!(list().is_empty());
        assert!(!file().exists());
        std::fs::remove_dir_all(&d).ok();
    }
}
