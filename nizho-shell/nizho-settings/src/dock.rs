//! Settings > Appearance > Dock: which dock runs (Ribbon or Classic), how Classic looks, where it sits and how large it is, and hiding.
//! `nizho-dock-switch` does the work; each dock keeps its own settings.

use crate::run_ok;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::process::Command;
use std::rc::Rc;

const STOPPED: &str = "The Ribbon dock stopped, so Classic is in use until you sign in again. Choose Ribbon to try it now.";
const MISSING: &str = "This version has no Ribbon dock. If you had chosen it, it is on again in a version that brings it back.";
const HIDES: &str = "Push the pointer to its edge and it comes back.";
/// The group's name on the page, for `scroll_to`.
const NAME: &str = "nizho-dock";
const NONE: &str = "No dock is running. Choose one to start it.";
/// The size of a card's picture; the files are twice as large, for sharp screens.
pub const PICTURE: (i32, i32) = (220, 96);

/// The cards: the picture and its name inside one ring, as the ring marks the whole card.
const CSS: &str = "
.dock-cards > flowboxchild, .dock-cards > flowboxchild:hover { padding: 0; background: none; }
.dock-card { padding: 6px; border-radius: 14px; border: 2px solid transparent; background: none; box-shadow: none; }
.dock-card:hover { background: none; border-color: @border_ui; }
.dock-card:checked { background: none; border-color: @text_hi; }
.dock-card:focus-visible { outline: 2px solid @accent_color; outline-offset: 3px; }
.dock-card picture { border-radius: 8px; }
.dock-card label { color: @text_hi; font-size: 13px; font-weight: 600; }
";

fn picture(kind: &str, dark: bool) -> &'static [u8] {
    match (kind, dark) {
        ("ribbon", false) => include_bytes!("../pictures/dock-ribbon-light.png"),
        ("ribbon", true) => include_bytes!("../pictures/dock-ribbon-dark.png"),
        ("flat", false) => include_bytes!("../pictures/dock-flat-light.png"),
        ("flat", true) => include_bytes!("../pictures/dock-flat-dark.png"),
        ("metal", false) => include_bytes!("../pictures/dock-metal-light.png"),
        ("metal", true) => include_bytes!("../pictures/dock-metal-dark.png"),
        (_, false) => include_bytes!("../pictures/dock-classic-light.png"),
        (_, true) => include_bytes!("../pictures/dock-classic-dark.png"),
    }
}

struct Status {
    choice: String,
    /// "ribbon", "classic", "both", "none", or "unknown" when the status could not be read: what is running now,
    /// which is not always the saved choice.
    running: String,
    classic_position: String,
    classic_size: String,
    /// "none" when this version of Nizho has a Classic dock without styles.
    classic_style: String,
    /// The docks that hide until the pointer comes to their edge.
    ribbon_hides: bool,
    classic_hides: bool,
    fallback: bool,
    /// This version of Nizho has no Ribbon dock.
    no_ribbon: bool,
}

/// Reads the `key=value` lines of `nizho-dock-switch status`.
fn parse(out: &str) -> Status {
    let get = |key: &str, or: &str| {
        out.lines()
            .find_map(|l| l.strip_prefix(key).and_then(|l| l.strip_prefix('=')))
            .map_or(or, str::trim)
            .to_string()
    };
    Status {
        choice: get("choice", "classic"),
        running: get("running", "unknown"),
        classic_position: get("classic_position", "bottom"),
        classic_size: get("classic_size", "normal"),
        classic_style: get("classic_style", "flat"),
        ribbon_hides: get("ribbon_hide", "off") == "on",
        classic_hides: get("classic_hide", "off") == "on",
        fallback: get("fallback", "no") == "yes",
        no_ribbon: get("ribbon", "here") == "missing",
    }
}

fn read_status() -> Status {
    let out = Command::new("nizho-dock-switch").arg("status").current_dir(glib::home_dir()).output();
    parse(&out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default())
}

