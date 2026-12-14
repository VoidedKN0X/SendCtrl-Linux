// SPDX-License-Identifier: GPL-3.0-only
//! Finding other devices, as LocalSend does it:
//! - multicast UDP: we announce ourselves to 224.0.0.167:53317 (three times, the official
//!   burst); a device that hears an announcement answers with an HTTP register request to the
//!   announcer, or, if that fails, with a multicast message of its own (announce: false);
//! - the HTTP fallback (only when you tap Scan): a register request to every address of the
//!   phone's subnets;
//! - by address: a register request to the address you typed.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;

use super::dto::InfoDto;
use super::{Device, Engine, iface};

pub struct Multicast {
    sock: Arc<tokio::net::UdpSocket>,
    joined: Arc<Mutex<HashSet<Ipv4Addr>>>,
    group: Ipv4Addr,
    port: u16,
    loopback: bool,
    send_lock: Arc<tokio::sync::Mutex<()>>,
    task: tokio::task::JoinHandle<()>,
}

const IP_MULTICAST_ALL: libc::c_int = 49;

impl Multicast {
    /// Binds the multicast port and joins the group on every usable interface.
    pub fn start(e: Arc<Engine>) -> anyhow::Result<Self> {
        let c = e.config();
        let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
        s.set_reuse_address(true)?;
        let _ = s.set_reuse_port(true);
        s.bind(&SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, c.mcast_port)).into())?;
        // Only the groups this socket joined, not every group someone on the phone joined.
        unsafe {
            let off: libc::c_int = 0;
            use std::os::fd::AsRawFd;
            libc::setsockopt(s.as_raw_fd(), libc::IPPROTO_IP, IP_MULTICAST_ALL, &off as *const _ as *const libc::c_void, std::mem::size_of::<libc::c_int>() as libc::socklen_t);
        }
        s.set_multicast_loop_v4(true)?;
        s.set_multicast_ttl_v4(1)?;
        s.set_nonblocking(true)?;
        let sock = Arc::new(tokio::net::UdpSocket::from_std(s.into())?);
        let mut m = Multicast {
            sock: sock.clone(),
            joined: Arc::new(Mutex::new(HashSet::new())),
            group: c.group,
            port: c.mcast_port,
            loopback: c.loopback_only,
            send_lock: Arc::new(tokio::sync::Mutex::new(())),
            task: tokio::spawn(async {}),
        };
        m.rejoin();
        if m.joined.lock().unwrap().is_empty() {
            anyhow::bail!("no network for multicast");
        }
        let task = {
            let (sock, e, loopback) = (sock, e.clone(), c.loopback_only);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65536];
                let mut errors = 0;
                loop {
                    let (n, src) = match sock.recv_from(&mut buf).await {
                        Ok(x) => {
                            errors = 0;
                            x
                        }
                        Err(_) => {
                            errors += 1;
                            if errors > 20 {
                                return;
                            }
                            tokio::time::sleep(Duration::from_millis(100)).await;
                            continue;
                        }
                    };
                    if loopback && !src.ip().is_loopback() {
                        continue;
                    }
                    let Ok(info) = serde_json::from_slice::<InfoDto>(&buf[..n]) else { continue };
                    if info.fingerprint.is_empty() || info.fingerprint == e.fingerprint() {
                        continue;
                    }
                    let ip = src.ip().to_string();
                    let d = Device::from_info(&info, ip.clone(), info.fingerprint.clone());
                    e.add_device(d.clone());
                    if info.wants_answer() && e.config().receive {
                        let e = e.clone();
                        tokio::spawn(async move {
                            let expected = d.https.then(|| d.fingerprint.clone());
                            if register(&e, &d.ip, d.port, d.https, expected).await.is_err() {
                                // The HTTP answer failed: answer over multicast.
                                let s = e.mcast.lock().unwrap().as_ref().map(|m| m.sender());
                                if let Some(m) = s {
                                    m.send(&e.info(Some(false))).await;
                                }
                            }
                        });
                    }
                }
            })
        };
        m.task.abort();
        m.task = task;
        Ok(m)
    }

    /// Joins the group on interfaces that came up since (Wi-Fi reconnected, hotspot started).
    pub fn rejoin(&self) {
        let sock = socket2::SockRef::from(self.sock.as_ref());
        let mut joined = self.joined.lock().unwrap();
        for i in iface::ipv4(self.loopback) {
            if joined.contains(&i.addr) {
                continue;
            }
            match sock.join_multicast_v4(&self.group, &i.addr) {
                Ok(()) => {
                    joined.insert(i.addr);
                }
                Err(e) if e.raw_os_error() == Some(libc::EADDRINUSE) => {
                    joined.insert(i.addr);
                }
                Err(_) => {}
            }
        }
    }

    pub fn sender(&self) -> Sender {
        Sender { sock: self.sock.clone(), joined: self.joined.clone(), group: self.group, port: self.port, lock: self.send_lock.clone() }
    }

    pub fn stop(&self) {
        self.task.abort();
    }
}

