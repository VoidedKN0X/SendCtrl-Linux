// SPDX-License-Identifier: GPL-3.0-only
//! The LocalSend engine: the HTTP(S) server that receives, multicast discovery, and sending.
//! It runs on the Tokio runtime and tells the GTK side what happens through [`Event`]s, so it
//! works the same with the window open or closed (background mode).

pub mod discovery;
pub mod dto;
pub mod iface;
pub mod send;
pub(crate) mod server;
pub mod tls;
pub mod web;

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use tokio::sync::oneshot;

pub use dto::FileDto;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum DeviceType {
    Mobile,
    Desktop,
    Web,
    Headless,
    Server,
}

impl DeviceType {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceType::Mobile => "mobile",
            DeviceType::Desktop => "desktop",
            DeviceType::Web => "web",
            DeviceType::Headless => "headless",
            DeviceType::Server => "server",
        }
    }
    /// Unknown values count as desktop, as in the official apps.
    pub fn parse(s: Option<&str>) -> Self {
        match s.map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("mobile") => DeviceType::Mobile,
            Some("web") => DeviceType::Web,
            Some("headless") => DeviceType::Headless,
            Some("server") => DeviceType::Server,
            _ => DeviceType::Desktop,
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            DeviceType::Mobile => "phone-symbolic",
            DeviceType::Desktop => "computer-symbolic",
            DeviceType::Web => "web-browser-symbolic",
            DeviceType::Headless => "utilities-terminal-symbolic",
            DeviceType::Server => "network-server-symbolic",
        }
    }
}

/// Another LocalSend device on the network.
#[derive(Clone, Debug)]
pub struct Device {
    pub fingerprint: String,
    pub alias: String,
    pub version: String,
    pub model: Option<String>,
    pub kind: DeviceType,
    pub ip: String,
    pub port: u16,
    pub https: bool,
    #[cfg_attr(not(feature = "testhooks"), allow(dead_code))]
    pub download: bool,
}

