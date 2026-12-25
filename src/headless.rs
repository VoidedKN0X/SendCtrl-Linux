// SPDX-License-Identifier: GPL-3.0-only
//! Test instances only (SENDCTRL_TEST=1): the engine without a window, for checking the protocol
//! against other LocalSend implementations from a script.
//!
//!   sendctrl --headless receive                 accept everything, print what happens
//!   sendctrl --headless discover SECONDS        announce, print the devices found
//!   sendctrl --headless scan                    the HTTP subnet scan, print the devices found
//!   sendctrl --headless share FILE…            share by link (every browser accepted)
//!   sendctrl --headless forget-keys             remove the test instance's keyring items
//!   sendctrl --headless send HOST:PORT ITEM…    ITEM is a path or text:…; exit 0 when delivered
//!                                               (SENDCTRL_TEST_PIN answers a PIN request)

use std::sync::Arc;
use std::time::Duration;

use crate::net::{self, Event, TransferState};

fn describe(t: &net::Transfer) -> String {
    let files: Vec<String> = t.files.iter().map(|f| format!("{}={:?}:{}/{}", f.name, f.state, f.done, f.size)).collect();
    format!("TRANSFER {} {} {:?} {} [{}] {}", if t.incoming { "in" } else { "out" }, t.peer.alias, t.state, t.error.clone().unwrap_or_default(), files.join(", "), t.files.iter().filter_map(|f| f.path.as_ref()).map(|p| p.display().to_string()).collect::<Vec<_>>().join(";"))
}

pub fn run(args: &[String]) -> i32 {
    if !crate::test_mode() {
        eprintln!("--headless is for test instances (SENDCTRL_TEST=1)");
        return 2;
    }
    let mode = args.first().map(String::as_str).unwrap_or("receive");
    if mode == "forget-keys" {
        // Removes this test instance's keyring items (application = com.vknxworks.SendCtrl.Test).
        for k in [crate::data::keys::DATA, crate::data::keys::LOCK_PEPPER, crate::data::keys::LOCK_BIOMETRIC] {
            crate::data::keys::delete(k);
        }
        println!("test keyring items removed");
        return 0;
    }
    let mut p = crate::data::prefs::load();
    if mode == "receive" {
        p.quick_save = "on".into();
    }
    let cfg = crate::data::prefs::engine_config(&p);
    let crate::data::identity::Loaded::Ready(id, _) = crate::data::identity::load(false) else {
        eprintln!("the keyring didn't answer, or the saved identity can't be used");
        return 1;
    };
    let (tx, rx) = async_channel::unbounded();
    let e = net::Engine::start(cfg, id, p.http_token.clone(), tx);
    println!("READY {} port {} https {} fingerprint {}", e.config().alias, e.config().port, e.config().https, e.fingerprint());
    crate::rt::rt().block_on(async move { main(e, rx, mode, &args[1.min(args.len())..]).await })
}

async fn main(e: Arc<net::Engine>, rx: async_channel::Receiver<Event>, mode: &str, rest: &[String]) -> i32 {
    match mode {
        "discover" | "scan" => {
            let secs: u64 = rest.first().and_then(|s| s.parse().ok()).unwrap_or(5);
            tokio::time::sleep(Duration::from_millis(500)).await;
            if mode == "scan" {
                e.scan();
            } else {
                e.announce();
            }
            let _ = tokio::time::timeout(Duration::from_secs(secs), async {
                while let Ok(ev) = rx.recv().await {
                    if let Event::Devices(d) = ev {
                        for d in d {
                            println!("DEVICE {} {} {}:{} https={} type={} model={:?} version={} download={} fp={}", d.alias, d.ip, d.ip, d.port, d.https, d.kind.as_str(), d.model, d.version, d.download, d.fingerprint);
                        }
                    }
                }
            })
            .await;
            0
        }
        "share" => {
            // Share via link, every browser accepted; runs until killed.
            let items = net::send::items_from_paths(&rest.iter().map(std::path::PathBuf::from).collect::<Vec<_>>());
            e.start_web_share(items, true);
            tokio::time::sleep(Duration::from_millis(600)).await;
            println!("SHARING http://127.0.0.1:{}", e.config().port);
            while let Ok(ev) = rx.recv().await {
                if let Event::WebShare = ev {
                    println!("BROWSERS {:?}", e.web_clients());
                }
            }
            0
        }
        "send" => {
            let Some((host, port)) = rest.first().and_then(|a| a.rsplit_once(':')) else { return 2 };
            let port: u16 = port.parse().unwrap_or(53317);
            tokio::time::sleep(Duration::from_millis(300)).await;
            let dev = match e.clone().probe(host.to_string(), port).await {
                Ok(d) => d,
                Err(err) => {
                    println!("PROBE FAILED {err:#}");
                    return 1;
                }
            };
            println!("DEVICE {} {}:{} https={} version={} fp={}", dev.alias, dev.ip, dev.port, dev.https, dev.version, dev.fingerprint);
            let mut items = vec![];
            for a in &rest[1..] {
                if let Some(t) = a.strip_prefix("text:") {
                    items.push(net::send::Item::text(t));
                } else {
                    items.extend(net::send::items_from_paths(&[a.into()]));
                }
            }
            let id = e.send(dev, items);
            cancel_later(&e, id.clone());
            while let Ok(ev) = rx.recv().await {
                match ev {
                    Event::Transfer(t) if t.id == id => {
                        if t.state.ended() {
                            println!("{}", describe(&t));
                            return if t.state == TransferState::Finished { 0 } else { 1 };
                        }
                    }
                    Event::PinNeeded { reply, wrong, .. } => {
                        println!("PIN NEEDED wrong={wrong}");
                        let pin = if wrong { None } else { crate::hook!("SENDCTRL_TEST_PIN").ok() };
                        let _ = reply.send(pin);
                    }
                    _ => {}
                }
            }
            1
        }
        _ => {
            let mut started = std::collections::HashSet::new();
            while let Ok(ev) = rx.recv().await {
                match ev {
                    Event::Devices(d) => println!("DEVICES {}", d.iter().map(|d| format!("{}@{}:{}", d.alias, d.ip, d.port)).collect::<Vec<_>>().join(", ")),
                    Event::Message { sender, text } => println!("MESSAGE from {}: {text}", sender.alias),
                    Event::Transfer(t) if t.state == TransferState::Running && !started.contains(&t.id) => {
                        started.insert(t.id.clone());
                        cancel_later(&e, t.id.clone());
                    }
                    Event::Transfer(t) if t.state.ended() || t.state == TransferState::Waiting => println!("{}", describe(&t)),
                    Event::Request(r) => println!("REQUEST {} {}", r.sender.alias, r.files.len()),
                    Event::Server { running, error } => println!("SERVER running={running} {}", error.unwrap_or_default()),
                    Event::Multicast { ok } => println!("MULTICAST ok={ok}"),
                    _ => {}
                }
            }
            0
        }
    }
}

/// SENDCTRL_TEST_CANCEL_MS: cancel the transfer after that many milliseconds (to test cancelling).
fn cancel_later(e: &Arc<net::Engine>, id: String) {
    let Some(ms) = crate::hook!("SENDCTRL_TEST_CANCEL_MS").ok().and_then(|v| v.parse::<u64>().ok()) else { return };
    let e = e.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        println!("CANCELLING {id}");
        e.cancel(&id);
    });
}
