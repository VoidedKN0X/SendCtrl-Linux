// SPDX-License-Identifier: GPL-3.0-only
//! The receive history: files and messages that arrived, newest first (a JSON file in
//! ~/.local/share/sendctrl, encrypted at rest as on Android: [crate::data::sealed]). Written by
//! the engine, also while the window is closed.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::data::sealed;
use crate::intact::{self, State};

const MAX: usize = 500;
/// One reader or writer at a time, and never while the keyring is being asked (the window and the receiving threads
/// take it too). Holds what arrived while the file couldn't be opened (sealed,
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

#[cfg(test)]
fn list() -> Vec<Entry> {
    let mut waiting = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    read(&mut waiting, sealed::key()).unwrap_or_else(|| waiting.clone())
}

/// [list] for the screens: read on a thread, as the keyring may take its time. And whether the history could be
/// read: without an answer from the keyring there are only the entries of since then.
pub async fn load() -> (Vec<Entry>, bool) {
    gtk::gio::spawn_blocking(|| {
        // (Asked before the lock is taken.)
        let key = if waiting() || file().symlink_metadata().is_ok() { sealed::key() } else { sealed::known() };
        let mut waiting = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        match read(&mut waiting, key) {
            Some(v) => (v, true),
            None => (waiting.clone(), false),
        }
    })
    .await
    .unwrap_or_default()
}

/// The history; None while its file can't be opened (then nothing is written). `key`: the keyring's answer.
fn read(waiting: &mut Vec<Entry>, key: Option<[u8; 32]>) -> Option<Vec<Entry>> {
    let mut v: Vec<Entry> = match sealed::read(&file(), key) {
        sealed::Read::Data(b) => match intact::parse::<Vec<Entry>>(&file(), &b) {
            (_, State::Untouchable) => return None,
            (v, state) => {
                // (The file as it was is kept.)
                if state == State::Damaged {
                    let _ = write(&v, key);
                }
                v
            }
        },
        sealed::Read::Missing => vec![],
        sealed::Read::Locked => return None,
    };
    if !waiting.is_empty() {
        v.splice(0..0, waiting.iter().cloned());
        v.truncate(MAX);
        // (Not saved: it goes on waiting.)
        if write(&v, key).is_ok() {
            waiting.clear();
        }
    }
    Some(v)
}

fn write(v: &[Entry], key: Option<[u8; 32]>) -> std::io::Result<()> {
    sealed::write(&file(), &serde_json::to_vec(v)?, key)
}

/// Never waits for the keyring: without the key the entry is kept in memory, and written when it answers.
fn add(e: Entry) {
    let key = sealed::known();
    let mut waiting = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if key.is_none() {
        waiting.insert(0, e);
        waiting.truncate(MAX);
        drop(waiting);
        #[cfg(test)]
        write_waiting();
        #[cfg(not(test))]
        write_later();
        return;
    }
    match read(&mut waiting, key) {
        Some(mut v) => {
            v.insert(0, e.clone());
            v.truncate(MAX);
            // What arrived isn't lost with a full storage: it waits, as with a silent keyring.
            if crate::saved::tell(write(&v, key)) {
                waiting.clear();
            } else {
                waiting.insert(0, e);
                waiting.truncate(MAX);
            }
        }
        None => {
            waiting.insert(0, e);
            waiting.truncate(MAX);
        }
    }
}

/// What waits in memory is written as soon as the keyring answers, whatever is on the screen: tried again after 5
/// seconds, then ever less often, up to once a minute. One thread does it.
#[cfg(not(test))]
fn write_later() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let mut wait = 5;
        write_waiting();
        loop {
            // (Something may arrive between the two.)
            if !waiting() {
                BUSY.store(false, SeqCst);
                if !waiting() || BUSY.swap(true, SeqCst) {
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(wait));
            wait = (wait * 2).min(60);
            let key = sealed::key();
            let _ = read(&mut LOCK.lock().unwrap_or_else(|e| e.into_inner()), key);
        }
    });
}

