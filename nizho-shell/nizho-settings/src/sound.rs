//! Settings, Sound: the devices and which one is in use, volume and mute, the
//! apps playing on a device, a test sound, and what to do when there is none.
//! Everything shown comes from the last read of PipeWire (nizho_sound::graph).

use crate::columns::Place;
use crate::parts::{self, Item, Kind as Button};
use crate::split::{self, Group, Split};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{accessible::Property, Align, Orientation};
use nizho_sound::graph::{self, Change, Device, Direction, Graph, Kind, Link, Stream};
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

fn item(device: &Device) -> Item {
    let mut item = Item::new(&key(device), device_icon(device), &device.name);
    if device.is_default {
        item.sub = Some(if device.direction == Direction::Output { "Sound plays here" } else { "Used for recording" }.into());
        item.strong = true;
    }
    item
}

/// The sentence under the device's name.
fn about(device: &Device) -> &'static str {
    match (device.direction, device.is_default) {
        (Direction::Output, true) => "Sound plays here.",
        (Direction::Output, false) => "Not the device sound plays on by default.",
        (Direction::Input, true) => "The microphone used by default.",
        (Direction::Input, false) => "Not the default microphone.",
    }
}

fn percent(volume: f64) -> String {
    format!("{}%", (volume * 100.0).round() as i64)
}

/// The row to open: the one already open while it is there, else where sound plays.
fn choose<'a>(graph: &'a Graph, wanted: Option<&str>) -> Option<&'a Device> {
    let all = || graph.outputs.iter().chain(&graph.inputs);
    all().find(|d| Some(key(d).as_str()) == wanted)
        .or_else(|| graph.outputs.iter().find(|d| d.is_default))
        .or_else(|| all().next())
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

