// SPDX-License-Identifier: GPL-3.0-only
//! The window, what the UI keeps (the selection, nearby devices, transfers), and what happens with
//! the engine's events, with the window open or closed (background mode: notifications).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::{f, t};
use crate::net::{self, Device, Engine, Event, Transfer, TransferState, send::Item};
use crate::ui::{home, request, transfer};

/// What changed, for the screens that show it.
#[derive(Clone, Debug, PartialEq)]
pub enum Changed {
    Devices,
    Selection,
    Transfer(String),
    History,
    Server,
    Favorites,
    Scanning,
    Prefs,
    WebShare,
}

type Listener = dyn Fn(&Changed) -> bool;

#[derive(Clone)]
pub struct Window(Rc<Inner>);

pub struct Inner {
    pub app: adw::Application,
    pub win: adw::ApplicationWindow,
    pub nav: adw::NavigationView,
    pub toasts: adw::ToastOverlay,
    pub engine: Arc<Engine>,
    pub selection: RefCell<Vec<Item>>,
    pub devices: RefCell<Vec<Device>>,
    pub transfers: RefCell<HashMap<String, Transfer>>,
    pub picked: RefCell<HashSet<String>>,
    pub server_running: Cell<bool>,
    pub server_error: RefCell<Option<String>>,
    pub multicast_ok: Cell<bool>,
    pub scanning: Cell<bool>,
    pub identity_saved: Cell<bool>,
    /// Weak: each screen keeps its own listener (release::tie), so a closed screen goes with it.
    listeners: RefCell<Vec<std::rc::Weak<Listener>>>,
    /// Requests waiting while the app was locked or hidden.
    pub pending_requests: RefCell<Vec<net::Request>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Window>> = const { RefCell::new(None) };
}