impl Drop for Multicast {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Sends one datagram to the group on every joined interface.
pub struct Sender {
    sock: Arc<tokio::net::UdpSocket>,
    joined: Arc<Mutex<HashSet<Ipv4Addr>>>,
    group: Ipv4Addr,
    port: u16,
    lock: Arc<tokio::sync::Mutex<()>>,
}

impl Sender {
    pub async fn send(&self, info: &InfoDto) {
        let Ok(payload) = serde_json::to_vec(info) else { return };
        let _one = self.lock.lock().await;
        let ifaces: Vec<Ipv4Addr> = self.joined.lock().unwrap().iter().copied().collect();
        for addr in ifaces {
            if socket2::SockRef::from(self.sock.as_ref()).set_multicast_if_v4(&addr).is_err() {
                continue;
            }
            let _ = self.sock.send_to(&payload, SocketAddrV4::new(self.group, self.port)).await;
        }
    }
}

/// The official burst: after 100 ms, 500 ms and 2 s, so a lost datagram doesn't hide us.
pub async fn announce_burst(e: Arc<Engine>) {
    for ms in [100u64, 500, 2000] {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        let s = e.mcast.lock().unwrap().as_ref().map(|m| m.sender());
        let Some(s) = s else { return };
        s.send(&e.info(Some(true))).await;
    }
}

fn host_url(host: &str) -> String {
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V6(_)) => format!("[{host}]"),
        _ => host.to_string(),
    }
}

/// POST /register to host:port and add the device that answers. With HTTPS its fingerprint is
/// its certificate's; `expected` pins it.
pub async fn register(e: &Arc<Engine>, host: &str, port: u16, https: bool, expected: Option<String>) -> anyhow::Result<Device> {
    let t = Duration::from_millis(e.config().timeout_ms.max(300));
    let client = super::tls::http_client(&e.identity, expected, Some(t))?;
    let scheme = if https { "https" } else { "http" };
    let base = format!("{scheme}://{}:{port}/api/localsend", host_url(host));
    let mut reg = e.info(None);
    reg.announce = None;
    reg.announcement = None;
    let res = client.post(format!("{base}/v2/register")).json(&reg).send().await?;
    let (info, fp) = if res.status().is_success() {
        let fp = if https { super::tls::response_fingerprint(&res) } else { None };
        let info: InfoDto = res.json().await?;
        let fp = fp.unwrap_or_else(|| info.fingerprint.clone());
        (info, fp)
    } else if res.status() == reqwest::StatusCode::NOT_FOUND {
        // Protocol v1 (very old apps): GET /info.
        let res = client.get(format!("{base}/v1/info?fingerprint={}", e.fingerprint())).send().await?.error_for_status()?;
        let fp = if https { super::tls::response_fingerprint(&res) } else { None };
        let mut info: InfoDto = res.json().await?;
        info.version = "1.0".into();
        let fp = fp.unwrap_or_else(|| info.fingerprint.clone()).to_string();
        let fp = if fp.is_empty() { format!("ip:{host}:{port}") } else { fp };
        (info, fp)
    } else {
        anyhow::bail!("register: {}", res.status());
    };
    if fp == e.fingerprint() {
        anyhow::bail!("that's this device");
    }
    let mut info = info;
    info.port = Some(port);
    info.protocol = Some(scheme.into());
    let d = Device::from_info(&info, host.to_string(), fp);
    e.add_device(d.clone());
    Ok(d)
}

/// The subnet scan (HTTP discovery), 50 addresses at a time.
pub async fn scan(e: Arc<Engine>) {
    let c = e.config();
    let targets: Vec<(String, u16)> = if c.loopback_only {
        vec![("127.0.0.1".into(), c.test_peer_port.unwrap_or(c.port))]
    } else {
        iface::ipv4(false).iter().flat_map(iface::scan_targets).map(|a| (a.to_string(), c.port)).collect()
    };
    futures_util::stream::iter(targets)
        .for_each_concurrent(50, |(host, port)| {
            let e = e.clone();
            async move {
                let _ = register(&e, &host, port, c.https, None).await;
            }
        })
        .await;
}
