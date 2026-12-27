//! Settings, Sound: the devices and which one is in use, volume and mute, the
//! apps playing on a device, a test sound, and what to do when there is none.
//! Everything shown comes from the last read of PipeWire (nizho_sound::graph).

use crate::parts::{self, Item, Kind as Button};
use crate::split::{Group, Split};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{accessible::Property, Align, Orientation};
use libadwaita as adw;
use libadwaita::prelude::*;
use nizho_sound::graph::{self, Change, Device, Direction, Graph, Kind, Link, Plugged, Stream};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// Where the page reads from and writes to. A preview gives its own.
pub trait Backend: Send + Sync {
    fn read(&self) -> Result<Graph, String>;
    fn device(&self, direction: Direction, node: &str, change: Change) -> Result<Graph, String>;
    fn stream(&self, serial: u64, change: Change) -> Result<Graph, String>;
    fn test(&self, node: &str) -> Result<(), String>;
    /// Whether the program that plays the test sound is on this computer.
    fn can_test(&self) -> bool {
        true
    }
}

pub struct PipeWire;

impl Backend for PipeWire {
    fn read(&self) -> Result<Graph, String> {
        graph::read()
    }
    fn device(&self, direction: Direction, node: &str, change: Change) -> Result<Graph, String> {
        graph::change(direction, node, change)
    }
    fn stream(&self, serial: u64, change: Change) -> Result<Graph, String> {
        graph::change_stream(serial, change)
    }
    fn test(&self, node: &str) -> Result<(), String> {
        graph::play_test(node)
    }
    fn can_test(&self) -> bool {
        std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|d| d.join("pw-play").is_file()))
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Request {
    Read,
    Device(Direction, String, Change),
    Stream(u64, Change),
    Test(String),
}

impl Request {
    /// A newer request for the same control replaces the one still waiting.
    fn replaces(&self, other: &Request) -> bool {
        use Request::*;
        let same = |a: &Change, b: &Change| std::mem::discriminant(a) == std::mem::discriminant(b);
        match (self, other) {
            (Read, Read) => true,
            (Device(d, n, c), Device(e, m, f)) => d == e && (n == m || *c == Change::MakeDefault) && same(c, f),
            (Stream(s, c), Stream(t, f)) => s == t && same(c, f),
            (Test(_), Test(_)) => true,
            _ => false,
        }
    }
}

// ── what is shown, worked out without any widget ────────────────────────────

fn key(device: &Device) -> String {
    format!("{}:{}", if device.direction == Direction::Output { "out" } else { "in" }, device.node)
}

fn device_icon(device: &Device) -> &'static str {
    match device.kind {
        Kind::Speakers => "speaker-high",
        Kind::Headphones => "headphones",
        Kind::Headset => "headset",
        Kind::Screen => "monitor",
        Kind::Microphone => "microphone",
    }
}

fn gone(device: &Device) -> bool {
    device.plugged == Plugged::No
}

/// The line under a device in the list.
fn row_line(device: &Device) -> Option<String> {
    let muted = device.muted == Some(true);
    let state = if gone(device) {
        Some(if device.is_default { "In use, not connected" } else { "Not connected" })
    } else if device.is_default {
        Some(if device.direction == Direction::Output { "Sound plays here" } else { "Used by default" })
    } else {
        None
    };
    match state {
        Some(state) => Some(if muted { format!("{state}, muted") } else { state.into() }),
        None if muted => Some("Muted".into()),
        None => device.volume.map(|v| format!("Volume {}", percent(v))),
    }
}

/// `open` has its own button on its page, so its row has none.
fn item(device: &Device, open: bool) -> Item {
    let mut item = Item::new(&key(device), device_icon(device), &device.name);
    item.sub = row_line(device);
    if !device.is_default && !gone(device) && !open {
        let words = if device.direction == Direction::Output { "Play sound here" } else { "Use this microphone" };
        item.button = Some(("Use", format!("{words}: {}", device.name)));
    }
    item
}

/// The heading of the other kind's default device, beside the page's own.
fn other_title(output: bool) -> &'static str {
    if output { "Default microphone" } else { "Sound plays on" }
}

/// The sentence under the device's name.
fn about(device: &Device) -> &'static str {
    let output = device.direction == Direction::Output;
    match (device.is_default, gone(device)) {
        (true, true) if output => "Sound is sent here, but nothing is connected.",
        (_, true) => "Not connected.",
        (true, false) if output && device.muted == Some(true) => "Sound plays here. Muted.",
        (true, false) if output => "Sound plays here.",
        (false, false) if output => "Not the device sound normally plays on.",
        (true, false) => "The microphone used by default.",
        (false, false) => "Not the default microphone.",
    }
}

/// Nizho's own plain words for a part of this computer ("Built-in speakers", "Microphone")
/// read as words; a product's name and a numbered screen stay as they are.
fn generic(device: &Device) -> bool {
    device.name != device.full && !device.name.starts_with("Screen")
}

/// The name as it stands inside a heading.
fn within(device: &Device) -> String {
    let mut letters = device.name.chars();
    match letters.next() {
        Some(first) if generic(device) => first.to_lowercase().chain(letters).collect(),
        _ => device.name.clone(),
    }
}

fn about_title(device: &Device) -> String {
    format!("About {}{}", if generic(device) { "the " } else { "" }, within(device))
}

fn percent(volume: f64) -> String {
    format!("{}%", (volume * 100.0).round() as i64)
}

/// Every device, those with nothing plugged in too.
fn every(graph: &Graph) -> impl Iterator<Item = &Device> {
    graph.outputs.iter().chain(&graph.not_connected).chain(&graph.inputs)
}

