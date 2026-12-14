// SPDX-License-Identifier: GPL-3.0-only
//! Share via link (LocalSend's download API, protocol section 5): devices without LocalSend open
//! http://<phone>:<port> in a browser and download what you picked. As in the official apps the
//! server runs on plain HTTP while sharing (browsers refuse self-signed certificates), and every
//! browser must be accepted unless "Accept automatically" is on.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::{Request, Response, StatusCode};
use tokio::io::AsyncReadExt;
use tokio::sync::oneshot;

use super::dto::FileDto;
use super::send::{Item, Source};
use super::{Engine, Event};

pub struct WebShare {
    pub items: Vec<(String, Item)>,
    pub auto_accept: bool,
    /// Browser sessions: id → (address, accepted).
    pub sessions: HashMap<String, (IpAddr, bool)>,
    pub pending: HashMap<String, oneshot::Sender<bool>>,
}

/// A browser asking for the shared files.
#[derive(Clone, Debug)]
pub struct WebRequest {
    pub session: String,
    pub ip: String,
    pub agent: String,
}

pub const PAGE: &str = include_str!("../../data/web/index.html");

impl Engine {
    /// Starts sharing `items` by link; the server switches to plain HTTP until [`stop_web_share`].
    pub fn start_web_share(self: &Arc<Self>, items: Vec<Item>, auto_accept: bool) {
        let items = items.into_iter().map(|i| (uuid::Uuid::new_v4().to_string(), i)).collect();
        *self.web.lock().unwrap() = Some(WebShare { items, auto_accept, sessions: HashMap::new(), pending: HashMap::new() });
        self.restart();
    }

    pub fn stop_web_share(self: &Arc<Self>) {
        if let Some(w) = self.web.lock().unwrap().take() {
            for (_, tx) in w.pending {
                let _ = tx.send(false);
            }
        }
        self.restart();
    }

    pub fn web_sharing(&self) -> bool {
        self.web.lock().unwrap().is_some()
    }

    pub fn set_web_auto_accept(&self, on: bool) {
        if let Some(w) = self.web.lock().unwrap().as_mut() {
            w.auto_accept = on;
        }
    }

    /// Lets the browser `session` download (or not).
    pub fn decide_web(&self, session: &str, accept: bool) {
        let mut g = self.web.lock().unwrap();
        if let Some(w) = g.as_mut() {
            if let Some(tx) = w.pending.remove(session) {
                let _ = tx.send(accept);
            }
        }
    }

    /// Browsers that were accepted.
    pub fn web_clients(&self) -> Vec<String> {
        self.web.lock().unwrap().as_ref().map(|w| w.sessions.values().filter(|(_, a)| *a).map(|(ip, _)| ip.to_string()).collect()).unwrap_or_default()
    }
}

pub type Body = http_body_util::combinators::BoxBody<Bytes, std::io::Error>;

fn status(code: StatusCode, msg: &str) -> Response<Body> {
    super::server::status(code, msg)
}

fn file_dto(id: &str, i: &Item) -> FileDto {
    FileDto { id: id.into(), file_name: i.name.clone(), size: i.size, file_type: i.mime.clone(), sha256: None, preview: i.preview.clone(), metadata: None }
}

