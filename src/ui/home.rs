// SPDX-License-Identifier: GPL-3.0-only
//! Receive, Send and Settings on the floating tab bar (as in the official LocalSend apps), in the
//! Ctrl Tonal look: the "SendCtrl" wordmark at the top, the pill tab bar at the bottom.

use std::cell::RefCell;

use adw::prelude::*;

use crate::i18n::t;
use crate::ui::window::Window;

thread_local! {
    static STACK: RefCell<Option<adw::ViewStack>> = const { RefCell::new(None) };
}

/// The floating tab bar (CtrlBottomBar, the FilesCtrl implementation): a pill only as wide as its
/// tabs, centred, in the see-through bar tone; the selected tab a soft accent pill with its icon and
/// name, the others just their icon.
fn tab_bar(stack: &adw::ViewStack, tabs: &[(&'static str, &'static str, &'static str)]) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    bar.add_css_class("ctrl-tabbar");
    bar.set_halign(gtk::Align::Center);
    bar.set_valign(gtk::Align::End);
    let mut parts: Vec<(&'static str, gtk::Button, gtk::Image, gtk::Label)> = vec![];
    for (name, title, icon_name) in tabs {
        let img = gtk::Image::from_icon_name(icon_name);
        // Shortens (…) before the floating bar gets wider than the screen (large text, long translations).
        let label = gtk::Label::builder().label(*title).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["ctrl-tab-label"]).build();
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        inner.set_halign(gtk::Align::Center);
        inner.append(&img);
        inner.append(&label);
        let b = gtk::Button::builder().child(&inner).css_classes(["ctrl-tab"]).tooltip_text(*title).build();
        b.update_property(&[gtk::accessible::Property::Label(title)]);
        let (st, n) = (stack.clone(), *name);
        b.connect_clicked(move |_| {
            if st.visible_child_name().as_deref() != Some(n) {
                crate::app::haptic(crate::haptic::TOUCH);
            } else if let Some(page) = st.visible_child() {
                // The tab you are on: back to the top of its list.
                to_top(&page);
            }
            st.set_visible_child_name(n);
        });
        bar.append(&b);
        super::widgets::tab_fits(&bar, &label);
        parts.push((name, b, img, label));
    }
    let update = move |st: &adw::ViewStack| {
        let cur = st.visible_child_name();
        for (name, b, img, label) in &parts {
            let sel = cur.as_deref() == Some(*name);
            if sel {
                b.add_css_class("selected");
            } else {
                b.remove_css_class("selected");
            }
            img.set_pixel_size(if sel { 18 } else { 20 });
            label.set_visible(sel);
            b.set_has_tooltip(!sel);
        }
    };
    update(stack);
    stack.connect_visible_child_name_notify(update);
    bar
}

/// The name of the tab that shows.
pub fn tab_name() -> Option<gtk::glib::GString> {
    STACK.with(|s| s.borrow().as_ref().and_then(|st| st.visible_child_name()))
}

pub fn select_tab(name: &str) {
    STACK.with(|s| {
        if let Some(st) = s.borrow().as_ref() {
            st.set_visible_child_name(name);
        }
    });
}

/// A main tab: the wordmark on the left, `actions` on the right, then the content.
fn tab(content: &impl IsA<gtk::Widget>, actions: &[&gtk::Widget]) -> adw::ToolbarView {
    let hb = adw::HeaderBar::builder().show_title(false).css_classes(["send-top"]).build();
    hb.pack_start(&gtk::Label::builder().label("SendCtrl").css_classes(["wordmark"]).build());
    for a in actions.iter().rev() {
        hb.pack_end(*a);
    }
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&hb);
    tv.set_content(Some(content));
    tv
}

pub fn page(win: &Window) -> adw::NavigationPage {
    // (Each tab as high as it needs to be, not as the highest of them: with the keyboard open there is little height.)
    let stack = adw::ViewStack::builder().vhomogeneous(false).build();
    let history = crate::ui::widgets::square("document-open-recent-symbolic", t("History"));
    {
        let w = win.clone();
        history.connect_clicked(move |_| w.push(&crate::ui::history::page(&w)));
    }
    let favs = crate::ui::widgets::square("emblem-favorite-symbolic", t("Favourites"));
    {
        let w = win.clone();
        favs.connect_clicked(move |_| w.push(&crate::ui::favorites::page(&w)));
    }
    stack.add_titled(&tab(&crate::ui::receive::view(win), &[history.upcast_ref()]), Some("receive"), t("Receive"));
    stack.add_titled(&tab(&crate::ui::send::view(win), &[favs.upcast_ref()]), Some("send"), t("Send"));
    stack.add_titled(&tab(&crate::ui::settings::view(win), &[]), Some("settings"), t("Settings"));
    let bar = tab_bar(&stack, &[("receive", t("Receive"), "folder-download-symbolic"), ("send", t("Send"), "document-send-symbolic"), ("settings", t("Settings"), "emblem-system-symbolic")]);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&stack));
    // It floats over the page with the page blurred behind it (blurbar.rs): Island.kt's islandBar blurs
    // 44 dp under its 42% bar tone, and so does this (blurbar's default radius, blurred downscaled).
    let bar_blur = crate::ui::blurbar::BlurBar::new(&bar, &stack, 999.0, false);
    bar_blur.set_halign(gtk::Align::Center);
    bar_blur.set_valign(gtk::Align::End);
    overlay.add_overlay(&bar_blur);
    crate::ui::room::bar(win.widget(), &bar_blur);
    // SENDCTRL_TEST_FRAMES=12: after 12 s, scrolls the visible list for 4 s and prints the frame times.
    #[cfg(feature = "testhooks")]
    if crate::test_mode() {
        crate::ui::frametest::schedule(&stack, "SENDCTRL_TEST_FRAMES");
    }
    STACK.with(|s| s.replace(Some(stack.clone())));
    // "Visible only while Receive is open" follows the tab on screen.
    {
        let w = win.clone();
        stack.connect_visible_child_name_notify(move |_| w.sync_receive_open());
    }
    // For checking screens on a device: SENDCTRL_TAB=receive|send|settings.
    if let Ok(t) = crate::hook!("SENDCTRL_TAB") {
        stack.set_visible_child_name(&t);
    }
    adw::NavigationPage::builder().title("SendCtrl").tag("home").child(&overlay).build()
}

