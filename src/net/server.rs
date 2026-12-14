// SPDX-License-Identifier: GPL-3.0-only
//! The receiving side: an HTTP(S) server with LocalSend's routes (protocol v2.2, and the v1
//! routes old apps still use). One session at a time, as the protocol says.
//!
//!   POST /api/localsend/v2/register          a device introduces itself (discovery)
//!   GET  /api/localsend/v{1,2}/info          who we are
//!   POST /api/localsend/v2/prepare-upload    a send request (metadata, optional ?pin=)
//!   POST /api/localsend/v2/upload            one file's bytes (?sessionId&fileId&token)
//!   POST /api/localsend/v2/cancel            the sender gives up (?sessionId)
//!   POST /api/localsend/v1/{register,send-request,send,cancel}   the same for protocol v1

use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::{Method, Request, Response, StatusCode};
use sha2::Digest;
use tokio::io::AsyncWriteExt;
use tokio::sync::{oneshot, watch};

use super::dto::{self, FileDto, InfoDto, PrepareUploadRequest, PrepareUploadResponse};
use super::{Decision, Device, Engine, Event, FileState, QuickSave, Request as UiRequest, TFile, Transfer, TransferState};

/// How long a request waits for Accept or Decline before it's declined.
const DECIDE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const MAX_PIN_ATTEMPTS: u32 = 3;
const JSON_LIMIT: usize = 32 * 1024 * 1024;

pub(crate) struct Session {
    pub id: String,
    pub sender_ip: IpAddr,
    pub pending: bool,
    pub transfer: Transfer,
    pub tokens: HashMap<String, String>,
    pub dtos: HashMap<String, FileDto>,
    pub cancel: watch::Sender<bool>,
    pub destination: PathBuf,
    pub last_emit: Instant,
}

type Res = Response<super::web::Body>;

fn full(b: Bytes) -> super::web::Body {
    Full::new(b).map_err(|n| match n {}).boxed()
}

pub(crate) fn status(code: StatusCode, msg: &str) -> Res {
    let body = if msg.is_empty() { Bytes::new() } else { Bytes::from(serde_json::json!({ "message": msg }).to_string()) };
    let mut r = Response::new(full(body));
    *r.status_mut() = code;
    if !msg.is_empty() {
        r.headers_mut().insert(hyper::header::CONTENT_TYPE, hyper::header::HeaderValue::from_static("application/json"));
    }
    r
}

pub(crate) fn json<T: serde::Serialize>(v: &T) -> Res {
    let mut r = Response::new(full(Bytes::from(serde_json::to_vec(v).unwrap_or_default())));
    r.headers_mut().insert(hyper::header::CONTENT_TYPE, hyper::header::HeaderValue::from_static("application/json"));
    r
}

pub(crate) fn query(req: &Request<Incoming>) -> HashMap<String, String> {
    req.uri().query().map(|q| url::form_urlencoded::parse(q.as_bytes()).into_owned().collect()).unwrap_or_default()
}

async fn read_json<T: serde::de::DeserializeOwned>(body: Incoming) -> Result<T, Res> {
    let mut buf = Vec::new();
    let mut body = body;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| status(StatusCode::BAD_REQUEST, "Invalid body"))?;
        if let Some(d) = frame.data_ref() {
            buf.extend_from_slice(d);
            if buf.len() > JSON_LIMIT {
                return Err(status(StatusCode::PAYLOAD_TOO_LARGE, "Body too large"));
            }
        }
    }
    serde_json::from_slice(&buf).map_err(|_| status(StatusCode::BAD_REQUEST, "Invalid body"))
}

