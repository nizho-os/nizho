//! Devices, Touchpad: what each gesture does, and the touchpad's scrolling and tapping.
//!
//! The swipes are words in kwinrc `[NizhoGestures]`, which the KWin plugin reads
//! (desktop/kwin-gestures). Scrolling and tapping belong to KWin: like Plasma's own touchpad page,
//! this one reads and sets the properties of `org.kde.KWin.InputDevice`. KWin puts them to use at
//! once and writes them to kcminputrc itself, so they are still there after the next sign-in.

use crate::columns::{Columns, Place};
use crate::parts::{self, Fact, Kind};
use crate::{devices, split};
use adw::prelude::*;
use gtk4::{accessible, gio, glib, Align, Orientation};
use libadwaita as adw;
use nizho_shell_common::gesture_art::{self, Move, Size};
use nizho_shell_common::gestures::{self, Action, Set, Stored, Touchpad, Way, SETS, WAYS};
use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;

/// One touchpad as KWin has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pad {
    /// KWin's name for the device, the end of its D-Bus path.
    pub id: String,
    pub name: String,
    /// None where the touchpad cannot scroll that way, or cannot tap.
    pub natural: Option<bool>,
    pub tap: Option<bool>,
    pub speed: f64,
    /// What Nizho ships for it.
    pub natural_default: bool,
    pub tap_default: bool,
}

impl Pad {
    fn changed(&self) -> bool {
        self.natural.is_some_and(|on| on != self.natural_default) || self.tap.is_some_and(|on| on != self.tap_default) || self.speed != 1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setting {
    Natural(bool),
    Tap(bool),
    Speed(f64),
    /// All three as Nizho ships them.
    Default,
}

impl Setting {
    /// The properties to set on one touchpad.
    fn properties(self, pad: &Pad) -> Vec<(&'static str, glib::Variant)> {
        match self {
            Setting::Natural(on) => pad.natural.map(|_| ("naturalScroll", on.to_variant())).into_iter().collect(),
            Setting::Tap(on) => pad.tap.map(|_| ("tapToClick", on.to_variant())).into_iter().collect(),
            Setting::Speed(by) => vec![("scrollFactor", by.to_variant())],
            Setting::Default => [Setting::Natural(pad.natural_default), Setting::Tap(pad.tap_default), Setting::Speed(1.0)]
                .into_iter().flat_map(|one| one.properties(pad)).collect(),
        }
    }
}

/// Plasma's own steps for the scrolling speed (kcm_touchpad); 1 is the usual speed.
const SPEEDS: [f64; 15] = [0.1, 0.3, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 7.0, 9.0, 12.0, 15.0, 20.0];

fn step_of(speed: f64) -> usize {
    (0..SPEEDS.len()).min_by(|a, b| (SPEEDS[*a] - speed).abs().total_cmp(&(SPEEDS[*b] - speed).abs())).unwrap_or(4)
}

fn speed_words(speed: f64) -> String {
    if speed == 1.0 { "usual speed".into() } else { format!("{speed} times the usual speed") }
}

/// What the page asks of the computer. All of it blocks.
pub trait Backend: Send + Sync {
    /// The kernel's list of input devices.
    fn hardware(&self) -> String;
    fn kwinrc(&self) -> String;
    /// Runs kwriteconfig6 with these arguments.
    fn write(&self, args: &[String]) -> bool;
    fn pads(&self) -> Result<Vec<Pad>, String>;
    fn set(&self, pad: &Pad, what: Setting) -> Result<(), String>;
    /// Is this page of Plasma's settings installed?
    fn plasma(&self, module: &str) -> bool;
}

pub struct System;

const KWIN: &str = "org.kde.KWin";
const DEVICE: &str = "org.kde.KWin.InputDevice";

fn call(path: &str, interface: &str, method: &str, args: glib::Variant) -> Result<glib::Variant, String> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).map_err(|e| e.to_string())?;
    bus.call_sync(Some(KWIN), path, interface, method, Some(&args), None, gio::DBusCallFlags::NO_AUTO_START, 3000, gio::Cancellable::NONE)
        .map_err(|e| e.to_string())
}

/// `[Libinput][Defaults][Touchpad]` of the system's kcminputrc, which KWin uses for every touchpad
/// that has no setting of its own.
fn shipped(kcminputrc: &str, key: &str) -> Option<bool> {
    let mut inside = false;
    let mut found = None;
    for line in kcminputrc.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Libinput][Defaults][Touchpad]";
        } else if let (true, Some((k, v))) = (inside, line.split_once('=')) {
            if k.trim() == key {
                found = Some(matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on"));
            }
        }
    }
    found
}

/// One device's answer to GetAll; None when it is not a touchpad.
fn pad_of(id: &str, all: &glib::VariantDict, system: &str) -> Option<Pad> {
    let flag = |name: &str| all.lookup::<bool>(name).ok().flatten();
    if flag("touchpad") != Some(true) {
        return None;
    }
    Some(Pad {
        id: id.to_string(),
        name: parts::clean(&all.lookup::<String>("name").ok().flatten().unwrap_or_default()),
        natural: flag("naturalScroll").filter(|_| flag("supportsNaturalScroll") == Some(true)),
        tap: flag("tapToClick").filter(|_| all.lookup::<i32>("tapFingerCount").ok().flatten().unwrap_or(0) > 0),
        speed: all.lookup::<f64>("scrollFactor").ok().flatten().unwrap_or(1.0),
        natural_default: shipped(system, "NaturalScroll").or(flag("naturalScrollEnabledByDefault")).unwrap_or(false),
        tap_default: shipped(system, "TapToClick").or(flag("tapToClickEnabledByDefault")).unwrap_or(true),
    })
}

impl Backend for System {
    fn hardware(&self) -> String {
        gestures::input_devices()
    }

    fn kwinrc(&self) -> String {
        std::fs::read_to_string(glib::user_config_dir().join("kwinrc")).unwrap_or_default()
    }

    fn write(&self, args: &[String]) -> bool {
        Command::new("kwriteconfig6").args(args).status().is_ok_and(|s| s.success())
    }

