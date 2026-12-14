// SPDX-License-Identifier: GPL-3.0-only
//! The sending side: prepare-upload (with the PIN when the receiver asks for one), then each
//! accepted file in turn, with progress; cancel tells the receiver. Protocol v1 devices get the
//! v1 routes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use sha2::Digest;
use tokio::io::AsyncReadExt;
use tokio::sync::{oneshot, watch};

use super::dto::{self, FileDto, FileMetadata, PrepareUploadRequest, PrepareUploadResponse};
use super::{Device, Engine, Event, FileState, TFile, Transfer, TransferState};

#[derive(Clone, Debug)]
pub enum Source {
    Path(PathBuf),
    Bytes(Vec<u8>),
}

/// One thing to send: a file (its name may hold a folder path, "Photos/2024/a.jpg") or a text.
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub source: Source,
    pub size: u64,
    pub mime: String,
    pub preview: Option<String>,
    pub modified: Option<String>,
}

fn mime_of(path: &Path) -> String {
    let (ct, _) = gtk::gio::content_type_guess(Some(path), None::<&[u8]>);
    gtk::gio::content_type_get_mime_type(&ct).map(|m| m.to_string()).unwrap_or_else(|| "application/octet-stream".into())
}

fn iso(t: std::time::SystemTime) -> Option<String> {
    let secs = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    let d = gtk::glib::DateTime::from_unix_utc(secs).ok()?;
    d.format("%Y-%m-%dT%H:%M:%SZ").ok().map(|s| s.to_string())
}

impl Item {
    pub fn file(path: &Path, name: String) -> Option<Item> {
        let md = std::fs::metadata(path).ok()?;
        if !md.is_file() {
            return None;
        }
        Some(Item { name, source: Source::Path(path.to_path_buf()), size: md.len(), mime: mime_of(path), preview: None, modified: md.modified().ok().and_then(iso) })
    }

    /// A text: a message when it's short (the official limit), else a .txt file.
    pub fn text(text: &str) -> Item {
        let id = uuid::Uuid::new_v4();
        Item {
            name: format!("{id}.txt"),
            size: text.len() as u64,
            source: Source::Bytes(text.as_bytes().to_vec()),
            mime: "text/plain".into(),
            preview: (text.len() <= dto::MAX_MESSAGE_BYTES).then(|| text.to_string()),
            modified: None,
        }
    }

    pub fn is_text(&self) -> bool {
        matches!(self.source, Source::Bytes(_))
    }
}

/// Files and folders (with everything in them, "Folder/sub/file" names) to send.
pub fn items_from_paths(paths: &[PathBuf]) -> Vec<Item> {
    let mut out = vec![];
    for p in paths {
        let Ok(md) = std::fs::metadata(p) else { continue };
        let base = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
        if md.is_dir() {
            walk(p, &base, &mut out, 0);
        } else if let Some(i) = Item::file(p, base) {
            out.push(i);
        }
    }
    out
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<Item>, depth: u32) {
    if depth > 32 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for ent in entries {
        let Ok(ft) = ent.file_type() else { continue };
        let name = format!("{prefix}/{}", ent.file_name().to_string_lossy());
        if ft.is_dir() {
            walk(&ent.path(), &name, out, depth + 1);
        } else if ft.is_file() {
            if let Some(i) = Item::file(&ent.path(), name) {
                out.push(i);
            }
        }
    }
}

/// Starts sending `items` to `to`; returns the transfer's ID.
pub fn start(e: Arc<Engine>, to: Device, items: Vec<Item>) -> String {
    let id = format!("send-{}", uuid::Uuid::new_v4().simple());
    let (tx, rx) = watch::channel(false);
    e.sends.lock().unwrap().insert(id.clone(), tx);
    let id2 = id.clone();
    crate::rt::rt().spawn(async move {
        run(e.clone(), id2.clone(), to, items, rx).await;
        e.sends.lock().unwrap().remove(&id2);
    });
    id
}

fn is_cert_fingerprint(fp: &str) -> bool {
    fp.len() == 64 && fp.chars().all(|c| c.is_ascii_hexdigit())
}

async fn sha256_of(src: &Source) -> Option<String> {
    match src {
        Source::Bytes(b) => Some(hex::encode(sha2::Sha256::digest(b))),
        Source::Path(p) => {
            let mut f = tokio::fs::File::open(p).await.ok()?;
            let mut h = sha2::Sha256::new();
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let n = f.read(&mut buf).await.ok()?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            Some(hex::encode(h.finalize()))
        }
    }
}