/// Binds the port and serves until the returned task is aborted.
pub(crate) async fn start(e: Arc<Engine>) -> anyhow::Result<tokio::task::JoinHandle<()>> {
    let c = e.config();
    let ip: IpAddr = if c.loopback_only { [127, 0, 0, 1].into() } else { [0, 0, 0, 0].into() };
    let sock = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None)?;
    sock.set_reuse_address(true)?;
    sock.set_nonblocking(true)?;
    sock.bind(&SocketAddr::new(ip, c.port).into())?;
    sock.listen(64)?;
    let listener = tokio::net::TcpListener::from_std(sock.into())?;
    let acceptor = if e.serving_https() { Some(tokio_rustls::TlsAcceptor::from(super::tls::server_config(&e.identity)?)) } else { None };
    Ok(crate::rt::rt().spawn(async move {
        let mut conns = tokio::task::JoinSet::new();
        loop {
            let (tcp, peer) = match listener.accept().await {
                Ok(x) => x,
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
            };
            while conns.try_join_next().is_some() {}
            if conns.len() >= 128 {
                continue;
            }
            let _ = tcp.set_nodelay(true);
            let (e, acceptor) = (e.clone(), acceptor.clone());
            conns.spawn(async move {
                let peer_ip = match peer.ip() {
                    IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(v6)),
                    v4 => v4,
                };
                match acceptor {
                    Some(acc) => {
                        let Ok(Ok(tls)) = tokio::time::timeout(Duration::from_secs(10), acc.accept(tcp)).await else { return };
                        let cert_fp = tls.get_ref().1.peer_certificates().and_then(|c| c.first()).map(|c| super::tls::fingerprint(c));
                        serve(e, tls, peer_ip, true, cert_fp).await;
                    }
                    None => serve(e, tcp, peer_ip, false, None).await,
                }
            });
        }
    }))
}

async fn serve<I>(e: Arc<Engine>, io: I, peer: IpAddr, tls: bool, cert_fp: Option<String>)
where
    I: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let svc = hyper::service::service_fn(move |req| {
        let (e, cert_fp) = (e.clone(), cert_fp.clone());
        async move { Ok::<_, Infallible>(route(e, req, peer, tls, cert_fp).await) }
    });
    let _ = hyper::server::conn::http1::Builder::new().serve_connection(hyper_util::rt::TokioIo::new(io), svc).await;
}

async fn route(e: Arc<Engine>, req: Request<Incoming>, peer: IpAddr, tls: bool, cert_fp: Option<String>) -> Res {
    let path = req.uri().path().trim_end_matches('/').to_string();
    match (req.method().clone(), path.as_str()) {
        (Method::POST, "/api/localsend/v2/register") | (Method::POST, "/api/localsend/v1/register") => register(e, req, peer, tls, cert_fp).await,
        (Method::GET, "/api/localsend/v2/info") | (Method::GET, "/api/localsend/v1/info") => json(&info_body(&e)),
        (Method::POST, "/api/localsend/v2/prepare-upload") => prepare_upload(e, req, peer, tls, cert_fp, false).await,
        (Method::POST, "/api/localsend/v1/send-request") => prepare_upload(e, req, peer, tls, cert_fp, true).await,
        (Method::POST, "/api/localsend/v2/upload") => upload(e, req, peer, false).await,
        (Method::POST, "/api/localsend/v1/send") => upload(e, req, peer, true).await,
        (Method::POST, "/api/localsend/v2/cancel") | (Method::POST, "/api/localsend/v1/cancel") => cancel(e, req, peer),
        (Method::GET, "") | (Method::GET, "/index.html") if e.web_sharing() => super::web::index(),
        (Method::POST, "/api/localsend/v2/prepare-download") => super::web::prepare_download(e, req, peer).await,
        (Method::GET, "/api/localsend/v2/download") => super::web::download(e, req, peer).await,
        _ => status(StatusCode::NOT_FOUND, ""),
    }
}

/// The info/register response: who we are, without port and protocol.
fn info_body(e: &Engine) -> InfoDto {
    let mut i = e.info(None);
    i.port = None;
    i.protocol = None;
    i
}

/// The claimed fingerprint, checked against the client certificate when there is one.
/// Returns (fingerprint, verified).
fn sender_fingerprint(claimed: &str, tls: bool, cert_fp: &Option<String>) -> Result<(String, bool), ()> {
    match (cert_fp, tls) {
        (Some(fp), _) => {
            if !claimed.is_empty() && !claimed.eq_ignore_ascii_case(fp) {
                return Err(());
            }
            Ok((fp.clone(), true))
        }
        (None, false) => Ok((claimed.to_string(), true)),
        // HTTPS without a client certificate (older apps): take the claim, but don't trust it.
        (None, true) => Ok((claimed.to_string(), false)),
    }
}