    fn pads(&self) -> Result<Vec<Pad>, String> {
        let get = ("org.kde.KWin.InputDeviceManager", "devicesSysNames").to_variant();
        let (names,): (glib::Variant,) = call("/org/kde/KWin/InputDevice", "org.freedesktop.DBus.Properties", "Get", get)?.get().ok_or("an odd answer")?;
        let names: Vec<String> = names.get().ok_or("an odd answer")?;
        let system: String = glib::system_config_dirs().iter().rev().filter_map(|d| std::fs::read_to_string(d.join("kcminputrc")).ok()).map(|t| t + "\n").collect();
        let mut pads = Vec::new();
        for id in names {
            // A device can go away between the two questions.
            let Ok(answer) = call(&format!("/org/kde/KWin/InputDevice/{id}"), "org.freedesktop.DBus.Properties", "GetAll", (DEVICE,).to_variant()) else { continue };
            pads.extend(pad_of(&id, &glib::VariantDict::new(Some(&answer.child_value(0))), &system));
        }
        Ok(pads)
    }

    fn set(&self, pad: &Pad, what: Setting) -> Result<(), String> {
        for (name, value) in what.properties(pad) {
            call(&format!("/org/kde/KWin/InputDevice/{}", pad.id), "org.freedesktop.DBus.Properties", "Set", (DEVICE, name, value).to_variant())?;
        }
        Ok(())
    }

    fn plasma(&self, module: &str) -> bool {
        devices::module_installed(module, &devices::plugin_dirs(std::env::var("QT_PLUGIN_PATH").ok().as_deref()))
    }
}

// ── the words ───────────────────────────────────────────────────────────────

const NATURAL: &str = "The page moves the way your fingers move.";
const SPEED: &str = "Some apps scroll faster or slower than others.";
const NO_SWIPES: &str = "This version of Nizho comes without its own swipes for three and four fingers, so KDE's are used. What you chose for them here is kept until a version has them again.";
const TWO_ONLY: &str = "This touchpad reports only two fingers, so gestures with three or four are not shown. Use the keys on this page instead.";
const ONE_ONLY: &str = "This touchpad reports only one finger, so gestures are not shown. Use the keys on this page instead.";
const NO_PAD: &str = "No touchpad was found on this computer. Windows and desktops also work from the keyboard.";
const NOT_READ: &str = "Scrolling and tapping could not be read just now.";
const NOT_SAVED: &str = "That could not be saved. The page shows what is set.";
const PLASMA: &str = "Plasma's settings";
const RESET: &str = "Back to default";
const RESET_ASK: &str = "Go back to Nizho's default?";
const RESET_ALL: &str = "Every swipe goes back, and so do natural scrolling, scroll speed and tap to click on this touchpad.";

fn tapping(fingers: u8) -> &'static str {
    match fingers {
        0 | 1 => "A light tap counts as a click.",
        2 => "A light tap counts as a click. The tap with two fingers needs this too.",
        _ => "A light tap counts as a click. The taps with two and three fingers need this too.",
    }
}

/// Which of them follow the hand: what KWin itself can move does, the rest happens once (desktop/kwin-gestures).
fn hand(fingers: u8, rows: u32) -> &'static str {
    if fingers == 3 && rows == 1 {
        "By default up, left and right follow your hand, and down shows the desktop at once. A changed swipe follows your hand only for Show all windows and Desktop grid."
    } else {
        "By default these swipes follow your hand. A changed swipe follows it only for Show all windows and Desktop grid, the others happen at once."
    }
}

fn swipe(way: Way) -> (&'static str, Move) {
    match way {
        Way::Up => ("Swipe up", Move::Up),
        Way::Down => ("Swipe down", Move::Down),
        Way::Left => ("Swipe left", Move::Left),
        Way::Right => ("Swipe right", Move::Right),
    }
}

const TWO: [(Move, &str, &str); 4] = [
    (Move::Scroll, "Move up or down", "Scroll"),
    (Move::Tap, "Tap", "Right-click"),
    (Move::Pinch, "Pinch or spread", "Zoom in some apps"),
    (Move::Sideways, "Swipe sideways", "Scroll, or back and forward in Firefox"),
];
const THREE: [(Move, &str, &str); 2] = [(Move::Tap, "Tap", "Middle-click"), (Move::Pinch, "Pinch or spread", "Zoom the whole screen")];

/// The keys as Nizho sets them (docs/SHORTCUTS.md).
type Keys = [(&'static str, &'static str)];
const SAME_KEYS: &Keys = &[
    ("Show all windows", "Meta + W"),
    ("Show the desktop", "Meta + D"),
    ("Desktop grid", "Meta + G"),
    ("Next desktop", "Meta + Ctrl + \u{2192}"),
    ("Previous desktop", "Meta + Ctrl + \u{2190}"),
];
const WINDOW_KEYS: &Keys = &[
    ("Show all windows", "Meta + W"),
    ("Show the desktop", "Meta + D"),
    ("Switch between windows", "Alt + Tab"),
    ("Left or right half of the screen", "Meta + \u{2190} or \u{2192}"),
    ("Upper or lower half of the screen", "Meta + \u{2191} or \u{2193}"),
    ("Maximise or minimise", "Meta + PgUp or PgDn"),
    ("Close the window", "Alt + F4"),
    ("Change the tile layout", "Meta + T"),
];
const DESKTOP_KEYS: &Keys = &[
    ("Desktop grid", "Meta + G"),
    ("Next desktop", "Meta + Ctrl + \u{2192}"),
    ("Previous desktop", "Meta + Ctrl + \u{2190}"),
    ("Desktop 1 or 2", "Ctrl + F1 or F2"),
];
const MORE_KEYS: &Keys = &[
    ("Open the launcher", "Meta"),
    ("Open a terminal", "Ctrl + Alt + T"),
    ("Lock the screen", "Meta + L"),
    ("Log out, restart or shut down", "Ctrl + Alt + Del"),
    ("The whole list of keys", "Meta + /"),
];

fn keys(title: &str, list: &Keys) -> gtk4::Box {
    parts::section(title, list.iter().map(|(what, key)| parts::fact(what, key)).collect())
}

/// The groups of the list of actions, left and right; Nothing stands under both.
const MENU: [&[(&str, &[Action])]; 2] = [
    &[
        ("Windows", &[Action::ShowWindows, Action::ShowDesktop, Action::Maximise, Action::Minimise]),
        ("Desktops", &[Action::DesktopGrid, Action::NextDesktop, Action::PreviousDesktop]),
    ],
    &[
        ("Apps", &[Action::NextApp, Action::PreviousApp, Action::Launcher]),
        ("Sound and media", &[Action::VolumeUp, Action::VolumeDown, Action::PlayPause, Action::NextTrack, Action::PreviousTrack]),
    ],
];

// ── the page ────────────────────────────────────────────────────────────────

/// How the gestures stand: one to a line with the drawing in one of two sizes, or in pairs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    Wide,
    Pairs,
    Narrow,
}

