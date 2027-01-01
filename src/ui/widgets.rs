// SPDX-License-Identifier: GPL-3.0-only
//! The Ctrl building blocks (CtrlComponents.kt, SettingsKit.kt) as GTK widgets.

use adw::prelude::*;

use crate::i18n::t;

/// Mono, upper-case section label ("NEARBY DEVICES"), with optional widgets at the end.
pub fn section(text: &str, trailing: &[&gtk::Widget]) -> gtk::Box {
    let b = gtk::Box::builder().spacing(6).margin_start(16).margin_end(4).margin_top(18).margin_bottom(8).build();
    let l = gtk::Label::builder().label(text.to_uppercase()).xalign(0.0).hexpand(true).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["ctrl-label"]).build();
    b.append(&l);
    for w in trailing {
        b.append(*w);
    }
    b
}

/// A list inside a card (rows get the Ctrl dividers).
pub fn list() -> gtk::ListBox {
    gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build()
}

/// The 36dp rounded tile with an icon.
pub fn tile(icon: &str) -> gtk::Image {
    let i = gtk::Image::from_icon_name(icon);
    i.add_css_class("row-tile");
    i.set_valign(gtk::Align::Center);
    i
}

/// A row with a tile, title and subtitle.
pub fn row(icon: Option<&str>, title: &str, subtitle: Option<&str>) -> adw::ActionRow {
    let r = adw::ActionRow::builder().title(glib_escape(title)).build();
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        r.set_subtitle(&glib_escape(s));
    }
    if let Some(i) = icon {
        r.add_prefix(&tile(i));
    }
    r
}

pub fn glib_escape(s: &str) -> String {
    gtk::glib::markup_escape_text(s).to_string()
}

/// A 44dp rounded-square bar button.
pub fn square(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).css_classes(["square-button"]).valign(gtk::Align::Center).build()
}

/// A small flat icon button for section headers.
pub fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).css_classes(["flat", "circular"]).valign(gtk::Align::Center).build()
}

pub fn primary(label: &str) -> gtk::Button {
    // A long label (a device name, a translation) wraps instead of running past the screen.
    gtk::Button::builder().child(&gtk::Label::builder().label(label).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).build()).css_classes(["accent-button"]).build()
}

pub fn secondary(label: &str) -> gtk::Button {
    // A long label (a device name, a translation) wraps instead of running past the screen.
    gtk::Button::builder().child(&gtk::Label::builder().label(label).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).build()).css_classes(["outline-button"]).build()
}

/// A row of pill buttons, one of them chosen (Quick save, send mode).
pub fn segment(options: &[(&str, String)], selected: &str, on_pick: impl Fn(&str) + 'static) -> gtk::Box {
    let b = gtk::Box::builder().homogeneous(true).spacing(4).css_classes(["ctrl-segment"]).build();
    let on_pick = std::rc::Rc::new(on_pick);
    let mut first: Option<gtk::ToggleButton> = None;
    for (key, label) in options {
        // The label gets smaller, or shortens (…), rather than widen the row past the screen with large text.
        let l = gtk::Label::builder().label(label.as_str()).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let n = options.len() as i32;
        share_fits(&l, n, 48 + 4 * (n - 1) + 14 * n);
        let tb = gtk::ToggleButton::builder().child(&l).tooltip_text(label.as_str()).active(*key == selected).css_classes(["seg"]).build();
        if let Some(f) = &first {
            tb.set_group(Some(f));
        } else {
            first = Some(tb.clone());
        }
        let (k, on_pick) = (key.to_string(), on_pick.clone());
        tb.connect_toggled(move |tb| {
            if tb.is_active() {
                crate::app::haptic(crate::haptic::TOUCH);
                on_pick(&k);
            }
        });
        b.append(&tb);
    }
    b
}

/// Mono status text with its dot: accent while active.
pub fn status(text: &str, on: bool) -> gtk::Box {
    let b = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
    let l = gtk::Label::builder().label(text.to_uppercase()).css_classes(["ctrl-status"]).build();
    let d = gtk::Box::builder().css_classes(["ctrl-dot"]).valign(gtk::Align::Center).build();
    if on {
        l.add_css_class("on");
        d.add_css_class("on");
    }
    b.append(&l);
    b.append(&d);
    b
}

