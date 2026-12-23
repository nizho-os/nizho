//! Settings, Sound: the devices and which one is in use, volume and mute, the
//! apps playing on a device, a test sound, and what to do when there is none.
//! Everything shown comes from the last read of PipeWire (nizho_sound::graph).

use crate::parts::{self, Item, Kind as Button};
use crate::split::{self, Group, Split};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{accessible::Property, Align, Orientation};
use nizho_sound::graph::{self, Change, Device, Direction, Graph, Kind, Stream};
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

fn playing_on<'a>(graph: &'a Graph, device: &Device) -> Vec<&'a Stream> {
    if device.direction != Direction::Output {
        return Vec::new();
    }
    graph.streams.iter().filter(|s| s.outputs.contains(&device.node)).collect()
}

/// Everything about the open device that decides which controls exist. Volumes
/// are left out: they move under the person's hand without a rebuild.
fn shape(graph: &Graph, device: &Device, problem: Option<&str>) -> String {
    let apps: Vec<_> = playing_on(graph, device).iter().map(|s| (s.serial, s.app.clone(), s.muted, s.volume.is_some())).collect();
    format!("{}|{}|{}|{:?}|{}|{apps:?}|{problem:?}", key(device), device.name, device.is_default, device.muted, device.volume.is_some())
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
            parts::section("Ways to connect", vec![
                parts::entry("headphones", "Cable", Some("Headphones or speakers in the sound socket."), None),
                parts::entry("bluetooth", "Bluetooth", Some("Pair headphones or a speaker."), None),
                parts::entry("monitor", "Screen", Some("A screen with speakers, on HDMI or DisplayPort."), None),
                parts::entry("speaker-high", "USB", Some("A USB headset or speaker."), None),
                parts::fact("Sound cards found", &cards),
            ]).upcast(),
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
        inner.split.set_details(&device.name, &header, &body);
        inner.shown_shape.replace(shape);
        if let Some(name) = focus {
            parts::focus_named(inner.split.widget().upcast_ref(), &name);
        }
    }

    fn details(&self, graph: &Graph, device: &Device, problem: Option<&str>) -> Vec<gtk4::Widget> {
        let mut body: Vec<gtk4::Widget> = Vec::new();
        if let Some(problem) = problem {
            body.push(parts::paragraph(problem, "t-warn").upcast());
        }
        let (direction, node) = (device.direction, device.node.clone());
        let ask = |request: Request| {
            let weak = Rc::downgrade(&self.inner);
            move || {
                if let Some(inner) = weak.upgrade() {
                    Sound { inner }.ask(request.clone());
                }
            }
        };
        if !device.is_default {
            let words = if direction == Direction::Output { "Play sound here" } else { "Use this microphone" };
            let button = parts::button(words, Button::Ink, None);
            button.set_halign(Align::Start);
            button.set_widget_name("k:use");
            let act = ask(Request::Device(direction, node.clone(), Change::MakeDefault));
            button.connect_clicked(move |_| act());
            body.push(button.upcast());
        }

        let mut facts = Vec::new();
        match device.volume {
            Some(volume) => {
                let weak = Rc::downgrade(&self.inner);
                let node = node.clone();
                let icon = if direction == Direction::Output { "speaker-high" } else { "microphone" };
                facts.push(self.slider("device", icon, "Volume", volume, &format!("Volume of {}", device.name), None, move |v| {
                    if let Some(inner) = weak.upgrade() {
                        Sound { inner }.ask(Request::Device(direction, node.clone(), Change::Volume(v)));
                    }
                }));
            }
            None => facts.push(parts::fact("Volume", "Not reported")),
        }
        if let Some(muted) = device.muted {
            let switch = parts::switch("Mute", muted);
            switch.set_widget_name("k:mute");
            let weak = Rc::downgrade(&self.inner);
            let node = node.clone();
            switch.connect_active_notify(move |s| {
                if let Some(inner) = weak.upgrade() {
                    Sound { inner }.ask(Request::Device(direction, node.clone(), Change::Mute(s.is_active())));
                }
            });
            facts.push(parts::control("Mute", None, &switch));
        }
        body.push(parts::section("This device", facts).upcast());

        let apps = playing_on(graph, device);
        if !apps.is_empty() {
            let facts = apps.iter().map(|stream| {
                let serial = stream.serial;
                let unmute = (stream.muted == Some(true)).then(|| {
                    let button = parts::icon_button("speaker-x", &parts::clean(&format!("Unmute {}", stream.app)));
                    button.set_widget_name(&format!("k:unmute:{serial}"));
                    let act = ask(Request::Stream(serial, Change::Mute(false)));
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
            }).collect();
            body.push(parts::section("Apps playing here", facts).upcast());
        }

        if direction == Direction::Output && self.inner.backend.can_test() {
            let play = parts::button("Play a sound", Button::Quiet, None);
            play.set_widget_name("k:test");
            let act = ask(Request::Test(node));
            play.connect_clicked(move |_| act());
            body.push(parts::section("Test", vec![parts::control("Test sound", None, &play)]).upcast());
        }
        body
    }

    /// An icon, the name and the number, and the slider under them.
    #[allow(clippy::too_many_arguments)]
    fn slider(&self, id: &str, icon: &str, name: &str, volume: f64, spoken: &str, end: Option<gtk4::Button>,
              changed: impl Fn(f64) + 'static) -> parts::Fact {
        let line = gtk4::Box::new(Orientation::Horizontal, 12);
        line.append(&parts::icon(icon, 20, "ic"));
        let column = gtk4::Box::new(Orientation::Vertical, 0);
        column.set_hexpand(true);
        column.set_valign(Align::Center);
        let top = gtk4::Box::new(Orientation::Horizontal, 8);
        let title = parts::label(name, "t-body");
        title.set_hexpand(true);
        top.append(&title);
        let value = parts::label(&percent(volume), "t-small");
        value.set_ellipsize(gtk4::pango::EllipsizeMode::None);
        top.append(&value);
        column.append(&top);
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
        column.append(&scale);
        line.append(&column);
        if let Some(end) = end {
            line.append(&end);
        }
        self.inner.sliders.borrow_mut().insert(id.to_string(), Slider { scale, value, silent });
        parts::custom(line, 60)
    }

    fn move_sliders(&self, graph: &Graph, device: &Device) {
        // A slider the person has just moved keeps their value until the write is answered.
        if self.inner.busy.get() || !self.inner.queue.borrow().is_empty() {
            return;
        }
        let mut readings: Vec<(String, Option<f64>)> = vec![("device".into(), device.volume)];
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
