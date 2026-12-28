//! The Wi-Fi list: one row per network with columns where there is room, group
//! titles, the message that stands above the rows when there is something to say,
//! and the order the rows keep while they are in use.

use crate::ondemand::Kind;
use crate::parts::{self, clean};
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use gtk4::{accessible::Property, accessible::State, glib, pango, Align, Orientation};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// One row, as it is shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub key: String,
    pub kind: Kind,
    pub icon: &'static str,
    pub name: String,
    /// Second line, only when there is something to say.
    pub sub: Option<String>,
    /// The second line is a failure.
    pub failed: bool,
    pub security: String,
    pub signal: String,
    /// The signal as a screen reader says it.
    pub says: Option<&'static str>,
    pub saved: bool,
    /// Under 620 px there are no columns: a lock, or "No password".
    pub lock: bool,
    pub no_password: bool,
    pub connecting: bool,
    /// Not seen at the last reading, and kept in its place.
    pub gone: bool,
}

impl Row {
    pub fn spoken(&self) -> String {
        let security = (!self.security.is_empty()).then_some(self.security.as_str());
        let signal = self.says.or((!self.signal.is_empty()).then_some(self.signal.as_str()));
        let parts = [Some(self.name.as_str()), self.sub.as_deref(), security, signal, self.saved.then_some("Saved")];
        clean(&parts.into_iter().flatten().collect::<Vec<_>>().join(", "))
    }

    fn info(&self) -> bool {
        matches!(self.kind, Kind::Saved | Kind::Away | Kind::Cable)
    }
}

/// A group of rows; the connected network's has no title.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub title: Option<&'static str>,
    pub rows: Vec<Row>,
}

/// The new reading in the order shown before: rows in use must not change place.
/// One that vanished stays, greyed; a new one joins the end of its group.
pub fn hold(before: &[Group], now: &[Group]) -> Vec<Group> {
    let fresh = |key: &str| now.iter().flat_map(|g| &g.rows).find(|r| r.key == key);
    let held = |key: &str| before.iter().flat_map(|g| &g.rows).any(|r| r.key == key);
    let mut out: Vec<Group> = before
        .iter()
        .map(|g| Group {
            title: g.title,
            rows: g.rows.iter().map(|old| match fresh(&old.key) {
                Some(row) => row.clone(),
                None => Row { gone: true, connecting: false, sub: None, failed: false, ..old.clone() },
            }).collect(),
        })
        .collect();
    for (index, group) in now.iter().enumerate() {
        let new: Vec<Row> = group.rows.iter().filter(|r| !held(&r.key)).cloned().collect();
        if new.is_empty() {
            continue;
        }
        match out.iter_mut().find(|g| g.title == group.title) {
            Some(into) => into.rows.extend(new),
            None => out.insert(index.min(out.len()), Group { title: group.title, rows: new }),
        }
    }
    out
}

/// Where Security, Signal and Saved start in a row `width` px wide; none under 620.
pub fn columns(width: i32) -> Option<[i32; 3]> {
    let shares = match width {
        ..=619 => return None,
        620..=1000 => [0.40, 0.665, 0.83],
        1001..=1500 => [0.42, 0.66, 0.83],
        _ => [0.36, 0.58, 0.78],
    };
    Some(shares.map(|s: f64| (s * f64::from(width)).round() as i32))
}

// ── the layout of one row or title line ─────────────────────────────────────

mod imp {
    use super::columns;
    use gtk4::glib;
    use gtk4::prelude::*;
    use gtk4::subclass::prelude::*;
    use std::cell::Cell;

    #[derive(Default)]
    pub struct RowLayout {
        /// Column titles, 30 px, gone where there are no columns.
        pub titles: Cell<bool>,
        /// A group title, 44 px.
        pub heading: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RowLayout {
        const NAME: &'static str = "NizhoWifiRowLayout";
        type Type = super::RowLayout;
        type ParentType = gtk4::LayoutManager;
    }

    impl ObjectImpl for RowLayout {}

    fn children(widget: &gtk4::Widget) -> impl Iterator<Item = gtk4::Widget> {
        std::iter::successors(widget.first_child(), |c| c.next_sibling())
    }