async fn register(e: Arc<Engine>, req: Request<Incoming>, peer: IpAddr, tls: bool, cert_fp: Option<String>) -> Res {
    let info: InfoDto = match read_json(req.into_body()).await {
        Ok(i) => i,
        Err(r) => return r,
    };
    if let Ok((fp, verified)) = sender_fingerprint(&info.fingerprint, tls, &cert_fp) {
        if verified && !fp.is_empty() {
            e.add_device(Device::from_info(&info, peer.to_string(), fp));
        }
    }
    json(&info_body(&e))
}

pub(crate) fn check_pin(e: &Engine, pin: Option<&String>, peer: IpAddr) -> Result<(), Res> {
    let Some(required) = e.config().pin.filter(|p| !p.is_empty()) else { return Ok(()) };
    let mut attempts = e.pin_attempts.lock().unwrap();
    let n = attempts.get(&peer).copied().unwrap_or(0);
    if n >= MAX_PIN_ATTEMPTS {
        return Err(status(StatusCode::TOO_MANY_REQUESTS, "Too many requests"));
    }
    match pin {
        Some(p) if *p == required => {
            attempts.remove(&peer);
            Ok(())
        }
        Some(_) => {
            attempts.insert(peer, n + 1);
            Err(status(StatusCode::UNAUTHORIZED, "Invalid PIN"))
        }
        None => Err(status(StatusCode::UNAUTHORIZED, "PIN required")),
    }
}

/// Clears a pending session if the request ends early (the sender hung up).
struct PendingGuard {
    e: Arc<Engine>,
    id: String,
    armed: bool,
}

impl Drop for PendingGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut s = self.e.session.lock().unwrap();
        if s.as_ref().is_some_and(|s| s.id == self.id && s.pending) {
            *s = None;
        }
        drop(s);
        self.e.decisions.lock().unwrap().remove(&self.id);
        self.e.emit(Event::RequestGone(self.id.clone()));
    }
}

