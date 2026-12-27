//! The parts of one page: one column, or two side by side when the window is wide.
//! Rows never run across a wide screen, and what would stand far below stands beside
//! them instead. Reading and Tab order: the first column down, then the second.

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use gtk4::Orientation;
use libadwaita as adw;
use nizho_shell_common::side_bar;
use std::cell::{Cell, RefCell};

/// The window width from which a page without a list shows two columns: the width it needs, and the
/// side bar beside it. The window's class "wide" has to begin at the same width, or the rows of a
/// one-column page get the sizes of a two-column one.
fn wide_from(text: f64) -> i32 {
    PAGE.from + side_bar::width(text)
}

/// Where a part of a page goes when there are two columns. In one column the parts
/// stand in the order they were added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Over both columns: the line that says what the page is for.
    Across,
    First,
    Second,
    /// Whichever column is shorter by then.
    Any,
}

/// The widths of one kind of page, all in px.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    /// Two columns when the page itself is this wide: what is left of a 1421 px window.
    from: i32,
    /// The widest both columns are together; the rest is empty on both sides.
    cap: i32,
    /// The side margin and the space between two parts in one column.
    margin: i32,
    gap: i32,
    /// How the width is shared, and the space between the columns.
    share: (i32, i32),
    between: i32,
}

/// Beside a list.
pub const DETAILS: Rule = Rule { from: 900, cap: 1208, margin: 24, gap: 22, share: (680, 480), between: 48 };
/// A page without a list.
pub const PAGE: Rule = Rule { from: 1181, cap: 1568, margin: 26, gap: 20, share: (1, 1), between: 48 };

/// One column with the page rules' side margin, however wide: the page lays its own columns.
pub const PLAIN: Rule = Rule { from: i32::MAX, cap: 0, margin: 24, gap: 0, share: (1, 1), between: 0 };

/// The space between two parts when there are two columns.
const WIDE_GAP: i32 = 28;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spans {
    first: (i32, i32),
    /// None in one column.
    second: Option<(i32, i32)>,
}

impl Rule {
    /// Two equal text columns inside a page, one under the other when there is not `from` px.
    pub const fn pair(from: i32) -> Rule {
        Rule { from, cap: i32::MAX, margin: 0, gap: 26, share: (1, 1), between: 32 }
    }

    pub const fn shared(self, first: i32, second: i32, between: i32) -> Rule {
        Rule { share: (first, second), between, ..self }
    }

    fn wide(&self, width: i32) -> bool {
        width >= self.from
    }

    /// Where the page's text starts.
    pub fn inset(&self, width: i32) -> i32 {
        // A rule without a margin is for columns inside a page, which stay at its edges.
        if !self.wide(width) || self.margin == 0 {
            return self.margin;
        }
        // 40 px when two columns first fit, 56 px when the widest pair does.
        let full = self.cap + 112;
        let side = 40 + 16 * (width - self.from).min(full - self.from) / (full - self.from);
        side.max((width - self.cap) / 2)
    }

    /// (x, width) of each column.
    fn spans(&self, width: i32) -> Spans {
        let x = self.inset(width);
        let room = (width - 2 * x).max(1);
        if !self.wide(width) {
            return Spans { first: (x, room), second: None };
        }
        let both = room - self.between;
        let first = both * self.share.0 / (self.share.0 + self.share.1);
        Spans { first: (x, first), second: Some((x + first + self.between, both - first)) }
    }
}

/// The column of each part, as First, Second or Across. `parts`: the place and the height of each.
fn sort(parts: &[(Place, i32)], gap: i32) -> Vec<Place> {
    let (mut first, mut second) = (0, 0);
    parts.iter().map(|(place, tall)| {
        let column = match place {
            Place::Any if second < first => Place::Second,
            Place::Any => Place::First,
            other => *other,
        };
        match column {
            Place::Across => {
                first = first.max(second) + tall + gap;
                second = first;
            }
            Place::Second => second += tall + gap,
            _ => first += tall + gap,
        }
        column
    }).collect()
}

/// The room a header bar keeps above and below what it holds, together.
const ABOVE_AND_BELOW: i32 = 12;

