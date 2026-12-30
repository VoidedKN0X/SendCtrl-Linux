// SPDX-License-Identifier: GPL-3.0-only
pub mod unreadable;
pub mod blurbar;
pub mod calm;
pub mod inview;
pub mod room;
pub mod release;
#[cfg(feature = "testhooks")]
pub mod soak;
pub mod favorites;
#[cfg(feature = "testhooks")]
pub mod frametest;
pub mod history;
pub mod home;
pub mod cover;
pub mod lock;
pub mod receive;
pub mod request;
pub mod send;
pub mod settings;
mod title_slot;
pub mod fit;
pub mod touchtext;
pub mod transfer;
pub mod webshare;
pub mod hint;
pub mod widgets;
pub mod window;

use window::Window;

/// Opens a screen by name: from a notification, after unlocking, or for testing
/// (SENDCTRL_PAGE=history|favorites|selection|lock|pin|text|address|request|message|transfer|sending|webshare).
pub fn open_target(win: &Window, target: &str) {
    match target {
        "history" => win.push(&history::page(win)),
        "favorites" => win.push(&favorites::page(win)),
        "selection" => win.push(&send::selection_page(win)),
        "text" => send::compose_text(win, "", None),
        "address" => send::by_address(win),
        "lock" => lock::lock_screen(win),
        "pin" => lock::pin_request(win, lock::Request::Enable, || {}),
        "receive-pin" => settings::set_receive_pin(win, |_| {}),
        #[cfg(feature = "testhooks")]
        "request" | "message" | "transfer" | "sending" if crate::test_mode() => demo(win, target),
        #[cfg(feature = "testhooks")]
        "webshare" if crate::test_mode() => {
            let w = win.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1200), move || webshare::start(&w));
        }
        t if t.starts_with("request:") => {
            let id = &t["request:".len()..];
            let r = win.i().pending_requests.borrow().iter().find(|r| r.session == id).cloned();
            if let Some(r) = r {
                win.i().pending_requests.borrow_mut().retain(|x| x.session != id);
                request::page(win, &r);
            }
        }
        _ => {}
    }
}

/// Test instances only: screens filled with made-up data, to check how they look.
#[cfg(feature = "testhooks")]
fn demo(win: &Window, what: &str) {
    use crate::net::{self, Device, DeviceType, FileDto, FileState, TFile, Transfer, TransferState};
    use std::time::Instant;
    let dev = Device { fingerprint: "DEMO".into(), alias: "Alex's laptop".into(), version: "2.2".into(), model: Some("Linux".into()), kind: DeviceType::Desktop, ip: "127.0.0.1".into(), port: 53392, https: true, download: false };
    let names = [("Holiday/IMG_0001.jpg", "image/jpeg", 2_400_000u64), ("Holiday/IMG_0002.jpg", "image/jpeg", 2_100_000), ("notes.pdf", "application/pdf", 380_000), ("song.ogg", "audio/ogg", 4_200_000)];
    match what {
        "request" => {
            let files = names.iter().enumerate().map(|(i, (n, m, s))| FileDto { id: format!("f{i}"), file_name: n.to_string(), size: *s, file_type: m.to_string(), ..Default::default() }).collect();
            request::page(win, &net::Request { session: "demo".into(), sender: dev, verified: true, files });
        }
        "message" => request::message_page(win, &dev, "Here's the link to the recipe: https://example.org/recipe. See you tonight!"),
        _ => {
            let incoming = what == "transfer";
            let files = names
                .iter()
                .enumerate()
                .map(|(i, (n, m, s))| TFile { id: format!("f{i}"), name: n.to_string(), size: *s, mime: m.to_string(), done: if i == 0 { *s } else if i == 1 { s / 3 } else { 0 }, state: if i == 0 { FileState::Done } else if i == 1 { FileState::Running } else { FileState::Waiting }, path: None })
                .collect();
            let tr = Transfer { id: format!("demo-{what}"), incoming, peer: dev, files, state: TransferState::Running, error: None, started: Instant::now(), message: None };
            win.i().transfers.borrow_mut().insert(tr.id.clone(), tr.clone());
            win.push(&transfer::page(win, &tr.id));
        }
    }
}