async fn prepare_upload(e: Arc<Engine>, req: Request<Incoming>, peer: IpAddr, tls: bool, cert_fp: Option<String>, v1: bool) -> Res {
    let q = query(&req);
    if let Err(r) = check_pin(&e, q.get("pin"), peer) {
        return r;
    }
    let body: PrepareUploadRequest = match read_json(req.into_body()).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    if body.files.is_empty() {
        return status(StatusCode::BAD_REQUEST, "No files provided");
    }
    let Ok((fp, verified)) = sender_fingerprint(&body.info.fingerprint, tls, &cert_fp) else {
        return status(StatusCode::FORBIDDEN, "Fingerprint does not match the client certificate");
    };
    let mut info = body.info.clone();
    if v1 {
        info.version = "1.0".into();
    }
    let sender = Device::from_info(&info, peer.to_string(), if fp.is_empty() { format!("ip:{peer}") } else { fp.clone() });
    if verified && !fp.is_empty() {
        e.add_device(sender.clone());
    }
    let cfg = e.config();

    // A message: the text is already here, nothing to transfer.
    if let Some(text) = dto::message_of(&body.files) {
        if cfg.save_history {
            crate::data::history::add_message(&sender.alias, &text);
        }
        e.emit(Event::Message { sender, text });
        return status(StatusCode::NO_CONTENT, "");
    }

    let session_id = uuid::Uuid::new_v4().to_string();
    let (cancel_tx, mut cancel_rx) = watch::channel(false);
    let mut files: Vec<FileDto> = body.files.values().cloned().collect();
    files.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    {
        let mut s = e.session.lock().unwrap();
        if s.is_some() {
            return status(StatusCode::CONFLICT, "Blocked by another session");
        }
        *s = Some(Session {
            id: session_id.clone(),
            sender_ip: peer,
            pending: true,
            transfer: Transfer {
                id: session_id.clone(),
                incoming: true,
                peer: sender.clone(),
                files: files.iter().map(|f| TFile { id: f.id.clone(), name: f.file_name.clone(), size: f.size, mime: f.file_type.clone(), done: 0, state: FileState::Waiting, path: None }).collect(),
                state: TransferState::Waiting,
                error: None,
                started: Instant::now(),
                message: None,
            },
            tokens: HashMap::new(),
            dtos: body.files.clone(),
            cancel: cancel_tx,
            destination: cfg.destination.clone(),
            last_emit: Instant::now(),
        });
    }
    let mut guard = PendingGuard { e: e.clone(), id: session_id.clone(), armed: true };

    let auto = match cfg.quick_save {
        QuickSave::On => true,
        QuickSave::Favorites => verified && cfg.favorites.contains(&fp),
        QuickSave::Off => false,
    };
    let decision = if auto {
        Decision { accept: body.files.keys().cloned().collect(), destination: None }
    } else {
        let (tx, rx) = oneshot::channel();
        e.decisions.lock().unwrap().insert(session_id.clone(), tx);
        e.emit(Event::Request(UiRequest { session: session_id.clone(), sender: sender.clone(), verified, files: files.clone() }));
        tokio::select! {
            d = rx => match d {
                Ok(d) => d,
                Err(_) => return status(StatusCode::INTERNAL_SERVER_ERROR, ""),
            },
            _ = cancel_rx.changed() => return status(StatusCode::FORBIDDEN, "Cancelled by sender"),
            _ = tokio::time::sleep(DECIDE_TIMEOUT) => return status(StatusCode::FORBIDDEN, "Rejected"),
        }
    };
    if decision.accept.is_empty() {
        return status(StatusCode::FORBIDDEN, "Rejected");
    }
    let accepted: HashSet<String> = decision.accept.into_iter().filter(|id| body.files.contains_key(id)).collect();
    let mut tokens = HashMap::new();
    let snapshot = {
        let mut s = e.session.lock().unwrap();
        let Some(sess) = s.as_mut().filter(|s| s.id == session_id) else {
            return status(StatusCode::FORBIDDEN, "Cancelled");
        };
        for id in &accepted {
            tokens.insert(id.clone(), uuid::Uuid::new_v4().to_string());
        }
        for f in sess.transfer.files.iter_mut() {
            if !accepted.contains(&f.id) {
                f.state = FileState::Skipped;
            }
        }
        sess.tokens = tokens.clone();
        sess.pending = false;
        if let Some(d) = decision.destination {
            sess.destination = d;
        }
        sess.transfer.state = TransferState::Running;
        sess.transfer.started = Instant::now();
        sess.transfer.clone()
    };
    guard.armed = false;
    e.emit(Event::Transfer(snapshot));
    if v1 {
        json(&tokens)
    } else {
        json(&PrepareUploadResponse { session_id, files: tokens })
    }
}

/// Keeps a file's name inside the destination: no absolute paths, no "..", no empty parts.
pub fn safe_relative(name: &str) -> PathBuf {
    let mut p = PathBuf::new();
    for part in name.split(['/', '\\']) {
        let part = part.trim().replace('\0', "");
        if part.is_empty() || part == "." || part == ".." {
            continue;
        }
        let mut part = part;
        while part.len() > 255 {
            part.pop();
        }
        p.push(part);
    }
    if p.as_os_str().is_empty() {
        p.push("file");
    }
    p
}

/// `path`, or "name (1).ext", "name (2).ext", … when it's taken.
pub fn unique(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = path.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let dir = path.parent().unwrap_or(Path::new("."));
    for n in 1.. {
        let p = dir.join(format!("{stem} ({n}){ext}"));
        if !p.exists() {
            return p;
        }
    }
    unreachable!()
}

fn file_time(iso: &str) -> Option<std::time::SystemTime> {
    let t = gtk::glib::DateTime::from_iso8601(iso, Some(&gtk::glib::TimeZone::utc())).ok()?;
    let secs = t.to_unix();
    (secs > 0).then(|| std::time::UNIX_EPOCH + Duration::from_secs(secs as u64))
}