    impl LayoutManagerImpl for RowLayout {
        fn request_mode(&self, _: &gtk4::Widget) -> gtk4::SizeRequestMode {
            gtk4::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, widget: &gtk4::Widget, orientation: gtk4::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            // Every child is asked, as GTK requires before it is given a place.
            let tallest = children(widget).filter(|c| c.should_layout()).map(|c| c.measure(orientation, -1).1).max().unwrap_or(0);
            if orientation == gtk4::Orientation::Horizontal {
                return (200, 200, -1, -1);
            }
            let height = if self.heading.get() {
                44
            } else if self.titles.get() {
                if for_size >= 0 && for_size < 620 { 0 } else { 30 }
            } else {
                tallest
            };
            (height, height, -1, -1)
        }

        fn allocate(&self, widget: &gtk4::Widget, w: i32, h: i32, _: i32) {
            let cols = columns(w);
            let title = self.titles.get() || self.heading.get();
            let mut saved_at = w - 68;
            // The narrow row's words at the end are placed first: the name gives way to them.
            for child in children(widget) {
                if cols.is_none() && matches!(child.widget_name().as_str(), "saved" | "word") {
                    let natural = child.measure(gtk4::Orientation::Horizontal, -1).1;
                    let end = if child.widget_name() == "word" { w - 44 } else { w - 68 };
                    saved_at = saved_at.min(end - natural);
                }
            }
            for child in children(widget) {
                let role = child.widget_name();
                let (nw, nh) = (
                    child.measure(gtk4::Orientation::Horizontal, -1).1,
                    child.measure(gtk4::Orientation::Vertical, -1).1,
                );
                let middle = (h - nh) / 2;
                let low = h - nh - 8;
                let text_x = if title { 12 } else { 48 };
                let place = match (role.as_str(), cols) {
                    ("icon", _) => Some((12, middle, nw, nh)),
                    ("end", _) => Some((w - 21 - 16, middle, 32, nh)),
                    ("line", _) => Some((12, h - 1, w - 24, 1)),
                    ("text", Some(c)) => Some((text_x, if title { low } else { middle }, c[0] - 12 - text_x, nh)),
                    ("text", None) => Some((text_x, if title { low } else { middle }, saved_at - 12 - text_x, nh)),
                    ("security", Some(c)) => Some((c[0], if title { low } else { middle }, c[1] - c[0] - 12, nh)),
                    ("signal", Some(c)) => Some((c[1], if title { low } else { middle }, c[2] - c[1] - 12, nh)),
                    ("saved" | "saved-column", Some(c)) => Some((c[2], middle, w - 48 - c[2], nh)),
                    ("saved", None) => Some((w - 68 - nw, middle, nw, nh)),
                    ("lock", None) => Some((w - 60, middle, 16, nh)),
                    ("word", None) => Some((w - 44 - nw, middle, nw, nh)),
                    _ => None,
                };
                let shown = place.is_some() && h > 1;
                child.set_child_visible(shown);
                if let Some((x, y, cw, ch)) = place.filter(|_| shown) {
                    let cw = cw.max(child.measure(gtk4::Orientation::Horizontal, -1).0);
                    child.size_allocate(&gtk4::Allocation::new(x, y, cw, ch), -1);
                }
            }
        }
    }
}

glib::wrapper! {
    pub struct RowLayout(ObjectSubclass<imp::RowLayout>) @extends gtk4::LayoutManager;
}

/// A box whose children are placed by their names.
fn line(titles: bool, heading: bool) -> gtk4::Box {
    let layout: RowLayout = glib::Object::new();
    layout.imp().titles.set(titles);
    layout.imp().heading.set(heading);
    let line = gtk4::Box::new(Orientation::Horizontal, 0);
    line.set_layout_manager(Some(layout));
    line
}

fn put(line: &gtk4::Box, role: &str, child: &impl IsA<gtk4::Widget>) {
    child.set_widget_name(role);
    line.append(child);
}

fn cell(line: &gtk4::Box, role: &str, text: &str, class: &str) {
    if !text.is_empty() {
        let label = parts::label(text, class);
        label.set_width_chars(1);
        put(line, role, &label);
    }
}

fn rule() -> gtk4::Box {
    let rule = gtk4::Box::new(Orientation::Horizontal, 0);
    rule.add_css_class("wl-rule");
    rule
}

/// The line over the rows of a group: its title, and the column titles where they are due.
fn header(title: Option<&'static str>, with_columns: bool) -> gtk4::Box {
    let line = line(title.is_none(), title.is_some());
    let words = title.unwrap_or("Network");
    let role = if title.is_some() { gtk4::AccessibleRole::Heading } else { gtk4::AccessibleRole::Label };
    let label = gtk4::Label::builder().label(words).xalign(0.0).ellipsize(pango::EllipsizeMode::End).accessible_role(role).build();
    label.add_css_class("t-head");
    put(&line, "text", &label);
    if with_columns {
        cell(&line, "security", "Security", "t-head");
        cell(&line, "signal", "Signal", "t-head");
    }
    let foot = rule();
    foot.add_css_class("strong");
    put(&line, "line", &foot);
    line
}

type Headers = Rc<RefCell<HashMap<String, (Option<&'static str>, bool)>>>;

type Call = RefCell<Option<Box<dyn Fn(&str)>>>;

struct Inner {
    root: gtk4::ScrolledWindow,
    column: gtk4::Box,
    status: gtk4::Box,
    list: gtk4::ListBox,
    shown: RefCell<Vec<Group>>,
    /// The rows that stand under a title line, with what the line says.
    headers: Headers,
    open: RefCell<Option<String>>,
    chosen: Call,
    info: Call,
}

#[derive(Clone)]
pub struct NetList {
    inner: Rc<Inner>,
}

const CSS: &str = "
list.wl { background: transparent; }
list.wl > row { padding: 0; min-height: 46px; border-radius: 0; background: transparent; }
list.wl > row.two { min-height: 56px; }
.tall list.wl > row { min-height: 52px; }
.tall list.wl > row.two { min-height: 62px; }
list.wl > row:hover { background: @row_hover; border-radius: 8px; }
list.wl > row.open { background: linear-gradient(to bottom, transparent 1px, @row_sel 1px); border-radius: 8px; }
list.wl > row:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; border-radius: 8px; }
list.wl > row.gone > box { opacity: 0.45; }
.wl-rule { background: @border_sub; min-height: 1px; }
.wl-rule.strong { background: @border_ui; }
.wl-cell { font-size: 14px; color: @text_lo; }
.wl-fail { font-size: 12px; color: @danger; }
.ic-danger { color: @danger; }
.wl-notch { color: @accent_color; animation: wl-turn 1s linear infinite; }
.wl-turning image { animation: wl-turn 1s linear infinite; }
@keyframes wl-turn { to { -gtk-icon-transform: rotate(1turn); } }
";

/// A spinning mark; it stands still where animations are off.
pub fn notch(size: i32) -> gtk4::Image {
    parts::icon("circle-notch", size, "wl-notch")
}

impl NetList {
    pub fn new() -> NetList {
        if let Some(display) = gtk4::gdk::Display::default() {
            let provider = gtk4::CssProvider::new();
            provider.load_from_string(&nizho_shell_common::theme::sizes_follow_font(CSS));
            gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
        let status = gtk4::Box::new(Orientation::Vertical, 0);
        let list = gtk4::ListBox::new();
        // The highlight means "this is what the panel is about"; the arrows select nothing.
        list.set_selection_mode(gtk4::SelectionMode::None);
        list.add_css_class("wl");
        list.update_property(&[Property::Label("Networks")]);
        // GTK takes away any header that was not put there by this.
        let headers: Headers = Headers::default();
        let due = headers.clone();
        list.set_header_func(move |row, _| {
            match due.borrow().get(row.widget_name().as_str()) {
                Some(&(title, with_columns)) => {
                    if row.header().is_none() {
                        row.set_header(Some(&header(title, with_columns)));
                    }
                }
                None => row.set_header(None::<&gtk4::Widget>),
            }
        });
        let column = gtk4::Box::new(Orientation::Vertical, 0);
        column.append(&status);
        column.append(&list);
        column.set_margin_start(12);
        column.set_margin_end(12);
        column.set_margin_bottom(12);
        let root = gtk4::ScrolledWindow::builder().vexpand(true).hexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).child(&column).build();
        let out = NetList {
            inner: Rc::new(Inner {
                root,
                column,
                status,
                list,
                shown: RefCell::new(Vec::new()),
                headers,
                open: RefCell::new(None),
                chosen: RefCell::new(None),
                info: RefCell::new(None),
            }),
        };
        let weak = Rc::downgrade(&out.inner);
        out.inner.list.connect_row_activated(move |_, row| {
            if let Some(inner) = weak.upgrade() {
                if let Some(call) = inner.chosen.borrow().as_ref() {
                    call(&row.widget_name());
                }
            }
        });
        // Right goes to a row's info button, Left comes back.
        let keys = gtk4::EventControllerKey::new();
        let weak = Rc::downgrade(&out.inner);
        keys.connect_key_pressed(move |_, key, _, state| {
            let Some(inner) = weak.upgrade() else { return glib::Propagation::Proceed };
            let Some((row, on_info)) = (NetList { inner: inner.clone() }).focused() else { return glib::Propagation::Proceed };
            let list = NetList { inner };
            // The list is one stop for Tab (the arrows move inside it), with the
            // info button of a saved row between the row and what comes after.
            let tab = matches!(key, gtk4::gdk::Key::Tab | gtk4::gdk::Key::ISO_Left_Tab);
            let back = key == gtk4::gdk::Key::ISO_Left_Tab || state.contains(gtk4::gdk::ModifierType::SHIFT_MASK);
            if tab && (on_info != back || list.info_button(&row).is_none()) {
                let held = list.inner.list.clone();
                held.set_can_focus(false);
                glib::idle_add_local_once(move || held.set_can_focus(true));
                return glib::Propagation::Proceed;
            }
            let done = match key {
                gtk4::gdk::Key::Tab | gtk4::gdk::Key::ISO_Left_Tab if back => list.row(&row).is_some_and(|r| r.grab_focus()),
                gtk4::gdk::Key::Tab => list.info_button(&row).is_some_and(|b| b.grab_focus()),
                gtk4::gdk::Key::Right if !on_info => list.info_button(&row).is_some_and(|b| b.grab_focus()),
                gtk4::gdk::Key::Left if on_info => list.row(&row).is_some_and(|r| r.grab_focus()),
                _ => false,
            };
            if done { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
        keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
        out.inner.list.add_controller(keys);
        out
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.inner.root
    }

    /// A click or Enter on a row.
    pub fn on_chosen(&self, call: impl Fn(&str) + 'static) {
        self.inner.chosen.replace(Some(Box::new(call)));
    }

    /// A row's info button.
    pub fn on_info(&self, call: impl Fn(&str) + 'static) {
        self.inner.info.replace(Some(Box::new(call)));
    }

    /// Under 600 px the list keeps 4 px at the sides instead of 12.
    pub fn set_narrow(&self, narrow: bool) {
        let margin = if narrow { 4 } else { 12 };
        self.inner.column.set_margin_start(margin);
        self.inner.column.set_margin_end(margin);
    }

    /// The message above the rows; None takes it away.
    pub fn set_status(&self, status: Option<&gtk4::Widget>) {
        while let Some(child) = self.inner.status.first_child() {
            self.inner.status.remove(&child);
        }
        if let Some(status) = status {
            self.inner.status.append(status);
        }
    }

    pub fn shown(&self) -> Vec<Group> {
        self.inner.shown.borrow().clone()
    }

    pub fn find(&self, key: &str) -> Option<Row> {
        self.inner.shown.borrow().iter().flat_map(|g| &g.rows).find(|r| r.key == key).cloned()
    }

    fn row(&self, key: &str) -> Option<gtk4::ListBoxRow> {
        let mut index = 0;
        while let Some(row) = self.inner.list.row_at_index(index) {
            if row.widget_name() == key {
                return Some(row);
            }
            index += 1;
        }
        None
    }

    fn info_button(&self, key: &str) -> Option<gtk4::Button> {
        let line = self.row(key)?.child()?;
        std::iter::successors(line.first_child(), |c| c.next_sibling()).find_map(|c| c.downcast::<gtk4::Button>().ok())
    }

    /// The row that has the keyboard, and whether it is on the info button.
    fn focused(&self) -> Option<(String, bool)> {
        let focus = self.inner.list.root()?.focus()?;
        if !focus.is_ancestor(&self.inner.list) {
            return None;
        }
        let row = focus.clone().downcast::<gtk4::ListBoxRow>().ok()
            .or_else(|| focus.ancestor(gtk4::ListBoxRow::static_type()).and_downcast())?;
        Some((row.widget_name().to_string(), focus.is::<gtk4::Button>()))
    }

    /// Whether the person is moving through the rows with the keyboard.
    pub fn keyboard_in_use(&self) -> bool {
        self.focused().is_some()
            && self.inner.list.root().and_downcast::<gtk4::Window>().is_some_and(|w| w.gets_focus_visible())
    }

    /// Gives the keyboard to the row of that key, else to the first row.
    pub fn focus(&self, key: &str) {
        if let Some(row) = self.row(key).or_else(|| self.inner.list.row_at_index(0)) {
            row.grab_focus();
        }
    }

    pub fn set(&self, groups: Vec<Group>) {
        if *self.inner.shown.borrow() == groups {
            return;
        }
        let focused = self.focused();
        while let Some(child) = self.inner.list.first_child() {
            self.inner.list.remove(&child);
        }
        let connected = groups.iter().any(|g| g.title.is_none());
        self.inner.headers.borrow_mut().clear();
        for group in &groups {
            let columns_here = match group.title {
                None => true,
                // With nothing connected the column titles share the line of "Nearby".
                Some(title) => title == "Nearby" && !connected,
            };
            for (index, item) in group.rows.iter().enumerate() {
                let row = self.build(item, index + 1 < group.rows.len());
                if index == 0 {
                    self.inner.headers.borrow_mut().insert(item.key.clone(), (group.title, columns_here));
                }
                self.inner.list.append(&row);
            }
        }
        self.inner.shown.replace(groups);
        let open = self.inner.open.borrow().clone();
        self.mark(open.as_deref());
        if let Some((key, on_info)) = focused {
            match self.info_button(&key).filter(|_| on_info) {
                Some(button) => { button.grab_focus(); }
                None => { if let Some(row) = self.row(&key) { row.grab_focus(); } }
            }
        }
    }

    fn build(&self, item: &Row, ruled: bool) -> gtk4::ListBoxRow {
        let line = line(false, false);
        put(&line, "icon", &parts::icon(item.icon, 20, "ic"));
        let text = gtk4::Box::new(Orientation::Vertical, 2);
        let name = parts::label(&item.name, "t-body");
        name.set_width_chars(1);
        text.append(&name);
        if let Some(sub) = &item.sub {
            let sub = parts::label(sub, if item.failed { "wl-fail" } else { "t-small" });
            sub.set_width_chars(1);
            sub.set_tooltip_text(Some(&sub.text()));
            text.append(&sub);
        }
        put(&line, "text", &text);
        cell(&line, "security", &item.security, "wl-cell");
        cell(&line, "signal", &item.signal, "wl-cell");
        if item.saved {
            let saved = parts::label("Saved", "wl-cell");
            // The connected row's "Saved" is a column only; narrow, it says "Connected" already.
            put(&line, if item.kind == Kind::Connected { "saved-column" } else { "saved" }, &saved);
        }
        if item.lock {
            put(&line, "lock", &parts::icon("lock-simple", 16, "ic"));
        }
        if item.no_password {
            let word = gtk4::Label::new(Some("No password"));
            word.add_css_class("wl-cell");
            put(&line, "word", &word);
        }
        if item.connecting {
            let turning = notch(18);
            turning.set_halign(Align::Center);
            put(&line, "end", &turning);
        } else if item.kind == Kind::Connected {
            let caret = parts::icon("caret-right", 18, "ic");
            caret.set_halign(Align::Center);
            put(&line, "end", &caret);
        } else if item.info() {
            let button = parts::icon_button("info", &format!("Details for {}", clean(&item.name)));
            let (weak, key) = (Rc::downgrade(&self.inner), item.key.clone());
            button.connect_clicked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    if let Some(call) = inner.info.borrow().as_ref() {
                        call(&key);
                    }
                }
            });
            put(&line, "end", &button);
        }
        if ruled {
            put(&line, "line", &rule());
        }
        let row = gtk4::ListBoxRow::new();
        row.set_child(Some(&line));
        row.set_widget_name(&item.key);
        row.set_tooltip_text(Some(&clean(&item.name)));
        row.update_property(&[Property::Label(&item.spoken())]);
        if item.sub.is_some() {
            row.add_css_class("two");
        }
        if item.gone {
            row.add_css_class("gone");
        }
        row
    }