/// The Receive tab is the one showing.
pub fn on_receive_tab() -> bool {
    STACK.with(|s| s.borrow().as_ref().and_then(|st| st.visible_child_name()).is_some_and(|n| n == "receive"))
}

/// Scrolls the tab's main list back to its top (a tap on the tab that is already open): the first
/// scrolled list on screen under `page` that isn't at its top. Animated over a quarter of a second;
/// at once when animations are off or the way is long. At the top already: nothing happens.
fn to_top(page: &gtk::Widget) {
    use adw::prelude::*;
    let mut queue = std::collections::VecDeque::from([page.clone()]);
    while let Some(w) = queue.pop_front() {
        if !w.is_mapped() {
            continue;
        }
        if let Some(sc) = w.downcast_ref::<gtk::ScrolledWindow>() {
            let adj = sc.vadjustment();
            let from = adj.value();
            if from > adj.lower() {
                let animate = gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations()) && from - adj.lower() < 20.0 * adj.page_size().max(1.0);
                if animate {
                    let (a2, to) = (adj.clone(), adj.lower());
                    let target = adw::CallbackAnimationTarget::new(move |v| a2.set_value(v));
                    adw::TimedAnimation::builder().widget(sc).value_from(from).value_to(to).duration(250).easing(adw::Easing::EaseOutCubic).target(&target).build().play();
                } else {
                    adj.set_value(adj.lower());
                }
                return;
            }
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            c = x.next_sibling();
            queue.push_back(x);
        }
    }
}