impl Window {
    pub fn new(app: &adw::Application, engine: Arc<Engine>, identity_saved: bool) -> Self {
        let nav = adw::NavigationView::new();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&nav));
        let win = adw::ApplicationWindow::builder().application(app).title("SendCtrl").default_width(400).default_height(800).width_request(360).height_request(120).build();
        crate::ui::calm::dialogs(&win);
        crate::ui::inview::pages(&win);
        crate::ui::touchtext::install(&win);
        crate::ui::cover::install(&win, &toasts);
        let this = Self(Rc::new(Inner {
            app: app.clone(),
            win,
            nav,
            toasts,
            engine,
            selection: RefCell::new(vec![]),
            devices: RefCell::new(vec![]),
            transfers: RefCell::new(HashMap::new()),
            picked: RefCell::new(HashSet::new()),
            server_running: Cell::new(false),
            server_error: RefCell::new(None),
            multicast_ok: Cell::new(true),
            scanning: Cell::new(false),
            identity_saved: Cell::new(identity_saved),
            listeners: RefCell::new(vec![]),
            pending_requests: RefCell::new(vec![]),
        }));
        // In background mode, closing the window keeps SendCtrl receiving.
        this.0.win.connect_close_request(|w| {
            let p = crate::data::prefs::load();
            // Nothing to keep receiving for when this phone is only visible while Receive is open.
            if p.background && !p.visible_only_open {
                w.set_visible(false);
                crate::ui::lock::on_background();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        this.0.win.connect_is_active_notify(|w| {
            if w.is_active() {
                // Back in the app: a locked keyring may ask for its password again.
                crate::data::guard::ask_again();
                crate::ui::lock::on_foreground();
                if let Some(me) = Window::current() {
                    me.show_pending();
                }
            } else {
                crate::ui::lock::on_background();
            }
            if let Some(me) = Window::current() {
                me.sync_receive_open();
            }
        });
        crate::ui::release::watch(&this.0.win, &this.0.nav);
        CURRENT.with(|c| c.replace(Some(this.clone())));
        this.0.nav.replace(&[home::page(&this)]);
        request::install(&this);
        this
    }

    pub fn current() -> Option<Window> {
        CURRENT.with(|c| c.borrow().clone())
    }
    pub fn i(&self) -> &Inner {
        &self.0
    }
    pub fn engine(&self) -> Arc<Engine> {
        self.0.engine.clone()
    }
    pub fn app(&self) -> &adw::Application {
        &self.0.app
    }
    pub fn widget(&self) -> &adw::ApplicationWindow {
        &self.0.win
    }
    pub fn nav(&self) -> &adw::NavigationView {
        &self.0.nav
    }
    pub fn push(&self, p: &adw::NavigationPage) {
        self.0.nav.push(p);
    }
    pub fn pop(&self) {
        self.0.nav.pop();
    }
    pub fn present(&self) {
        // Locked before it's on the screen again, not once it is.
        crate::ui::lock::before_showing();
        self.0.win.present();
    }
    pub fn visible(&self) -> bool {
        self.0.win.is_visible()
    }
    /// Messages sit above the floating tab bar while the tabs show, not on it.
    fn lift_toasts(&self) {
        if self.0.nav.visible_page().and_then(|p| p.tag()).is_some_and(|t| t == "home") {
            self.0.toasts.add_css_class("above-bar");
        } else {
            self.0.toasts.remove_css_class("above-bar");
        }
    }
    pub fn toast(&self, text: &str) {
        // A long text wraps instead of being cut off at the edge of the message.
        let toast = adw::Toast::new("");
        // Fewer characters a line when the text is large, or the message is measured wider than the
        // screen, too low for its lines, and the first and last line are cut off.
        let chars = (30.0 * 98304.0 / gtk::Settings::default().map_or(98304, |s| s.gtk_xft_dpi()).max(98304) as f64) as i32;
        let label = gtk::Label::builder().label(text).wrap(text.chars().count() > chars as usize).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(chars).justify(gtk::Justification::Center).build();
        toast.set_custom_title(Some(&label));
        toast.set_timeout(3);
        self.lift_toasts();
        self.0.toasts.add_toast(toast);
    }

    /// Calls `f` on every change until it returns false or `owner` (its screen) goes: `owner` keeps
    /// `f`, the list only a weak reference, so `f` holding the screen's widgets doesn't keep a
    /// closed screen alive.
    pub fn subscribe(&self, owner: &impl IsA<gtk::Widget>, f: impl Fn(&Changed) -> bool + 'static) {
        let f: Rc<Listener> = Rc::new(f);
        self.0.listeners.borrow_mut().push(crate::ui::release::tie(owner, f));
    }

    pub fn changed(&self, c: Changed) {
        let list = self.0.listeners.take();
        let keep: Vec<_> = list.into_iter().filter(|w| w.upgrade().is_some_and(|f| f(&c))).collect();
        let mut l = self.0.listeners.borrow_mut();
        let added = std::mem::take(&mut *l);
        *l = keep;
        l.extend(added);
    }

    pub fn locked(&self) -> bool {
        crate::data::lock::enabled() && !crate::data::lock::is_open()
    }

    // ---------------------------------------------------------------- the selection

    pub fn add_items(&self, items: Vec<Item>) {
        if items.is_empty() {
            return;
        }
        self.0.selection.borrow_mut().extend(items);
        self.changed(Changed::Selection);
    }

    pub fn add_paths(&self, paths: Vec<std::path::PathBuf>) {
        let w = self.clone();
        crate::rt::spawn_local(async move {
            let items = crate::rt::run(async move { net::send::items_from_paths(&paths) }).await;
            if items.is_empty() {
                w.toast(t("Nothing to send there"));
            }
            w.add_items(items);
        });
    }

    pub fn clear_selection(&self) {
        self.0.selection.borrow_mut().clear();
        self.changed(Changed::Selection);
    }

    /// Sends the selection to `devices` and shows the progress.
    pub fn send_to(&self, devices: Vec<Device>) {
        let items = self.0.selection.borrow().clone();
        if items.is_empty() {
            self.toast(t("Pick something to send first"));
            return;
        }
        let mut last = None;
        for d in devices.iter() {
            last = Some(self.engine().send(d.clone(), items.clone()));
        }
        if devices.len() == 1 {
            if let Some(id) = last {
                self.push(&transfer::page(self, &id));
            }
        } else {
            self.toast(&f("Sending to {n} devices", &[("n", &devices.len())]));
        }
    }

    // ---------------------------------------------------------------- engine events

    pub fn handle(&self, ev: Event) {
        match ev {
            Event::Devices(d) => {
                self.0.devices.replace(d);
                self.changed(Changed::Devices);
            }
            Event::Server { running, error } => {
                self.0.server_running.set(running);
                self.0.server_error.replace(error);
                self.changed(Changed::Server);
            }
            Event::Multicast { ok } => {
                self.0.multicast_ok.set(ok);
                self.changed(Changed::Server);
            }
            Event::Scanning(on) => {
                self.0.scanning.set(on);
                self.changed(Changed::Scanning);
            }
            Event::Request(r) => self.incoming(r),
            Event::RequestGone(id) => {
                self.0.pending_requests.borrow_mut().retain(|r| r.session != id);
                self.0.app.withdraw_notification(&format!("request-{id}"));
                request::gone(self, &id);
            }
            Event::Message { sender, text } => {
                self.changed(Changed::History);
                if self.visible() && !self.locked() {
                    request::message_page(self, &sender, &text);
                    let w = self.clone();
                    glib::spawn_future_local(async move {
                        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                        if gio::spawn_blocking(crate::data::history::waiting).await.unwrap_or(false) && !SAID.swap(true, std::sync::atomic::Ordering::SeqCst) {
                            w.toast(t("Saved as soon as this phone's keyring answers. Leave SendCtrl open until then."));
                        }
                    });
                }
                if !self.0.win.is_active() {
                    let n = gio::Notification::new(&f("Message from {name}", &[("name", &sender.alias)]));
                    n.set_body(Some(&text.chars().take(300).collect::<String>()));
                    n.set_default_action("app.show-history");
                    n.add_button(t("Copy"), &format!("app.copy-text::{}", glib::base64_encode(text.as_bytes())));
                    self.0.app.send_notification(Some(&format!("message-{}", glib::monotonic_time())), &n);
                }
            }
            Event::Transfer(tr) => self.transfer_update(tr),
            Event::PinNeeded { peer, wrong, reply, .. } => crate::ui::send::ask_pin(self, &peer, wrong, reply),
            Event::WebRequest(r) => crate::ui::webshare::request(self, &r),
            Event::WebShare => self.changed(Changed::WebShare),
        }
    }

    /// "Visible only while Receive is open": tells the engine whether the Receive tab is on screen
    /// (this window in front with that tab chosen; pages opened from it count). While something is being
    /// received or a request waits for an answer it counts as open, so leaving the tab never cuts
    /// a transfer off; it is looked at again when that ends.
    pub fn sync_receive_open(&self) {
        crate::data::prefs::ask_pin_again();
        let p = crate::data::prefs::load();
        let showing = self.0.win.is_active() && self.0.win.is_visible() && home::on_receive_tab();
        let busy = self.0.transfers.borrow().values().any(|t| t.incoming && !t.state.ended()) || !self.0.pending_requests.borrow().is_empty();
        let open = showing || (busy && crate::data::prefs::receive_open());
        if crate::data::prefs::set_receive_open(open) && p.visible_only_open {
            crate::data::prefs::apply(&self.engine(), &p);
        }
    }

    fn transfer_update(&self, tr: Transfer) {
        let id = tr.id.clone();
        let ended = tr.state.ended();
        let was_ended = self.0.transfers.borrow().get(&id).is_some_and(|o| o.state.ended());
        self.0.transfers.borrow_mut().insert(id.clone(), tr.clone());
        if ended && !was_ended && tr.incoming {
            let me = self.clone();
            glib::idle_add_local_once(move || me.sync_receive_open());
        }
        self.changed(Changed::Transfer(id.clone()));
        if !tr.incoming || was_ended {
            if ended && !was_ended && !tr.incoming && !self.0.win.is_active() {
                self.notify_sent(&tr);
            }
            return;
        }
        // Incoming: a quick-saved transfer starts without a request page, so show its progress.
        if tr.state == TransferState::Running && self.visible() && !self.locked() && !transfer::showing(self, &id) && !request::showing(self, &id) {
            self.push(&transfer::page(self, &id));
        }
        if ended {
            self.changed(Changed::History);
            self.0.app.withdraw_notification(&format!("request-{id}"));
            if !self.0.win.is_active() || !self.visible() {
                let done = tr.files.iter().filter(|f| f.state == net::FileState::Done).count();
                let title = match tr.state {
                    TransferState::Finished if done == 1 => f("Received a file from {name}", &[("name", &tr.peer.alias)]),
                    TransferState::Finished => f("Received {n} files from {name}", &[("n", &done), ("name", &tr.peer.alias)]),
                    TransferState::CancelledByPeer => f("{name} cancelled the transfer", &[("name", &tr.peer.alias)]),
                    _ => f("Receiving from {name} failed", &[("name", &tr.peer.alias)]),
                };
                let n = gio::Notification::new(&title);
                if let Some(first) = tr.files.iter().find(|f| f.state == net::FileState::Done) {
                    n.set_body(Some(&first.name));
                }
                n.set_default_action("app.show-history");
                self.0.app.send_notification(Some(&format!("received-{id}")), &n);
            }
        }
    }

    fn notify_sent(&self, tr: &Transfer) {
        let title = match tr.state {
            TransferState::Finished => f("Sent to {name}", &[("name", &tr.peer.alias)]),
            TransferState::Declined => f("{name} declined", &[("name", &tr.peer.alias)]),
            _ => f("Sending to {name} failed", &[("name", &tr.peer.alias)]),
        };
        let n = gio::Notification::new(&title);
        self.0.app.send_notification(Some(&format!("sent-{}", tr.id)), &n);
    }

    fn incoming(&self, r: net::Request) {
        let id = r.session.clone();
        if crate::test_mode() {
            eprintln!("SENDCTRL-TEST request {id}");
        }
        let total: u64 = r.files.iter().map(|f| f.size).sum();
        if self.visible() && !self.locked() {
            request::page(self, &r);
            if self.0.win.is_active() {
                return;
            }
        } else {
            self.0.pending_requests.borrow_mut().push(r.clone());
        }
        let n = gio::Notification::new(&if r.files.len() == 1 { f("{name} wants to send you a file", &[("name", &r.sender.alias)]) } else { f("{name} wants to send you {n} files", &[("name", &r.sender.alias), ("n", &r.files.len())]) });
        let names: Vec<String> = r.files.iter().take(3).map(|f| f.file_name.clone()).collect();
        n.set_body(Some(&format!("{} · {}", names.join(", "), crate::ui::widgets::bytes(total))));
        n.set_priority(gio::NotificationPriority::High);
        n.set_default_action_and_target_value("app.show-request", Some(&id.to_variant()));
        n.add_button_with_target_value(t("Decline"), "app.decline", Some(&id.to_variant()));
        n.add_button_with_target_value(t("Accept"), "app.accept", Some(&id.to_variant()));
        self.0.app.send_notification(Some(&format!("request-{id}")), &n);
    }

    /// Requests that came while hidden or locked, shown once the window is back and unlocked.
    pub fn show_pending(&self) {
        if self.locked() {
            return;
        }
        let list = self.0.pending_requests.take();
        for r in list {
            request::page(self, &r);
        }
    }

    /// Accept from a notification: everything, into the usual folder (the page offers choices).
    pub fn accept(&self, session: &str) {
        let waiting = self.0.pending_requests.borrow().iter().find(|r| r.session == session).cloned();
        self.0.pending_requests.borrow_mut().retain(|r| r.session != session);
        self.0.app.withdraw_notification(&format!("request-{session}"));
        match waiting {
            Some(r) => self.engine().decide(session, net::Decision { accept: r.files.iter().map(|f| f.id.clone()).collect(), destination: None }),
            None => request::answer(self, session, true),
        }
    }

    pub fn decline(&self, session: &str) {
        let waiting = self.0.pending_requests.borrow().iter().any(|r| r.session == session);
        self.0.pending_requests.borrow_mut().retain(|r| r.session != session);
        self.0.app.withdraw_notification(&format!("request-{session}"));
        if waiting {
            self.engine().decide(session, net::Decision { accept: HashSet::new(), destination: None });
        } else {
            request::answer(self, session, false);
        }
    }

    pub fn transfer(&self, id: &str) -> Option<Transfer> {
        self.0.transfers.borrow().get(id).cloned()
    }

    /// Favourites changed: tell the engine (quick save from favourites) and the screens.
    pub fn favorites_changed(&self) {
        let p = crate::data::prefs::load();
        crate::data::prefs::apply(&self.engine(), &p);
        self.changed(Changed::Favorites);
    }

    pub fn is_favorite(&self, fp: &str) -> bool {
        crate::data::prefs::load().favorites.iter().any(|f| f.fingerprint == fp)
    }

    pub fn toggle_favorite(&self, d: &Device) {
        let fp = d.fingerprint.clone();
        let fav = crate::data::prefs::Favorite { fingerprint: fp.clone(), alias: d.alias.clone(), ip: d.ip.clone(), port: d.port, https: d.https, kind: d.kind.as_str().into() };
        let added = Cell::new(false);
        let (_, ok) = crate::data::prefs::change(|p| {
            if p.favorites.iter().any(|f| f.fingerprint == fp) {
                p.favorites.retain(|f| f.fingerprint != fp);
            } else {
                p.favorites.push(fav);
                added.set(true);
            }
        });
        if ok {
            self.toast(if added.get() { t("Added to favourites") } else { t("Removed from favourites") });
        }
        self.favorites_changed();
    }
}

/// Says once what of the app's own files couldn't be read.
pub fn tell_unreadable(win: &impl IsA<gtk::Widget>) {
    // Behind the app lock the note stays where it is: unlocking calls this again.
    if win.as_ref().downcast_ref::<adw::ApplicationWindow>().is_some_and(crate::ui::cover::shown) {
        return;
    }
    crate::ui::unreadable::tell(win, &[
        (crate::data::prefs::dir().join("settings.json"), t("Settings: some are back to what they were at the start, and this phone is only visible while Receive is open. Check them, also your favourites and the receive PIN.")),
        (crate::data::prefs::data_dir().join("history.json"), t("The receive history: entries may be missing. The files you received are still where they were saved.")),
        (crate::data::lock::lost_file(), t("App lock: what it saved was damaged, so the lock is off now. Set a PIN again.")),
    ]);
}