async fn run(e: Arc<Engine>, id: String, to: Device, items: Vec<Item>, mut cancel: watch::Receiver<bool>) {
    let cfg = e.config();
    let v1 = to.version.starts_with("1.");
    let ids: Vec<String> = items.iter().map(|_| uuid::Uuid::new_v4().to_string()).collect();
    let mut t = Transfer {
        id: id.clone(),
        incoming: false,
        peer: to.clone(),
        files: items.iter().zip(&ids).map(|(i, fid)| TFile { id: fid.clone(), name: i.name.clone(), size: i.size, mime: i.mime.clone(), done: 0, state: FileState::Waiting, path: None }).collect(),
        state: TransferState::Waiting,
        error: None,
        started: Instant::now(),
        message: items.first().filter(|i| items.len() == 1 && i.preview.is_some()).and_then(|i| i.preview.clone()),
    };
    e.emit(Event::Transfer(t.clone()));
    let end = |t: &mut Transfer, s: TransferState, err: Option<String>| {
        t.state = s;
        t.error = err;
        e.emit(Event::Transfer(t.clone()));
    };

    let mut files = HashMap::new();
    for (i, fid) in items.iter().zip(&ids) {
        let sha256 = if cfg.create_checksums && !v1 { sha256_of(&i.source).await } else { None };
        files.insert(
            fid.clone(),
            FileDto {
                id: fid.clone(),
                file_name: i.name.clone(),
                size: i.size,
                file_type: if v1 { dto::v1_file_type(&i.mime).into() } else { i.mime.clone() },
                sha256,
                preview: i.preview.clone(),
                metadata: (!v1 && i.modified.is_some()).then(|| FileMetadata { modified: i.modified.clone(), accessed: None }),
            },
        );
    }

    let expected = (to.https && is_cert_fingerprint(&to.fingerprint)).then(|| to.fingerprint.clone());
    let client = match super::tls::http_client(&e.identity, expected, None) {
        Ok(c) => c,
        Err(err) => return end(&mut t, TransferState::Failed, Some(err.to_string())),
    };
    let scheme = if to.https { "https" } else { "http" };
    let host = if to.ip.contains(':') { format!("[{}]", to.ip) } else { to.ip.clone() };
    let base = format!("{scheme}://{host}:{}/api/localsend/{}", to.port, if v1 { "v1" } else { "v2" });
    let mut info = e.info(None);
    info.announce = None;
    info.announcement = None;
    let body = PrepareUploadRequest { info, files };

    // prepare-upload, asking for the PIN as often as the receiver wants it.
    let mut pin: Option<String> = None;
    let (session_id, tokens) = loop {
        let mut url = format!("{base}/{}", if v1 { "send-request" } else { "prepare-upload" });
        if let Some(p) = &pin {
            url.push_str(&format!("?pin={}", url::form_urlencoded::byte_serialize(p.as_bytes()).collect::<String>()));
        }
        let req = client.post(&url).json(&body).send();
        let res = tokio::select! {
            r = req => r,
            _ = cancel.changed() => {
                // The receiver may be showing the request: withdraw it.
                let _ = client.post(format!("{base}/cancel")).send().await;
                return end(&mut t, TransferState::Cancelled, None);
            }
        };
        let res = match res {
            Ok(r) => r,
            Err(err) => return end(&mut t, TransferState::Failed, Some(describe(&err))),
        };
        match res.status().as_u16() {
            200 => {
                if v1 {
                    match res.json::<HashMap<String, String>>().await {
                        Ok(tok) => break (String::new(), tok),
                        Err(err) => return end(&mut t, TransferState::Failed, Some(err.to_string())),
                    }
                }
                match res.json::<PrepareUploadResponse>().await {
                    Ok(r) => break (r.session_id, r.files),
                    Err(err) => return end(&mut t, TransferState::Failed, Some(err.to_string())),
                }
            }
            // Nothing to transfer: a message was shown, or nothing was wanted.
            204 => {
                for f in t.files.iter_mut() {
                    if t.message.is_some() {
                        f.state = FileState::Done;
                        f.done = f.size;
                    } else {
                        f.state = FileState::Skipped;
                    }
                }
                let s = if t.message.is_some() { TransferState::Finished } else { TransferState::Declined };
                return end(&mut t, s, None);
            }
            401 => {
                let (tx, rx) = oneshot::channel();
                e.emit(Event::PinNeeded { transfer: id.clone(), peer: to.alias.clone(), wrong: pin.is_some(), reply: tx });
                let answer = tokio::select! {
                    a = rx => a.ok().flatten(),
                    _ = cancel.changed() => None,
                };
                match answer {
                    Some(p) => pin = Some(p),
                    None => return end(&mut t, TransferState::Cancelled, None),
                }
            }
            403 => return end(&mut t, TransferState::Declined, None),
            409 => return end(&mut t, TransferState::Failed, Some("busy".into())),
            429 => return end(&mut t, TransferState::Failed, Some("too-many-pins".into())),
            s => return end(&mut t, TransferState::Failed, Some(format!("HTTP {s}"))),
        }
    };

    for f in t.files.iter_mut() {
        if !tokens.contains_key(&f.id) {
            f.state = FileState::Skipped;
        }
    }
    t.state = TransferState::Running;
    t.started = Instant::now();
    e.emit(Event::Transfer(t.clone()));

    let mut peer_stopped = false;
    for (idx, item) in items.iter().enumerate() {
        let fid = ids[idx].clone();
        let Some(token) = tokens.get(&fid) else { continue };
        t.files[idx].state = FileState::Running;
        e.emit(Event::Transfer(t.clone()));
        let sent = Arc::new(AtomicU64::new(0));
        let body = match &item.source {
            Source::Bytes(b) => {
                sent.store(b.len() as u64, Ordering::Relaxed);
                reqwest::Body::from(b.clone())
            }
            Source::Path(p) => match tokio::fs::File::open(p).await {
                Ok(file) => {
                    let sent = sent.clone();
                    let stream = futures_util::stream::unfold(file, move |mut file| {
                        let sent = sent.clone();
                        async move {
                            let mut buf = vec![0u8; 128 * 1024];
                            match file.read(&mut buf).await {
                                Ok(0) => None,
                                Ok(n) => {
                                    buf.truncate(n);
                                    sent.fetch_add(n as u64, Ordering::Relaxed);
                                    Some((Ok::<_, std::io::Error>(bytes::Bytes::from(buf)), file))
                                }
                                Err(err) => Some((Err(err), file)),
                            }
                        }
                    });
                    reqwest::Body::wrap_stream(stream)
                }
                Err(_) => {
                    t.files[idx].state = FileState::Failed;
                    continue;
                }
            },
        };
        let mut url = format!("{base}/{}?fileId={}&token={}", if v1 { "send" } else { "upload" }, enc(&fid), enc(token));
        if !v1 {
            url.push_str(&format!("&sessionId={}", enc(&session_id)));
        }
        let req = client.post(&url).header(reqwest::header::CONTENT_LENGTH, item.size).header(reqwest::header::CONTENT_TYPE, "application/octet-stream").body(body).send();
        tokio::pin!(req);
        let mut tick = tokio::time::interval(Duration::from_millis(200));
        let res = loop {
            tokio::select! {
                r = &mut req => break Some(r),
                _ = tick.tick() => {
                    t.files[idx].done = sent.load(Ordering::Relaxed).min(item.size);
                    e.emit(Event::Transfer(t.clone()));
                }
                _ = cancel.changed() => break None,
            }
        };
        let Some(res) = res else {
            let q = if v1 { String::new() } else { format!("?sessionId={}", enc(&session_id)) };
            let _ = client.post(format!("{base}/cancel{q}")).send().await;
            t.files[idx].state = FileState::Failed;
            return end(&mut t, TransferState::Cancelled, None);
        };
        match res {
            Ok(r) if r.status().is_success() => {
                t.files[idx].state = FileState::Done;
                t.files[idx].done = item.size;
            }
            Ok(r) if r.status() == reqwest::StatusCode::FORBIDDEN || r.status() == reqwest::StatusCode::NOT_FOUND => {
                // The receiver ended the session (cancelled on its side).
                t.files[idx].state = FileState::Failed;
                peer_stopped = true;
                break;
            }
            Ok(r) => {
                t.files[idx].state = FileState::Failed;
                t.error = Some(format!("HTTP {}", r.status().as_u16()));
            }
            Err(err) => {
                t.files[idx].state = FileState::Failed;
                t.error = Some(describe(&err));
                // A dropped connection mostly means the receiver stopped.
                if err.is_connect() || err.is_request() {
                    peer_stopped = err.is_connect();
                }
            }
        }
        e.emit(Event::Transfer(t.clone()));
    }
    if peer_stopped {
        for f in t.files.iter_mut().filter(|f| f.state == FileState::Waiting) {
            f.state = FileState::Failed;
        }
        let err = t.error.clone();
        return end(&mut t, TransferState::CancelledByPeer, err);
    }
    let failed = t.files.iter().any(|f| f.state == FileState::Failed);
    let err = t.error.clone();
    end(&mut t, if failed { TransferState::Failed } else { TransferState::Finished }, err)
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn describe(err: &reqwest::Error) -> String {
    let mut s = err.to_string();
    let mut src: Option<&dyn std::error::Error> = std::error::Error::source(err);
    while let Some(e) = src {
        s = format!("{s}: {e}");
        src = e.source();
    }
    s
}