mod imp {
    use super::*;

    /// The width, the parts and the column each was given.
    type Sorted = (i32, Vec<gtk4::Widget>, Vec<Place>);

    #[derive(Default)]
    pub struct Columns {
        pub rule: Cell<Option<Rule>>,
        pub parts: RefCell<Vec<(gtk4::Widget, Place)>>,
        /// The last sorting, with what it was made for: a part must not jump across
        /// because a line was added to another one.
        pub sorted: RefCell<Option<Sorted>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Columns {
        const NAME: &'static str = "NizhoColumns";
        type Type = super::Columns;
        type ParentType = gtk4::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk4::AccessibleRole::Group);
        }
    }

    impl ObjectImpl for Columns {
        fn dispose(&self) {
            for (part, _) in self.parts.take() {
                part.unparent();
            }
        }
    }

    impl Columns {
        fn rule(&self) -> Rule {
            self.rule.get().unwrap_or(PAGE)
        }

        /// The parts on the screen, each with its column.
        fn shown(&self, width: i32) -> Vec<(gtk4::Widget, Place)> {
            let shown: Vec<(gtk4::Widget, Place)> = self.parts.borrow().iter().filter(|p| p.0.should_layout()).cloned().collect();
            let widgets: Vec<gtk4::Widget> = shown.iter().map(|p| p.0.clone()).collect();
            let spans = self.rule().spans(width);
            let Some(second) = spans.second else {
                return widgets.into_iter().map(|w| (w, Place::First)).collect();
            };
            let known = self.sorted.borrow().as_ref().filter(|s| s.0 == width && s.1 == widgets).map(|s| s.2.clone());
            let sides = known.unwrap_or_else(|| {
                let tall = |w: &gtk4::Widget, width: i32| w.measure(Orientation::Vertical, width.max(w.measure(Orientation::Horizontal, -1).0)).1;
                // A part that may go either way is measured in the first column's width.
                let parts: Vec<(Place, i32)> = shown.iter().map(|(w, place)| (*place, tall(w, match place {
                    Place::Across => second.0 + second.1 - spans.first.0,
                    Place::Second => second.1,
                    _ => spans.first.1,
                }))).collect();
                sort(&parts, WIDE_GAP)
            });
            self.sorted.replace(Some((width, widgets.clone(), sides.clone())));
            widgets.into_iter().zip(sides).collect()
        }

        /// Where each part goes, and the height of the taller column.
        fn arrange(&self, width: i32) -> (Vec<(gtk4::Widget, gtk4::Allocation)>, i32) {
            let rule = self.rule();
            let spans = rule.spans(width);
            let gap = if spans.second.is_some() { WIDE_GAP } else { rule.gap };
            // How far down each column is filled.
            let (mut first, mut second) = (0, 0);
            let places = self.shown(width).into_iter().map(|(part, column)| {
                let (x, room, from) = match (column, spans.second) {
                    (Place::Second, Some((x, room))) => (x, room, second),
                    (Place::Across, Some((x, room))) => (spans.first.0, x + room - spans.first.0, first.max(second)),
                    _ => (spans.first.0, spans.first.1, first),
                };
                let y = if from > 0 { from + gap } else { 0 };
                let room = room.max(part.measure(Orientation::Horizontal, -1).0);
                let tall = part.measure(Orientation::Vertical, room).1;
                match column {
                    Place::Second => second = y + tall,
                    Place::Across => (first, second) = (y + tall, y + tall),
                    _ => first = y + tall,
                }
                (part, gtk4::Allocation::new(x, y, room, tall))
            }).collect();
            (places, first.max(second))
        }
    }

    impl WidgetImpl for Columns {
        fn request_mode(&self) -> gtk4::SizeRequestMode {
            gtk4::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let widest = || {
                let parts = self.parts.borrow();
                let sizes = parts.iter().filter(|p| p.0.should_layout()).map(|p| p.0.measure(Orientation::Horizontal, -1));
                let (min, natural) = sizes.fold((0, 0), |all, one| (all.0.max(one.0), all.1.max(one.1)));
                let margins = 2 * self.rule().margin;
                (min + margins, natural + margins)
            };
            if orientation == Orientation::Horizontal {
                let (min, natural) = widest();
                return (min, natural, -1, -1);
            }
            let tall = self.arrange(if for_size < 0 { widest().1 } else { for_size }).1;
            (tall, tall, -1, -1)
        }

        fn size_allocate(&self, width: i32, _height: i32, _baseline: i32) {
            let mirrored = self.obj().direction() == gtk4::TextDirection::Rtl;
            for (part, mut at) in self.arrange(width).0 {
                if mirrored {
                    at = gtk4::Allocation::new(width - at.x() - at.width(), at.y(), at.width(), at.height());
                }
                part.size_allocate(&at, -1);
            }
        }

        /// Tab goes down the first column, then down the second. GTK's own order is by
        /// height on the screen, which would jump between the two.
        fn focus(&self, direction: gtk4::DirectionType) -> bool {
            let back = match direction {
                gtk4::DirectionType::TabForward => false,
                gtk4::DirectionType::TabBackward => true,
                _ => return self.parent_focus(direction),
            };
            let shown = self.shown(self.obj().width());
            let (first, second): (Vec<_>, Vec<_>) = shown.into_iter().partition(|p| p.1 != Place::Second);
            let mut order: Vec<gtk4::Widget> = first.into_iter().chain(second).map(|p| p.0).collect();
            if back {
                order.reverse();
            }
            let from = self.obj().focus_child().and_then(|at| order.iter().position(|w| *w == at)).unwrap_or(0);
            order[from.min(order.len())..].iter().any(|part| part.child_focus(direction))
        }
    }

    /// More than any screen is wide.
    const ALL: i32 = 10_000;

    /// One widget that starts where the page under it does.
    #[derive(Default)]
    pub struct Inset {
        pub child: RefCell<Option<gtk4::Widget>>,
        pub x: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Inset {
        const NAME: &'static str = "NizhoInset";
        type Type = super::Inset;
        type ParentType = gtk4::Widget;
    }

    impl ObjectImpl for Inset {
        fn dispose(&self) {
            if let Some(child) = self.child.take() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Inset {
        fn measure(&self, orientation: Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let Some(child) = self.child.borrow().clone() else { return (0, 0, -1, -1) };
            let across = orientation == Orientation::Horizontal;
            let inside = if across || for_size < 0 { for_size } else { (for_size - self.x.get()).max(child.measure(Orientation::Horizontal, -1).0) };
            let (min, natural, _, _) = child.measure(orientation, inside);
            // It takes all the bar has left, so that where the text starts can be settled last.
            (min, if across { natural.max(ALL) } else { natural }, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let Some(child) = self.child.borrow().clone() else { return };
            let x = self.x.get().min(width - child.measure(Orientation::Horizontal, -1).0).max(0);
            let start = if self.obj().direction() == gtk4::TextDirection::Rtl { 0 } else { x };
            child.size_allocate(&gtk4::Allocation::new(start, 0, width - x, height), -1);
        }
    }

    /// A header bar whose title starts where the page under it does.
    #[derive(Default)]
    pub struct Strip {
        pub bar: RefCell<Option<adw::HeaderBar>>,
        pub inset: RefCell<Option<super::Inset>>,
        pub rule: Cell<Option<Rule>>,
        /// How far from the page's edge the bar puts its first widget by itself.
        pub own: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Strip {
        const NAME: &'static str = "NizhoStrip";
        type Type = super::Strip;
        type ParentType = gtk4::Widget;
    }

    impl ObjectImpl for Strip {
        fn dispose(&self) {
            if let Some(bar) = self.bar.take() {
                bar.unparent();
            }
        }
    }

    impl WidgetImpl for Strip {
        fn request_mode(&self) -> gtk4::SizeRequestMode {
            gtk4::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let (Some(bar), Some(inset), Some(rule)) = (self.bar.borrow().clone(), self.inset.borrow().clone(), self.rule.get()) else { return (0, 0, -1, -1) };
            let (min, natural, _, _) = bar.measure(orientation, for_size);
            if orientation == Orientation::Horizontal || for_size < 0 {
                return (min, natural, -1, -1);
            }
            // The bar asks for the height of a title on one line. One that wraps needs more, or it runs into the page.
            let others = bar.measure(Orientation::Horizontal, -1).0 - inset.measure(Orientation::Horizontal, -1).0;
            let x = (rule.inset(for_size) - self.own.get()).max(0);
            let Some(child) = inset.imp().child.borrow().clone() else { return (min, natural, -1, -1) };
            let across = (for_size - others - x).max(child.measure(Orientation::Horizontal, -1).0);
            let tall = child.measure(Orientation::Vertical, across).0 + super::ABOVE_AND_BELOW;
            (min.max(tall), natural.max(tall), -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let (Some(bar), Some(inset), Some(rule)) = (self.bar.borrow().clone(), self.inset.borrow().clone(), self.rule.get()) else { return };
            let x = (rule.inset(width) - self.own.get()).max(0);
            inset.imp().x.set(x);
            bar.size_allocate(&gtk4::Allocation::new(0, 0, width, height), -1);
        }
    }
}

glib::wrapper! {
    pub struct Columns(ObjectSubclass<imp::Columns>)
        @extends gtk4::Widget, @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

glib::wrapper! {
    pub struct Inset(ObjectSubclass<imp::Inset>)
        @extends gtk4::Widget, @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

glib::wrapper! {
    pub struct Strip(ObjectSubclass<imp::Strip>)
        @extends gtk4::Widget, @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

impl Columns {
    pub fn new(rule: Rule) -> Columns {
        let columns: Columns = glib::Object::new();
        columns.imp().rule.set(Some(rule));
        columns.set_hexpand(true);
        columns
    }

    pub fn add(&self, part: &impl IsA<gtk4::Widget>, place: Place) {
        part.set_parent(self);
        self.imp().parts.borrow_mut().push((part.clone().upcast(), place));
        self.queue_resize();
    }

    /// Adds a part that may stand in either column.
    #[allow(dead_code)] // the ordinary pages
    pub fn append(&self, part: &impl IsA<gtk4::Widget>) {
        self.add(part, Place::Any);
    }

    pub fn clear(&self) {
        for (part, _) in self.imp().parts.take() {
            part.unparent();
        }
        self.imp().sorted.replace(None);
    }

    #[cfg(test)]
    pub fn parts(&self) -> Vec<gtk4::Widget> {
        self.imp().parts.borrow().iter().map(|p| p.0.clone()).collect()
    }
}

impl Strip {
    /// `content` stands at the start of `bar`, `own` px from the edge of the page.
    pub fn new(bar: &adw::HeaderBar, content: &impl IsA<gtk4::Widget>, rule: Rule, own: i32) -> Strip {
        let inset: Inset = glib::Object::new();
        content.set_parent(&inset);
        inset.imp().child.replace(Some(content.clone().upcast()));
        bar.pack_start(&inset);
        let strip: Strip = glib::Object::new();
        bar.set_parent(&strip);
        strip.imp().bar.replace(Some(bar.clone()));
        strip.imp().inset.replace(Some(inset));
        strip.imp().rule.set(Some(rule));
        strip.imp().own.set(own);
        strip
    }
}

/// Marks `window` as wide from the width where pages show two columns, for the taller
/// rows. The caller may add setters of its own before giving it to the window. The desktop's
/// text size is read once, when the window opens.
pub fn wide_breakpoint(window: &impl IsA<gtk4::Widget>) -> adw::Breakpoint {
    let wide = adw::Breakpoint::new(adw::BreakpointCondition::parse(&format!("min-width: {}px", wide_from(side_bar::text_size()))).expect("condition"));
    let (on, off) = (window.as_ref().downgrade(), window.as_ref().downgrade());
    wide.connect_apply(move |_| {
        if let Some(window) = on.upgrade() {
            window.add_css_class("wide");
        }
    });
    wide.connect_unapply(move |_| {
        if let Some(window) = off.upgrade() {
            window.remove_css_class("wide");
        }
    });
    wide
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_column_below_1421_and_two_from_there() {
        // What a list page has left of the window: the side bar, the list and a hairline are off.
        assert_eq!(DETAILS.spans(1420 - 240 - 280 - 1), Spans { first: (24, 851), second: None });
        assert_eq!(DETAILS.spans(1421 - 240 - 280 - 1), Spans { first: (40, 452), second: Some((540, 320)) });
        assert_eq!(PAGE.spans(1420 - 240).second, None);
        assert!(PAGE.spans(1421 - 240).second.is_some());
    }

    #[test]
    fn the_window_is_called_wide_exactly_where_its_page_gets_two_columns() {
        for text in [1.0, 1.25, 1.5, 2.0] {
            let (from, bar) = (wide_from(text), side_bar::width(text));
            assert!(!PAGE.wide(from - 1 - bar) && PAGE.wide(from - bar), "{from} at {text}");
        }
        assert_eq!(wide_from(1.0), 1421);
    }

    #[test]
    fn at_1920_the_columns_are_those_of_the_picture_and_never_wider() {
        assert_eq!(DETAILS.spans(1320), Spans { first: (56, 680), second: Some((784, 480)) });
        assert_eq!(PAGE.shared(680, 832, 56).spans(1680), Spans { first: (56, 680), second: Some((792, 832)) });
        for (rule, width) in [(DETAILS, 1960), (PAGE, 2320), (DETAILS, 3240)] {
            let spans = rule.spans(width);
            let (x, last) = (spans.first.0, spans.second.unwrap());
            assert_eq!(last.0 + last.1 - x, rule.cap, "{width}");
            assert_eq!(x, (width - rule.cap) / 2, "centred at {width}");
        }
    }

    #[test]
    fn a_part_goes_to_the_shorter_column_unless_it_has_its_own() {
        use Place::*;
        assert_eq!(sort(&[(First, 100), (Any, 50), (Any, 60), (Any, 40)], 10), [First, Second, Second, First]);
        assert_eq!(sort(&[(Second, 10), (Second, 500), (Any, 5)], 10), [Second, Second, First]);
        // The first one starts the first column.
        assert_eq!(sort(&[(Any, 10)], 10), [First]);
        // The line over both columns does not push the first section to the right.
        assert_eq!(sort(&[(Across, 20), (Any, 100), (Any, 90), (Any, 50)], 10), [Across, First, Second, Second]);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
    fn tab_goes_down_the_first_column_and_then_the_second() {
        adw::init().expect("GTK display");
        let columns = Columns::new(PAGE);
        let button = |name: &str, tall: i32| gtk4::Button::builder().label(name).height_request(tall).build();
        // Added in another order than they are walked, and taller on the left.
        let all = [("a", 200, Place::First), ("x", 40, Place::Second), ("b", 200, Place::First), ("y", 40, Place::Second)].map(|(name, tall, place)| {
            let b = button(name, tall);
            columns.add(&b, place);
            b
        });
        // Asked for by the page itself: a window is made no wider than the screen, and the test screen is 640 px.
        // In one column the order is the one they were added in, which is also the one on the screen.
        columns.set_size_request(1500, -1);
        let window = gtk4::Window::builder().default_width(1500).default_height(600).child(&columns).build();
        window.present();
        let context = glib::MainContext::default();
        for _ in 0..200 {
            context.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let walk = |direction| {
            gtk4::prelude::GtkWindowExt::set_focus(&window, None::<&gtk4::Widget>);
            (0..4).map(|_| {
                window.child_focus(direction);
                gtk4::prelude::GtkWindowExt::focus(&window).and_downcast::<gtk4::Button>().and_then(|b| b.label()).unwrap_or_default().to_string()
            }).collect::<Vec<_>>().join("")
        };
        assert_eq!(walk(gtk4::DirectionType::TabForward), "abxy");
        assert_eq!(walk(gtk4::DirectionType::TabBackward), "yxba");
        // Side by side, and each column's parts under one another.
        let y = |b: &gtk4::Button| b.compute_bounds(&columns).unwrap().y();
        assert_eq!((y(&all[0]), y(&all[1])), (0.0, 0.0));
        assert_eq!(y(&all[2]), 228.0);
        assert_eq!(y(&all[3]), 68.0);
        window.destroy();
    }
}
