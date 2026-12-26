//! The bar of pages on the left of an app with several pages: the title, a search field, one row
//! for each page with thin lines between the groups, and a quiet last line. Its sizes are all here.
//! The rows stand closer in a lower window, and the last line goes, so that every page stays in view.

use crate::theme;
use gtk4::prelude::*;
use gtk4::{accessible::Property, glib, pango, Align, Orientation};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The bar's width at the standard text size. What a page has left is the window less this.
pub const WIDTH: i32 = 240;
/// From the bar's edge to a row, and from there to its icon.
const SIDE: i32 = 12;
const PAD: i32 = 13;
const RADIUS: i32 = 10;
const ICON: i32 = 18;
/// Between a row's icon and its name.
const GAP: i32 = 12;
/// Type sizes: the names, and the last line.
const TEXT: f64 = 13.8;
const SMALL: f64 = 12.5;
/// Line heights of the two.
const LINE: i32 = 20;
const SMALL_LINE: i32 = 18;
/// The title: its room above and its height; then the search field, after 10 px and before 12.
const TOP: i32 = 14;
const TITLE: i32 = 28;
const FIELD: i32 = 34;
const OVER_FIELD: i32 = 10;
const UNDER_FIELD: i32 = 12;
/// The least room under the last row, and under the last line.
const UNDER: i32 = 6;
const UNDER_FOOT: i32 = 12;

/// How close the rows stand.
struct Rows {
    class: &'static str,
    /// A row, the space between two, and the space above and below a line.
    row: i32,
    gap: i32,
    above: i32,
    below: i32,
}

const ROWS: [Rows; 5] = [
    Rows { class: "rows-full", row: 40, gap: 4, above: 8, below: 7 },
    Rows { class: "rows-close", row: 40, gap: 2, above: 8, below: 7 },
    Rows { class: "rows-tight", row: 40, gap: 0, above: 6, below: 5 },
    Rows { class: "rows-low", row: 36, gap: 0, above: 6, below: 5 },
    Rows { class: "rows-least", row: 32, gap: 0, above: 6, below: 5 },
];

/// `px` at a text size, on whole pixels.
fn at(px: i32, text: f64) -> i32 {
    (f64::from(px) * text).round() as i32
}

/// Larger text gets a wider bar, up to 320 px: the longest name fits there at twice the size.
pub fn width(text: f64) -> i32 {
    WIDTH + (160.0 * (text.clamp(1.0, 1.5) - 1.0)).round() as i32
}

/// How much larger than standard the desktop's text is: its font size and its text scaling.
pub fn text_size() -> f64 {
    let dpi = gtk4::Settings::default().map_or(-1, |s| s.gtk_xft_dpi());
    let scaling = if dpi > 0 { f64::from(dpi) / 1024.0 / 96.0 } else { 1.0 };
    (theme::text_scale() * scaling).clamp(1.0, 4.0)
}

impl Rows {
    fn padding(&self) -> i32 {
        (self.row - 32) / 2
    }

    /// The window height at which `rows` pages with `lines` lines between them all show.
    fn need(&self, rows: i32, lines: i32, text: f64) -> i32 {
        let row = self.row.max(at(LINE, text) + 2 * self.padding());
        let top = TOP + TITLE.max(at(LINE, text)) + OVER_FIELD + at(FIELD, text) + UNDER_FIELD;
        top + rows * row + (rows - 1 - lines) * self.gap + lines * (self.above + 1 + self.below) + UNDER
    }
}

/// Which of [`ROWS`] fits a bar `height` px high; the closest one when none does.
fn fit(height: i32, rows: i32, lines: i32, text: f64) -> usize {
    ROWS.iter().position(|r| r.need(rows, lines, text) <= height).unwrap_or(ROWS.len() - 1)
}

/// Whether the last line has its room under rows that stand like that.
fn foot_fits(which: usize, height: i32, rows: i32, lines: i32, text: f64) -> bool {
    ROWS[which].need(rows, lines, text) - UNDER + 8 + at(SMALL_LINE, text) + UNDER_FOOT <= height
}