    /// Fills the row the panel is about; no line is drawn around it.
    pub fn mark(&self, open: Option<&str>) {
        self.inner.open.replace(open.map(str::to_string));
        let mut index = 0;
        while let Some(row) = self.inner.list.row_at_index(index) {
            let is = |r: &gtk4::ListBoxRow| open.is_some_and(|key| r.widget_name() == key);
            let here = is(&row);
            if here { row.add_css_class("open") } else { row.remove_css_class("open") }
            row.update_state(&[State::Expanded(Some(here))]);
            let next = self.inner.list.row_at_index(index + 1).is_some_and(|r| is(&r));
            if let Some(line) = row.child() {
                for child in std::iter::successors(line.first_child(), |c| c.next_sibling()) {
                    if child.widget_name() == "line" {
                        child.set_opacity(if here || next { 0.0 } else { 1.0 });
                    }
                }
            }
            index += 1;
        }
    }
}

/// The message block: a large icon, the sentence, and what can be done.
pub fn message(icon: gtk4::Image, words: &str, buttons: &[gtk4::Button]) -> gtk4::Box {
    icon.set_valign(Align::Start);
    let text = gtk4::Box::new(Orientation::Vertical, 10);
    text.set_hexpand(true);
    let title = parts::paragraph(words, "t-name");
    title.set_accessible_role(gtk4::AccessibleRole::Heading);
    text.append(&title);
    if !buttons.is_empty() {
        text.append(&parts::buttons(&buttons.iter().collect::<Vec<_>>()));
    }
    let block = gtk4::Box::new(Orientation::Horizontal, 18);
    block.set_margin_start(12);
    block.set_margin_top(20);
    block.set_margin_bottom(12);
    block.append(&icon);
    block.append(&text);
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str) -> Row {
        Row { key: key.into(), name: key.into(), ..Row::default() }
    }