/// A scrolled, centred column for a page's content, with room under the floating bar.
pub fn page_column() -> (gtk::ScrolledWindow, gtk::Box) {
    let col = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_start(20).margin_end(20).margin_bottom(94).build();
    let clamp = adw::Clamp::builder().maximum_size(640).child(&col).build();
    let sw = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&clamp).build();
    (sw, col)
}

/// A sub screen's top bar (CtrlBackBar, as in FilesCtrl): a 44 square back button, then the title in
/// bold on the left with an optional mono subtitle under it, and actions on the right.
pub fn back_bar(title: &str, subtitle: Option<&str>, actions: &[&gtk::Widget]) -> (adw::HeaderBar, gtk::Label, gtk::Label) {
    let hb = adw::HeaderBar::builder().show_back_button(false).show_start_title_buttons(false).show_end_title_buttons(false).css_classes(["ctrl-backbar"]).build();
    hb.set_title_widget(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
    let back = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text(t("Back")).css_classes(["square-button"]).valign(gtk::Align::Center).action_name("navigation.pop").build();
    hb.pack_start(&back);
    let tl = gtk::Label::builder().label(title).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).natural_wrap_mode(gtk::NaturalWrapMode::None).lines(if gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 98304) { 3 } else { 2 }).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["back-title"]).build();
    let sl = gtk::Label::builder().label(subtitle.unwrap_or("")).visible(subtitle.is_some_and(|s| !s.is_empty())).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["back-sub"]).build();
    let tb = gtk::Box::new(gtk::Orientation::Vertical, 0);
    tb.set_valign(gtk::Align::Center);
    tb.append(&tl);
    tb.append(&sl);
    hb.pack_start(&super::title_slot::Slot::around(&tb));
    for a in actions.iter().rev() {
        hb.pack_end(*a);
    }
    (hb, tl, sl)
}

/// A sub screen: the back bar over `content`.
pub fn sub_page(title: &str, tag: &str, content: &impl IsA<gtk::Widget>, actions: &[&gtk::Widget]) -> adw::NavigationPage {
    sub_page_with(title, None, tag, content, actions).0
}

pub fn sub_page_with(title: &str, subtitle: Option<&str>, tag: &str, content: &impl IsA<gtk::Widget>, actions: &[&gtk::Widget]) -> (adw::NavigationPage, gtk::Label, gtk::Label) {
    let (hb, tl, sub) = back_bar(title, subtitle, actions);
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&hb);
    tv.set_content(Some(content));
    let page = adw::NavigationPage::builder().title(title).child(&tv).build();
    // Only the tags something looks up: a tag stays taken while its page closes, so reopening a
    // tagged page quickly would be refused.
    if tag == "webshare" || tag.starts_with("request-") || tag.starts_with("transfer-") {
        page.set_tag(Some(tag));
    }
    (page, tl, sub)
}

/// Asks before doing something that can't be undone.
pub fn confirm(parent: &impl IsA<gtk::Widget>, title: &str, body: Option<&str>, action: &str, destructive: bool, then: impl Fn() + 'static) {
    let d = adw::AlertDialog::new(Some(title), body);
    d.add_responses(&[("cancel", t("Cancel")), ("ok", action)]);
    d.set_response_appearance("ok", if destructive { adw::ResponseAppearance::Destructive } else { adw::ResponseAppearance::Suggested });
    d.set_default_response(Some("cancel"));
    d.connect_response(None, move |_, r| {
        if r == "ok" {
            then();
        }
    });
    d.connect_map(|d| whole_buttons(d.upcast_ref()));
    d.present(Some(parent));
}