fn css(text: f64) -> String {
    let (inset, icon) = (SIDE + PAD, icon_size(text));
    let mut css = format!("
.nizho-sidebar {{ background-color: @bg_side; box-shadow: inset -1px 0 0 @border_sub; }}
.nizho-sidebar:dir(rtl) {{ box-shadow: inset 1px 0 0 @border_sub; }}
.nizho-sidebar.folded {{ box-shadow: none; }}
.nizho-sidebar label {{ font-size: {TEXT}px; line-height: {line}px; color: @text_lo; }}
.nizho-sidebar label.side-title {{ font-weight: 600; color: @text_hi; }}
.nizho-sidebar label.side-foot {{ font-size: {SMALL}px; line-height: {small}px; }}
.nizho-sidebar windowcontrols {{ border-spacing: 0; margin-top: -3px; margin-bottom: -3px; }}
.nizho-sidebar entry {{ background: none; border: none; box-shadow: inset 0 0 0 1px @field_edge; border-radius: {RADIUS}px;
  min-height: {field}px; padding: 1px {PAD}px 0; color: @text_hi; font-size: {TEXT}px; }}
.nizho-sidebar entry:focus-within {{ outline: 2px solid @accent_color; outline-offset: -2px; }}
.nizho-sidebar entry > image {{ opacity: 1; filter: none; -gtk-icon-filter: none; color: @text_lo; -gtk-icon-size: {icon}px; margin: 0 {GAP}px 0 0; }}
.nizho-sidebar entry > text > placeholder {{ color: @text_lo; opacity: 1; }}
.nizho-sidebar list {{ background: transparent; }}
.nizho-sidebar row {{ min-height: 32px; margin: 0; border-radius: {RADIUS}px; background: transparent; }}
.nizho-sidebar row image {{ color: @text_lo; }}
.nizho-sidebar row:hover {{ background-color: @row_hover; }}
.nizho-sidebar row:selected {{ background-color: @row_sel; }}
.nizho-sidebar row:hover label, .nizho-sidebar row:selected label, .nizho-sidebar row:hover image, .nizho-sidebar row:selected image {{ color: @text_hi; }}
.nizho-sidebar row:selected label {{ font-weight: 500; }}
.nizho-sidebar row:focus-visible {{ outline: 2px solid @accent_color; outline-offset: -2px; }}
.nizho-sidebar row label.side-number {{ font-weight: 500; font-variant-numeric: tabular-nums; color: @text_hi; }}
.nizho-sidebar .side-dot {{ min-width: 8px; min-height: 8px; border-radius: 4px; background: @warn; }}
.nizho-sidebar .side-line {{ min-height: 1px; background: @border_ui; }}
", line = at(LINE, text), small = at(SMALL_LINE, text), field = at(FIELD, text) - 1);
    for r in &ROWS {
        // A row's own space is there above a line too.
        css.push_str(&format!(".{c} row {{ padding: {p}px {PAD}px; margin-bottom: {g}px; }}\n.{c} .side-line {{ margin: {a}px {PAD}px {b}px; }}\n",
            c = r.class, p = r.padding(), g = r.gap, a = r.above - r.gap, b = r.below));
    }
    css.push_str(&format!(".nizho-sidebar .side-title {{ margin: 0 {SIDE}px 0 {inset}px; }}\n"));
    theme::sizes_follow_font(&css)
}

fn icon_size(text: f64) -> i32 {
    (f64::from(ICON) * text / 2.0).round() as i32 * 2
}

mod imp {
    use super::*;
    use gtk4::subclass::prelude::*;

    /// The bar's column with the last line under it. It knows its height, so it says how close the
    /// rows stand and whether the last line shows.
    #[derive(Default)]
    pub struct Fit {
        pub column: RefCell<Option<gtk4::Widget>>,
        pub foot: RefCell<Option<gtk4::Label>>,
        pub rows: Cell<i32>,
        pub lines: Cell<i32>,
        pub text: Cell<f64>,
        pub which: Cell<Option<usize>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Fit {
        const NAME: &'static str = "NizhoSideBar";
        type Type = super::Fit;
        type ParentType = gtk4::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk4::AccessibleRole::Generic);
        }
    }

    impl ObjectImpl for Fit {
        fn dispose(&self) {
            self.column.take().inspect(|w| w.unparent());
            self.foot.take().inspect(|w| w.unparent());
        }
    }

    impl WidgetImpl for Fit {
        fn measure(&self, orientation: Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            // The last line never asks for room: it shows where there is some.
            self.column.borrow().as_ref().map_or((0, 0, -1, -1), |c| {
                let (min, natural, _, _) = c.measure(orientation, for_size);
                (min, natural, -1, -1)
            })
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let (rows, lines, text) = (self.rows.get(), self.lines.get(), self.text.get());
            let which = fit(height, rows, lines, text);
            if self.which.replace(Some(which)) != Some(which) {
                let bar = self.obj();
                for (i, r) in ROWS.iter().enumerate() {
                    if i == which { bar.add_css_class(r.class) } else { bar.remove_css_class(r.class) }
                }
            }
            let mut left = height;
            if let Some(foot) = self.foot.borrow().as_ref() {
                let shown = !foot.text().is_empty() && foot_fits(which, height, rows, lines, text);
                foot.set_child_visible(shown);
                // Measured also when it stays away, as GTK asks of every child.
                let tall = foot.measure(Orientation::Vertical, width.max(foot.measure(Orientation::Horizontal, -1).0)).1;
                if shown {
                    left -= tall;
                    foot.size_allocate(&gtk4::Allocation::new(0, left, width, tall), -1);
                }
            }
            if let Some(column) = self.column.borrow().as_ref() {
                column.size_allocate(&gtk4::Allocation::new(0, 0, width, left), -1);
            }
        }
    }
}