/// The row to open: the one already open while it is in the list, else where sound plays.
/// `away`: the outputs with nothing plugged in are in the list.
fn choose<'a>(graph: &'a Graph, wanted: Option<&str>, away: bool) -> Option<&'a Device> {
    let listed = || graph.outputs.iter().chain(graph.not_connected.iter().filter(move |_| away)).chain(&graph.inputs);
    listed().find(|d| Some(key(d).as_str()) == wanted)
        .or_else(|| graph.outputs.iter().find(|d| d.is_default))
        .or_else(|| listed().next())
}

fn other(direction: Direction) -> Direction {
    if direction == Direction::Output { Direction::Input } else { Direction::Output }
}

fn playing_on<'a>(graph: &'a Graph, device: &Device) -> Vec<&'a Stream> {
    if device.direction != Direction::Output {
        return Vec::new();
    }
    graph.streams.iter().filter(|s| s.outputs.contains(&device.node)).collect()
}

/// The device of the other direction that is in use; it stands beside the open one.
fn beside<'a>(graph: &'a Graph, device: &Device) -> Option<&'a Device> {
    let list = if device.direction == Direction::Output { &graph.inputs } else { &graph.outputs };
    list.iter().find(|d| d.is_default)
}

fn connection(device: &Device) -> Option<&'static str> {
    Some(match device.link? {
        Link::BuiltIn => "Built in",
        Link::Bluetooth => "Bluetooth",
        Link::Usb => "USB",
        Link::Screen => "HDMI or DisplayPort",
    })
}

fn kind_word(device: &Device) -> Option<&'static str> {
    if !device.kind_reported {
        return None;
    }
    Some(match device.kind {
        Kind::Speakers => "Speakers",
        Kind::Headphones => "Headphones",
        Kind::Headset => "Headset",
        // The connection line already says it is a screen.
        Kind::Screen => return None,
        Kind::Microphone => "Microphone",
    })
}

fn channels(device: &Device) -> Option<String> {
    let count = device.channels?;
    let at: Vec<&str> = device.positions.iter().map(String::as_str).collect();
    Some(match (count, at.as_slice()) {
        (1, _) => "1, mono".into(),
        (2, ["FL", "FR"]) => "2, left and right".into(),
        _ => count.to_string(),
    })
}

/// What the sound service says about a device. What it does not say has no line.
fn known(device: &Device) -> Vec<(&'static str, String)> {
    let part = if device.direction == Direction::Output { "Plays through" } else { "Records through" };
    [("Connection", connection(device).map(str::to_owned)), ("Kind", kind_word(device).map(str::to_owned)),
     (part, device.port.clone()), ("Channels", channels(device)),
     ("Full name", (device.full != device.name).then(|| device.full.clone()))]
        .into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
        .collect()
}

fn recording(graph: &Graph, device: &Device) -> String {
    let mut apps: Vec<&str> = graph.recordings.iter().filter(|r| r.inputs.contains(&device.node)).map(|r| r.app.as_str()).collect();
    apps.dedup();
    if apps.is_empty() { "None seen".into() } else { apps.join(", ") }
}

const HEAR_NOTHING: [&str; 3] = [
    "Check Mute and the volume, for this device and for the app.",
    "The list marks the device that sound plays on.",
    "Headphones and speakers can have a volume or mute button of their own.",
];

const NOT_HEARD: [&str; 3] = [
    "Check Mute and the volume of the microphone in use.",
    "The app can have its own microphone choice and mute button.",
    "An app from App Library also needs access to sound. See App permissions.",
];

const WAYS: [(&str, &str); 4] = [
    ("Cable", "Headphones or speakers in the sound socket."),
    ("Bluetooth", "Pair headphones or a speaker."),
    ("Screen", "A screen with speakers, on HDMI or DisplayPort."),
    ("USB", "A USB headset or speaker."),
];

/// Something asked for that did not work.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Trouble {
    Test,
    Change,
}

impl Trouble {
    fn words(self) -> (&'static str, &'static str) {
        match self {
            Trouble::Test => ("Couldn’t play the sound", "Check that the device is connected, then press Play a sound again."),
            Trouble::Change => ("The change may not have worked", "That change could not be confirmed. What you see was read again."),
        }
    }
}

/// How much room the page has: everything in one column, a panel beside it, or two
/// columns and the panel (a whole screen).
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
enum Room {
    #[default]
    One,
    Panel,
    Two,
}

/// The page widths from which there is room for the panel, and for two columns beside it.
const PANEL_FROM: i32 = 1220;
const TWO_FROM: i32 = 1520;
/// The height of the name over the first column, so that its first line is at 84 px.
const NAME_AREA: i32 = 80;

/// Everything that decides which controls exist. Volumes are left out: they move under
/// the person's hand without a rebuild.
fn shape(graph: &Graph, open: &str, problem: Option<Trouble>) -> String {
    let mut graph = graph.clone();
    let devices = graph.outputs.iter_mut().chain(&mut graph.not_connected).chain(&mut graph.inputs);
    devices.for_each(|d| d.volume = d.volume.map(|_| 0.0));
    graph.streams.iter_mut().for_each(|s| s.volume = s.volume.map(|_| 0.0));
    format!("{open}|{problem:?}|{graph:?}")
}

fn stacked(parts: Vec<gtk4::Widget>, gap: i32) -> gtk4::Box {
    let column = gtk4::Box::new(Orientation::Vertical, gap);
    parts.iter().for_each(|part| column.append(part));
    column
}

// ── the page ────────────────────────────────────────────────────────────────

struct Slider {
    scale: gtk4::Scale,
    value: gtk4::Label,
    /// Set while the page itself moves the slider.
    silent: Rc<Cell<bool>>,
}

