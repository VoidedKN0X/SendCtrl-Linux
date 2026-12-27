// SPDX-License-Identifier: GPL-3.0-only
//! Share via link: the web address(es) to open, the browsers that may download, "Accept
//! automatically", and Stop. Leaving the screen stops sharing and switches back to HTTPS.

use adw::prelude::*;
use gtk::gio;

use crate::data::prefs;
use crate::i18n::{f, t};
use crate::net::web::WebRequest;
use crate::ui::widgets;
use crate::ui::window::{Changed, Window};

pub fn start(win: &Window) {
    let items = win.i().selection.borrow().clone();
    if items.is_empty() {
        win.toast(t("Pick something to send first"));
        return;
    }
    win.engine().start_web_share(items, prefs::load().web_auto_accept);
    win.push(&page(win));
}

fn urls(win: &Window) -> Vec<String> {
    let c = win.engine().config();
    crate::net::iface::ipv4(c.loopback_only).iter().map(|i| format!("http://{}:{}", i.addr, c.port)).collect()
}

fn page(win: &Window) -> adw::NavigationPage {
    let (sw, col) = widgets::page_column();
    col.set_margin_bottom(24);
    let icon = gtk::Image::builder().icon_name("web-browser-symbolic").css_classes(["ctrl-radar"]).halign(gtk::Align::Center).margin_top(16).build();
    col.append(&icon);
    col.append(&gtk::Label::builder().label(t("Open this address in a browser on the other device")).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).margin_top(16).build());
    let list = widgets::list();
    list.set_margin_top(14);
    let addrs = urls(win);
    if addrs.is_empty() {
        list.append(&widgets::row(Some("network-wireless-offline-symbolic"), t("No network"), Some(t("Connect to Wi-Fi or start a hotspot first"))));
    }
    for u in addrs {
        let r = widgets::row(Some("web-browser-symbolic"), &u, None);
        r.set_title_selectable(true);
        let copy = gtk::Button::builder().icon_name("edit-copy-symbolic").tooltip_text(t("Copy")).css_classes(["flat", "circular"]).valign(gtk::Align::Center).build();
        let (w, u2) = (win.clone(), u.clone());
        copy.connect_clicked(move |_| crate::ui::history::copy_text(&w, &u2));
        r.add_suffix(&copy);
        list.append(&r);
    }
    col.append(&list);
    let n = win.i().selection.borrow().len();
    col.append(&gtk::Label::builder().label(if n == 1 { t("1 item shared · plain HTTP, as browsers don't accept this phone's certificate").to_string() } else { f("{n} items shared · plain HTTP, as browsers don't accept this phone's certificate", &[("n", &n)]) }).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["ctrl-meta"]).margin_top(10).margin_start(16).margin_end(16).xalign(0.0).build());
    col.append(&widgets::section(t("Browsers"), &[]));
    let clients = widgets::list();
    col.append(&clients);
    let opts = widgets::list();
    opts.set_margin_top(14);
    let auto = widgets::switch_row(t("Accept automatically"), Some(t("Every browser on the network may download without asking")), Some("object-select-symbolic"), prefs::load().web_auto_accept, {
        let w = win.clone();
        move |on| {
            prefs::update(|p| p.web_auto_accept = on);
            w.engine().set_web_auto_accept(on);
        }
    });
    opts.append(&auto);
    col.append(&opts);
    let stop = widgets::primary(t("Stop sharing"));
    stop.set_margin_top(22);
    {
        let w = win.clone();
        stop.connect_clicked(move |_| w.pop());
    }
    col.append(&stop);
    let fill = {
        let (w, clients) = (win.clone(), clients.clone());
        move || {
            clients.remove_all();
            let list = w.engine().web_clients();
            if list.is_empty() {
                clients.append(&widgets::row(Some("content-loading-symbolic"), t("No browser yet"), None));
            }
            for ip in list {
                clients.append(&widgets::row(Some("web-browser-symbolic"), &ip, Some(t("Can download"))));
            }
        }
    };
    fill();
    {
        let weak = clients.downgrade();
        win.subscribe(&clients, move |c| {
            if weak.upgrade().is_none() {
                return false;
            }
            if *c == Changed::WebShare {
                fill();
            }
            true
        });
    }
    // Leaving the screen stops sharing (request::install watches the pops).
    widgets::sub_page(t("Share via link"), "webshare", &sw, &[])
}

/// A browser wants the files.
pub fn request(win: &Window, r: &WebRequest) {
    let body = if r.agent.is_empty() { r.ip.clone() } else { format!("{} · {}", r.ip, browser_name(&r.agent)) };
    let d = adw::AlertDialog::new(Some(t("A browser wants the shared files")), Some(&body));
    d.add_responses(&[("no", t("Decline")), ("yes", t("Accept"))]);
    d.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
    let (w, s) = (win.clone(), r.session.clone());
    d.connect_response(None, move |_, resp| {
        w.engine().decide_web(&s, resp == "yes");
        w.app().withdraw_notification(&format!("web-{s}"));
    });
    if !win.visible() {
        win.present();
    }
    d.present(Some(win.widget()));
    if !win.widget().is_active() {
        let n = gio::Notification::new(t("A browser wants the shared files"));
        n.set_body(Some(&body));
        win.app().send_notification(Some(&format!("web-{}", r.session)), &n);
    }
}

fn browser_name(agent: &str) -> String {
    for (k, v) in [("Firefox", "Firefox"), ("Edg", "Edge"), ("Chrome", "Chrome"), ("Safari", "Safari")] {
        if agent.contains(k) {
            return v.into();
        }
    }
    agent.chars().take(40).collect()
}