glib::wrapper! {
    pub struct Fit(ObjectSubclass<imp::Fit>)
        @extends gtk4::Widget, @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

/// One page in the bar.
pub struct Item<'a> {
    pub name: &'a str,
    pub icon: &'a str,
    /// A line above it: it opens a new group.
    pub line: bool,
}

/// What stands at the end of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Nothing,
    /// A value, such as the battery's charge.
    Value(String),
    /// An orange dot and how many things need attention. None are not shown.
    Attention(usize),
}

/// What a screen reader says for a row.
fn spoken(name: &str, end: &End) -> String {
    match end {
        End::Nothing | End::Attention(0) => name.into(),
        End::Value(value) => format!("{name}, {value}"),
        End::Attention(1) => format!("{name}, 1 thing needs attention"),
        End::Attention(n) => format!("{name}, {n} things need attention"),
    }
}

struct Row {
    name: String,
    row: gtk4::ListBoxRow,
    line: gtk4::Box,
    icon: gtk4::Image,
    end: RefCell<(End, Option<gtk4::Box>)>,
}

struct Inner {
    root: Fit,
    controls: gtk4::WindowControls,
    search: gtk4::Entry,
    nothing: gtk4::Label,
    list: gtk4::ListBox,
    rows: Vec<Row>,
    foot: gtk4::Label,
    provider: gtk4::CssProvider,
    width_changed: RefCell<Option<Box<dyn Fn(i32)>>>,
}

#[derive(Clone)]
pub struct SideBar {
    inner: Rc<Inner>,
}

impl SideBar {
    /// `search` is what the field says while it is empty.
    pub fn new(title: &str, search: &str, items: &[Item]) -> SideBar {
        let provider = gtk4::CssProvider::new();
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }

        let name = gtk4::Label::builder().label(title).xalign(0.0).hexpand(true).build();
        name.add_css_class("side-title");
        // Folded, the bar is the whole window, so it carries the window buttons then.
        let controls = gtk4::WindowControls::new(gtk4::PackType::End);
        controls.set_margin_end(11);
        controls.set_valign(Align::Center);
        controls.set_visible(false);
        let strip = gtk4::Box::new(Orientation::Horizontal, 0);
        strip.set_height_request(TITLE);
        strip.append(&name);
        strip.append(&controls);
        // The bar has no header bar to drag the window by.
        let handle = gtk4::WindowHandle::builder().child(&strip).margin_top(TOP).build();

        let entry = gtk4::Entry::builder().placeholder_text(search)
            .primary_icon_name("nizho-magnifying-glass-symbolic").primary_icon_activatable(false).primary_icon_sensitive(false)
            .margin_top(OVER_FIELD).margin_bottom(UNDER_FIELD).margin_start(SIDE).margin_end(SIDE).build();
        crate::a11y::name(&entry, search);
        let nothing = gtk4::Label::builder().label("Nothing found").xalign(0.0).margin_start(SIDE + PAD).margin_end(SIDE)
            .visible(false).accessible_role(gtk4::AccessibleRole::Status).build();