/// What decides which widgets there are; everything else is only filled in.
#[derive(Clone, Debug, PartialEq)]
struct Shape {
    layout: Layout,
    touchpads: Vec<Touchpad>,
    names: Vec<String>,
    /// Natural scrolling and tapping can be set; None while nothing was read.
    can: Option<(bool, bool)>,
    failed: bool,
    rows: u32,
}

/// The widgets that show a value.
#[derive(Default)]
struct Shown {
    picks: Vec<(u8, Way, gtk4::Label, gtk4::MenuButton)>,
    sets: Vec<(u8, gtk4::DropDown)>,
    natural: Option<gtk4::Switch>,
    tap: Option<gtk4::Switch>,
    speed: Option<gtk4::Scale>,
}

struct Inner {
    backend: Arc<dyn Backend>,
    view: adw::ToolbarView,
    columns: Columns,
    reset: gtk4::Button,
    trouble: gtk4::Label,
    back: RefCell<Box<dyn Fn()>>,
    touchpads: RefCell<Vec<Touchpad>>,
    stored: RefCell<Stored>,
    pads: RefCell<Option<Result<Vec<Pad>, String>>>,
    shape: RefCell<Option<Shape>>,
    shown: RefCell<Shown>,
    /// "Choose each one" was picked while the choices still make a ready-made set.
    own: [Cell<bool>; 2],
    /// The page itself moves a control: nothing to save.
    filling: Cell<bool>,
    /// What is still to be written, and whether something is being written now.
    want: RefCell<Option<Stored>>,
    writing: Cell<bool>,
    queue: RefCell<Vec<Setting>>,
    setting: Cell<bool>,
}

#[derive(Clone)]
pub struct Page {
    inner: Rc<Inner>,
}