async fn upload(e: Arc<Engine>, req: Request<Incoming>, peer: IpAddr, v1: bool) -> Res {
    let q = query(&req);
    let (Some(file_id), Some(token)) = (q.get("fileId"), q.get("token")) else {
        return status(StatusCode::BAD_REQUEST, "Missing parameters");
    };
    let session_id = q.get("sessionId");
    if !v1 && session_id.is_none() {
        return status(StatusCode::BAD_REQUEST, "Missing parameters");
    }
    // Claim the file.
    let (dto, target, mut cancel_rx, sid) = {
        let mut s = e.session.lock().unwrap();
        let Some(sess) = s.as_mut().filter(|s| !s.pending && s.sender_ip == peer && session_id.is_none_or(|id| *id == s.id)) else {
            return status(StatusCode::FORBIDDEN, "Invalid token or IP address");
        };
        if sess.tokens.get(file_id) != Some(token) {
            return status(StatusCode::FORBIDDEN, "Invalid token or IP address");
        }
        let Some(tf) = sess.transfer.files.iter_mut().find(|f| f.id == *file_id) else {
            return status(StatusCode::FORBIDDEN, "Invalid token or IP address");
        };
        if tf.state != FileState::Waiting {
            return status(StatusCode::CONFLICT, "Blocked by another session");
        }
        tf.state = FileState::Running;
        let dto = sess.dtos.get(file_id).cloned().unwrap_or_default();
        let target = sess.destination.join(safe_relative(&dto.file_name));
        (dto, target, sess.cancel.subscribe(), sess.id.clone())
    };
    let verify = e.config().verify_checksums;
    let result = save(&e, &sid, file_id, req.into_body(), &target, &dto, verify, &mut cancel_rx).await;
    let (state, path, code) = match result {
        Ok(p) => (FileState::Done, Some(p), StatusCode::OK),
        Err(c) => (FileState::Failed, None, c),
    };
    finish_file(&e, &sid, file_id, state, path);
    if code == StatusCode::OK { status(code, "") } else if code == StatusCode::UNPROCESSABLE_ENTITY { status(code, "Checksum mismatch") } else { status(code, "") }
}

#[allow(clippy::too_many_arguments)]
async fn save(e: &Arc<Engine>, sid: &str, file_id: &str, mut body: Incoming, target: &Path, dto: &FileDto, verify: bool, cancel: &mut watch::Receiver<bool>) -> Result<PathBuf, StatusCode> {
    let dir = target.parent().map(Path::to_path_buf).unwrap_or_default();
    tokio::fs::create_dir_all(&dir).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let part = dir.join(format!(".{}.sendctrl-part", uuid::Uuid::new_v4().simple()));
    let mut f = tokio::fs::File::create(&part).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut hasher = (verify && dto.sha256.is_some()).then(sha2::Sha256::new);
    let mut written = 0u64;
    let outcome: Result<(), StatusCode> = loop {
        let frame = tokio::select! {
            f = body.frame() => f,
            _ = cancel.changed() => break Err(StatusCode::FORBIDDEN),
        };
        match frame {
            None => break Ok(()),
            Some(Err(_)) => break Err(StatusCode::INTERNAL_SERVER_ERROR),
            Some(Ok(fr)) => {
                if let Some(d) = fr.data_ref() {
                    if f.write_all(d).await.is_err() {
                        break Err(StatusCode::INTERNAL_SERVER_ERROR);
                    }
                    if let Some(h) = hasher.as_mut() {
                        h.update(d);
                    }
                    written += d.len() as u64;
                    progress(e, sid, file_id, written);
                }
            }
        }
    };
    let outcome = match outcome {
        Ok(()) => f.flush().await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR),
        x => x,
    };
    drop(f);
    if let Err(c) = outcome {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(c);
    }
    if let (Some(h), Some(expected)) = (hasher, dto.sha256.as_ref()) {
        if !hex::encode(h.finalize()).eq_ignore_ascii_case(expected.trim()) {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
    }
    let final_path = unique(target);
    if tokio::fs::rename(&part, &final_path).await.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }
    if let Some(t) = dto.metadata.as_ref().and_then(|m| m.modified.as_deref()).and_then(file_time) {
        if let Ok(f) = std::fs::File::options().write(true).open(&final_path) {
            let _ = f.set_modified(t);
        }
    }
    Ok(final_path)
}

fn progress(e: &Engine, sid: &str, file_id: &str, done: u64) {
    let snap = {
        let mut s = e.session.lock().unwrap();
        let Some(sess) = s.as_mut().filter(|s| s.id == sid) else { return };
        if let Some(f) = sess.transfer.files.iter_mut().find(|f| f.id == file_id) {
            f.done = done;
        }
        if sess.last_emit.elapsed() < Duration::from_millis(150) {
            return;
        }
        sess.last_emit = Instant::now();
        sess.transfer.clone()
    };
    e.emit(Event::Transfer(snap));
}