/// What waits in memory joins the history, if the keyring answers (or there is none, and the file is an ordinary one).
fn write_waiting() {
    let key = sealed::key();
    let mut waiting = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // (Read, but it couldn't be saved: a full storage.)
    if read(&mut waiting, key).is_some() && !waiting.is_empty() {
        crate::saved::tell(Err::<(), ()>(()));
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Something received isn't in the file yet, because the keyring hasn't answered: it is only in memory.
pub fn waiting() -> bool {
    !LOCK.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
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

/// Removes the entry; with `delete_file` the received file too. When the history can't be saved both
/// stay (that is said). Called by the window, so the keyring isn't asked: without its key only what is in memory is
/// shown, and can go.
pub fn remove(id: &str, delete_file: bool) {
    let key = sealed::known();
    let mut waiting = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let gone = match read(&mut waiting, key) {
        Some(mut v) => v.iter().position(|e| e.id == id).and_then(|i| {
            let e = v.remove(i);
            if !crate::saved::tell(write(&v, key)) {
                return None;
            }
            // (What waited is in what was just saved.)
            waiting.clear();
            Some(e)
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
    if file().symlink_metadata().is_ok() {
        crate::saved::tell(Err::<(), ()>(()));
    }
    if let Some(d) = file().parent() {
        intact::forget(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (What waits in memory is one list for the whole app.)
    static ONE: Mutex<()> = Mutex::new(());

    #[test]
    fn sealed_on_disk_moved_from_plain_and_kept_while_locked() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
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

    #[test]
    fn with_a_full_storage_nothing_is_lost_or_deleted() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("sendctrl-history-full-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        TEST_FILE.with(|f| f.replace(Some(d.join("history.json"))));
        let got = d.join("holiday.jpg");
        std::fs::write(&got, b"x").unwrap();
        add_file("Sam's phone", &got, 1, "image/jpeg");
        let id = list()[0].id.clone();
        let full = |on| sealed::TEST_FULL.with(|f| f.set(on));
        full(true);
        // What arrives is shown, once, and waits.
        add_message("Sam's phone", "one");
        add_message("Sam's phone", "two");
        let texts = || list().iter().map(|e| e.text.clone()).collect::<Vec<_>>();
        assert_eq!(texts(), ["two", "one", ""]);
        // Its row can't go, so the file stays too.
        remove(&id, true);
        assert_eq!((list().len(), got.exists()), (3, true));
        full(false);
        add_message("Sam's phone", "three");
        assert_eq!(texts(), ["three", "two", "one", ""]);
        assert!(LOCK.lock().unwrap().is_empty());
        remove(&id, true);
        assert_eq!((texts(), got.exists()), (vec!["three".to_string(), "two".into(), "one".into()], false));
        clear();
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_damaged_history_keeps_what_can_be_read_and_the_file() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("sendctrl-history-damaged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        TEST_FILE.with(|f| f.replace(Some(d.join("history.json"))));
        let copies = || std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".unreadable-")).count();
        // One row of another shape costs only itself.
        sealed::write(&file(), br#"[{"id":"1","kind":"message","text":"one"},7,{"id":"3","kind":"message","text":"three"}]"#, sealed::key()).unwrap();
        assert_eq!(list().iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["one", "three"]);
        assert_eq!(copies(), 1);
        add_message("Sam's phone", "four");
        assert_eq!((list().len(), copies()), (3, 1));
        // Cut off: nothing is left of it, the file is kept, and what comes next is saved.
        let disk = std::fs::read(file()).unwrap();
        std::fs::write(file(), &disk[..disk.len() / 2]).unwrap();
        assert!(list().is_empty());
        add_message("Sam's phone", "five");
        assert_eq!((list().len(), copies()), (1, 2));
        clear();
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        std::fs::remove_dir_all(&d).ok();
    }
}