impl Page {
    pub fn new(backend: Arc<dyn Backend>) -> Page {
        let back = parts::icon_button("caret-left", "Back to Devices");
        let reset = parts::button(RESET, Kind::Quiet, None);
        reset.set_tooltip_text(Some("Swipes, scrolling and tapping"));
        reset.update_property(&[accessible::Property::Description("Swipes, scrolling and tapping")]);
        reset.set_visible(false);
        let (view, columns) = split::own_page("Touchpad", &back, &reset);
        let trouble = parts::paragraph("", "t-warn");
        trouble.set_accessible_role(gtk4::AccessibleRole::Alert);
        let page = Page {
            inner: Rc::new(Inner {
                backend, view, columns, reset, trouble,
                back: RefCell::new(Box::new(|| {})),
                touchpads: RefCell::default(),
                stored: RefCell::default(),
                pads: RefCell::default(),
                shape: RefCell::default(),
                shown: RefCell::default(),
                own: Default::default(),
                filling: Cell::new(false),
                want: RefCell::default(),
                writing: Cell::new(false),
                queue: RefCell::default(),
                setting: Cell::new(false),
            }),
        };
        let weak = Rc::downgrade(&page.inner);
        back.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                (inner.back.borrow())();
            }
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.reset.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Page { inner }.ask_reset();
            }
        });

        // The layout follows the window, which says when it is wide or narrow.
        let weak = Rc::downgrade(&page.inner);
        let watched: Rc<RefCell<Option<(gtk4::Root, glib::SignalHandlerId)>>> = Rc::default();
        let left = watched.clone();
        page.inner.view.connect_map(move |view| {
            let (Some(inner), Some(window)) = (weak.upgrade(), view.root()) else { return };
            Page { inner }.read();
            let weak = weak.clone();
            let handler = window.connect_css_classes_notify(move |_| {
                let weak = weak.clone();
                // After the window has given out its new size.
                glib::idle_add_local_once(move || {
                    if let Some(inner) = weak.upgrade().filter(|i| i.view.is_mapped()) {
                        Page { inner }.render();
                    }
                });
            });
            watched.replace(Some((window, handler)));
        });
        page.inner.view.connect_unmap(move |_| {
            if let Some((window, handler)) = left.take() {
                window.disconnect(handler);
            }
        });
        page
    }

    pub fn widget(&self) -> &adw::ToolbarView {
        &self.inner.view
    }

    /// Where the back button goes.
    pub fn on_back(&self, call: impl Fn() + 'static) {
        *self.inner.back.borrow_mut() = Box::new(call);
    }

    /// Reads everything again; KWin's answer comes a moment later.
    fn read(&self) {
        let inner = &self.inner;
        inner.trouble.set_visible(false);
        inner.own.iter().for_each(|own| own.set(false));
        inner.touchpads.replace(gestures::touchpads(&inner.backend.hardware()));
        if !inner.writing.get() {
            inner.stored.replace(Stored::read(&inner.backend.kwinrc()));
        }
        self.render();
        if !inner.setting.get() {
            self.apply();
        }
    }

    // ── saving ──────────────────────────────────────────────────────────────

    /// Shows the new choices at once and writes them; what comes while that runs is written after it.
    fn save(&self, to: Stored) {
        self.inner.stored.replace(to.clone());
        self.inner.want.replace(Some(to));
        self.inner.trouble.set_visible(false);
        self.fill();
        if !self.inner.writing.replace(true) {
            self.write();
        }
    }

    fn write(&self) {
        let Some(to) = self.inner.want.take() else {
            self.inner.writing.set(false);
            return;
        };
        let page = self.clone();
        glib::spawn_future_local(async move {
            let backend = page.inner.backend.clone();
            let done = gio::spawn_blocking(move || {
                let ok = Stored::read(&backend.kwinrc()).calls(&to).iter().all(|args| backend.write(args));
                (ok, Stored::read(&backend.kwinrc()))
            }).await;
            let more = page.inner.want.borrow().is_some();
            if let (false, Ok((ok, now))) = (more, done) {
                page.inner.stored.replace(now);
                page.fill();
                page.say(!ok);
            }
            page.write();
        });
    }

    fn set(&self, what: Setting) {
        {
            let mut queue = self.inner.queue.borrow_mut();
            // Only the last of a kind matters, as while the speed is being dragged.
            queue.retain(|one| std::mem::discriminant(one) != std::mem::discriminant(&what));
            queue.push(what);
        }
        self.inner.trouble.set_visible(false);
        if !self.inner.setting.get() {
            self.apply();
        }
    }

    /// Gives KWin what waits, then shows what KWin has now.
    fn apply(&self) {
        self.inner.setting.set(true);
        let todo = self.inner.queue.take();
        let page = self.clone();
        glib::spawn_future_local(async move {
            let (backend, pads) = (page.inner.backend.clone(), page.inner.pads.borrow().clone().and_then(Result::ok).unwrap_or_default());
            let done = gio::spawn_blocking(move || {
                let mut ok = true;
                for what in todo {
                    for pad in &pads {
                        ok &= backend.set(pad, what).is_ok();
                    }
                }
                (ok, backend.pads())
            }).await;
            page.inner.setting.set(false);
            if !page.inner.queue.borrow().is_empty() {
                page.apply();
                return;
            }
            let (ok, pads) = done.unwrap_or((false, Err("stopped".into())));
            page.inner.pads.replace(Some(pads));
            page.render();
            if !ok {
                page.say(true);
            }
        });
    }

    fn say(&self, trouble: bool) {
        self.inner.trouble.set_text(NOT_SAVED);
        self.inner.trouble.set_visible(trouble);
    }

    fn ask_reset(&self) {
        let window = self.inner.view.root().and_downcast::<gtk4::Window>();
        let d = adw::MessageDialog::new(window.as_ref(), Some(RESET_ASK), Some(RESET_ALL));
        d.add_response("cancel", "Cancel");
        d.add_response("go", RESET);
        d.set_response_appearance("go", adw::ResponseAppearance::Suggested);
        d.set_default_response(Some("go"));
        d.set_close_response("cancel");
        let page = self.clone();
        glib::spawn_future_local(async move {
            if d.choose_future().await == "go" {
                page.reset();
            }
        });
    }

    fn reset(&self) {
        // The button goes away with this: the keyboard goes to the page, not to nowhere.
        self.inner.columns.child_focus(gtk4::DirectionType::TabForward);
        self.inner.own.iter().for_each(|own| own.set(false));
        let plain = self.inner.stored.borrow().plain();
        self.save(plain);
        self.set(Setting::Default);
    }

    // ── showing ─────────────────────────────────────────────────────────────

    fn wanted_shape(&self) -> Shape {
        let inner = &self.inner;
        let has = |class: &str| inner.view.root().is_some_and(|window| window.has_css_class(class));
        let pads = inner.pads.borrow();
        let read = pads.as_ref().and_then(|p| p.as_ref().ok()).filter(|p| !p.is_empty());
        let touchpads = inner.touchpads.borrow().clone();
        let mut names: Vec<String> = match read {
            Some(pads) => pads.iter().map(|p| p.name.clone()).collect(),
            None => touchpads.iter().map(|t| t.name.clone()).collect(),
        };
        names.dedup();
        Shape {
            layout: if has("wide") { Layout::Wide } else if has("narrow") { Layout::Narrow } else { Layout::Pairs },
            can: read.map(|pads| (pads.iter().any(|p| p.natural.is_some()), pads.iter().any(|p| p.tap.is_some()))),
            failed: pads.is_some() && read.is_none(),
            rows: inner.stored.borrow().rows,
            touchpads, names,
        }
    }

    /// Builds the page anew only when other widgets are needed.
    fn render(&self) {
        let shape = self.wanted_shape();
        if self.inner.shape.borrow().as_ref() != Some(&shape) {
            let focus = parts::focused_name(&self.inner.columns);
            self.build(&shape);
            self.inner.shape.replace(Some(shape));
            if let Some(name) = focus {
                parts::focus_named(self.inner.columns.upcast_ref(), &name);
            }
        }
        self.fill();
    }

    fn build(&self, shape: &Shape) {
        let columns = &self.inner.columns;
        self.inner.shown.replace(Shown::default());
        columns.clear();
        columns.add(&self.inner.trouble, Place::Across);
        let reports = shape.touchpads.iter().map(|t| t.fingers).max().unwrap_or(0);
        // Without our swipes the page is that of a touchpad with two fingers.
        let without = reports > 2 && nizho_shell_common::left_out::is_out("swipes");
        let most = if without { 2 } else { reports };
        let intro = match most {
            _ if without => Some(NO_SWIPES),
            0 => Some(NO_PAD),
            1 => Some(ONE_ONLY),
            2 => Some(TWO_ONLY),
            _ => None,
        };
        if let Some(text) = intro {
            columns.add(&parts::paragraph(text, "nizho-sub"), Place::Across);
        }
        if most > 0 {
            columns.add(&self.two_fingers(shape, most), Place::First);
        }
        if most > 2 {
            columns.add(&self.many_fingers(3, shape), Place::Second);
        }
        if most > 3 {
            columns.add(&self.many_fingers(4, shape), Place::Second);
        }
        // In one column the keys that stand in for the gestures come before the facts.
        if most < 3 {
            columns.add(&keys("Windows, from the keyboard", WINDOW_KEYS), Place::Second);
            columns.add(&keys("Desktops, from the keyboard", DESKTOP_KEYS), Place::Second);
            columns.add(&keys("More keys", MORE_KEYS), if most == 0 { Place::First } else { Place::Second });
        }
        if most > 0 {
            columns.add(&self.about(shape, reports), Place::First);
        }
        if most > 2 {
            columns.add(&keys("The same from the keyboard", SAME_KEYS), Place::First);
        } else {
            let mut links = Vec::new();
            if self.inner.backend.plasma("kcm_mouse") {
                links.push(plasma(&self.inner.view, "Mouse speed and buttons", "kcm_mouse"));
            }
            links.push(parts::link(None, "More keys for windows", None, "Desktop", "Desktop"));
            columns.add(&parts::section("Related", links), Place::First);
        }
    }

    fn two_fingers(&self, shape: &Shape, most: u8) -> gtk4::Box {
        let mut facts = Vec::new();
        if most > 1 {
            let items = TWO.iter().map(|(what, name, does)| (*what, *name, Does::Fixed(does))).collect();
            // With nothing else to show, the pictures may be large.
            facts = self.gestures(2, items, shape.layout, most == 2, false);
        }
        let weak = Rc::downgrade(&self.inner);
        let change = move |what: Setting| {
            if let Some(inner) = weak.upgrade().filter(|i| !i.filling.get()) {
                Page { inner }.set(what);
            }
        };
        let mut shown = self.inner.shown.borrow_mut();
        // Until KWin answers the controls are there, but cannot be used.
        let (natural, tap) = shape.can.unwrap_or((!shape.failed, !shape.failed));
        let ready = shape.can.is_some();
        if natural {
            let switch = parts::switch("Natural scrolling", false);
            let change = change.clone();
            switch.connect_active_notify(move |s| change(Setting::Natural(s.is_active())));
            facts.push(self.keep(parts::control("Natural scrolling", Some(NATURAL), &switch), &switch, "natural", ready));
            shown.natural = Some(switch);
        }
        if !shape.failed {
            let scale = gtk4::Scale::with_range(Orientation::Horizontal, 0.0, (SPEEDS.len() - 1) as f64, 1.0);
            scale.set_draw_value(false);
            scale.set_round_digits(0);
            scale.set_width_request(if shape.layout == Layout::Narrow { 110 } else { 220 });
            scale.set_valign(Align::Center);
            scale.update_property(&[accessible::Property::Label("Scroll speed")]);
            let change = change.clone();
            scale.connect_value_changed(move |s| {
                let speed = SPEEDS[(s.value().round() as usize).min(SPEEDS.len() - 1)];
                s.update_property(&[accessible::Property::ValueText(&speed_words(speed))]);
                change(Setting::Speed(speed));
            });
            let line = gtk4::Box::new(Orientation::Horizontal, 12);
            for (i, word) in ["Slower", "Faster"].into_iter().enumerate() {
                let word = parts::label(word, "t-small");
                word.set_ellipsize(gtk4::pango::EllipsizeMode::None);
                word.set_margin_top(4);
                line.append(&word);
                if i == 0 {
                    line.append(&scale);
                }
            }
            facts.push(self.keep(parts::control("Scroll speed", Some(SPEED), &line), &scale, "speed", ready));
            shown.speed = Some(scale);
        }
        if tap {
            let switch = parts::switch("Tap to click", false);
            switch.connect_active_notify(move |s| change(Setting::Tap(s.is_active())));
            facts.push(self.keep(parts::control("Tap to click", Some(tapping(most)), &switch), &switch, "tap", ready));
            shown.tap = Some(switch);
        }
        if shape.failed {
            facts.push(parts::sentence(NOT_READ));
        }
        parts::section(if most > 1 { "Two fingers" } else { "Scrolling and tapping" }, facts)
    }

    fn keep(&self, fact: Fact, control: &impl IsA<gtk4::Widget>, name: &str, ready: bool) -> Fact {
        control.set_widget_name(&format!("{}touchpad-{name}", parts::KEEP));
        control.set_sensitive(ready);
        fact
    }

    fn many_fingers(&self, fingers: u8, shape: &Shape) -> gtk4::Box {
        let list = gtk4::DropDown::from_strings(&SETS.map(|s| s.1));
        list.set_width_request(184);
        list.set_widget_name(&format!("{}touchpad-set-{fingers}", parts::KEEP));
        let said = format!("What swipes with {} fingers do", count(fingers));
        nizho_shell_common::a11y::name_drop_down(&list, &said);
        let weak = Rc::downgrade(&self.inner);
        list.connect_selected_notify(move |list| {
            let Some(inner) = weak.upgrade().filter(|i| !i.filling.get()) else { return };
            let Some((set, _)) = SETS.get(list.selected() as usize) else { return };
            inner.own[usize::from(fingers) - 3].set(*set == Set::Own);
            let to = inner.stored.borrow().with_set(fingers, *set);
            Page { inner }.save(to);
        });
        let mut facts = vec![parts::control("What swipes do", None, &list)];
        self.inner.shown.borrow_mut().sets.push((fingers, list));
        let mut items: Vec<_> = WAYS.iter().map(|way| (swipe(*way).1, swipe(*way).0, Does::Pick(*way))).collect();
        if fingers == 3 {
            items.extend(THREE.iter().map(|(what, name, does)| (*what, *name, Does::Fixed(does))));
        }
        facts.extend(self.gestures(fingers, items, shape.layout, false, true));
        parts::explained(if fingers == 3 { "Three fingers" } else { "Four fingers" }, Some(hand(fingers, shape.rows)), facts)
    }

    /// The lines of one group. `picks`: some of them can be changed, so the others keep the room
    /// of the small arrow, and the words stay in line.
    fn gestures(&self, fingers: u8, items: Vec<(Move, &'static str, Does)>, layout: Layout, large: bool, picks: bool) -> Vec<Fact> {
        let art = |what: Move, size: Size| {
            let art = gesture_art::gesture(fingers, what, size);
            art.set_margin_top(8);
            art.set_margin_bottom(8);
            art
        };
        if layout == Layout::Pairs {
            let mut items = items.into_iter().peekable();
            let mut out = Vec::new();
            while items.peek().is_some() {
                let line = gtk4::Box::builder().orientation(Orientation::Horizontal).spacing(16).homogeneous(true).build();
                for (what, name, does) in items.by_ref().take(2) {
                    let words = gtk4::Box::builder().orientation(Orientation::Vertical).hexpand(true).valign(Align::Center).build();
                    words.append(&parts::label(name, "t-small"));
                    match does {
                        Does::Pick(way) => words.append(&self.pick(fingers, way, true)),
                        Does::Fixed(does) => {
                            let does = parts::label(does, "t-dim");
                            does.set_tooltip_text(Some(&does.text()));
                            does.set_height_request(28);
                            words.append(&does);
                        }
                    }
                    let half = gtk4::Box::new(Orientation::Horizontal, 14);
                    half.append(&art(what, Size::Small));
                    half.append(&words);
                    line.append(&half);
                }
                out.push(parts::custom(line, 64));
            }
            return out;
        }
        let (size, height) = match layout {
            Layout::Narrow => (Size::Small, 64),
            _ if large => (Size::Large, 112),
            _ => (Size::Line, 80),
        };
        items.into_iter().map(|(what, name, does)| {
            let line = gtk4::Box::new(Orientation::Horizontal, if layout == Layout::Narrow { 14 } else { 20 });
            line.append(&art(what, size));
            let name = parts::paragraph(name, "t-body");

            let end: gtk4::Widget = match does {
                Does::Pick(way) => self.pick(fingers, way, layout == Layout::Narrow).upcast(),
                Does::Fixed(does) => {
                    let does = parts::paragraph(does, "t-dim");
                    if layout != Layout::Narrow {
                        does.set_xalign(1.0);
                        does.set_width_chars(does.text().chars().count() as i32);
                        does.set_margin_end(if picks { 22 } else { 0 });
                    }
                    does.upcast()
                }
            };
            if layout == Layout::Narrow {
                // Under one another: there is no room beside.
                let words = gtk4::Box::builder().orientation(Orientation::Vertical).hexpand(true).valign(Align::Center).build();
                words.append(&name);
                words.append(&end);
                line.append(&words);
            } else {
                name.set_hexpand(true);
                line.append(&name);
                end.set_valign(Align::Center);
                line.append(&end);
            }

            parts::custom(line, height)
        }).collect()
    }

    /// What a swipe does, as a button that opens the list of actions.
    fn pick(&self, fingers: u8, way: Way, under: bool) -> gtk4::MenuButton {
        let label = gtk4::Label::new(None);
        label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        let inside = gtk4::Box::new(Orientation::Horizontal, 8);
        inside.append(&label);
        inside.append(&parts::icon("caret-down", 14, "ic"));
        let button = gtk4::MenuButton::builder().child(&inside).valign(Align::Center).halign(if under { Align::Start } else { Align::End }).build();
        button.add_css_class("pick");
        if under {
            button.add_css_class("under");
        }
        button.set_widget_name(&format!("{}touchpad-{fingers}-{way:?}", parts::KEEP));
        let menu = gtk4::Popover::builder().has_arrow(false).halign(if under { Align::Start } else { Align::End }).build();
        menu.add_css_class("pick");
        // Filled when it opens, with what is set then.
        let weak = Rc::downgrade(&self.inner);
        menu.connect_show(move |menu| {
            if let Some(inner) = weak.upgrade() {
                Page { inner }.fill_menu(menu, fingers, way);
            }
        });
        button.set_popover(Some(&menu));
        self.inner.shown.borrow_mut().picks.push((fingers, way, label, button.clone()));
        button
    }

    fn fill_menu(&self, menu: &gtk4::Popover, fingers: u8, way: Way) {
        let stored = self.inner.stored.borrow().clone();
        let (now, shipped) = (stored.chosen(fingers, way), gestures::shipped(fingers, way, stored.rows));
        let current = now.or(shipped);
        let first: RefCell<Option<gtk4::Button>> = RefCell::default();
        let item = |words: &str, action: Option<Action>| {
            let (on, default) = (action == current, action == shipped);
            let line = gtk4::Box::new(Orientation::Horizontal, 8);
            let label = gtk4::Label::builder().label(words).xalign(0.0).hexpand(true).build();
            line.append(&label);
            if default {
                let mark = parts::label("Default", "t-small");
                mark.set_ellipsize(gtk4::pango::EllipsizeMode::None);
                line.append(&mark);
            }
            if on {
                line.append(&parts::icon("check", 16, "ic-hi"));
            }
            let button = gtk4::Button::builder().child(&line).accessible_role(gtk4::AccessibleRole::MenuItemRadio).build();
            let said = if default { format!("{words}, default") } else { words.to_string() };
            button.update_property(&[accessible::Property::Label(&said)]);
            button.update_state(&[accessible::State::Checked(if on { gtk4::AccessibleTristate::True } else { gtk4::AccessibleTristate::False })]);
            if on {
                button.add_css_class("on");
                first.replace(Some(button.clone()));
            }
            let (weak, menu) = (Rc::downgrade(&self.inner), menu.downgrade());
            button.connect_clicked(move |_| {
                if let Some(menu) = menu.upgrade() {
                    menu.popdown();
                }
                if let Some(inner) = weak.upgrade() {
                    let to = inner.stored.borrow().with(fingers, way, action);
                    inner.own[usize::from(fingers) - 3].set(false);
                    Page { inner }.save(to);
                }
            });
            button
        };
        let sides = gtk4::Box::new(Orientation::Horizontal, 12);
        for groups in MENU {
            let side = gtk4::Box::new(Orientation::Vertical, 0);
            side.set_width_request(212);
            for (i, (title, actions)) in groups.iter().enumerate() {
                let title_label = parts::heading(title, "t-head");
                title_label.set_margin_top(if i == 0 { 6 } else { 14 });
                title_label.set_margin_bottom(4);
                title_label.set_margin_start(8);
                side.append(&title_label);
                if *title == "Desktops" && shipped.is_none() {
                    side.append(&item(gestures::shipped_label(fingers, way, stored.rows), None));
                }
                for action in *actions {
                    side.append(&item(action.label(), Some(*action)));
                }
            }
            sides.append(&side);
        }
        let rule = gtk4::Box::new(Orientation::Horizontal, 0);
        rule.add_css_class("rule");
        let all = gtk4::Box::new(Orientation::Vertical, 8);
        all.append(&sides);
        all.append(&rule);
        all.append(&item(Action::Nothing.label(), Some(Action::Nothing)));
        menu.set_child(Some(&all));
        if let Some(button) = first.take() {
            button.grab_focus();
        }
    }

    fn about(&self, shape: &Shape, most: u8) -> gtk4::Box {
        let mut facts: Vec<Fact> = shape.names.iter().filter(|n| !n.is_empty()).map(|name| parts::long_fact("Name", name)).collect();
        facts.push(parts::fact("Fingers it reports", &if most > 2 { format!("Up to {most}") } else { most.to_string() }));
        if self.inner.backend.plasma(devices::TOUCHPAD_MODULE) {
            facts.push(plasma(&self.inner.view, "Pointer speed, right-click and dragging", devices::TOUCHPAD_MODULE));
        }
        parts::section(if shape.names.len() > 1 { "These touchpads" } else { "This touchpad" }, facts)
    }

    /// Puts what is set into the controls that are there.
    fn fill(&self) {
        let inner = &self.inner;
        inner.filling.set(true);
        let stored = inner.stored.borrow().clone();
        let shown = inner.shown.borrow();
        for (fingers, way, label, button) in &shown.picks {
            let does = stored.label(*fingers, *way);
            label.set_text(does);
            let said = format!("{} with {} fingers: {does}", swipe(*way).0, count(*fingers));
            button.update_property(&[accessible::Property::Label(&said)]);
            // The button inside is what takes the keyboard.
            if let Some(inside) = button.first_child() {
                inside.update_property(&[accessible::Property::Label(&said)]);
            }
        }
        for (fingers, list) in &shown.sets {
            let set = if inner.own[usize::from(*fingers) - 3].get() { Set::Own } else { stored.set(*fingers) };
            list.set_selected(SETS.iter().position(|s| s.0 == set).unwrap_or(0) as u32);
        }
        let pads = inner.pads.borrow();
        let pads = pads.as_ref().and_then(|p| p.as_ref().ok()).map(Vec::as_slice).unwrap_or_default();
        // While something is on its way to KWin the controls stay where the person put them.
        if !inner.setting.get() && inner.queue.borrow().is_empty() {
            if let (Some(switch), Some(on)) = (&shown.natural, pads.iter().find_map(|p| p.natural)) {
                switch.set_active(on);
            }
            if let (Some(switch), Some(on)) = (&shown.tap, pads.iter().find_map(|p| p.tap)) {
                switch.set_active(on);
            }
            if let (Some(scale), Some(pad)) = (&shown.speed, pads.first()) {
                scale.set_value(step_of(pad.speed) as f64);
                scale.update_property(&[accessible::Property::ValueText(&speed_words(pad.speed))]);
            }
        }
        inner.reset.set_visible(!inner.touchpads.borrow().is_empty() && (stored.changed() || pads.iter().any(Pad::changed)));
        inner.filling.set(false);
    }
}