pub(crate) async fn prepare_download(e: Arc<Engine>, req: Request<Incoming>, peer: IpAddr) -> Response<Body> {
    let q = super::server::query(&req);
    if !e.web_sharing() {
        return status(StatusCode::FORBIDDEN, "Not sharing");
    }
    if let Err(r) = super::server::check_pin(&e, q.get("pin"), peer) {
        return r;
    }
    let agent = req.headers().get(hyper::header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    // A known session (the page was reloaded): no new question.
    let known = q.get("sessionId").and_then(|sid| {
        let g = e.web.lock().unwrap();
        g.as_ref().and_then(|w| w.sessions.get(sid)).filter(|(ip, ok)| *ip == peer && *ok).map(|_| sid.clone())
    });
    let session = match known {
        Some(s) => s,
        None => {
            let sid = uuid::Uuid::new_v4().to_string();
            let (auto, rx) = {
                let mut g = e.web.lock().unwrap();
                let Some(w) = g.as_mut() else { return status(StatusCode::FORBIDDEN, "Not sharing") };
                if w.auto_accept {
                    w.sessions.insert(sid.clone(), (peer, true));
                    (true, None)
                } else {
                    let (tx, rx) = oneshot::channel();
                    w.pending.insert(sid.clone(), tx);
                    w.sessions.insert(sid.clone(), (peer, false));
                    (false, Some(rx))
                }
            };
            if !auto {
                e.emit(Event::WebRequest(WebRequest { session: sid.clone(), ip: peer.to_string(), agent }));
                let ok = tokio::select! {
                    r = rx.unwrap() => r.unwrap_or(false),
                    _ = tokio::time::sleep(Duration::from_secs(300)) => false,
                };
                let mut g = e.web.lock().unwrap();
                if let Some(w) = g.as_mut() {
                    w.pending.remove(&sid);
                    if ok {
                        w.sessions.insert(sid.clone(), (peer, true));
                    } else {
                        w.sessions.remove(&sid);
                    }
                }
                drop(g);
                e.emit(Event::WebShare);
                if !ok {
                    return status(StatusCode::FORBIDDEN, "Rejected");
                }
            } else {
                e.emit(Event::WebShare);
            }
            sid
        }
    };
    let files: HashMap<String, FileDto> = {
        let g = e.web.lock().unwrap();
        g.as_ref().map(|w| w.items.iter().map(|(id, i)| (id.clone(), file_dto(id, i))).collect()).unwrap_or_default()
    };
    let mut info = e.info(None);
    info.port = None;
    info.protocol = None;
    super::server::json(&serde_json::json!({ "info": info, "sessionId": session, "files": files }))
}

pub(crate) async fn download(e: Arc<Engine>, req: Request<Incoming>, peer: IpAddr) -> Response<Body> {
    let q = super::server::query(&req);
    let (Some(sid), Some(fid)) = (q.get("sessionId"), q.get("fileId")) else { return status(StatusCode::BAD_REQUEST, "Missing parameters") };
    let item = {
        let g = e.web.lock().unwrap();
        let Some(w) = g.as_ref() else { return status(StatusCode::FORBIDDEN, "Not sharing") };
        if !w.sessions.get(sid).is_some_and(|(ip, ok)| *ip == peer && *ok) {
            return status(StatusCode::FORBIDDEN, "Invalid session");
        }
        match w.items.iter().find(|(id, _)| id == fid) {
            Some((_, i)) => i.clone(),
            None => return status(StatusCode::NOT_FOUND, "Unknown file"),
        }
    };
    let name = item.name.rsplit('/').next().unwrap_or("file").to_string();
    let enc: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>().replace('+', "%20");
    let body: Body = match item.source {
        Source::Bytes(b) => http_body_util::Full::new(Bytes::from(b)).map_err(|n| match n {}).boxed(),
        Source::Path(p) => {
            let Ok(file) = tokio::fs::File::open(&p).await else { return status(StatusCode::NOT_FOUND, "File gone") };
            let stream = futures_util::stream::unfold(file, |mut f| async move {
                let mut buf = vec![0u8; 128 * 1024];
                match f.read(&mut buf).await {
                    Ok(0) => None,
                    Ok(n) => {
                        buf.truncate(n);
                        Some((Ok(Frame::data(Bytes::from(buf))), f))
                    }
                    Err(err) => Some((Err(err), f)),
                }
            });
            StreamBody::new(stream).boxed()
        }
    };
    let mut r = Response::new(body);
    let h = r.headers_mut();
    h.insert(hyper::header::CONTENT_LENGTH, item.size.into());
    if let Ok(v) = hyper::header::HeaderValue::from_str(&item.mime) {
        h.insert(hyper::header::CONTENT_TYPE, v);
    }
    if let Ok(v) = hyper::header::HeaderValue::from_str(&format!("attachment; filename=\"{}\"; filename*=UTF-8''{enc}", name.replace(['"', '\\'], "_").chars().filter(|c| c.is_ascii() && !c.is_ascii_control()).collect::<String>())) {
        h.insert(hyper::header::CONTENT_DISPOSITION, v);
    }
    r
}

pub(crate) fn index() -> Response<Body> {
    let mut r = Response::new(http_body_util::Full::new(Bytes::from_static(PAGE.as_bytes())).map_err(|n| match n {}).boxed());
    r.headers_mut().insert(hyper::header::CONTENT_TYPE, hyper::header::HeaderValue::from_static("text/html; charset=utf-8"));
    r
}