impl Status {
    /// The dock that is running now, if exactly one is.
    fn active(&self) -> Option<&'static str> {
        match self.running.as_str() {
            "ribbon" => Some("ribbon"),
            "classic" => Some("classic"),
            _ => None,
        }
    }

    /// The dock whose settings are offered: the one that runs, or the saved choice when none does.
    fn shown(&self) -> &'static str {
        self.active().unwrap_or(if self.choice == "ribbon" { "ribbon" } else { "classic" })
    }

    /// Whether the shown dock hides.
    fn hides(&self) -> bool {
        if self.shown() == "ribbon" { self.ribbon_hides } else { self.classic_hides }
    }

    /// The line at the top of the group: what went wrong just now, or that Classic stands in for the Ribbon.
    fn line(&self, failed: Option<&str>) -> Option<String> {
        if let Some(lead) = failed {
            // What is true now, never a guess about which dock came back.
            let now = match (self.active(), self.running.as_str()) {
                (Some("ribbon"), _) => "The Ribbon dock is on.",
                (Some(_), _) => "The Classic dock is on.",
                (None, "both") => "Both docks are running. Sign out and back in.",
                (None, "none") => NONE,
                _ => "The dock's state couldn't be read.",
            };
            return Some(format!("{lead} {now}"));
        }
        match (self.active(), self.running.as_str()) {
            (Some("classic"), _) if self.no_ribbon => Some(MISSING.to_string()),
            (Some("classic"), _) if self.choice == "ribbon" && self.fallback => Some(STOPPED.to_string()),
            (None, "none") => Some(NONE.to_string()),
            _ => None,
        }
    }

    /// Choosing `kind` changes nothing: it runs and it is the saved choice. After a fallback Classic runs while the
    /// saved choice is still the Ribbon, and choosing Classic then has to save it.
    fn settled(&self, kind: &str) -> bool {
        self.active() == Some(kind) && self.choice == kind
    }
}

/// Changes a setting of a dock. It reads its settings when it starts, so it is restarted; `restart` makes one restart
/// of quick changes. A style it takes while it runs.
fn change(what: &str, which: &str, value: &str) -> bool {
    run_ok("nizho-dock-switch", &[what, which, value]) && (what == "style" || run_ok("nizho-dock-switch", &["restart", "--wait"]))
}

type Work = Box<dyn FnOnce() -> bool + Send>;

/// What was pressed while a change was still running: the last press of each kind, a dock before its settings.
#[derive(Default)]
struct Waiting {
    dock: Option<(&'static str, Work)>,
    settings: BTreeMap<&'static str, (&'static str, Work)>,
}

impl Waiting {
    fn take(&mut self) -> Option<(&'static str, Work)> {
        self.dock.take().or_else(|| self.settings.pop_first().map(|(_, work)| work))
    }
}

