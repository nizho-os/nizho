//! A list that fills the page, with a panel on the right that is there only after a
//! click. The rules for when it opens and closes come first; they need no screen.
//! Under 900 px of window width the panel is the page, with a back arrow.

use crate::parts;
use gtk4::prelude::*;
use gtk4::{accessible::Property, glib, pango, Orientation};
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What a row stands for, which decides what a click on it does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Connected,
    /// Saved and in range: a click connects it.
    Saved,
    /// Needs something typed before it can be joined.
    Protected,
    Open,
    /// Saved and not in range.
    Away,
    Cable,
    /// Joining a network by its name.
    Other,
}

#[derive(Debug, PartialEq)]
pub enum Click {
    Open,
    Close,
    Connect,
    Nothing,
}

/// A click or Enter on a row. `open` is the row the panel is about, `connecting`
/// the row an attempt is running for.
pub fn click(open: Option<&str>, connecting: Option<&str>, key: &str, kind: Kind) -> Click {
    if open == Some(key) {
        return Click::Close;
    }
    if let Some(connecting) = connecting {
        // No other row reacts. Its own password can be looked at again.
        let typed = matches!(kind, Kind::Protected | Kind::Other | Kind::Open);
        return if connecting == key && typed { Click::Open } else { Click::Nothing };
    }
    if kind == Kind::Saved {
        Click::Connect
    } else {
        Click::Open
    }
}

/// The info button of a row.
pub fn info(open: Option<&str>, connecting: Option<&str>, key: &str) -> Click {
    match (open == Some(key), connecting) {
        (true, _) => Click::Close,
        (false, Some(_)) => Click::Nothing,
        (false, None) => Click::Open,
    }
}

/// How an attempt to connect ended, as far as the panel cares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    Joined,
    SignIn,
    /// The password was turned down.
    PasswordWanted,
    Failed,
}

/// The row the panel is about after an attempt for `row`; `network` is the key the
/// network has once it is joined.
pub fn after(open: Option<&str>, row: &str, network: &str, end: End) -> Option<String> {
    let open = open.map(str::to_string);
    match end {
        End::Joined => open.filter(|o| o != row && o != network),
        End::SignIn => open.map(|o| if o == row { network.to_string() } else { o }),
        End::PasswordWanted => Some(row.to_string()),
        End::Failed => open,
    }
}

/// What the page as a whole is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Reading,
    Unreadable,
    NoAdapter,
    Off,
    NoneFound,
    Networks,
}

/// The panel closes when the page turns into a message. Nothing about the page opens it.
pub fn page_changed(open: Option<String>, before: Page, now: Page) -> Option<String> {
    open.filter(|_| before == now || now == Page::Networks)
}

/// The panel's width beside the list, from the width of the page. The page is the
/// window less the 220 px sidebar: 440 above 1600, 400 from 1200, else 360.
pub fn width(page: i32) -> i32 {
    match page {
        1381.. => 440,
        980..=1380 => 400,
        _ => 360,
    }
}

const CSS: &str = "
.wl-panel { background: @bg_raised; border-left: 1px solid @border_ui; border-top: 1px solid @border_ui; }
.wl-page .wl-panel.folded { background: @bg_base; border-left: none; }
.wl-sub { font-size: 12px; color: @text_lo; }
.wl-panel .caption { font-size: 12px; color: @text_lo; }
.wl-panel button.b.ink:disabled { opacity: 0.45; }
.wl-danger { font-size: 13px; font-weight: 500; color: @danger; }
.wl-single list.boxed-list { background: transparent; box-shadow: none; }
.wl-single row.entry { min-height: 54px; border-radius: 9px; background: @bg_base; box-shadow: inset 0 0 0 1px @border_emph; outline: none; }
.wl-title:focus-visible { outline: 2px solid @accent_color; outline-offset: 2px; border-radius: 4px; }
.wl-single row.entry.focused, .wl-single row.entry:focus-within { box-shadow: inset 0 0 0 2px @accent; }
.wl-single row.entry:disabled { box-shadow: inset 0 0 0 1px @border_emph; }
.wl-single.refused row.entry { box-shadow: inset 0 0 0 2px @danger; }
.wl-single row.entry .edit-icon { opacity: 0; }
";

struct Inner {
    page: adw::ToolbarView,
    view: adw::OverlaySplitView,
    strip: adw::HeaderBar,
    title: gtk4::Box,
    back: gtk4::Button,
    switch: gtk4::Switch,
    again: gtk4::Button,
    panel: gtk4::Box,
    name: gtk4::Label,
    /// What the keyboard rests on: a label takes it only when its text can be selected.
    held: gtk4::Box,
    sub: gtk4::Label,
    close: gtk4::Button,
    body: gtk4::Box,
    closed: RefCell<Option<Box<dyn Fn()>>>,
    narrow: RefCell<Option<Box<dyn Fn(bool)>>>,
    open: Cell<bool>,
}