enum Does {
    Fixed(&'static str),
    Pick(Way),
}

fn count(fingers: u8) -> &'static str {
    if fingers == 3 { "three" } else { "four" }
}

/// A line that opens one page of Plasma's settings.
fn plasma(from: &impl IsA<gtk4::Widget>, name: &str, module: &'static str) -> Fact {
    let from = from.upcast_ref::<gtk4::Widget>().downgrade();
    parts::opens(name, PLASMA, move || {
        if let Some(from) = from.upgrade() { parts::open_app(&from, "System Settings", &["systemsettings", module]); }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake;
    use nizho_shell_common::gestures::ACTIONS;

    #[test]
    fn every_key_named_here_was_pressed_according_to_the_shortcuts_page() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/SHORTCUTS.md")).unwrap();
        for (what, keys) in SAME_KEYS.iter().chain(WINDOW_KEYS).chain(DESKTOP_KEYS).chain(MORE_KEYS) {
            let keys = if *keys == "Ctrl + F1 or F2" { "Ctrl + F1, F2".into() } else { keys.replace(" or ", " / ") };
            assert!(text.lines().any(|l| l.starts_with(&format!("| {keys} |")) && l.contains("| Pressed")), "{what}: {keys}");
        }
    }

    #[test]
    fn the_list_offers_every_action_once() {
        let mut offered: Vec<_> = MENU.iter().flat_map(|side| side.iter()).flat_map(|group| group.1).map(|a| a.word()).collect();
        offered.push(Action::Nothing.word());
        let mut all: Vec<_> = ACTIONS.iter().map(|a| a.1).collect();
        offered.sort();
        all.sort();
        assert_eq!(offered, all);
    }

    #[test]
    fn a_page_for_desktops_never_calls_them_anything_else() {
        let texts = [NATURAL, SPEED, NO_SWIPES, TWO_ONLY, ONE_ONLY, NO_PAD, NOT_READ, NOT_SAVED, RESET_ASK, RESET_ALL, hand(3, 1), hand(4, 1)];
        let named = MENU.iter().flat_map(|s| s.iter()).map(|g| g.0).chain(ACTIONS.iter().map(|a| a.2)).chain(SAME_KEYS.iter().chain(DESKTOP_KEYS).map(|k| k.0));
        for text in texts.into_iter().chain(named) {
            assert!(!text.to_lowercase().contains("space") && !text.contains("workspace"), "{text}");
        }
    }

    #[test]
    fn the_words_about_the_hand_are_true_for_rows_of_desktops_too() {
        assert!(hand(3, 1).contains("down shows the desktop at once"));
        for text in [hand(3, 1), hand(4, 1)] {
            // The two that desktop/kwin-gestures/decision.h hands to KWin (wayInKWin), by the names in the menu.
            assert!(text.contains(Action::ShowWindows.label()) && text.contains(Action::DesktopGrid.label()), "{text}");
        }
        assert_eq!(hand(3, 2), hand(4, 1));
    }

    #[test]
    fn the_shipped_scrolling_direction_is_read_from_the_systems_own_file() {
        let nizho = "[Mouse]\ncursorTheme=x\n[Libinput][Defaults][Touchpad]\nNaturalScroll=true\n[Libinput][1][2][x]\nNaturalScroll=false\n";
        assert_eq!(shipped(nizho, "NaturalScroll"), Some(true));
        assert_eq!(shipped(nizho, "TapToClick"), None);
        assert_eq!(shipped("", "NaturalScroll"), None);
    }

    fn answer(change: impl Fn(&glib::VariantDict)) -> glib::VariantDict {
        let all = glib::VariantDict::new(None);
        for (name, on) in [("touchpad", true), ("supportsNaturalScroll", true), ("naturalScroll", true), ("naturalScrollEnabledByDefault", false),
                           ("tapToClick", false), ("tapToClickEnabledByDefault", true)] {
            all.insert(name, on);
        }
        all.insert("name", "ELAN\n Touchpad");
        all.insert("tapFingerCount", 3i32);
        all.insert("scrollFactor", 0.5f64);
        change(&all);
        all
    }

    #[test]
    fn kwins_answer_becomes_a_touchpad() {
        let system = "[Libinput][Defaults][Touchpad]\nNaturalScroll=true\n";
        let pad = pad_of("event5", &answer(|_| {}), system).unwrap();
        assert_eq!((pad.name.as_str(), pad.natural, pad.tap, pad.speed), ("ELAN Touchpad", Some(true), Some(false), 0.5));
        assert_eq!((pad.natural_default, pad.tap_default), (true, true));
        assert!(pad.changed());
        // Without Nizho's file the device's own default counts.
        assert!(!pad_of("event5", &answer(|_| {}), "").unwrap().natural_default);
        // A mouse is not a touchpad; what a touchpad cannot do is not offered.
        assert!(pad_of("event6", &answer(|a| a.insert("touchpad", false)), system).is_none());
        let plain = pad_of("event5", &answer(|a| { a.insert("supportsNaturalScroll", false); a.insert("tapFingerCount", 0i32); }), system).unwrap();
        assert_eq!((plain.natural, plain.tap), (None, None));
        assert_eq!(Setting::Default.properties(&plain).len(), 1);
    }

    #[test]
    fn back_to_default_sets_all_three_by_kwins_names() {
        let pad = pad_of("event5", &answer(|_| {}), "[Libinput][Defaults][Touchpad]\nNaturalScroll=true\n").unwrap();
        let set: Vec<_> = Setting::Default.properties(&pad).into_iter().map(|(n, v)| (n, v.type_().as_str().to_string())).collect();
        assert_eq!(set, [("naturalScroll", "b".to_string()), ("tapToClick", "b".into()), ("scrollFactor", "d".into())]);
        assert!(RESET_ALL.contains("natural scrolling, scroll speed and tap to click"));
    }

    #[test]
    fn the_scroll_speed_has_plasmas_steps() {
        assert_eq!(SPEEDS[step_of(1.0)], 1.0);
        assert_eq!(step_of(0.1), 0);
        assert_eq!(step_of(99.0), SPEEDS.len() - 1);
        // One in between, set by hand, is shown at the nearest.
        assert_eq!(SPEEDS[step_of(0.55)], 0.5);
        assert_eq!(speed_words(1.0), "usual speed");
        assert_eq!(speed_words(1.5), "1.5 times the usual speed");
    }

    fn settle() {
        let context = glib::MainContext::default();
        for _ in 0..200 {
            context.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn all(widget: &gtk4::Widget, out: &mut Vec<gtk4::Widget>) {
        out.push(widget.clone());
        let mut child = widget.first_child();
        while let Some(c) = child {
            all(&c, out);
            child = c.next_sibling();
        }
    }

    /// The words on the page, without those of closed lists.
    fn words(page: &Page) -> String {
        let mut widgets = Vec::new();
        all(page.widget().upcast_ref(), &mut widgets);
        widgets.iter().filter(|w| w.is_mapped()).filter_map(|w| w.downcast_ref::<gtk4::Label>()).map(|l| l.text().to_string()).collect::<Vec<_>>().join(" | ")
    }

    fn named<T: IsA<gtk4::Widget>>(page: &Page, name: &str) -> T {
        let mut widgets = Vec::new();
        all(page.widget().upcast_ref(), &mut widgets);
        widgets.into_iter().find(|w| w.widget_name() == format!("{}touchpad-{name}", parts::KEEP)).and_downcast().unwrap_or_else(|| panic!("no {name}"))
    }

    fn choose(page: &Page, swipe: &str, action: &str) {
        let button: gtk4::MenuButton = named(page, swipe);
        button.popup();
        settle();
        let mut widgets = Vec::new();
        all(button.popover().unwrap().upcast_ref(), &mut widgets);
        let item = widgets.into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok()).find(|b| {
            let mut inside = Vec::new();
            all(b.upcast_ref(), &mut inside);
            inside.iter().any(|w| w.downcast_ref::<gtk4::Label>().is_some_and(|l| l.text() == action))
        });
        item.unwrap_or_else(|| panic!("no {action}")).emit_clicked();
        settle();
    }

    fn window(page: &Page) -> gtk4::Window {
        let window = gtk4::Window::builder().default_width(1000).default_height(700).child(page.widget()).build();
        window.present();
        settle();
        window
    }

    #[test]
    #[ignore = "requires a display; run alone: GTK allows one test thread"]
    fn the_page_reads_shows_and_saves_what_is_chosen() {
        adw::init().expect("GTK display");
        parts::install_css();
        let backend = Arc::new(fake::Touchpad::new(5));
        let page = Page::new(backend.clone());
        let shown = window(&page);
        let calls = || std::mem::take(&mut *backend.calls.lock().unwrap());
        assert!(calls().is_empty(), "showing the page changes nothing");
        assert!(!page.inner.reset.is_visible());
        // Up with three and with four fingers, the keys, and the sentence above each list of swipes.
        assert_eq!(words(&page).matches("Show all windows").count(), 5);

        // One direction: that word is written, the set becomes "Choose each one", and a way back is offered.
        choose(&page, "3-Up", "Volume up");
        assert_eq!(calls(), ["--key ThreeUp VolumeUp"]);
        assert_eq!(named::<gtk4::DropDown>(&page, "set-3").selected(), 4);
        assert_eq!(named::<gtk4::DropDown>(&page, "set-4").selected(), 0);
        assert!(page.inner.reset.is_visible());
        assert!(words(&page).contains("Volume up"));
        // The default again: the word goes.
        choose(&page, "3-Up", "Show all windows");
        assert_eq!(calls(), ["--key ThreeUp --delete"]);
        assert_eq!(named::<gtk4::DropDown>(&page, "set-3").selected(), 0);
        assert!(!page.inner.reset.is_visible());

        // A set, then "Choose each one", which keeps the choices.
        named::<gtk4::DropDown>(&page, "set-3").set_selected(2);
        settle();
        assert_eq!(calls().len(), 4);
        assert!(words(&page).contains("Previous track"));
        named::<gtk4::DropDown>(&page, "set-3").set_selected(4);
        settle();
        assert!(calls().is_empty());
        assert_eq!(named::<gtk4::DropDown>(&page, "set-3").selected(), 4);

        // KWin's three.
        named::<gtk4::Switch>(&page, "natural").set_active(false);
        settle();
        named::<gtk4::Scale>(&page, "speed").set_value(6.0);
        settle();
        assert_eq!(calls(), ["Natural(false)", "Speed(2.0)"]);
        assert!(!named::<gtk4::Switch>(&page, "natural").is_active());

        // Everything back, swipes and scrolling.
        page.reset();
        settle();
        let mut reset = calls();
        reset.sort();
        assert_eq!(reset, ["--key ThreeDown --delete", "--key ThreeLeft --delete", "--key ThreeRight --delete", "--key ThreeUp --delete", "Default"]);
        assert!(named::<gtk4::Switch>(&page, "natural").is_active());
        assert_eq!(named::<gtk4::Scale>(&page, "speed").value(), 4.0);
        assert!(!page.inner.reset.is_visible());

        // Changed elsewhere while the page was away.
        backend.kwinrc.lock().unwrap().push_str("[NizhoGestures]\nEnabled=false\n");
        page.widget().set_visible(false);
        settle();
        page.widget().set_visible(true);
        settle();
        assert_eq!(named::<gtk4::DropDown>(&page, "set-3").selected(), 3);

        // The layout changes with the window; what is set stays.
        for class in ["wide", "narrow"] {
            shown.add_css_class(class);
            settle();
            assert_eq!(named::<gtk4::DropDown>(&page, "set-3").selected(), 3, "{class}");
            shown.remove_css_class(class);
        }

        // KWin does not answer: no switches that would lie.
        backend.pad.lock().unwrap().take();
        page.read();
        settle();
        assert!(words(&page).contains(NOT_READ) && !words(&page).contains("Tap to click"));
        assert!(calls().is_empty());
        shown.destroy();

        // Two fingers, and none.
        let page = Page::new(Arc::new(fake::Touchpad::new(2)));
        let shown = window(&page);
        let said = words(&page);
        assert!(said.contains(TWO_ONLY) && said.contains("Windows, from the keyboard") && !said.contains("Three fingers") && said.contains("The tap with two fingers"), "{said}");
        shown.destroy();
        let page = Page::new(Arc::new(fake::Touchpad::new(0)));
        let shown = window(&page);
        let said = words(&page);
        assert!(said.contains(NO_PAD) && !said.contains("Scroll speed") && said.contains("More keys"), "{said}");
        shown.destroy();
    }
}