type Choice = (gtk4::ToggleButton, &'static str);

/// Buttons side by side, one of them on.
fn segments(options: &[(&str, &'static str)]) -> (gtk4::Box, Vec<Choice>) {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    row.add_css_class("linked");
    row.set_valign(gtk4::Align::Center);
    let buttons: Vec<Choice> = options.iter().map(|(label, value)| (gtk4::ToggleButton::with_label(label), *value)).collect();
    for (b, _) in &buttons {
        if *b != buttons[0].0 {
            b.set_group(Some(&buttons[0].0));
        }
        row.append(b);
    }
    (row, buttons)
}

/// A picture for Light or Dark with its name under it. `marks`: a mark on the picture and one before the name.
pub fn card(label: &str, picture: impl Fn(bool) -> &'static [u8] + 'static, marks: Option<(&gtk4::Box, &gtk4::Box)>) -> gtk4::ToggleButton {
    let pic = gtk4::Picture::new();
    pic.set_size_request(PICTURE.0, PICTURE.1);
    pic.set_can_shrink(true);
    pic.set_overflow(gtk4::Overflow::Hidden);
    let style = adw::StyleManager::default();
    let paint = {
        let pic = pic.downgrade();
        move |style: &adw::StyleManager| {
            let Some(pic) = pic.upgrade() else { return };
            let bytes = glib::Bytes::from_static(picture(style.is_dark()));
            pic.set_paintable(gtk4::gdk::Texture::from_bytes(&bytes).ok().as_ref());
        }
    };
    paint(&style);
    style.connect_dark_notify(paint);

    let name = gtk4::Label::new(Some(label));
    name.set_halign(gtk4::Align::Start);
    let column = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    // The picture file is twice this size; without the limit the card would grow to it.
    let clamp = adw::Clamp::builder().maximum_size(PICTURE.0).tightening_threshold(PICTURE.0).child(&pic).build();
    match marks {
        None => {
            column.append(&clamp);
            column.append(&name);
        }
        Some((on_picture, before_name)) => {
            let over = gtk4::Overlay::builder().child(&clamp).build();
            over.add_overlay(on_picture);
            column.append(&over);
            let caption = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            caption.append(before_name);
            caption.append(&name);
            column.append(&caption);
        }
    }
    let b = gtk4::ToggleButton::new();
    b.set_child(Some(&column));
    b.add_css_class("flat");
    b.add_css_class("dock-card");
    b.set_valign(gtk4::Align::Start);
    b.update_property(&[gtk4::accessible::Property::Label(label)]);
    b
}

/// The cards side by side in a row of their group, below each other when the page is narrow.
pub fn card_row(title: &str, cards: &[&gtk4::ToggleButton]) -> adw::PreferencesRow {
    let row = gtk4::FlowBox::new();
    row.add_css_class("dock-cards");
    row.set_selection_mode(gtk4::SelectionMode::None);
    row.set_max_children_per_line(2);
    row.set_column_spacing(12);
    row.set_row_spacing(8);
    row.set_halign(gtk4::Align::Start);
    row.set_margin_start(4); // the pictures line up with the text of the rows below
    row.set_margin_top(8);
    row.set_margin_bottom(8);
    for b in cards {
        row.append(*b);
        // the card takes the keyboard, not the cell around it
        if let Some(cell) = b.parent() {
            cell.set_focusable(false);
        }
    }
    let holder = adw::PreferencesRow::new();
    holder.set_activatable(false);
    holder.set_focusable(false);
    holder.set_title(title);
    holder.set_child(Some(&row));
    holder
}

/// Puts the title of a row of cards above them, where the titles of the other rows stand.
fn name_above(row: &adw::PreferencesRow, title: &str) {
    let Some(cards) = row.child() else { return };
    row.set_child(gtk4::Widget::NONE);
    let name = gtk4::Label::builder().label(title).halign(gtk4::Align::Start).margin_start(12).margin_top(12).build();
    let column = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    column.append(&name);
    column.append(&cards);
    row.set_child(Some(&column));
}

struct Ui {
    line: adw::ActionRow,
    cards: Vec<Choice>,
    /// The row with the cards: with one dock there is nothing to choose.
    choice: adw::PreferencesRow,
    /// How Classic looks: cards again, with their name above them.
    style: (adw::PreferencesRow, Vec<Choice>),
    /// Where Classic is and how large. The Ribbon is at the bottom, in the middle, and follows the screen.
    position: (adw::ActionRow, Vec<Choice>),
    size: (adw::ActionRow, Vec<Choice>),
    hide: adw::SwitchRow,
    /// The buttons are being set from the state: that is not a press.
    setting: Cell<bool>,
    /// A change is running; a press now waits for its turn, and only the last one of its kind counts.
    busy: Cell<bool>,
    waiting: RefCell<Waiting>,
}

impl Ui {
    fn show(&self, st: &Status, failed: Option<&str>) {
        self.setting.set(true);
        let line = st.line(failed);
        self.line.set_visible(line.is_some());
        self.line.set_title(line.as_deref().unwrap_or_default());
        self.choice.set_visible(!st.no_ribbon);
        for (b, kind) in &self.cards {
            b.set_active(st.active() == Some(kind));
        }
        // Nothing is marked, and nothing can be changed, while no dock runs.
        let on = st.active().is_some();
        for ((row, buttons), now) in [(&self.position, &st.classic_position), (&self.size, &st.classic_size)] {
            row.set_visible(st.shown() == "classic");
            row.set_sensitive(on);
            for (b, value) in buttons {
                b.set_active(on && now.as_str() == *value);
            }
        }
        self.style.0.set_visible(st.shown() == "classic" && st.classic_style != "none");
        self.style.0.set_sensitive(on);
        for (b, value) in &self.style.1 {
            b.set_active(on && st.classic_style == *value);
        }
        self.hide.set_sensitive(on);
        self.hide.set_active(on && st.hides());
        self.setting.set(false);
    }

    /// Does the work off the main thread, then shows what is true, with `lead` if it failed.
    fn run(self: &Rc<Self>, lead: &'static str, work: Work) {
        // Not greyed out meanwhile: that would take the keyboard focus away from the button that was pressed.
        let ui = self.clone();
        ui.busy.set(true);
        glib::spawn_future_local(async move {
            let mut next = Some((lead, work));
            while let Some((lead, work)) = next {
                let (ok, st) = gtk4::gio::spawn_blocking(move || (work(), read_status())).await.unwrap_or_else(|_| (false, parse("")));
                next = ui.waiting.borrow_mut().take();
                if next.is_none() {
                    ui.show(&st, (!ok).then_some(lead));
                }
            }
            ui.busy.set(false);
        });
    }

    fn choose(self: &Rc<Self>, kind: &'static str) {
        let work: Work = Box::new(move || read_status().settled(kind) || run_ok("nizho-dock-switch", &[kind]));
        let lead = "Couldn't change the dock.";
        if self.busy.get() {
            self.waiting.borrow_mut().dock = Some((lead, work));
        } else {
            self.run(lead, work);
        }
        // the ring goes to the card that was pressed at once; show() corrects it if that dock does not start
        self.setting.set(true);
        for (b, k) in &self.cards {
            b.set_active(*k == kind);
        }
        self.setting.set(false);
    }

    fn set(self: &Rc<Self>, what: &'static str, which: &'static str, value: &'static str) {
        let work: Work = Box::new(move || change(what, which, value));
        let lead = match what {
            "position" => "Couldn't move the dock.",
            "size" => "Couldn't change the size of the dock.",
            "style" => "Couldn't change the style of the dock.",
            _ => "Couldn't change when the dock hides.",
        };
        if self.busy.get() {
            self.waiting.borrow_mut().settings.insert(what, (lead, work));
        } else {
            self.run(lead, work);
        }
    }

    /// The dock whose card is marked.
    fn marked(&self) -> Option<&'static str> {
        self.cards.iter().find(|(b, _)| b.is_active()).map(|(_, kind)| *kind)
    }
}

/// Scrolls to the Dock group, once the page has its place on the screen.
pub fn scroll_to(scroll: &gtk4::ScrolledWindow) {
    fn find(w: &gtk4::Widget) -> Option<gtk4::Widget> {
        if w.widget_name() == NAME && w.is_mapped() {
            return Some(w.clone());
        }
        std::iter::successors(w.first_child(), |c| c.next_sibling()).find_map(|c| find(&c))
    }
    let (scroll, tries) = (scroll.clone(), Cell::new(0));
    glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
        tries.set(tries.get() + 1);
        let place = scroll.child().and_then(|page| find(&page).and_then(|dock| dock.compute_point(&page, &gtk4::graphene::Point::new(0.0, 0.0))));
        if let Some(place) = place {
            let bar = scroll.vadjustment();
            bar.set_value(bar.value() + f64::from(place.y()) - 12.0);
        }
        // Pictures above it can still take their place in the first moments.
        if tries.get() < 10 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
    });
}