/// The buttons of a question show their whole text, on two lines when it's long in large text.
pub fn whole_buttons(w: &gtk::Widget) {
    if let Some(l) = w.downcast_ref::<gtk::Button>().and_then(|b| b.child()).and_downcast::<gtk::Label>() {
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        l.set_wrap(true);
        l.set_justify(gtk::Justification::Center);
        // (The dialog counts with one line: the room for a second one is asked for when its width is known.)
        l.add_tick_callback(|l, _| {
            if l.width() == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            l.set_height_request(-1); // (what was asked for a longer text)
            l.set_height_request(l.measure(gtk::Orientation::Vertical, l.width()).1);
            gtk::glib::ControlFlow::Break
        });
        return;
    }
    let mut c = w.first_child();
    while let Some(ch) = c {
        whole_buttons(&ch);
        c = ch.next_sibling();
    }
}

pub fn bytes(n: u64) -> String {
    // GLib follows the C library here, which has no comma for our languages on the phone.
    let s = gtk::glib::format_size(n).to_string();
    match crate::i18n::language() {
        "fr" => s.replace('.', ",").replace("bytes", "octets"),
        "nl" => s.replace('.', ","),
        "de" => s.replace('.', ",").replace("bytes", "Bytes"),
        _ => s,
    }
}

/// "12 Dec, 14:03" or "14:03" today.
pub fn when(unix: i64) -> String {
    let Ok(d) = gtk::glib::DateTime::from_unix_local(unix) else { return String::new() };
    let now = gtk::glib::DateTime::now_local().ok();
    let same_day = now.as_ref().is_some_and(|n| n.ymd() == d.ymd());
    crate::i18n::format_date(&d, if same_day { "%H:%M" } else { "%e %b, %H:%M" }).trim().to_string()
}

/// An icon for a MIME type.
pub fn mime_icon(mime: &str) -> &'static str {
    match mime.split('/').next().unwrap_or("") {
        "image" => "image-x-generic-symbolic",
        "video" => "video-x-generic-symbolic",
        "audio" => "audio-x-generic-symbolic",
        "text" => "text-x-generic-symbolic",
        _ if mime.contains("zip") || mime.contains("tar") || mime.contains("compressed") => "package-x-generic-symbolic",
        _ if mime.contains("pdf") || mime.contains("document") => "x-office-document-symbolic",
        _ => "text-x-generic-symbolic",
    }
}

/// The first http(s) link in a text.
pub fn first_link(text: &str) -> Option<String> {
    text.split_whitespace().find(|w| w.starts_with("http://") || w.starts_with("https://")).map(|w| w.trim_end_matches(['.', ',', ')', ';']).to_string())
}

/// A settings group (SettingsKit.Group): mono upper-case label, the rows in a 28px card, a footer.
pub fn group(title: Option<&str>, footer: Option<&str>) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    if let Some(t) = title {
        g.set_title(&glib_escape(&t.to_uppercase()));
    }
    g.add_css_class("ctrl-group");
    if let Some(f) = footer {
        g.set_description(Some(&glib_escape(f)));
    }
    g
}

/// A switch row with its tile; ticks like the system switches.
pub fn switch_row(title: &str, subtitle: Option<&str>, icon: Option<&str>, active: bool, on: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let r = adw::SwitchRow::builder().title(glib_escape(title)).active(active).build();
    if let Some(s) = subtitle {
        r.set_subtitle(&glib_escape(s));
    }
    if let Some(i) = icon {
        r.add_prefix(&tile(i));
    }
    r.connect_active_notify(move |r| {
        crate::app::haptic(if r.is_active() { crate::haptic::ON } else { crate::haptic::OFF });
        // A tap on a switch doesn't move the focus: a page opened from here would come back scrolled to where it was.
        if r.is_mapped() {
            r.grab_focus();
        }
        on(r.is_active());
    });
    r
}

/// `end` at the end of row `r`; with large text below its words: beside it these had room for a few letters only.
fn add_end(r: &adw::ActionRow, end: &impl IsA<gtk::Widget>) {
    let large = gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 98304 * 14 / 10);
    let mut c = r.child().filter(|_| large).and_then(|b| b.first_child());
    while let Some(x) = c {
        c = x.next_sibling();
        if let Some(words) = x.downcast_ref::<gtk::Box>().filter(|x| x.has_css_class("title")) {
            end.set_halign(gtk::Align::Start);
            end.set_margin_top(4);
            words.append(end);
            return;
        }
    }
    r.add_suffix(end);
}