#[derive(Clone)]
pub struct OnDemand {
    inner: Rc<Inner>,
}

impl OnDemand {
    /// `list` fills the page under a strip with the title, the main switch and `again`.
    pub fn new(title: &str, switch: &gtk4::Switch, again: &gtk4::Button, list: &impl IsA<gtk4::Widget>) -> OnDemand {
        install_css();
        let heading = parts::list_title(title, Some(switch));
        heading.set_margin_start(18);
        heading.set_height_request(68);
        let back = parts::icon_button("caret-left", &format!("Back to {title}"));
        back.set_visible(false);
        if let Some(arrow) = back.child() {
            // As strong as the window's own back arrow, which it stands in for.
            arrow.add_css_class("ic-hi");
            arrow.remove_css_class("ic");
        }
        heading.prepend(&back);
        let strip = adw::HeaderBar::new();
        strip.add_css_class("flat");
        strip.add_css_class("tall");
        strip.set_show_title(false);
        strip.pack_start(&heading);
        again.set_margin_end(16);
        strip.pack_end(again);

        let name = gtk4::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .lines(2)
            .ellipsize(pango::EllipsizeMode::End)
            .hexpand(true)
            .valign(gtk4::Align::Start)
            .accessible_role(gtk4::AccessibleRole::Heading)
            .build();
        name.add_css_class("t-name");
        let sub = gtk4::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::End).build();
        sub.add_css_class("wl-sub");
        let words = gtk4::Box::new(Orientation::Vertical, 2);
        words.set_hexpand(true);
        words.set_margin_top(18);
        words.set_margin_start(24);
        let held = gtk4::Box::builder().orientation(Orientation::Vertical).accessible_role(gtk4::AccessibleRole::Group).build();
        held.add_css_class("wl-title");
        held.append(&name);
        words.append(&held);
        words.append(&sub);
        let close = parts::icon_button("x", "Close details");
        close.set_valign(gtk4::Align::Start);
        close.set_margin_top(19);
        close.set_margin_start(8);
        close.set_margin_end(17);
        let head = gtk4::Box::new(Orientation::Horizontal, 0);
        head.append(&words);
        head.append(&close);