        let list = gtk4::ListBox::new();
        crate::a11y::one_tab_stop(&list);
        crate::a11y::name(&list, title);
        list.set_margin_start(SIDE);
        list.set_margin_end(SIDE);
        list.set_margin_bottom(UNDER - ROWS[0].gap);
        let rows: Vec<Row> = items.iter().map(|item| {
            let line = gtk4::Box::new(Orientation::Horizontal, GAP);
            let icon = gtk4::Image::from_icon_name(item.icon);
            icon.set_accessible_role(gtk4::AccessibleRole::Presentation);
            let label = gtk4::Label::builder().label(item.name).xalign(0.0).hexpand(true).wrap(true).wrap_mode(pango::WrapMode::WordChar).build();
            line.append(&icon);
            line.append(&label);
            let row = gtk4::ListBoxRow::builder().child(&line).build();
            crate::a11y::name(&row, item.name);
            list.append(&row);
            Row { name: item.name.into(), row, line, icon, end: RefCell::new((End::Nothing, None)) }
        }).collect();
        let groups: Vec<bool> = items.iter().map(|i| i.line).collect();
        let field = entry.downgrade();
        list.set_header_func(move |row, before| {
            // What a search found stands together, without lines.
            let searching = field.upgrade().is_some_and(|e| !e.text().trim().is_empty());
            let wanted = before.is_some() && !searching && groups.get(row.index() as usize) == Some(&true);
            if wanted != row.header().is_some() {
                let line = wanted.then(|| gtk4::Box::builder().accessible_role(gtk4::AccessibleRole::Presentation).css_classes(["side-line"]).build());
                row.set_header(line.as_ref());
            }
        });
        let scroll = gtk4::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).child(&list).build();

        let column = gtk4::Box::new(Orientation::Vertical, 0);
        column.append(&handle);
        column.append(&entry);
        column.append(&nothing);
        column.append(&scroll);
        let foot = gtk4::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::End)
            .margin_start(SIDE + PAD).margin_end(SIDE + PAD).margin_bottom(UNDER_FOOT).build();
        foot.add_css_class("side-foot");

        let root: Fit = glib::Object::new();
        root.add_css_class("nizho-sidebar");
        {
            use gtk4::subclass::prelude::ObjectSubclassIsExt;
            let imp = root.imp();
            column.set_parent(&root);
            foot.set_parent(&root);
            imp.column.replace(Some(column.upcast()));
            imp.foot.replace(Some(foot.clone()));
            imp.rows.set(items.len() as i32);
            imp.lines.set(items.iter().filter(|i| i.line).count() as i32);
        }

        let bar = SideBar { inner: Rc::new(Inner { root, controls, search: entry, nothing, list, rows, foot, provider, width_changed: RefCell::new(None) }) };
        bar.follow_text();
        if let Some(settings) = gtk4::Settings::default() {
            for what in ["gtk-font-name", "gtk-xft-dpi"] {
                let weak = Rc::downgrade(&bar.inner);
                settings.connect_notify_local(Some(what), move |_, _| {
                    if let Some(inner) = weak.upgrade() {
                        SideBar { inner }.follow_text();
                    }
                });
            }
        }
        bar
    }

    pub fn widget(&self) -> &Fit {
        &self.inner.root
    }

    pub fn list(&self) -> &gtk4::ListBox {
        &self.inner.list
    }

    pub fn search(&self) -> &gtk4::Entry {
        &self.inner.search
    }

    /// Says under the search field that no page matches.
    pub fn say_nothing_found(&self, nothing: bool) {
        self.inner.nothing.set_visible(nothing);
    }

    /// The bar is the whole window, or stands beside a page.
    pub fn set_folded(&self, folded: bool) {
        self.inner.controls.set_visible(folded);
        if folded { self.inner.root.add_css_class("folded") } else { self.inner.root.remove_css_class("folded") }
    }

    /// Called with the bar's width now, and again when the desktop's text size changes.
    pub fn on_width(&self, call: impl Fn(i32) + 'static) {
        call(width(text_size()));
        self.inner.width_changed.replace(Some(Box::new(call)));
    }

    pub fn set_end(&self, name: &str, end: End) {
        let Some(row) = self.inner.rows.iter().find(|r| r.name == name) else { return };
        if row.end.borrow().0 == end {
            return;
        }
        if let Some(old) = row.end.borrow_mut().1.take() {
            row.line.remove(&old);
        }
        let (dot, words) = match &end {
            End::Nothing | End::Attention(0) => (false, None),
            End::Value(value) => (false, Some(value.clone())),
            End::Attention(n) => (true, Some(n.to_string())),
        };
        let shown = words.map(|words| {
            let group = gtk4::Box::new(Orientation::Horizontal, 8);
            if dot {
                group.append(&gtk4::Box::builder().valign(Align::Center).css_classes(["side-dot"]).build());
            }
            group.append(&gtk4::Label::builder().label(words).css_classes(["side-number"]).build());
            row.line.append(&group);
            group
        });
        row.row.update_property(&[Property::Label(&spoken(name, &end))]);
        row.end.replace((end, shown));
    }

    /// The quiet last line; it shows only in a window high enough for it.
    pub fn set_foot(&self, text: &str) {
        if self.inner.foot.text() != text {
            self.inner.foot.set_text(text);
        }
    }

    fn follow_text(&self) {
        use gtk4::subclass::prelude::ObjectSubclassIsExt;
        let inner = &self.inner;
        let text = text_size();
        if inner.root.imp().text.replace(text) == text {
            return;
        }
        inner.provider.load_from_data(&css(text));
        for row in &inner.rows {
            row.icon.set_pixel_size(icon_size(text));
        }
        if let Some(call) = inner.width_changed.borrow().as_ref() {
            call(width(text));
        }
        inner.root.queue_resize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings' own list: 15 pages in four groups.
    const LIST: (i32, i32) = (15, 3);

    #[test]
    fn the_rows_close_up_as_in_the_approved_pictures() {
        let need: Vec<i32> = ROWS.iter().map(|r| r.need(LIST.0, LIST.1, 1.0)).collect();
        assert_eq!(need, [796, 774, 740, 680, 620]);
        let class = |height| ROWS[fit(height, LIST.0, LIST.1, 1.0)].class;
        for (height, want) in [(1044, "rows-full"), (840, "rows-full"), (800, "rows-full"), (795, "rows-close"), (740, "rows-tight"), (732, "rows-low"), (620, "rows-least"), (300, "rows-least")] {
            assert_eq!(class(height), want, "{height}");
        }
        // At 125 % text, 800 px high.
        assert_eq!(ROWS[fit(800, LIST.0, LIST.1, 1.25)].class, "rows-close");
    }

    #[test]
    fn the_last_line_shows_only_where_it_has_room() {
        let shown = |height| foot_fits(fit(height, LIST.0, LIST.1, 1.0), height, LIST.0, LIST.1, 1.0);
        for (height, want) in [(1044, true), (840, true), (828, true), (827, false), (800, false), (732, true), (620, false)] {
            assert_eq!(shown(height), want, "{height}");
        }
    }

    #[test]
    fn the_bar_is_240_px_and_grows_with_the_text() {
        for (text, want) in [(1.0, 240), (1.25, 280), (1.5, 320), (2.0, 320), (0.8, 240)] {
            assert_eq!(width(text), want, "{text}");
        }
        for text in [1.0, 1.25, 1.5, 2.0] {
            assert_eq!(icon_size(text) % 2, 0, "{text}");
        }
    }

    #[test]
    fn a_screen_reader_hears_the_number_with_the_name() {
        assert_eq!(spoken("Overview", &End::Attention(0)), "Overview");
        assert_eq!(spoken("Overview", &End::Attention(1)), "Overview, 1 thing needs attention");
        assert_eq!(spoken("Overview", &End::Attention(3)), "Overview, 3 things need attention");
        assert_eq!(spoken("Battery", &End::Value("72%".into())), "Battery, 72%");
        assert_eq!(spoken("Wi-Fi", &End::Nothing), "Wi-Fi");
    }

    #[test]
    fn every_size_in_the_stylesheet_is_a_whole_pixel_but_the_text() {
        for text in [1.0, 1.1, 1.25, 1.5, 2.0] {
            let css = css(text);
            for part in css.split([' ', ';', '\n']).filter_map(|w| w.strip_suffix("px")) {
                assert!(part.parse::<i32>().is_ok(), "{part}px at {text}");
            }
            assert_eq!(css.matches("rem").count(), 3, "the text sizes follow the desktop's");
        }
    }

    /// GTK draws text on the graphics card. Between 13.34 and 13.74 screen pixels it leaves out the
    /// top row of Inter's capitals and numbers.
    #[test]
    fn no_letter_loses_its_top() {
        for size in [TEXT, SMALL] {
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
                assert!(!(13.3..13.78).contains(&(size * scale)), "{size}px at {scale}");
            }
        }
    }
}