/// Every device of this direction but `not`.
fn others<'a>(graph: &'a Graph, direction: Direction, not: Option<&Device>) -> Vec<&'a Device> {
    let list = if direction == Direction::Output { &graph.outputs } else { &graph.inputs };
    list.iter().filter(|d| Some(&d.node) != not.map(|n| &n.node)).collect()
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
    device.kind_reported.then_some(match device.kind {
        Kind::Speakers => "Speakers",
        Kind::Headphones => "Headphones",
        Kind::Headset => "Headset",
        Kind::Screen => "Screen",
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

/// The line under another device: "Built in. Volume 40%."
fn state_line(device: &Device) -> String {
    let mut said: Vec<String> = Vec::new();
    if device.is_default {
        said.push(if device.direction == Direction::Output { "Sound plays here" } else { "In use" }.into());
    }
    said.extend(connection(device).map(str::to_owned));
    match (device.muted, device.volume) {
        (Some(true), _) => said.push("Muted".into()),
        (_, Some(volume)) => said.push(format!("Volume {}", percent(volume))),
        _ => {}
    }
    said.iter().map(|s| format!("{s}.")).collect::<Vec<_>>().join(" ")
}

fn recording(graph: &Graph, device: &Device) -> String {
    let mut apps: Vec<&str> = graph.recordings.iter().filter(|r| r.inputs.contains(&device.node)).map(|r| r.app.as_str()).collect();
    apps.dedup();
    if apps.is_empty() { "None seen".into() } else { apps.join(", ") }
}

const HEAR_NOTHING: [&str; 3] = [
    "Check Mute and the volume, for the device and for the app.",
    "The list marks the device that sound plays on.",
    "Headphones and speakers can have a volume or mute button of their own.",
];

const NOT_HEARD: [&str; 3] = [
    "Check Mute and the volume of the microphone in use.",
    "The app can have its own microphone choice and mute button.",
    "An app from App Library also needs access to sound. App permissions shows it.",
];

/// Everything about the open device that decides which controls exist. Volumes
/// are left out: they move under the person's hand without a rebuild.
fn shape(graph: &Graph, device: &Device, problem: Option<&str>) -> String {
    let apps: Vec<_> = playing_on(graph, device).iter().map(|s| (s.serial, s.app.clone(), s.muted, s.volume.is_some())).collect();
    let side = beside(graph, device);
    let around: Vec<_> = others(graph, device.direction, Some(device)).into_iter().chain(others(graph, other(device.direction), side))
        .map(|d| (key(d), d.name.clone(), state_line(d))).collect();
    let facts = |d: &Device| (key(d), d.name.clone(), d.muted, d.volume.is_some(), known(d), recording(graph, d));
    format!("{}|{:?}|{:?}|{apps:?}|{around:?}|{problem:?}", device.is_default, facts(device), side.map(facts))
}

fn ways() -> Vec<parts::Fact> {
    let way = |icon: &str, name: &str, sub: &str| parts::control(name, Some(sub), &gtk4::Box::new(Orientation::Horizontal, 0)).with_icon(icon);
    vec![
        way("headphones", "Cable", "Headphones or speakers in the sound socket."),
        way("bluetooth", "Bluetooth", "Pair headphones or a speaker."),
        way("monitor", "Screen", "A screen with speakers, on HDMI or DisplayPort."),
        way("speaker-high", "USB", "A USB headset or speaker."),
    ]
}

// ── the page ────────────────────────────────────────────────────────────────

struct Slider {
    line: gtk4::Box,
    grid: gtk4::Grid,
    title: gtk4::Label,
    scale: gtk4::Scale,
    value: gtk4::Label,
    /// Set while the page itself moves the slider.
    silent: Rc<Cell<bool>>,
}

impl Slider {
    /// The name and the number over the slider; in a wide window, all on one line.
    fn arrange(&self, wide: bool) {
        let Some(layout) = self.grid.layout_manager() else { return };
        let put = |widget: &gtk4::Widget, column: i32, row: i32, span: i32| {
            if let Ok(child) = layout.layout_child(widget).downcast::<gtk4::GridLayoutChild>() {
                child.set_column(column);
                child.set_row(row);
                child.set_column_span(span);
            }
        };
        put(self.value.upcast_ref(), if wide { 2 } else { 1 }, 0, 1);
        put(self.scale.upcast_ref(), if wide { 1 } else { 0 }, if wide { 0 } else { 1 }, if wide { 1 } else { 2 });
        // Sliders under each other start at the same place, unless a name needs more.
        self.title.set_width_chars(if wide { 14 } else { -1 });
        self.title.set_max_width_chars(if wide { 26 } else { -1 });
        self.title.set_hexpand(!wide);
        self.value.set_width_chars(if wide { 5 } else { -1 });
        self.line.set_height_request(if wide { WIDE_LINE } else { LINE });
    }
}

const LINE: i32 = 60;
const WIDE_LINE: i32 = 48;

fn is_wide(widget: &impl IsA<gtk4::Widget>) -> bool {
    widget.root().is_some_and(|window| window.has_css_class("wide"))
}

struct Inner {
    backend: Arc<dyn Backend>,
    root: gtk4::Box,
    split: Split,
    graph: RefCell<Option<Result<Graph, String>>>,
    selected: RefCell<Option<String>>,
    shown_shape: RefCell<String>,
    shown_list: RefCell<Vec<Item>>,
    sliders: RefCell<HashMap<String, Slider>>,
    problem: RefCell<Option<String>>,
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
        let split = Split::new("Sound", None, None);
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
                sliders: RefCell::new(HashMap::new()),
                problem: RefCell::new(None),
                queue: RefCell::new(Vec::new()),
                busy: Cell::new(false),
                open_bluetooth: RefCell::new(Box::new(|| {
                    let _ = std::process::Command::new("nizho-bluetooth").spawn();
                })),
            }),
        };
        let weak = Rc::downgrade(&page.inner);
        page.inner.split.on_chosen(move |key| {
            if let Some(inner) = weak.upgrade() {
                inner.selected.replace(Some(key.to_string()));
                inner.problem.replace(None);
                Sound { inner }.render();
            }
        });
        page.render();
        // The window says when it is wide enough for sliders on one line.
        let weak = Rc::downgrade(&page.inner);
        let watched: Rc<RefCell<Option<(gtk4::Root, glib::SignalHandlerId)>>> = Rc::default();
        let left = watched.clone();
        page.inner.root.connect_map(move |root| {
            let (Some(inner), Some(window)) = (weak.upgrade(), root.root()) else { return };
            Sound { inner }.arrange();
            let weak = weak.clone();
            let handler = window.connect_css_classes_notify(move |_| {
                if let Some(inner) = weak.upgrade() {
                    Sound { inner }.arrange();
                }
            });
            watched.replace(Some((window, handler)));
        });
        page.inner.root.connect_unmap(move |_| {
            if let Some((window, handler)) = left.take() {
                window.disconnect(handler);
            }
        });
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

    fn arrange(&self) {
        let wide = is_wide(&self.inner.root);
        for slider in self.inner.sliders.borrow().values() {
            slider.arrange(wide);
        }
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
                        page.inner.problem.replace(None);
                    }
                    page.show(Ok(graph));
                }
                Some(Err(e)) if request == Request::Read => page.show(Err(e)),
                Some(Err(_)) => {
                    page.inner.problem.replace(Some(match request {
                        Request::Test(_) => "Couldn't play the sound.".into(),
                        _ => "That change could not be confirmed. What you see was read again.".into(),
                    }));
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
            None => self.whole("reading", vec![parts::empty("speaker-high", "Sound", "Reading the sound devices.").upcast()]),
            Some(Err(_)) => {
                let body = vec![
                    parts::empty("warning-circle", "Can't read the sound devices", "The sound service didn't answer. Nothing is shown until it does.").upcast(),
                    self.look_again(Button::Ink).upcast(),
                ];
                self.whole("unreadable", body);
            }
            Some(Ok(graph)) if graph.outputs.is_empty() && graph.inputs.is_empty() => self.none(&graph),
            Some(Ok(graph)) => self.devices(&graph),
        }
    }

    fn look_again(&self, kind: Button) -> gtk4::Button {
        let button = parts::button("Look again", kind, Some("arrows-clockwise"));
        button.set_halign(Align::Start);
        button.set_widget_name("k:again");
        let weak = Rc::downgrade(&self.inner);
        button.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Sound { inner }.ask(Request::Read);
            }
        });
        button
    }

    /// A page without the list, rebuilt only when what it says changes.
    fn whole(&self, what: &str, body: Vec<gtk4::Widget>) {
        let inner = &self.inner;
        if inner.shown_shape.borrow().as_str() == what {
            return;
        }
        let focus = parts::focused_name(&inner.root);
        while let Some(child) = inner.root.first_child() {
            inner.root.remove(&child);
        }
        let view = split::whole_page("Sound", None, &body);
        view.set_vexpand(true);
        inner.root.append(&view);
        inner.shown_shape.replace(what.to_string());
        inner.sliders.borrow_mut().clear();
        if let Some(name) = focus {
            parts::focus_named(inner.root.upcast_ref(), &name);
        }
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
        let cards = if graph.cards == 0 { "none".to_string() } else { graph.cards.to_string() };
        let body = vec![
            parts::empty("speaker-x", "No sound device found", "Nothing here can play sound.").upcast(),
            parts::paragraph("Connect headphones or a speaker. They appear here when the computer sees them.", "t-text").upcast(),
            parts::buttons(&[&bluetooth, &again]),
            parts::section("Ways to connect", ways().into_iter().chain([parts::fact("Sound cards found", &cards)]).collect()).upcast(),
        ];
        self.whole(&format!("none:{cards}"), body);
    }

    fn devices(&self, graph: &Graph) {
        let inner = &self.inner;
        if inner.split.widget().parent().is_none() {
            while let Some(child) = inner.root.first_child() {
                inner.root.remove(&child);
            }
            inner.split.widget().set_vexpand(true);
            inner.root.append(inner.split.widget());
            inner.shown_shape.replace(String::new());
            inner.shown_list.borrow_mut().clear();
        }

        let list = |devices: &[Device], none: &str| -> Vec<Item> {
            if devices.is_empty() {
                return vec![Item::new(none, "speaker-x", "None found")];
            }
            devices.iter().map(item).collect()
        };
        let (outputs, inputs) = (list(&graph.outputs, "no-output"), list(&graph.inputs, "no-input"));
        let all: Vec<Item> = outputs.iter().chain(&inputs).cloned().collect();
        let device = choose(graph, inner.selected.borrow().as_deref());
        if *inner.shown_list.borrow() != all {
            inner.split.set_list(vec![
                Group { heading: Some("Speakers and headphones"), items: outputs },
                Group { heading: Some("Microphones"), items: inputs },
            ]);
            inner.shown_list.replace(all);
        }
        let Some(device) = device else { return };
        inner.selected.replace(Some(key(device)));
        inner.split.mark(&key(device));

        let problem = inner.problem.borrow().clone();
        let shape = shape(graph, device, problem.as_deref());
        if *inner.shown_shape.borrow() == shape {
            self.move_sliders(graph, device);
            return;
        }
        let focus = parts::focused_name(inner.split.widget());
        inner.sliders.borrow_mut().clear();
        let header = parts::name_header(device_icon(device), &device.name, about(device), "ic-hi");
        let body = self.details(graph, device, problem.as_deref());
        inner.split.set_columns(&device.name, &header, body);
        inner.shown_shape.replace(shape);
        if let Some(name) = focus {
            let all = inner.split.widget().upcast_ref();
            // The button of a device that has just become the one in use is gone.
            if !parts::focus_named(all, &name) && name.starts_with("k:use") {
                parts::focus_named(all, "k:device");
            }
        }
    }

    /// The open device on the left with the others of its kind, the device in use for the
    /// other direction on the right.
    fn details(&self, graph: &Graph, device: &Device, problem: Option<&str>) -> Vec<(gtk4::Widget, Place)> {
        let mut main: Vec<gtk4::Widget> = Vec::new();
        let mut side: Vec<gtk4::Widget> = Vec::new();
        if let Some(problem) = problem {
            main.push(parts::paragraph(problem, "t-warn").upcast());
        }
        let direction = device.direction;
        if !device.is_default {
            main.push(self.use_button(device, Button::Ink, "k:use").upcast());
        }
        main.push(parts::section("This device", self.levels(graph, device, "")).upcast());
        let apps = self.apps(graph, device);
        if !apps.is_empty() {
            main.push(parts::section("Apps playing here", apps).upcast());
        }
        let list = |direction: Direction, not: Option<&Device>| {
            let facts: Vec<parts::Fact> = others(graph, direction, not).into_iter().map(|d| self.another(d)).collect();
            let title = if direction == Direction::Output { "Other speakers" } else { "Other microphones" };
            (!facts.is_empty()).then(|| parts::section(title, facts).upcast())
        };
        main.extend(list(direction, Some(device)));
        main.push(parts::section("Related", vec![
            parts::link(Some("bluetooth"), "Connect or forget headphones", None, "Bluetooth", "Bluetooth"),
            parts::link(Some("app-window"), "What each app can reach", None, "App permissions", "Privacy/permissions"),
            parts::link(Some("headset"), "Before a call", None, "Meeting mode", "Meeting mode"),
        ]).upcast());

        let used = beside(graph, device);
        if let Some(used) = used {
            let title = if direction == Direction::Output { "Microphone in use" } else { "Sound plays on" };
            side.push(parts::section(&format!("{title}: {}", used.name), self.levels(graph, used, ":beside")).upcast());
        }
        side.extend(list(other(direction), used));
        for d in [Some(device), used].into_iter().flatten() {
            let facts: Vec<parts::Fact> = known(d).iter().map(|(key, value)| parts::fact(key, value)).collect();
            if !facts.is_empty() {
                side.push(parts::section(&format!("About {}", d.name), facts).upcast());
            }
        }

        let help = |direction: Direction| {
            let (title, lines) = if direction == Direction::Output { ("If you hear nothing", HEAR_NOTHING) } else { ("If others can't hear you", NOT_HEARD) };
            parts::section(title, lines.iter().map(|t| parts::sentence(t)).collect()).upcast()
        };
        main.push(help(direction));
        side.push(help(other(direction)));
        // With one device there is room to say how to add another.
        if graph.outputs.len() < 2 {
            main.push(parts::section("Ways to connect", ways()).upcast());
        }
        main.into_iter().map(|w| (w, Place::First)).chain(side.into_iter().map(|w| (w, Place::Second))).collect()
    }

    fn act(&self, request: Request) -> impl Fn() + 'static {
        let weak = Rc::downgrade(&self.inner);
        move || {
            if let Some(inner) = weak.upgrade() {
                Sound { inner }.ask(request.clone());
            }
        }
    }

    fn use_button(&self, device: &Device, kind: Button, name: &str) -> gtk4::Button {
        let words = if device.direction == Direction::Output { "Play sound here" } else { "Use this microphone" };
        let button = parts::button(words, kind, None);
        button.set_halign(Align::Start);
        button.set_widget_name(name);
        button.update_property(&[Property::Label(&parts::clean(&format!("{words}: {}", device.name)))]);
        let act = self.act(Request::Device(device.direction, device.node.clone(), Change::MakeDefault));
        button.connect_clicked(move |_| act());
        button
    }

    /// Another device, with the button that makes it the one in use.
    fn another(&self, device: &Device) -> parts::Fact {
        let line = state_line(device);
        let sub = (!line.is_empty()).then_some(line.as_str());
        let fact = if device.is_default {
            parts::control(&device.name, sub, &gtk4::Box::new(Orientation::Horizontal, 0))
        } else {
            parts::control(&device.name, sub, &self.use_button(device, Button::Quiet, &format!("k:use:{}", key(device))))
        };
        fact.with_icon(device_icon(device))
    }

    /// Volume, mute, and the test sound or the apps recording. `which` keeps the controls of
    /// the device beside apart from those of the open one.
    fn levels(&self, graph: &Graph, device: &Device, which: &str) -> Vec<parts::Fact> {
        let (direction, node) = (device.direction, device.node.clone());
        let (icon, off) = if direction == Direction::Output { ("speaker-high", "speaker-x") } else { ("microphone", "microphone-slash") };
        let mut facts = Vec::new();
        match device.volume {
            Some(volume) => {
                let weak = Rc::downgrade(&self.inner);
                let node = node.clone();
                facts.push(self.slider(&format!("device{which}"), icon, "Volume", volume, &format!("Volume of {}", device.name), None, move |v| {
                    if let Some(inner) = weak.upgrade() {
                        Sound { inner }.ask(Request::Device(direction, node.clone(), Change::Volume(v)));
                    }
                }));
            }
            None => facts.push(parts::fact("Volume", "Not reported").with_icon(icon)),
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
            facts.push(parts::control("Mute", None, &switch).with_icon(off));
        }
        if direction == Direction::Input {
            facts.push(parts::fact("Apps recording", &recording(graph, device)).with_icon("app-window"));
        } else if self.inner.backend.can_test() && which.is_empty() {
            let play = parts::button("Play a sound", Button::Quiet, None);
            play.set_widget_name("k:test");
            let act = self.act(Request::Test(node));
            play.connect_clicked(move |_| act());
            facts.push(parts::control("Test sound", None, &play).with_icon(device_icon(device)));
        }
        facts
    }

    fn apps(&self, graph: &Graph, device: &Device) -> Vec<parts::Fact> {
        playing_on(graph, device).iter().map(|stream| {
            let serial = stream.serial;
            let unmute = (stream.muted == Some(true)).then(|| {
                let button = parts::icon_button("speaker-x", &parts::clean(&format!("Unmute {}", stream.app)));
                button.set_widget_name(&format!("k:unmute:{serial}"));
                let act = self.act(Request::Stream(serial, Change::Mute(false)));
                button.connect_clicked(move |_| act());
                button
            });
            match stream.volume {
                Some(volume) => {
                    let weak = Rc::downgrade(&self.inner);
                    self.slider(&format!("app:{serial}"), "app-window", &stream.app, volume, &format!("Volume of {}", stream.app), unmute, move |v| {
                        if let Some(inner) = weak.upgrade() {
                            Sound { inner }.ask(Request::Stream(serial, Change::Volume(v)));
                        }
                    })
                }
                None => parts::entry("app-window", &stream.app, Some("Volume not reported"), None),
            }
        }).collect()
    }

    /// An icon, the name, the number and the slider.
    #[allow(clippy::too_many_arguments)]
    fn slider(&self, id: &str, icon: &str, name: &str, volume: f64, spoken: &str, end: Option<gtk4::Button>,
              changed: impl Fn(f64) + 'static) -> parts::Fact {
        let line = gtk4::Box::new(Orientation::Horizontal, 16);
        line.append(&parts::icon(icon, 20, "ic"));
        let grid = gtk4::Grid::builder().column_spacing(8).hexpand(true).valign(Align::Center).build();
        let title = parts::label(name, "t-body");
        let value = parts::label(&percent(volume), "t-small");
        value.set_xalign(1.0);
        value.set_ellipsize(gtk4::pango::EllipsizeMode::None);
        let scale = gtk4::Scale::with_range(Orientation::Horizontal, 0.0, 1.0, 0.01);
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
        grid.attach(&title, 0, 0, 1, 1);
        grid.attach(&scale, 0, 1, 2, 1);
        grid.attach(&value, 1, 0, 1, 1);
        line.append(&grid);
        if let Some(end) = end {
            line.append(&end);
        }
        let wide = is_wide(&self.inner.root);
        let slider = Slider { line: line.clone(), grid, title, scale, value, silent };
        slider.arrange(wide);
        self.inner.sliders.borrow_mut().insert(id.to_string(), slider);
        parts::custom(line, if wide { WIDE_LINE } else { LINE })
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
        assert_eq!(state_line(find("laptop")), "Sound plays here. Built in. Volume 40%.");
        // A plain name leaves the full one in the details.
        let mut named = find("laptop").clone();
        named.name = "Built-in speakers".into();
        assert_eq!(known(&named).last(), Some(&("Full name", "Laptop speakers".to_string())));
        assert!(known(find("bare")).is_empty() && state_line(find("bare")).is_empty());
        assert_eq!(known(find("mic")), [("Channels", "1, mono".to_string())]);
        assert_eq!(recording(&g, find("mic")), "Sangam Chat");
        assert_eq!(beside(&g, find("bare")).unwrap().node, "mic");
        assert_eq!(others(&g, Direction::Output, Some(find("laptop"))).len(), 1);
    }

    #[test]
    fn only_a_volume_under_the_hand_changes_without_a_rebuild() {
        let g = graph::parse(DUMP).unwrap();
        let of = |g: &Graph| shape(g, g.outputs.iter().find(|d| d.node == "laptop").unwrap(), None);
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