impl Device {
    pub fn from_info(info: &dto::InfoDto, ip: String, fingerprint: String) -> Self {
        Device {
            fingerprint,
            alias: if info.alias.trim().is_empty() { ip.clone() } else { info.alias.clone() },
            version: info.version.clone(),
            model: info.device_model.clone().filter(|m| !m.trim().is_empty()),
            kind: DeviceType::parse(info.device_type.as_deref()),
            ip,
            port: info.port.unwrap_or(53317),
            // v1 had no HTTPS; v2 without a protocol field means the default, https.
            https: match info.protocol.as_deref() {
                Some(p) => p == "https",
                None => !info.is_v1(),
            },
            download: info.download.unwrap_or(false),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QuickSave {
    Off,
    Favorites,
    On,
}

/// What the engine needs from the settings.
#[derive(Clone)]
pub struct Config {
    pub alias: String,
    pub model: Option<String>,
    pub kind: DeviceType,
    pub port: u16,
    pub https: bool,
    pub group: Ipv4Addr,
    pub mcast_port: u16,
    pub pin: Option<String>,
    pub destination: PathBuf,
    pub quick_save: QuickSave,
    pub favorites: HashSet<String>,
    pub verify_checksums: bool,
    pub create_checksums: bool,
    pub save_history: bool,
    pub timeout_ms: u64,
    pub receive: bool,
    /// Listen and discover on 127.0.0.1 only (test instances, unless they run in a private
    /// network namespace).
    pub loopback_only: bool,
    /// Test instance: the port the subnet scan probes (another test instance).
    pub test_peer_port: Option<u16>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileState {
    Waiting,
    Running,
    Done,
    Failed,
    Skipped,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransferState {
    /// Waiting for the receiver to accept (sending), or for you to (receiving).
    Waiting,
    Running,
    Finished,
    Declined,
    /// Cancelled by you.
    Cancelled,
    /// Cancelled by the other device.
    CancelledByPeer,
    Failed,
}

impl TransferState {
    pub fn ended(self) -> bool {
        !matches!(self, TransferState::Waiting | TransferState::Running)
    }
}

#[derive(Clone, Debug)]
pub struct TFile {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub mime: String,
    pub done: u64,
    pub state: FileState,
    pub path: Option<PathBuf>,
}

/// A transfer in either direction, as the progress screen shows it.
#[derive(Clone, Debug)]
pub struct Transfer {
    pub id: String,
    pub incoming: bool,
    pub peer: Device,
    pub files: Vec<TFile>,
    pub state: TransferState,
    pub error: Option<String>,
    pub started: Instant,
    pub message: Option<String>,
}

impl Transfer {
    pub fn total(&self) -> u64 {
        self.files.iter().filter(|f| f.state != FileState::Skipped).map(|f| f.size).sum()
    }
    pub fn done(&self) -> u64 {
        self.files.iter().filter(|f| f.state != FileState::Skipped).map(|f| f.done).sum()
    }
}

/// An incoming request waiting for Accept or Decline.
#[derive(Clone, Debug)]
pub struct Request {
    pub session: String,
    pub sender: Device,
    /// The sender's fingerprint was proven by its certificate (or plain HTTP was used).
    pub verified: bool,
    pub files: Vec<FileDto>,
}

pub enum Event {
    Devices(Vec<Device>),
    Request(Request),
    /// The request was withdrawn by the sender or timed out.
    RequestGone(String),
    Message { sender: Device, text: String },
    Transfer(Transfer),
    /// A receiver asks for a PIN (`wrong`: the last one was wrong). Answer None to give up.
    PinNeeded { peer: String, wrong: bool, reply: oneshot::Sender<Option<String>> },
    Server { running: bool, error: Option<String> },
    Multicast { ok: bool },
    /// A browser asks for the files shared by link.
    WebRequest(web::WebRequest),
    /// Browsers came or went.
    WebShare,
    Scanning(bool),
}

/// The answer to a request: the file IDs to receive (empty = decline), and where to.
pub struct Decision {
    pub accept: HashSet<String>,
    pub destination: Option<PathBuf>,
}

/// This device's identity. Until the keyring has given the saved one, a stand-in that is never shown
/// to another device: the network part only starts with the real one ([Engine::go_on]).
pub struct Mine {
    known: OnceLock<tls::Identity>,
    stand_in: tls::Identity,
}

impl std::ops::Deref for Mine {
    type Target = tls::Identity;
    fn deref(&self) -> &tls::Identity {
        self.known.get().unwrap_or(&self.stand_in)
    }
}

pub struct Engine {
    pub(crate) cfg: Mutex<Config>,
    pub(crate) identity: Mine,
    /// The fingerprint sent in plain HTTP mode (random, kept between starts).
    pub(crate) http_token: String,
    pub(crate) events: async_channel::Sender<Event>,
    pub(crate) devices: Mutex<HashMap<String, Device>>,
    pub(crate) session: Mutex<Option<server::Session>>,
    pub(crate) decisions: Mutex<HashMap<String, oneshot::Sender<Decision>>>,
    pub(crate) pin_attempts: Mutex<HashMap<IpAddr, u32>>,
    pub(crate) server_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub(crate) mcast: Mutex<Option<discovery::Multicast>>,
    pub(crate) sends: Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>,
    pub(crate) running_cfg: Mutex<Option<(u16, bool, bool, Ipv4Addr, u16)>>,
    pub(crate) web: Mutex<Option<web::WebShare>>,
}

static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();

pub fn engine() -> Option<Arc<Engine>> {
    ENGINE.get().cloned()
}

impl Engine {
    /// Starts the engine once per process; later calls return the running one.
    pub fn start(cfg: Config, identity: tls::Identity, http_token: String, events: async_channel::Sender<Event>) -> Arc<Engine> {
        let e = Self::hold(cfg, identity.clone(), http_token, events);
        e.go_on(identity);
        e
    }

    /// The engine, doing nothing on the network until [Engine::go_on].
    pub fn hold(cfg: Config, stand_in: tls::Identity, http_token: String, events: async_channel::Sender<Event>) -> Arc<Engine> {
        ENGINE
            .get_or_init(|| {
                Arc::new(Engine {
                    cfg: Mutex::new(cfg),
                    identity: Mine { known: OnceLock::new(), stand_in },
                    http_token,
                    events,
                    devices: Mutex::new(HashMap::new()),
                    session: Mutex::new(None),
                    decisions: Mutex::new(HashMap::new()),
                    pin_attempts: Mutex::new(HashMap::new()),
                    server_task: Mutex::new(None),
                    mcast: Mutex::new(None),
                    sends: Mutex::new(HashMap::new()),
                    running_cfg: Mutex::new(None),
                    web: Mutex::new(None),
                })
            })
            .clone()
    }

    /// This device's identity is there: starts receiving and announcing.
    pub fn go_on(self: &Arc<Self>, identity: tls::Identity) {
        let _ = self.identity.known.set(identity);
        let e2 = self.clone();
        crate::rt::rt().spawn(async move { e2.apply().await });
        static WATCHING: std::sync::Once = std::sync::Once::new();
        WATCHING.call_once(|| {
            let e3 = self.clone();
            crate::rt::rt().spawn(async move { e3.watch_network().await });
        });
    }

    /// Still waiting for this device's identity.
    pub fn held(&self) -> bool {
        self.identity.known.get().is_none()
    }

    /// Follows the phone's networks: when Wi-Fi (or a hotspot, USB, Ethernet) comes, goes or gets a new address,
    /// multicast is set up again on what's there now and this device announces itself. Without this, SendCtrl
    /// started before Wi-Fi was up (at login, in the background) or after a reconnect could neither hear nor send
    /// announcements, and devices were only found by scanning.
    async fn watch_network(self: Arc<Self>) {
        let mut last: Option<Vec<Ipv4Addr>> = None;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
            let mut now: Vec<Ipv4Addr> = iface::ipv4(self.config().loopback_only).iter().map(|i| i.addr).collect();
            now.sort();
            let missing = self.mcast.lock().unwrap().is_none();
            if last.as_ref().is_some_and(|l| *l == now) && !(missing && !now.is_empty()) {
                continue;
            }
            let first = last.is_none();
            last = Some(now);
            // The first look only takes note, unless multicast couldn't start (no network yet).
            if first && !missing {
                continue;
            }
            self.network_changed();
        }
    }

    /// Multicast again on the networks there are now, and announce.
    pub(crate) fn network_changed(self: &Arc<Self>) {
        if self.running_cfg.lock().unwrap().is_none() {
            return;
        }
        if let Some(m) = self.mcast.lock().unwrap().take() {
            m.stop();
        }
        match discovery::Multicast::start(self.clone()) {
            Ok(m) => {
                *self.mcast.lock().unwrap() = Some(m);
                self.emit(Event::Multicast { ok: true });
                self.announce();
            }
            Err(_) => self.emit(Event::Multicast { ok: false }),
        }
    }

    pub fn config(&self) -> Config {
        self.cfg.lock().unwrap().clone()
    }

    /// New settings: restarts the server and multicast when the port, protocol or group changed.
    pub fn set_config(self: &Arc<Self>, cfg: Config) {
        *self.cfg.lock().unwrap() = cfg;
        let me = self.clone();
        crate::rt::rt().spawn(async move { me.apply().await });
    }

    async fn apply(self: Arc<Self>) {
        if self.held() {
            return;
        }
        let c = self.config();
        let sharing = self.web_sharing();
        let key = (c.port, self.serving_https(), c.receive || sharing, c.group, c.mcast_port);
        let changed = self.running_cfg.lock().unwrap().replace(key) != Some(key);
        if !changed {
            return;
        }
        if let Some(t) = self.server_task.lock().unwrap().take() {
            t.abort();
        }
        if let Some(m) = self.mcast.lock().unwrap().take() {
            m.stop();
        }
        // Let the old sockets go before binding the port again.
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        if c.receive || sharing {
            match server::start(self.clone()).await {
                Ok(t) => {
                    *self.server_task.lock().unwrap() = Some(t);
                    self.emit(Event::Server { running: true, error: None });
                }
                Err(e) => self.emit(Event::Server { running: false, error: Some(crate::plain::cause(&e.to_string())) }),
            }
        } else {
            self.emit(Event::Server { running: false, error: None });
        }
        match discovery::Multicast::start(self.clone()) {
            Ok(m) => {
                *self.mcast.lock().unwrap() = Some(m);
                self.emit(Event::Multicast { ok: true });
                self.announce();
            }
            Err(e) => {
                eprintln!("sendctrl: multicast: {e:#}");
                self.emit(Event::Multicast { ok: false });
            }
        }
    }

    /// HTTPS, unless it's off or a link share needs plain HTTP for browsers.
    pub fn serving_https(&self) -> bool {
        self.config().https && !self.web_sharing()
    }

    /// Restarts the server (link sharing switched the protocol).
    pub(crate) fn restart(self: &Arc<Self>) {
        let me = self.clone();
        crate::rt::rt().spawn(async move {
            me.apply().await;
        });
    }

    pub(crate) fn emit(&self, e: Event) {
        let _ = self.events.try_send(e);
    }

    /// This device's fingerprint as other devices see it.
    pub fn fingerprint(&self) -> String {
        if self.serving_https() { self.identity.fingerprint() } else { self.http_token.clone() }
    }

    /// The register/announce body describing this device.
    pub fn info(&self, announce: Option<bool>) -> dto::InfoDto {
        let c = self.config();
        dto::InfoDto {
            alias: c.alias.clone(),
            version: dto::PROTOCOL_VERSION.into(),
            device_model: c.model.clone(),
            device_type: Some(c.kind.as_str().into()),
            fingerprint: self.fingerprint(),
            port: Some(c.port),
            protocol: Some(if self.serving_https() { "https" } else { "http" }.into()),
            download: Some(self.web_sharing()),
            announce,
            announcement: announce,
        }
    }

    pub fn devices(&self) -> Vec<Device> {
        let mut v: Vec<Device> = self.devices.lock().unwrap().values().cloned().collect();
        v.sort_by(|a, b| a.alias.to_lowercase().cmp(&b.alias.to_lowercase()).then(a.ip.cmp(&b.ip)));
        v
    }

    pub(crate) fn add_device(&self, d: Device) {
        if d.fingerprint == self.fingerprint() || d.fingerprint.is_empty() {
            return;
        }
        let changed = {
            let mut m = self.devices.lock().unwrap();
            let old = m.get(&d.fingerprint);
            let same = old.is_some_and(|o| o.alias == d.alias && o.ip == d.ip && o.port == d.port && o.https == d.https && o.model == d.model && o.kind == d.kind);
            m.insert(d.fingerprint.clone(), d);
            !same
        };
        if changed {
            self.emit(Event::Devices(self.devices()));
        }
    }

    /// Refresh: forget the list and announce again (multicast only, as the official apps do).
    pub fn refresh(self: &Arc<Self>) {
        self.devices.lock().unwrap().clear();
        self.emit(Event::Devices(vec![]));
        if let Some(m) = self.mcast.lock().unwrap().as_ref() {
            m.rejoin();
        }
        self.announce();
    }

    pub fn announce(self: &Arc<Self>) {
        let me = self.clone();
        crate::rt::rt().spawn(async move { discovery::announce_burst(me).await });
    }

    /// The HTTP fallback: asks every address in the phone's subnets. Only when you tap it.
    pub fn scan(self: &Arc<Self>) {
        let me = self.clone();
        crate::rt::rt().spawn(async move {
            me.emit(Event::Scanning(true));
            discovery::scan(me.clone()).await;
            me.emit(Event::Scanning(false));
        });
    }

    /// Adds a device by address (Send > by address). Tries the given or own protocol, then the other.
    pub async fn probe(self: Arc<Self>, host: String, port: u16) -> anyhow::Result<Device> {
        let https = self.config().https;
        match discovery::register(&self, &host, port, https, None).await {
            Ok(d) => Ok(d),
            Err(_) => discovery::register(&self, &host, port, !https, None).await,
        }
    }

    pub fn decide(&self, session: &str, d: Decision) {
        if let Some(tx) = self.decisions.lock().unwrap().remove(session) {
            let _ = tx.send(d);
        }
    }

    /// Stops the transfer `id` (incoming: the current session; outgoing: that send).
    pub fn cancel(self: &Arc<Self>, id: &str) {
        if let Some(tx) = self.sends.lock().unwrap().get(id) {
            let _ = tx.send(true);
            return;
        }
        server::cancel_by_receiver(self, id);
    }

    pub fn send(self: &Arc<Self>, to: Device, items: Vec<send::Item>) -> String {
        send::start(self.clone(), to, items)
    }

    /// Stops listening (quit).
    pub fn shutdown(&self) {
        if let Some(t) = self.server_task.lock().unwrap().take() {
            t.abort();
        }
        if let Some(m) = self.mcast.lock().unwrap().take() {
            m.stop();
        }
    }
}