struct Inner {
    backend: Arc<dyn Backend>,
    root: gtk4::Box,
    split: Split,
    graph: RefCell<Option<Result<Graph, String>>>,
    selected: RefCell<Option<String>>,
    shown_shape: RefCell<String>,
    shown_list: RefCell<Vec<Item>>,
    /// The outputs with nothing plugged in are in the list.
    away: Cell<bool>,
    room: Cell<Room>,
    sliders: RefCell<HashMap<String, Slider>>,
    problem: Cell<Option<Trouble>>,
    queue: RefCell<Vec<Request>>,
    busy: Cell<bool>,
    open_bluetooth: RefCell<Box<dyn Fn()>>,
}

#[derive(Clone)]
pub struct Sound {
    inner: Rc<Inner>,
}

impl Sound {
    pub fn new(backend: Arc<dyn Backend>) -> Sound {
        let split = Split::plain("Sound");
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        let page = Sound {
            inner: Rc::new(Inner {
                backend,
                root,
                split,
                graph: RefCell::new(None),
                selected: RefCell::new(None),
                shown_shape: RefCell::new(String::new()),
                shown_list: RefCell::new(Vec::new()),
                away: Cell::new(false),
                room: Cell::new(Room::One),
                sliders: RefCell::new(HashMap::new()),
                problem: Cell::new(None),
                queue: RefCell::new(Vec::new()),
                busy: Cell::new(false),
                open_bluetooth: RefCell::new(Box::new(|| {
                    let _ = std::process::Command::new("nizho-bluetooth").spawn();
                })),
            }),
        };
        let weak = Rc::downgrade(&page.inner);
        page.inner.split.on_chosen(move |key| {
            let Some(inner) = weak.upgrade() else { return };
            if key == "act:toggle" {
                inner.away.set(!inner.away.get());
            } else if key.starts_with(parts::ACT) {
                return;
            } else {
                inner.selected.replace(Some(key.to_string()));
                inner.problem.set(None);
            }
            Sound { inner }.render();
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.split.on_button(move |wanted| {
            let Some(inner) = weak.upgrade() else { return };
            let device = inner.graph.borrow().as_ref().and_then(|g| g.as_ref().ok()).and_then(|g| every(g).find(|d| key(d) == wanted).map(|d| (d.direction, d.node.clone())));
            if let Some((direction, node)) = device {
                Sound { inner }.ask(Request::Device(direction, node, Change::MakeDefault));
            }
        });

        // The page's own width says how much stands side by side.
        let bin = adw::BreakpointBin::new();
        bin.set_size_request(360, 200);
        bin.set_vexpand(true);
        bin.set_child(Some(page.inner.split.widget()));
        let from = |width: i32| {
            let at = adw::Breakpoint::new(adw::BreakpointCondition::parse(&format!("min-width: {width}px")).expect("condition"));
            bin.add_breakpoint(at.clone());
            at
        };
        let (panel, two) = (from(PANEL_FROM), from(TWO_FROM));
        let weak = Rc::downgrade(&page.inner);
        bin.connect_current_breakpoint_notify(move |bin| {
            let now = bin.current_breakpoint();
            let room = if now.as_ref() == Some(&two) { Room::Two } else if now.as_ref() == Some(&panel) { Room::Panel } else { Room::One };
            // Not while GTK is still handing out the sizes.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(inner) = weak.upgrade() {
                    inner.room.set(room);
                    inner.split.set_list_width(room == Room::Two);
                    Sound { inner }.render();
                }
            });
        });
        page.inner.root.append(&bin);
        page.render();
        // Devices are read only while the page is on the screen.
        let weak = Rc::downgrade(&page.inner);
        page.inner.root.connect_map(move |_| {
            let Some(inner) = weak.upgrade() else { return };
            Sound { inner: inner.clone() }.ask(Request::Read);
            let weak = Rc::downgrade(&inner);
            glib::timeout_add_seconds_local(2, move || match weak.upgrade() {
                Some(inner) if inner.root.is_mapped() => {
                    if !inner.busy.get() {
                        Sound { inner }.ask(Request::Read);
                    }
                    glib::ControlFlow::Continue
                }
                _ => glib::ControlFlow::Break,
            });
        });
        page
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.inner.root
    }

    /// The window folds this with its own columns.
    pub fn split(&self) -> &Split {
        &self.inner.split
    }

    /// What "Open Bluetooth" does; the Settings window shows its own page.
    #[allow(dead_code)] // used by the tests
    pub fn on_open_bluetooth(&self, call: impl Fn() + 'static) {
        *self.inner.open_bluetooth.borrow_mut() = Box::new(call);
    }

    fn ask(&self, request: Request) {
        let mut queue = self.inner.queue.borrow_mut();
        queue.retain(|waiting| !request.replaces(waiting));
        queue.push(request);
        drop(queue);
        self.next();
    }

    /// One command at a time, off the interface's thread.
    fn next(&self) {
        let inner = self.inner.clone();
        if inner.busy.get() || inner.queue.borrow().is_empty() {
            return;
        }
        let request = inner.queue.borrow_mut().remove(0);
        inner.busy.set(true);
        let backend = inner.backend.clone();
        glib::spawn_future_local(async move {
            let asked = request.clone();
            let answer = gtk4::gio::spawn_blocking(move || match asked {
                Request::Read => Some(backend.read()),
                Request::Device(d, node, change) => Some(backend.device(d, &node, change)),
                Request::Stream(serial, change) => Some(backend.stream(serial, change)),
                Request::Test(node) => backend.test(&node).err().map(Err),
            })
            .await
            .unwrap_or_else(|_| Some(Err("The sound task stopped".into())));
            inner.busy.set(false);
            let page = Sound { inner };
            match answer {
                Some(Ok(graph)) => {
                    if request != Request::Read {
                        page.inner.problem.set(None);
                    }
                    page.show(Ok(graph));
                }
                Some(Err(e)) if request == Request::Read => page.show(Err(e)),
                Some(Err(_)) => {
                    page.inner.problem.set(Some(if matches!(request, Request::Test(_)) { Trouble::Test } else { Trouble::Change }));
                    page.ask(Request::Read);
                }
                None => {}
            }
            page.next();
        });
    }

    /// Draws one reading.
    pub fn show(&self, graph: Result<Graph, String>) {
        self.inner.graph.replace(Some(graph));
        self.render();
    }

    fn render(&self) {
        let graph = self.inner.graph.borrow().clone();
        match graph {
            None => self.without_devices("reading", None, vec![parts::note("", "Reading the sound devices.").upcast()], Vec::new()),
            Some(Err(_)) => {
                let again = self.look_again(Button::Ink);
                let strip = parts::strip("warning-circle", "Can’t read the sound devices", "The sound service didn’t answer. Nothing is shown until it does.", &[&again]);
                self.without_devices("unreadable", Some("No devices to show"), vec![strip.upcast(), self.ways(100, None).upcast()], vec![self.related().upcast()]);
            }
            Some(Ok(graph)) if every(&graph).next().is_none() => self.none(&graph),
            Some(Ok(graph)) => self.devices(&graph),
        }
    }

    fn look_again(&self, kind: Button) -> gtk4::Button {
        let button = parts::button("Look again", kind, None);
        button.add_css_class("pg");
        button.set_widget_name("k:again");
        let weak = Rc::downgrade(&self.inner);
        button.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Sound { inner }.ask(Request::Read);
            }
        });
        button
    }

    fn none(&self, graph: &Graph) {
        let bluetooth = parts::button("Open Bluetooth", Button::Ink, None);
        bluetooth.set_widget_name("k:bluetooth");
        let weak = Rc::downgrade(&self.inner);
        bluetooth.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                (inner.open_bluetooth.borrow())();
            }
        });
        let again = self.look_again(Button::Quiet);
        let cards = if graph.cards == 0 { "None".to_string() } else { graph.cards.to_string() };
        let strip = parts::strip("speaker-x", "No sound device found", "Connect headphones or a speaker. They appear here when the computer sees them.", &[&again, &bluetooth]);
        self.without_devices(&format!("none:{cards}"), Some("None found"), vec![strip.upcast(), self.ways(158, Some(cards)).upcast()], vec![self.related().upcast()]);
    }

    fn ways(&self, name_width: i32, cards: Option<String>) -> gtk4::Box {
        let mut list: Vec<(&str, String)> = WAYS.iter().map(|(name, how)| (*name, how.to_string())).collect();
        list.extend(cards.map(|cards| ("Sound cards found", cards)));
        parts::facts("Ways to connect", &list, &[], name_width, self.inner.room.get() == Room::Two)
    }

    fn related(&self) -> gtk4::Box {
        let wide = self.inner.room.get() == Room::Two;
        parts::links("Related", vec![
            parts::go("bluetooth", "Connect or forget headphones", "Bluetooth", "Bluetooth", wide),
            parts::go("app-window", "What each app can reach", "App permissions", "Privacy/permissions", wide),
            parts::go("headset", "Before a call", "Meeting mode", "Meeting mode", wide),
        ])
    }

    fn list(&self, graph: &Graph, open: Option<&str>, nothing: &str) {
        let inner = &self.inner;
        let is_open = |d: &Device| open == Some(key(d).as_str());
        let items = |devices: &[Device]| devices.iter().map(|d| item(d, is_open(d))).collect::<Vec<_>>();
        let none = |key: &str, icon| vec![Item::new(key, icon, nothing)];
        let mut outputs = items(&graph.outputs);
        // Where sound is sent with nothing connected comes first.
        if let Some(at) = graph.outputs.iter().position(|d| d.is_default && gone(d)) {
            outputs[..=at].rotate_right(1);
        }
        if every(graph).next().is_none() {
            outputs = none("act:none-out", "");
        } else if !graph.not_connected.is_empty() {
            let away = inner.away.get();
            let words = format!("{} {} not connected", if away { "Hide" } else { "Show" }, graph.not_connected.len());
            outputs.push(Item::new("act:toggle", if away { "caret-up" } else { "caret-down" }, &words));
            if away {
                outputs.extend(items(&graph.not_connected));
            }
        }
        let inputs = match items(&graph.inputs) {
            inputs if !inputs.is_empty() => inputs,
            _ => none("act:none-in", if outputs.first().is_some_and(|o| o.icon.is_empty()) { "" } else { "microphone-slash" }),
        };
        let all: Vec<Item> = outputs.iter().chain(&inputs).cloned().collect();
        if *inner.shown_list.borrow() != all {
            inner.split.set_list(vec![
                Group { heading: Some("Speakers and headphones"), items: outputs },
                Group { heading: Some("Microphones"), items: inputs },
            ]);
            inner.shown_list.replace(all);
        }
    }

    /// A page with no device to open: what is so at the top, and what there is to do.
    fn without_devices(&self, what: &str, nothing: Option<&str>, mut main: Vec<gtk4::Widget>, side: Vec<gtk4::Widget>) {
        let inner = &self.inner;
        match nothing {
            Some(nothing) => self.list(&Graph::default(), None, nothing),
            None => {
                inner.split.set_list(Vec::new());
                inner.shown_list.borrow_mut().clear();
            }
        }
        let room = inner.room.get();
        let what = format!("{what}|{room:?}");
        if *inner.shown_shape.borrow() == what {
            return;
        }
        let focus = parts::focused_name(inner.split.widget());
        inner.sliders.borrow_mut().clear();
        let body = if room == Room::One {
            main.extend(side);
            let body = stacked(main, 26);
            inner.split.set_page("Sound", None, &body, &[]);
            body
        } else {
            let body = stacked(main, 26);
            // No name stands over it: the strip starts where the name's lines would.
            body.set_margin_top(NAME_AREA);
            let panel = stacked(side, 26);
            panel.set_visible(true);
            inner.split.set_page("Sound", None, &body, &[panel.upcast()]);
            body
        };
        inner.shown_shape.replace(what);
        if let Some(name) = focus {
            parts::focus_named(body.upcast_ref(), &name);
        }
    }

    fn devices(&self, graph: &Graph) {
        let inner = &self.inner;
        let device = choose(graph, inner.selected.borrow().as_deref(), inner.away.get());
        let open = device.map(key);
        self.list(graph, open.as_deref(), "None found");
        let Some(device) = device else { return };
        let open = key(device);
        inner.selected.replace(Some(open.clone()));
        inner.split.mark(&open);

        let room = inner.room.get();
        let problem = inner.problem.get();
        let shape = format!("{room:?}|{}", shape(graph, &open, problem));
        if *inner.shown_shape.borrow() == shape {
            self.move_sliders(graph, device);
            return;
        }
        let focus = parts::focused_name(inner.split.widget());
        inner.sliders.borrow_mut().clear();
        self.details(graph, device, problem);
        inner.shown_shape.replace(shape);
        if let Some(name) = focus {
            let all = inner.split.widget().upcast_ref();
            // The button of a device that has just become the one in use is gone.
            if !parts::focus_named(all, &name) && name.starts_with("k:use") {
                parts::focus_named(all, "k:device");
            }
        }
    }

    /// The name of the open device with its icon and one line about it.
    fn name_of(device: &Device) -> gtk4::Box {
        let header = parts::name_header(device_icon(device), &device.name, about(device), "ic-hi");
        header.set_spacing(12);
        if let Some(under) = header.last_child().and_then(|text| text.last_child()).and_downcast::<gtk4::Label>() {
            under.set_css_classes(&["pg-sub"]);
        }
        header
    }

    /// The open device with what concerns it, and the device in use for the other direction.
    fn details(&self, graph: &Graph, device: &Device, problem: Option<Trouble>) {
        let room = self.inner.room.get();
        let wide = room == Room::Two;
        let gap = parts::group_gap(wide);
        let direction = device.direction;
        let output = direction == Direction::Output;
        let used = beside(graph, device);
        let screen = device.link == Some(Link::Screen) || device.kind == Kind::Screen;

        let mut own: Vec<gtk4::Widget> = Vec::new();
        if !device.is_default {
            // Filled only where using it would be heard or recorded.
            let button = self.use_button(device, if gone(device) { Button::Quiet } else { Button::Ink });
            let top = stacked(vec![button.upcast()], 10);
            if gone(device) && output && screen {
                top.append(&parts::note("", "Connect a screen with speakers to hear sound here."));
            }
            top.set_margin_bottom(22);
            own.push(top.upcast());
        }
        let said = if device.is_default && gone(device) && output {
            // The way on names the first other output that is there.
            let other = graph.outputs.iter().find(|d| !d.is_default && !gone(d));
            let next = other.filter(|_| screen).map(|d| format!("Connect the screen again, or press Use beside {} in the list.", d.name));
            Some(parts::problem("Nothing is plugged in here", next.as_deref()))
        } else {
            problem.map(|p| parts::problem(p.words().0, Some(p.words().1)))
        };
        if let Some(said) = said {
            said.set_margin_bottom(18);
            own.push(said.upcast());
        }
        own.push(parts::settings("", self.levels(device, "")).upcast());
        let apps = self.apps(graph, device);
        if !apps.is_empty() {
            let apps = parts::settings("Apps playing here", apps);
            apps.set_margin_top(gap);
            own.push(apps.upcast());
        }

        let second = used.map(|used| {
            let title = other_title(output);
            parts::settings(&format!("{title}: {}", within(used)), self.levels(used, ":beside"))
        });
        let own_help = self.help(direction);
        // With nothing of the other kind, its place says how to add one.
        let none_there = if output { graph.inputs.is_empty() } else { graph.outputs.is_empty() };
        let other_help = match (none_there, output) {
            (false, _) => self.help(other(direction)),
            (true, true) => parts::note("No microphone found", "Connect a microphone or a headset. It appears here when the computer sees it."),
            (true, false) => parts::note("No sound device found", "Connect headphones or a speaker. They appear here when the computer sees them."),
        };
        let about = |d: &Device| {
            let mut known = known(d);
            let full: Vec<(&str, String)> = known.iter().position(|f| f.0 == "Full name").map(|at| known.remove(at)).into_iter().collect();
            if d.direction == Direction::Input {
                known.push(("Apps recording", recording(graph, d)));
            }
            parts::facts(&about_title(d), &known, &full, 118, wide)
        };
        let about_open = about(device);
        let about_used = used.map(about);
        let ways = self.ways(100, None);
        let related = self.related();
        let spaced = |w: &gtk4::Widget| w.set_margin_top(gap);
        let header = Sound::name_of(device);
        let name = device.name.clone();
        let abouts: Vec<gtk4::Widget> = std::iter::once(about_open.clone()).chain(about_used.clone()).map(|w| w.upcast()).collect();

        match room {
            Room::One => {
                if let Some(second) = &second {
                    spaced(second.upcast_ref());
                    own.push(second.clone().upcast());
                }
                let at_least = 440;
                let helps = parts::pair(&own_help, &other_help, at_least);
                let nothing = gtk4::Box::new(Orientation::Vertical, 0);
                let abouts = parts::pair(&about_open, about_used.as_ref().unwrap_or(&nothing), at_least);
                let ends = parts::pair(&related, &ways, at_least);
                for part in [helps, abouts, ends] {
                    spaced(part.upcast_ref());
                    own.push(part.upcast());
                }
                self.inner.split.set_page(&name, Some(&header), &stacked(own, 0), &[]);
            }
            Room::Panel => {
                if let Some(second) = &second {
                    spaced(second.upcast_ref());
                    own.push(second.clone().upcast());
                }
                let helps = parts::pair(&own_help, &other_help, 440);
                spaced(helps.upcast_ref());
                own.push(helps.upcast());
                spaced(ways.upcast_ref());
                own.push(ways.upcast());
                let mut panel = abouts;
                panel.push(related.upcast());
                self.inner.split.set_page(&name, Some(&header), &stacked(own, 0), &[stacked(panel, gap).upcast()]);
            }
            Room::Two => {
                header.set_height_request(NAME_AREA);
                spaced(own_help.upcast_ref());
                own.insert(0, header.upcast());
                own.push(own_help.upcast());
                let first = stacked(own, 0);
                let mut right: Vec<gtk4::Widget> = Vec::new();
                // Its heading stands over the first column's first line.
                let top = if second.is_some() { NAME_AREA - 30 } else { NAME_AREA };
                right.extend(second.map(|s| s.upcast()));
                right.push(other_help.upcast());
                right.push(ways.upcast());
                let right = stacked(right, gap);
                right.set_margin_top(top);
                let both = parts::side_by_side(44);
                both.set_margin_end(4);
                both.attach(&first, 0, 0, 1, 1);
                both.attach(&right, 1, 0, 1, 1);
                let mut panel = abouts;
                panel.push(related.upcast());
                let panel = stacked(panel, gap);
                // Level with the first column's first line.
                panel.set_margin_top(12);
                for whole in [both.upcast_ref::<gtk4::Widget>(), panel.upcast_ref()] {
                    whole.add_css_class(parts::WHOLE_SCREEN);
                }
                self.inner.split.set_page(&name, None, &both, &[panel.upcast()]);
            }
        }
    }

    fn help(&self, direction: Direction) -> gtk4::Box {
        if direction == Direction::Output {
            return parts::help("If you hear nothing", &HEAR_NOTHING);
        }
        let help = parts::help("If others can’t hear you", &NOT_HEARD);
        // The last line's page is a link.
        let last = help.last_child().and_then(|list| list.last_child()).and_then(|line| line.last_child()).and_downcast::<gtk4::Label>();
        if let Some(words) = last {
            words.set_markup("An app from App Library also needs access to sound. See <a href=\"Privacy/permissions\">App\u{a0}permissions</a>.");
            words.connect_activate_link(|words, to| {
                let _ = words.activate_action("app.show-page", Some(&to.to_variant()));
                glib::Propagation::Stop
            });
        }
        help
    }

    fn act(&self, request: Request) -> impl Fn() + 'static {
        let weak = Rc::downgrade(&self.inner);
        move || {
            if let Some(inner) = weak.upgrade() {
                Sound { inner }.ask(request.clone());
            }
        }
    }

    fn use_button(&self, device: &Device, kind: Button) -> gtk4::Button {
        let words = if device.direction == Direction::Output { "Play sound here" } else { "Use this microphone" };
        let button = parts::button(words, kind, None);
        button.add_css_class("pg");
        button.set_halign(Align::Start);
        button.set_widget_name("k:use");
        button.update_property(&[Property::Label(&parts::clean(&format!("{words}: {}", device.name)))]);
        let act = self.act(Request::Device(device.direction, device.node.clone(), Change::MakeDefault));
        button.connect_clicked(move |_| act());
        button
    }

    /// A row's height without its line.
    fn row(&self) -> i32 {
        if self.inner.room.get() == Room::Two { 61 } else { 47 }
    }

    /// Volume, mute and, for the open output, the test sound. `which` keeps the controls of
    /// the device beside apart from those of the open one.
    fn levels(&self, device: &Device, which: &str) -> Vec<parts::Fact> {
        let (direction, node) = (device.direction, device.node.clone());
        let (icon, off) = if direction == Direction::Output { ("speaker-high", "speaker-x") } else { ("microphone", "microphone-slash") };
        let mut rows = Vec::new();
        match device.volume {
            Some(volume) => {
                let weak = Rc::downgrade(&self.inner);
                let node = node.clone();
                let line = self.slider(&format!("device{which}"), "Volume", 76, volume, &format!("Volume of {}", device.name), move |v| {
                    if let Some(inner) = weak.upgrade() {
                        Sound { inner }.ask(Request::Device(direction, node.clone(), Change::Volume(v)));
                    }
                });
                rows.push(parts::setting(icon, self.row(), &line));
            }
            None => rows.push(parts::named(icon, self.row(), "Volume", &parts::label("Not reported", "pg-val"))),
        }
        if let Some(muted) = device.muted {
            let switch = parts::switch(&parts::clean(&format!("Mute {}", device.name)), muted);
            switch.set_widget_name(&format!("k:mute{which}"));
            let weak = Rc::downgrade(&self.inner);
            let node = node.clone();
            switch.connect_active_notify(move |s| {
                if let Some(inner) = weak.upgrade() {
                    Sound { inner }.ask(Request::Device(direction, node.clone(), Change::Mute(s.is_active())));
                }
            });
            rows.push(parts::named(off, self.row(), "Mute", &switch));
        }
        if direction == Direction::Output && which.is_empty() && self.inner.backend.can_test() {
            let play = parts::button("Play a sound", Button::Quiet, None);
            play.add_css_class("pg");
            play.set_widget_name("k:test");
            // Nothing would be heard with nothing plugged in.
            play.set_sensitive(!gone(device));
            let act = self.act(Request::Test(node));
            play.connect_clicked(move |_| act());
            rows.push(parts::named("music-note", self.row() + if self.row() < 50 { 2 } else { 0 }, "Test sound", &play));
        }
        rows
    }

    fn apps(&self, graph: &Graph, device: &Device) -> Vec<parts::Fact> {
        let playing = playing_on(graph, device);
        // A muted app has its button at the end; the other lines keep its room.
        let any_muted = playing.iter().any(|s| s.muted == Some(true));
        playing.iter().map(|stream| {
            let serial = stream.serial;
            let line = match stream.volume {
                Some(volume) => {
                    let weak = Rc::downgrade(&self.inner);
                    self.slider(&format!("app:{serial}"), &stream.app, 108, volume, &format!("Volume of {}", stream.app), move |v| {
                        if let Some(inner) = weak.upgrade() {
                            Sound { inner }.ask(Request::Stream(serial, Change::Volume(v)));
                        }
                    })
                }
                None => {
                    let line = gtk4::Box::new(Orientation::Horizontal, 16);
                    let name = parts::label(&stream.app, "pg-name");
                    name.set_hexpand(true);
                    line.append(&name);
                    line.append(&parts::label("Volume not reported", "pg-val"));
                    line
                }
            };
            if any_muted {
                let slot = gtk4::Box::new(Orientation::Horizontal, 0);
                slot.set_size_request(84, -1);
                // The button fills the slot; the slot takes nothing from the slider.
                slot.set_hexpand(false);
                if stream.muted == Some(true) {
                    let button = parts::button("Unmute", Button::Quiet, None);
                    button.add_css_class("pg");
                    button.set_hexpand(true);
                    button.set_halign(Align::End);
                    button.set_widget_name(&format!("k:unmute:{serial}"));
                    button.update_property(&[Property::Label(&parts::clean(&format!("Unmute {}", stream.app)))]);
                    let act = self.act(Request::Stream(serial, Change::Mute(false)));
                    button.connect_clicked(move |_| act());
                    slot.append(&button);
                }
                line.append(&slot);
            }
            parts::setting("app-window", self.row(), &line)
        }).collect()
    }

    /// The name, the slider and the number on one line.
    fn slider(&self, id: &str, name: &str, name_width: i32, volume: f64, spoken: &str, changed: impl Fn(f64) + 'static) -> gtk4::Box {
        let line = gtk4::Box::new(Orientation::Horizontal, 16);
        let scale_of_text = nizho_shell_common::theme::text_scale();
        let title = parts::label(name, "pg-name");
        title.set_width_chars(1);
        title.set_max_width_chars(1);
        title.set_size_request((f64::from(name_width) * scale_of_text) as i32, -1);
        let value = parts::label(&percent(volume), "pg-val");
        value.set_xalign(1.0);
        value.set_ellipsize(gtk4::pango::EllipsizeMode::None);
        value.set_size_request((40.0 * scale_of_text) as i32, -1);
        let scale = gtk4::Scale::with_range(Orientation::Horizontal, 0.0, 1.0, 0.01);
        scale.add_css_class("pg");
        scale.set_value(volume.min(1.0));
        scale.set_draw_value(false);
        scale.set_widget_name(&format!("k:{id}"));
        scale.update_property(&[Property::Label(&parts::clean(spoken)), Property::ValueText(&percent(volume))]);
        let silent = Rc::new(Cell::new(false));
        {
            let (silent, value) = (silent.clone(), value.clone());
            scale.connect_value_changed(move |scale| {
                if !silent.get() {
                    // Two decimals, as they are written and read back.
                    let v = (scale.value() * 100.0).round() / 100.0;
                    value.set_text(&percent(v));
                    scale.update_property(&[Property::ValueText(&percent(v))]);
                    changed(v);
                }
            });
        }
        scale.set_hexpand(true);
        line.append(&title);
        line.append(&scale);
        line.append(&value);
        self.inner.sliders.borrow_mut().insert(id.to_string(), Slider { scale, value, silent });
        line
    }

    fn move_sliders(&self, graph: &Graph, device: &Device) {
        // A slider the person has just moved keeps their value until the write is answered.
        if self.inner.busy.get() || !self.inner.queue.borrow().is_empty() {
            return;
        }
        let mut readings: Vec<(String, Option<f64>)> = vec![("device".into(), device.volume)];
        readings.extend(beside(graph, device).map(|d| ("device:beside".to_string(), d.volume)));
        readings.extend(playing_on(graph, device).iter().map(|s| (format!("app:{}", s.serial), s.volume)));
        let sliders = self.inner.sliders.borrow();
        for (id, volume) in readings {
            let (Some(slider), Some(volume)) = (sliders.get(&id), volume) else { continue };
            slider.silent.set(true);
            slider.scale.set_value(volume.min(1.0));
            slider.silent.set(false);
            slider.value.set_text(&percent(volume));
            slider.scale.update_property(&[Property::ValueText(&percent(volume))]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = r#"[{"id":0,"type":"PipeWire:Interface:Core"},
        {"id":1,"type":"PipeWire:Interface:Metadata","props":{"metadata.name":"default"},"metadata":[
            {"key":"default.audio.sink","value":{"name":"laptop"}},{"key":"default.audio.source","value":{"name":"mic"}}]},
        {"id":11,"type":"PipeWire:Interface:Node","info":{"props":{"node.name":"laptop","node.description":"Laptop speakers","media.class":"Audio/Sink",
            "device.bus":"pci","device.form-factor":"internal","audio.channels":2,"audio.position":"FL,FR"},"params":{"Props":[{"mute":false,"channelVolumes":[0.064]}]}}},
        {"id":12,"type":"PipeWire:Interface:Node","info":{"props":{"node.name":"bare","node.description":"Bare","media.class":"Audio/Sink"}}},
        {"id":13,"type":"PipeWire:Interface:Node","info":{"props":{"node.name":"mic","node.description":"Microphone","media.class":"Audio/Source","audio.channels":1}}},
        {"id":14,"type":"PipeWire:Interface:Node","info":{"state":"running","props":{"node.name":"r","application.name":"Sangam Chat","media.class":"Stream/Input/Audio"}}},
        {"id":15,"type":"PipeWire:Interface:Link","info":{"output-node-id":13,"input-node-id":14}}]"#;

    #[test]
    fn a_device_is_told_of_only_by_what_was_reported() {
        let g = graph::parse(DUMP).unwrap();
        let find = |node: &str| g.outputs.iter().chain(&g.inputs).find(|d| d.node == node).unwrap();
        assert_eq!(known(find("laptop")), [("Connection", "Built in".to_string()), ("Channels", "2, left and right".into())]);
        assert_eq!(row_line(find("laptop")).as_deref(), Some("Sound plays here"));
        // A plain name leaves the full one in the details.
        let mut named = find("laptop").clone();
        named.name = "Built-in speakers".into();
        assert_eq!(known(&named).last(), Some(&("Full name", "Laptop speakers".to_string())));
        assert!(known(find("bare")).is_empty() && row_line(find("bare")).is_none());
        // The default microphone is not said to be in use: nothing may be recording.
        let mut mic = find("mic").clone();
        mic.is_default = true;
        assert_eq!(row_line(&mic).as_deref(), Some("Used by default"));
        assert_eq!(other_title(true), "Default microphone");
        assert_eq!(known(find("mic")), [("Channels", "1, mono".to_string())]);
        assert_eq!(recording(&g, find("mic")), "Sangam Chat");
        assert_eq!(beside(&g, find("bare")).unwrap().node, "mic");

    }

    #[test]
    fn only_a_volume_under_the_hand_changes_without_a_rebuild() {
        let g = graph::parse(DUMP).unwrap();
        let of = |g: &Graph| shape(g, "out:laptop", None);
        let mut moved = g.clone();
        moved.outputs.iter_mut().find(|d| d.node == "laptop").unwrap().volume = Some(0.9);
        assert_eq!(of(&g), of(&moved));
        moved.recordings.clear();
        assert_ne!(of(&g), of(&moved));
        let mut muted = g.clone();
        muted.inputs[0].muted = Some(true);
        assert_ne!(of(&g), of(&muted));
    }

    #[test]
    fn a_device_with_nothing_plugged_in_says_so_and_is_not_offered_in_the_list() {
        let g = graph::parse(DUMP).unwrap();
        let mut screen = g.outputs.iter().find(|d| d.node == "bare").unwrap().clone();
        screen.plugged = Plugged::No;
        assert_eq!(row_line(&screen).as_deref(), Some("Not connected"));
        assert_eq!(about(&screen), "Not connected.");
        assert!(item(&screen, false).button.is_none());
        screen.is_default = true;
        assert_eq!(row_line(&screen).as_deref(), Some("In use, not connected"));
        assert_eq!(about(&screen), "Sound is sent here, but nothing is connected.");
    }

    #[test]
    fn another_connected_device_has_use_unless_its_own_page_is_open() {
        let g = graph::parse(DUMP).unwrap();
        let bare = g.outputs.iter().find(|d| d.node == "bare").unwrap();
        assert_eq!(item(bare, false).button.map(|b| b.0), Some("Use"));
        assert!(item(bare, true).button.is_none());
        assert!(item(g.outputs.iter().find(|d| d.is_default).unwrap(), false).button.is_none());
        assert_eq!(about(bare), "Not the device sound normally plays on.");
    }

    #[test]
    fn only_nizhos_own_plain_names_are_lowered_inside_a_heading() {
        let g = graph::parse(DUMP).unwrap();
        let mut d = g.outputs.iter().find(|d| d.node == "laptop").unwrap().clone();
        assert_eq!(about_title(&d), "About Laptop speakers");
        d.name = "Built-in speakers".into();
        assert_eq!(about_title(&d), "About the built-in speakers");
        d.name = "Screen 2".into();
        assert_eq!((within(&d), about_title(&d)), ("Screen 2".into(), "About Screen 2".into()));
    }

    #[test]
    fn a_waiting_request_is_replaced_only_by_one_for_the_same_control() {
        use Request::Device as D;
        let volume = |node: &str, v| D(Direction::Output, node.into(), Change::Volume(v));
        assert!(volume("a", 0.2).replaces(&volume("a", 0.1)));
        assert!(!volume("a", 0.2).replaces(&volume("b", 0.1)));
        assert!(!volume("a", 0.2).replaces(&D(Direction::Output, "a".into(), Change::Mute(true))));
        // The last default chosen wins.
        assert!(D(Direction::Output, "b".into(), Change::MakeDefault).replaces(&D(Direction::Output, "a".into(), Change::MakeDefault)));
        assert!(!Request::Stream(1, Change::Volume(0.2)).replaces(&Request::Stream(2, Change::Volume(0.2))));
    }
}