    fn keys(groups: &[Group]) -> Vec<(Option<&str>, Vec<&str>)> {
        groups.iter().map(|g| (g.title, g.rows.iter().map(|r| r.key.as_str()).collect())).collect()
    }

    #[test]
    fn rows_keep_their_places_while_in_use() {
        let before = [Group { title: None, rows: vec![row("a")] }, Group { title: Some("Nearby"), rows: vec![row("b"), row("c")] }];
        // "b" is now the connected one, "a" is gone and "d" has appeared.
        let mut joined = row("b");
        joined.sub = Some("Connected".into());
        let now = [Group { title: None, rows: vec![joined] }, Group { title: Some("Nearby"), rows: vec![row("d"), row("c")] }];
        let held = hold(&before, &now);
        assert_eq!(keys(&held), [(None, vec!["a"]), (Some("Nearby"), vec!["b", "c", "d"])]);
        assert!(held[0].rows[0].gone && !held[1].rows[0].gone);
        assert_eq!(held[1].rows[0].sub.as_deref(), Some("Connected"));
    }

    #[test]
    fn a_group_that_appears_takes_its_place() {
        let before = [Group { title: Some("Nearby"), rows: vec![row("a")] }];
        let now = [Group { title: None, rows: vec![row("z")] }, before[0].clone()];
        assert_eq!(keys(&hold(&before, &now)), [(None, vec!["z"]), (Some("Nearby"), vec!["a"])]);
    }

    #[test]
    fn columns_are_shares_of_the_list_and_go_under_620() {
        assert_eq!(columns(619), None);
        assert_eq!(columns(620), Some([248, 412, 515]));
        assert_eq!(columns(1200), Some([504, 792, 996]));
        assert_eq!(columns(1676), Some([603, 972, 1307]));
    }

    #[test]
    fn a_row_is_read_out_with_what_its_columns_say() {
        let mut one = row("Banyan-5G");
        one.security = "WPA2/WPA3 password".into();
        one.signal = "Strong".into();
        one.says = Some("strong signal");
        one.saved = true;
        one.lock = true;
        assert_eq!(one.spoken(), "Banyan-5G, WPA2/WPA3 password, strong signal, Saved");
        one.name = "a\u{202e}b".into();
        assert!(one.spoken().starts_with("ab, "));
    }
}