/// A row that shows the current value; tapping it opens a list to pick another (GroupChoice).
pub fn choice_row(parent: &impl IsA<gtk::Widget>, title: &str, icon: Option<&str>, options: Vec<(String, String)>, selected: &str, on: impl Fn(&str) + 'static) -> adw::ActionRow {
    let r = row(icon, title, None);
    let value = gtk::Label::builder().css_classes(["ctrl-meta"]).wrap(true).justify(gtk::Justification::Right).xalign(1.0).max_width_chars(14).build();
    let cur = options.iter().find(|o| o.0 == selected).map(|o| o.1.clone()).unwrap_or_default();
    value.set_label(&cur);
    add_end(&r, &value);
    r.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    r.set_activatable(true);
    let on = std::rc::Rc::new(on);
    let parent = parent.clone().upcast::<gtk::Widget>();
    let title = title.to_string();
    let selected = std::rc::Rc::new(std::cell::RefCell::new(selected.to_string()));
    r.connect_activated(move |_| {
        let d = adw::AlertDialog::new(Some(&title), None);
        let lb = list();
        let mut group: Option<gtk::CheckButton> = None;
        for (k, label) in &options {
            let cb = gtk::CheckButton::builder().active(*k == *selected.borrow()).build();
            if let Some(g) = &group {
                cb.set_group(Some(g));
            } else {
                group = Some(cb.clone());
            }
            let row = adw::ActionRow::builder().title(glib_escape(label)).build();
            crate::ui::widgets::activates(&row, &cb);
            row.add_prefix(&cb);
            let (k, on, value, label, d2, sel) = (k.clone(), on.clone(), value.clone(), label.clone(), d.clone(), selected.clone());
            cb.connect_toggled(move |cb| {
                if cb.is_active() {
                    value.set_label(&label);
                    sel.replace(k.clone());
                    on(&k);
                    d2.close();
                }
            });
            lb.append(&row);
        }
        d.set_extra_child(Some(&lb));
        d.add_response("close", t("Close"));
        d.present(Some(&parent));
    });
    r
}

/// An entry row that saves when you press Enter or leave it.
pub fn entry_row(title: &str, value: &str, on: impl Fn(&str) + 'static) -> adw::EntryRow {
    let r = adw::EntryRow::builder().title(glib_escape(title)).text(value).show_apply_button(true).build();
    crate::ui::hint::fits(&r);
    r.connect_apply(move |r| on(r.text().as_str()));
    r
}

/// Makes `row` toggle `w` when tapped, like AdwActionRow's activatable-widget, without the handler
/// ids libadwaita keeps on `w` (they'd be gone once a closed screen is released: GLib criticals).
pub fn activates(row: &adw::ActionRow, w: &impl IsA<gtk::Widget>) {
    row.set_activatable(true);
    let w = w.downgrade();
    row.connect_activated(move |_| {
        if let Some(w) = w.upgrade() {
            w.activate();
        }
    });
}

/// A long button name takes a second line instead of making its page wider than the screen (large text).
pub fn wrap_name(b: &impl IsA<gtk::Button>) {
    if let Some(l) = b.child().and_downcast::<gtk::Label>() {
        l.set_wrap(true);
        l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        l.set_justify(gtk::Justification::Center);
    }
}

/// Long words on a button go on a second line when it would be wider than the screen (large text).
pub fn wraps(content: adw::ButtonContent) -> adw::ButtonContent {
    fn go(w: &gtk::Widget) {
        if let Some(l) = w.downcast_ref::<gtk::Label>() {
            l.set_wrap(true);
            l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            // (Otherwise a tall button asks for two lines although one would fit.)
            l.set_natural_wrap_mode(gtk::NaturalWrapMode::None);
            l.set_justify(gtk::Justification::Center);
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            go(&x);
            c = x.next_sibling();
        }
    }
    go(content.upcast_ref());
    content
}