        let body = gtk4::Box::new(Orientation::Vertical, 24);
        body.set_margin_top(22);
        body.set_margin_bottom(24);
        body.set_margin_start(24);
        body.set_margin_end(24);
        let scroll = gtk4::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).child(&body).build();
        let panel = gtk4::Box::builder().orientation(Orientation::Vertical).accessible_role(gtk4::AccessibleRole::Group).build();
        panel.add_css_class("wl-panel");
        panel.append(&head);
        panel.append(&scroll);

        let view = adw::OverlaySplitView::new();
        view.set_sidebar_position(gtk4::PackType::End);
        view.set_pin_sidebar(true);
        view.set_show_sidebar(false);
        view.set_enable_show_gesture(false);
        view.set_enable_hide_gesture(false);
        view.set_sidebar_width_unit(adw::LengthUnit::Px);
        view.set_content(Some(list));
        view.set_sidebar(Some(&panel));

        // The bin reports the page's size; its breakpoints only mark the thresholds.
        let bin = adw::BreakpointBin::new();
        bin.set_size_request(1, 1);
        bin.set_child(Some(&view));
        for condition in [
            "min-width: 600px",
            "min-width: 980px",
            "min-width: 1381px",
            "min-height: 901px",
            "min-height: 901px and min-width: 600px",
            "min-height: 901px and min-width: 980px",
            "min-height: 901px and min-width: 1381px",
        ] {
            bin.add_breakpoint(adw::Breakpoint::new(adw::BreakpointCondition::parse(condition).expect("condition")));
        }

        let page = adw::ToolbarView::new();
        page.add_top_bar(&strip);
        page.set_content(Some(&bin));
        page.set_hexpand(true);
        page.set_vexpand(true);
        page.add_css_class("b-page");
        page.add_css_class("wl-page");

        let demand = OnDemand {
            inner: Rc::new(Inner {
                page,
                view,
                strip,
                title: heading,
                back,
                switch: switch.clone(),
                again: again.clone(),
                panel,
                name,
                held,
                sub,
                close,
                body,
                closed: RefCell::new(None),
                narrow: RefCell::new(None),
                open: Cell::new(false),
            }),
        };

        // Weak: these widgets are owned by what would otherwise keep itself alive.
        for button in [&demand.inner.close, &demand.inner.back] {
            let weak = Rc::downgrade(&demand.inner);
            button.connect_clicked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    OnDemand { inner }.ask_close();
                }
            });
        }
        let weak = Rc::downgrade(&demand.inner);
        let resize = move || {
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(inner) = weak.upgrade() {
                    OnDemand { inner }.resize();
                }
            });
        };
        let on_size = resize.clone();
        bin.connect_current_breakpoint_notify(move |_| on_size());
        let on_fold = resize.clone();
        demand.inner.view.connect_collapsed_notify(move |_| on_fold());
        demand.inner.page.connect_map(move |_| resize());
        // libadwaita closes a panel that lies over the list on its own (Esc, a click beside it).
        let weak = Rc::downgrade(&demand.inner);
        demand.inner.view.connect_show_sidebar_notify(move |view| {
            if let Some(inner) = weak.upgrade() {
                if inner.open.get() && !view.shows_sidebar() {
                    OnDemand { inner }.ask_close();
                }
            }
        });
        // The name takes the keyboard when the details open; it is not a stop for Tab.
        let focus = gtk4::EventControllerFocus::new();
        let weak = demand.inner.held.downgrade();
        focus.connect_leave(move |_| {
            if let Some(name) = weak.upgrade() {
                name.set_focusable(false);
            }
        });
        demand.inner.held.add_controller(focus);
        let keys = gtk4::EventControllerKey::new();
        let weak = Rc::downgrade(&demand.inner);
        keys.connect_key_pressed(move |_, key, _, _| match weak.upgrade() {
            Some(inner) if key == gtk4::gdk::Key::Escape && inner.open.get() => {
                OnDemand { inner }.ask_close();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        demand.inner.page.add_controller(keys);
        demand.resize();
        demand
    }

    /// The whole page.
    pub fn widget(&self) -> &adw::ToolbarView {
        &self.inner.page
    }

    /// Folded with the window's sidebar, the panel is a page of its own.
    pub fn view(&self) -> &adw::OverlaySplitView {
        &self.inner.view
    }

    /// Called when the person asks to close the panel: its button, the back arrow or Esc.
    pub fn on_close(&self, call: impl Fn() + 'static) {
        self.inner.closed.replace(Some(Box::new(call)));
    }

    /// Called with whether the page is under 600 px wide.
    pub fn on_narrow(&self, call: impl Fn(bool) + 'static) {
        self.inner.narrow.replace(Some(Box::new(call)));
    }

    fn ask_close(&self) {
        if let Some(call) = self.inner.closed.borrow().as_ref() {
            call();
        }
    }

    fn resize(&self) {
        let inner = &self.inner;
        let (w, h) = (inner.page.width(), inner.page.height());
        if inner.view.is_collapsed() {
            inner.view.set_min_sidebar_width(0.0);
            inner.view.set_max_sidebar_width(100_000.0);
            inner.view.set_sidebar_width_fraction(1.0);
            inner.panel.add_css_class("folded");
        } else {
            let panel = f64::from(width(w));
            inner.view.set_max_sidebar_width(panel);
            inner.view.set_min_sidebar_width(panel);
            inner.panel.remove_css_class("folded");
        }
        if h > 900 {
            inner.page.add_css_class("tall");
        } else {
            inner.page.remove_css_class("tall");
        }
        if let Some(call) = inner.narrow.borrow().as_ref() {
            call(w > 0 && w < 600);
        }
        self.strip();
    }

    /// The strip over a panel that is the page: an arrow and the title, nothing else.
    fn strip(&self) {
        let inner = &self.inner;
        let page = inner.view.is_collapsed() && inner.open.get();
        inner.back.set_visible(page);
        inner.strip.set_show_back_button(!page);
        inner.switch.set_visible(!page);
        inner.again.set_opacity(if page { 0.0 } else { 1.0 });
        inner.again.set_can_target(!page);
        inner.again.set_can_focus(!page);
        inner.close.set_visible(!inner.view.is_collapsed());
        inner.title.set_margin_start(if inner.view.is_collapsed() { 6 } else { 18 });
    }

    pub fn show(&self, open: bool) {
        if self.inner.open.replace(open) != open {
            self.inner.view.set_show_sidebar(open);
            self.strip();
        }
    }

    /// Replaces the name and the line under it, leaving the controls below as they are.
    pub fn set_head(&self, name: &str, sub: &str) {
        let (name, sub) = (parts::clean(name), parts::clean(sub));
        if self.inner.name.text() != name {
            self.inner.name.set_text(&name);
            self.inner.name.set_tooltip_text(Some(&name));
            self.inner.held.update_property(&[Property::Label(&name)]);
            self.inner.panel.update_property(&[Property::Label(&name)]);
        }
        if self.inner.sub.text() != sub {
            self.inner.sub.set_text(&sub);
        }
    }

    pub fn set_body(&self, body: &[gtk4::Widget]) {
        while let Some(child) = self.inner.body.first_child() {
            self.inner.body.remove(&child);
        }
        for widget in body {
            self.inner.body.append(widget);
        }
    }

    /// The part of the page that holds the controls of the open row.
    pub fn panel(&self) -> &gtk4::Box {
        &self.inner.panel
    }

    pub fn focus_name(&self) {
        self.inner.held.set_focusable(true);
        self.inner.held.grab_focus();
    }
}

fn install_css() {
    let Some(display) = gtk4::gdk::Display::default() else { return };
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(&nizho_shell_common::theme::sizes_follow_font(CSS));
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_network_connects_at_the_click_and_everything_else_opens() {
        assert_eq!(click(None, None, "a", Kind::Saved), Click::Connect);
        for kind in [Kind::Connected, Kind::Protected, Kind::Open, Kind::Away, Kind::Cable, Kind::Other] {
            assert_eq!(click(None, None, "a", kind), Click::Open, "{kind:?}");
            assert_eq!(click(Some("b"), None, "a", kind), Click::Open, "{kind:?}");
        }
    }

    #[test]
    fn a_second_click_on_the_open_row_closes_it() {
        for kind in [Kind::Connected, Kind::Saved, Kind::Protected] {
            assert_eq!(click(Some("a"), None, "a", kind), Click::Close);
        }
        assert_eq!(info(Some("a"), None, "a"), Click::Close);
        assert_eq!(info(Some("b"), None, "a"), Click::Open);
    }

    #[test]
    fn while_connecting_no_other_row_reacts() {
        for kind in [Kind::Connected, Kind::Saved, Kind::Protected, Kind::Away] {
            assert_eq!(click(None, Some("a"), "b", kind), Click::Nothing);
        }
        assert_eq!(info(None, Some("a"), "b"), Click::Nothing);
        assert_eq!(click(None, Some("a"), "a", Kind::Saved), Click::Nothing);
        // Its own password can be looked at again after Esc.
        assert_eq!(click(None, Some("a"), "a", Kind::Protected), Click::Open);
        assert_eq!(click(Some("a"), Some("a"), "a", Kind::Protected), Click::Close);
    }

    #[test]
    fn joining_closes_the_panel_and_a_refused_password_opens_it() {
        assert_eq!(after(Some("a"), "a", "a", End::Joined), None);
        assert_eq!(after(Some("other"), "other", "net", End::Joined), None);
        assert_eq!(after(None, "a", "a", End::Joined), None);
        // Also for a saved network, which connected with no panel.
        assert_eq!(after(None, "a", "a", End::PasswordWanted), Some("a".into()));
        assert_eq!(after(None, "a", "a", End::Failed), None);
        assert_eq!(after(Some("a"), "a", "a", End::Failed), Some("a".into()));
        // A sign-in page: the panel stays only if it was there.
        assert_eq!(after(None, "a", "a", End::SignIn), None);
        assert_eq!(after(Some("other"), "other", "net", End::SignIn), Some("net".into()));
    }

    #[test]
    fn a_page_message_closes_the_panel_and_nothing_opens_it() {
        let open = || Some("a".to_string());
        assert_eq!(page_changed(open(), Page::Networks, Page::Networks), open());
        for now in [Page::Off, Page::NoneFound, Page::NoAdapter, Page::Unreadable] {
            assert_eq!(page_changed(open(), Page::Networks, now), None, "{now:?}");
            assert_eq!(page_changed(None, Page::Networks, now), None);
            // A cable's details opened while the message stands stay open.
            assert_eq!(page_changed(open(), now, now), open());
        }
        assert_eq!(page_changed(None, Page::Off, Page::Networks), None);
        assert_eq!(page_changed(open(), Page::Off, Page::Networks), open());
    }

    #[test]
    fn the_panel_is_440_400_or_360_by_window_width() {
        // Page = window less the 220 px sidebar.
        for (window, want) in [(1920, 440), (1601, 440), (1600, 400), (1366, 400), (1200, 400), (1199, 360), (1096, 360), (900, 360)] {
            assert_eq!(width(window - 220), want, "{window}");
        }
    }

    #[test]
    fn the_icons_of_the_wifi_page_are_shipped() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/hicolor/scalable/actions");
        for n in ["info", "x", "circle-notch"] {
            assert!(dir.join(format!("nizho-{n}-symbolic.svg")).is_file(), "{n}");
        }
    }
}