fn finish_file(e: &Engine, sid: &str, file_id: &str, state: FileState, path: Option<PathBuf>) {
    let (snap, ended) = {
        let mut s = e.session.lock().unwrap();
        let Some(sess) = s.as_mut().filter(|s| s.id == sid) else {
            // The session was cancelled meanwhile: a finished file stays, a partial one is gone.
            return;
        };
        if let Some(f) = sess.transfer.files.iter_mut().find(|f| f.id == file_id) {
            f.state = state;
            if state == FileState::Done {
                f.done = f.size;
            }
            f.path = path;
        }
        let all_ended = sess.transfer.files.iter().all(|f| matches!(f.state, FileState::Done | FileState::Failed | FileState::Skipped));
        if all_ended {
            let failed = sess.transfer.files.iter().any(|f| f.state == FileState::Failed);
            sess.transfer.state = if failed { TransferState::Failed } else { TransferState::Finished };
        }
        let snap = sess.transfer.clone();
        if all_ended {
            *s = None;
        }
        (snap, all_ended)
    };
    if ended {
        record(e, &snap);
    }
    e.emit(Event::Transfer(snap));
}

/// Received files go into the history.
fn record(e: &Engine, t: &Transfer) {
    if !e.config().save_history {
        return;
    }
    for f in t.files.iter().filter(|f| f.state == FileState::Done) {
        if let Some(p) = &f.path {
            crate::data::history::add_file(&t.peer.alias, p, f.size, &f.mime);
        }
    }
}

fn cancel(e: Arc<Engine>, req: Request<Incoming>, peer: IpAddr) -> Res {
    let q = query(&req);
    let sid = q.get("sessionId");
    let snap = {
        let mut s = e.session.lock().unwrap();
        let Some(sess) = s.as_mut().filter(|s| s.sender_ip == peer && sid.is_none_or(|id| *id == s.id)) else {
            return status(StatusCode::OK, "");
        };
        let _ = sess.cancel.send(true);
        if sess.pending {
            // prepare-upload ends itself and says RequestGone.
            return status(StatusCode::OK, "");
        }
        sess.transfer.state = TransferState::CancelledByPeer;
        let snap = sess.transfer.clone();
        *s = None;
        snap
    };
    record(&e, &snap);
    e.emit(Event::Transfer(snap));
    status(StatusCode::OK, "")
}

/// You stop the transfer you're receiving (or decline a pending request).
pub(crate) fn cancel_by_receiver(e: &Arc<Engine>, id: &str) {
    let snap = {
        let mut s = e.session.lock().unwrap();
        let Some(sess) = s.as_mut().filter(|s| s.id == id) else { return };
        if sess.pending {
            drop(s);
            e.decide(id, Decision { accept: HashSet::new(), destination: None });
            return;
        }
        let _ = sess.cancel.send(true);
        sess.transfer.state = TransferState::Cancelled;
        let snap = sess.transfer.clone();
        *s = None;
        snap
    };
    record(e, &snap);
    e.emit(Event::Transfer(snap));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_names_inside() {
        assert_eq!(safe_relative("../../etc/passwd"), PathBuf::from("etc/passwd"));
        assert_eq!(safe_relative("/abs/x.txt"), PathBuf::from("abs/x.txt"));
        assert_eq!(safe_relative("Folder/sub/a.jpg"), PathBuf::from("Folder/sub/a.jpg"));
        assert_eq!(safe_relative("a\\..\\b"), PathBuf::from("a/b"));
        assert_eq!(safe_relative(".."), PathBuf::from("file"));
    }

    #[test]
    fn fingerprint_rules() {
        assert_eq!(sender_fingerprint("AB", true, &Some("ab".into())), Ok(("ab".into(), true)));
        assert!(sender_fingerprint("XX", true, &Some("ab".into())).is_err());
        assert_eq!(sender_fingerprint("x", false, &None), Ok(("x".into(), true)));
        assert_eq!(sender_fingerprint("x", true, &None), Ok(("x".into(), false)));
    }
}