/// A page's big title gets smaller when a long word is wider than the screen (large text). [outer]: the
/// margins around it, left and right together.
pub fn fit_title(title: &gtk::Label, outer: i32) {
    // (The page isn't made wider by it before it is shown.)
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    // (Again when the phone is turned: what fits on its side is too wide upright.)
    crate::ui::fit::when_sized(title, move |l, width| {
        let room = width - outer;
        l.set_attributes(None);
        let whole = l.measure(gtk::Orientation::Horizontal, -1).1;
        if whole > room && room > 0 {
            let small = gtk::pango::AttrList::new();
            small.insert(gtk::pango::AttrFloat::new_scale(room as f64 / whole as f64 * 0.97));
            l.set_attributes(Some(&small));
        }
    });
}

/// A text view knows how tall its text is only once it has its width, and what it stands in doesn't ask again: after the
/// screen was turned, the last lines of a text were gone or had a gap below them. So it asks when its width changes.
pub fn follows_width(view: &gtk::TextView) {
    use gtk::prelude::*;
    let Some(a) = view.hadjustment() else { return };
    let (width, view) = (std::cell::Cell::new(0.0), view.downgrade());
    a.connect_page_size_notify(move |a| {
        let before = width.replace(a.page_size());
        if let (Some(v), true) = (view.upgrade(), before != a.page_size()) {
            // (After this layout.)
            v.add_tick_callback(|v, _| {
                v.queue_resize();
                gtk::glib::ControlFlow::Break
            });
        }
    });
}

/// Smaller letters when the widest word of `l` is wider than `room`.
pub fn word_fits(l: &gtk::Label, room: i32) {
    word_fits_to(l, room, 0.65);
}

/// The word on one of `n` equally wide buttons beside each other: smaller letters (at 200 % never smaller than normal ones)
/// before anything of it is cut off. `outer`: what of the window's width isn't theirs, their own padding too.
pub fn share_fits(l: &gtk::Label, n: i32, outer: i32) {
    crate::ui::fit::when_sized(l, move |l, width| {
        let ellipsis = l.ellipsize();
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        word_fits_to(l, (width.min(680) - outer) / n, 0.5);
        l.set_ellipsize(ellipsis);
    });
}

fn word_fits_to(l: &gtk::Label, room: i32, least: f64) {
    l.set_attributes(None);
    l.set_wrap_mode(gtk::pango::WrapMode::Word);
    let mut scale = 1.0;
    for _ in 0..3 {
        let word = l.measure(gtk::Orientation::Horizontal, -1).0;
        if word <= room || room <= 0 {
            break;
        }
        scale = f64::max(scale * room as f64 / word as f64 * 0.98, least);
        let small = gtk::pango::AttrList::new();
        small.insert(gtk::pango::AttrFloat::new_scale(scale));
        l.set_attributes(Some(&small));
    }
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
}

/// The name in the tab bar's pill: smaller letters when the bar, with the icons beside it, would be wider than the window.
pub fn tab_fits(bar: &gtk::Box, name: &gtk::Label) {
    let bar = bar.downgrade();
    crate::ui::fit::when_sized(name, move |l, width| {
        let Some(bar) = bar.upgrade() else { return };
        l.set_attributes(None);
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        let wide = |w: &gtk::Widget| w.measure(gtk::Orientation::Horizontal, -1).0;
        word_fits(l, width - 52 - (wide(bar.upcast_ref()) - wide(l.upcast_ref())));
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    });
}

/// The name of a field for a screen reader, where the field shows it as a hint only.
pub fn said_as(e: &impl IsA<gtk::Editable>, name: &str) {
    let e: &gtk::Editable = e.as_ref();
    // (An entry has the focus itself; in an entry row it is the text in it, named by a label that may be empty.)
    e.update_property(&[gtk::accessible::Property::Label(name)]);
    if let Some(typed) = e.delegate().and_downcast::<gtk::Text>() {
        typed.reset_relation(gtk::AccessibleRelation::LabelledBy);
        typed.update_property(&[gtk::accessible::Property::Label(name)]);
    }
}