pub fn group() -> adw::PreferencesGroup {
    if let Some(display) = gtk4::gdk::Display::default() {
        // The Style group's cards use it too.
        let css = gtk4::CssProvider::new();
        css.load_from_data(&nizho_shell_common::theme::sizes_follow_font(CSS));
        gtk4::style_context_add_provider_for_display(&display, &css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    let group = adw::PreferencesGroup::new();
    group.set_title("Dock");
    group.set_widget_name(NAME);

    let line = adw::ActionRow::new();
    line.add_prefix(&gtk4::Image::from_icon_name("nizho-info-symbolic"));
    line.set_title_lines(0);
    group.add(&line);

    let cards: Vec<Choice> = [("Ribbon", "ribbon"), ("Classic", "classic")].map(|(label, kind)| (card(label, move |dark| picture(kind, dark), None), kind)).into();
    let choice = card_row("Dock style", &cards.iter().map(|(b, _)| b).collect::<Vec<_>>());
    group.add(&choice);

    let styles: Vec<Choice> = [("Flat", "flat"), ("Metal", "metal")].map(|(label, kind)| (card(label, move |dark| picture(kind, dark), None), kind)).into();
    styles[1].0.set_group(Some(&styles[0].0));
    let style = card_row("Style", &styles.iter().map(|(b, _)| b).collect::<Vec<_>>());
    name_above(&style, "Style");
    group.add(&style);

    let row = |title: &str, options: &[(&str, &'static str)]| {
        let row = adw::ActionRow::new();
        row.set_title(title);
        let (buttons, choices) = segments(options);
        row.add_suffix(&buttons);
        group.add(&row);
        (row, choices)
    };
    let position = row("Dock position", &[("Bottom", "bottom"), ("Left", "left"), ("Right", "right")]);
    let size = row("Dock size", &[("Small", "small"), ("Normal", "normal"), ("Large", "large")]);
    let hide = adw::SwitchRow::new();
    hide.set_title("Hide dock automatically");
    hide.set_subtitle(HIDES);
    group.add(&hide);

    let ui = Rc::new(Ui { line, cards, choice, style: (style, styles), position, size, hide, setting: Cell::new(false), busy: Cell::new(false), waiting: RefCell::default() });
    for (b, kind) in &ui.cards {
        let (weak, kind) = (Rc::downgrade(&ui), *kind);
        b.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.choose(kind);
            }
        });
    }
    for (what, buttons) in [("position", &ui.position.1), ("size", &ui.size.1), ("style", &ui.style.1)] {
        for (b, value) in buttons {
            let (weak, value) = (Rc::downgrade(&ui), *value);
            b.connect_toggled(move |b| {
                let Some(ui) = weak.upgrade() else { return };
                if b.is_active() && !ui.setting.get() {
                    ui.set(what, "classic", value);
                }
            });
        }
    }
    let weak = Rc::downgrade(&ui);
    ui.hide.connect_active_notify(move |row| {
        let Some(ui) = weak.upgrade() else { return };
        if let (false, Some(which)) = (ui.setting.get(), ui.marked()) {
            ui.set("hide", which, if row.is_active() { "on" } else { "off" });
        }
    });
    ui.show(&parse(""), None);
    ui.run("", Box::new(|| true));
    // The dock's own menu can change hiding, so the state is read again when the window comes to the front.
    let weak = Rc::downgrade(&ui);
    group.connect_realize(move |group| {
        let (Some(window), weak) = (group.root().and_downcast::<gtk4::Window>(), weak.clone()) else { return };
        window.connect_is_active_notify(move |window| {
            let Some(ui) = weak.upgrade() else { return };
            if window.is_active() && !ui.busy.get() {
                ui.run("", Box::new(|| true));
            }
        });
    });
    // the group keeps its state for as long as it is on the page
    group.connect_destroy(move |_| { let _ = &ui; });
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(choice: &str, running: &str, fallback: &str) -> Status {
        parse(&format!("choice={choice}\nclassic_position=right\nclassic_size=small\nribbon_hide=on\nclassic_hide=off\nrunning={running}\nfallback={fallback}\n"))
    }

    #[test]
    fn the_running_dock_is_marked_not_the_saved_choice() {
        let s = st("ribbon", "classic", "yes");
        assert_eq!((s.active(), s.shown(), s.hides()), (Some("classic"), "classic", false));
        let s = st("ribbon", "ribbon", "no");
        assert_eq!((s.active(), s.shown(), s.hides()), (Some("ribbon"), "ribbon", true));
    }

    #[test]
    fn nothing_is_marked_when_no_dock_runs() {
        for running in ["none", "both", "unknown"] {
            let s = st("ribbon", running, "no");
            assert_eq!((s.active(), s.shown()), (None, "ribbon"));
        }
    }

    #[test]
    fn the_line_appears_only_while_classic_stands_in() {
        assert_eq!(st("ribbon", "classic", "yes").line(None).as_deref(), Some(STOPPED));
        assert_eq!(st("ribbon", "ribbon", "yes").line(None), None); // a mark left from an earlier sign-in
        assert_eq!(st("classic", "classic", "no").line(None), None);
        assert_eq!(st("classic", "none", "no").line(None).as_deref(), Some(NONE));
        let without = parse("choice=ribbon\nrunning=classic\nfallback=yes\nribbon=missing\n");
        assert_eq!((without.no_ribbon, without.line(None).as_deref()), (true, Some(MISSING)));
        assert!(!st("ribbon", "classic", "yes").no_ribbon);
    }

    #[test]
    fn choosing_classic_after_a_fallback_is_a_change() {
        assert!(!st("ribbon", "classic", "yes").settled("classic")); // Classic runs, but the Ribbon is the saved choice
        assert!(!st("ribbon", "classic", "yes").settled("ribbon"));
        assert!(st("classic", "classic", "no").settled("classic"));
        assert!(st("ribbon", "ribbon", "no").settled("ribbon"));
        assert!(!st("classic", "none", "no").settled("classic")); // it is not running: start it
    }

    #[test]
    fn of_quick_presses_the_last_of_each_kind_counts_and_the_dock_comes_first() {
        let mut w = Waiting::default();
        for i in 0..3 {
            w.settings.insert("size", ("size", Box::new(move || i == 2)));
            w.settings.insert("position", ("position", Box::new(move || i == 2)));
            w.dock = Some(("dock", Box::new(move || i == 2)));
        }
        for want in ["dock", "position", "size"] {
            let (lead, work) = w.take().unwrap();
            assert_eq!((lead, work()), (want, true));
        }
        assert!(w.take().is_none());
    }

    #[test]
    fn a_failure_says_which_dock_is_on() {
        let say = |running| st("ribbon", running, "no").line(Some("Couldn't change the dock.")).unwrap();
        assert_eq!(say("ribbon"), "Couldn't change the dock. The Ribbon dock is on.");
        assert_eq!(say("classic"), "Couldn't change the dock. The Classic dock is on.");
        assert_eq!(say("none"), "Couldn't change the dock. No dock is running. Choose one to start it.");
        assert_eq!(say("both"), "Couldn't change the dock. Both docks are running. Sign out and back in.");
        assert_eq!(say("unknown"), "Couldn't change the dock. The dock's state couldn't be read.");
    }

    #[test]
    fn an_empty_status_is_unknown_and_counts_as_classic() {
        let s = parse("");
        assert_eq!((s.running.as_str(), s.choice.as_str(), s.fallback), ("unknown", "classic", false));
        assert_eq!((s.classic_position.as_str(), s.classic_size.as_str(), s.hides()), ("bottom", "normal", false));
        assert_eq!(s.classic_style, "flat");
        assert_eq!(parse("classic_style=metal\n").classic_style, "metal");
    }

    #[test]
    fn the_pictures_are_twice_the_card() {
        for kind in ["ribbon", "classic", "flat", "metal"] {
            for dark in [false, true] {
                let p = picture(kind, dark);
                let size = |at: usize| u32::from_be_bytes(p[at..at + 4].try_into().unwrap()) as i32;
                assert_eq!((size(16), size(20)), (PICTURE.0 * 2, PICTURE.1 * 2));
            }
        }
    }
}
