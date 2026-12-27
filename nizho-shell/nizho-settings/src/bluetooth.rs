//! Settings, Bluetooth: the paired and nearby devices in one wide list, and one device in a
//! panel at the right: pair (with the number or PIN), connect, disconnect, forget, on and off.
//! The panel opens only when a device is clicked or while pairing.
//! BlueZ is read once a second while the page is on the screen; a reading that
//! changes nothing draws nothing, and drawing never asks BlueZ for anything.

use crate::parts::{self, clean, Kind};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{accessible::Property, Align, Orientation};
use libadwaita as adw;
use libadwaita::prelude::*;
use nizho_bluetooth::bluez::{self, Adapter, Ask, Bluez, Device, Paired, Request, Snapshot, Step};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Searching can break up sound on headphones, so one search does not run for ever.
const SEARCH_FOR: Duration = Duration::from_secs(60);
const NOT_RUNNING: &str = "Bluetooth isn't running on this computer.";

/// What is asked of BlueZ once it has answered. Every call blocks.
pub trait Ops: Send + Sync {
    fn snapshot(&self) -> Result<Snapshot, &'static str>;
    fn set_powered(&self, adapter: &str, on: bool) -> Result<(), &'static str>;
    fn start_discovery(&self, adapter: &str) -> Result<(), &'static str>;
    fn stop_discovery(&self, adapter: &str);
    fn pair(&self, device: &str) -> Result<Paired, &'static str>;
    fn cancel_pairing(&self, device: &str);
    fn connect(&self, device: &str) -> Result<(), &'static str>;
    fn disconnect(&self, device: &str) -> Result<(), &'static str>;
    fn forget(&self, adapter: &str, device: &str) -> Result<(), &'static str>;
}

pub trait Backend: Send + Sync {
    /// Connects; pairing questions arrive on `asks`. Blocks.
    fn open(&self, asks: async_channel::Sender<Request>) -> Result<Arc<dyn Ops>, &'static str>;
}

pub struct System;

/// A device's name inside one of our sentences. The device chose it, so it stands in quotation marks:
/// it must not read as part of what Nizho says.
fn quoted(name: &str) -> String {
    format!("\u{201c}{}\u{201d}", clean(name))
}

impl Backend for System {
    fn open(&self, asks: async_channel::Sender<Request>) -> Result<Arc<dyn Ops>, &'static str> {
        Bluez::start(asks).map(|b| Arc::new(b) as Arc<dyn Ops>).map_err(|_| NOT_RUNNING)
    }
}

impl Ops for Bluez {
    fn snapshot(&self) -> Result<Snapshot, &'static str> {
        Bluez::snapshot(self).map_err(|f| bluez::explain(Step::Search, &f))
    }
    fn set_powered(&self, adapter: &str, on: bool) -> Result<(), &'static str> {
        Bluez::set_powered(self, adapter, on).map_err(|f| bluez::explain(Step::Power, &f))
    }
    fn start_discovery(&self, adapter: &str) -> Result<(), &'static str> {
        Bluez::start_discovery(self, adapter).map_err(|f| bluez::explain(Step::Search, &f))
    }
    fn stop_discovery(&self, adapter: &str) {
        let _ = Bluez::stop_discovery(self, adapter);
    }
    fn pair(&self, device: &str) -> Result<Paired, &'static str> {
        Bluez::pair(self, device)
    }
    fn cancel_pairing(&self, device: &str) {
        Bluez::cancel_pairing(self, device)
    }
    fn connect(&self, device: &str) -> Result<(), &'static str> {
        Bluez::connect(self, device)
    }
    fn disconnect(&self, device: &str) -> Result<(), &'static str> {
        Bluez::disconnect(self, device)
    }
    fn forget(&self, adapter: &str, device: &str) -> Result<(), &'static str> {
        Bluez::forget(self, adapter, device)
    }
}

// ── what is shown, worked out without any widget ────────────────────────────

fn device_icon(icon: &str) -> &'static str {
    match icon {
        "audio-headset" => "headset",
        "audio-headphones" => "headphones",
        "audio-card" => "speaker-high",
        "input-keyboard" => "keyboard",
        "input-mouse" => "mouse-simple",
        "phone" => "device-mobile",
        "computer" => "laptop",
        "video-display" => "monitor",
        _ => "bluetooth",
    }
}

fn kind(icon: &str) -> Option<&'static str> {
    Some(match icon {
        "audio-headset" => "Headset",
        "audio-headphones" => "Headphones",
        "audio-card" => "Audio device",
        "input-keyboard" => "Keyboard",
        "input-mouse" => "Mouse",
        "input-gaming" => "Game controller",
        "phone" => "Phone",
        "computer" => "Computer",
        "video-display" => "Screen",
        _ => return None,
    })
}

fn about(device: &Device) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if let Some(kind) = kind(&device.icon) {
        out.push(("Kind", kind.to_string()));
    }
    if let Some(percent) = device.battery {
        out.push(("Battery", format!("{percent}%")));
    }
    if let Some(trusted) = device.trusted.filter(|_| device.paired) {
        out.push(("Connects without asking", if trusted { "Yes" } else { "No" }.to_string()));
    }
    if !device.address.is_empty() {
        out.push(("Address", clean(&device.address)));
    }
    out
}

/// What the device says it can do, from the standard service numbers. Others are left out.
fn abilities(services: &[String]) -> Vec<&'static str> {
    let has = |short: &str| services.iter().any(|s| s.to_ascii_lowercase() == format!("0000{short}-0000-1000-8000-00805f9b34fb"));
    [
        (["110b", "110b"], "Plays sound from this computer."),
        (["110a", "110a"], "Can send its sound to this computer."),
        (["111e", "1108"], "Has a microphone for calls."),
        (["110c", "110e"], "Can use play and pause buttons."),
        (["1124", "1812"], "Sends keys or pointer movement."),
        (["1105", "1105"], "Can receive files."),
        (["1116", "1116"], "Can share a network connection."),
    ].into_iter().filter(|(ids, _)| ids.iter().any(|id| has(id))).map(|(_, words)| words).collect()
}

fn this_computer(adapter: &Adapter) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if !adapter.name.is_empty() {
        out.push(("Name others see", clean(&adapter.name)));
    }
    if !adapter.address.is_empty() {
        out.push(("Address", clean(&adapter.address)));
    }
    if let Some(found) = adapter.discoverable {
        out.push(("Found when others search", if found { "Yes" } else { "No" }.to_string()));
    }
    out
}

const ADD: [&str; 3] = [
    "Put it in pairing mode. Its manual says how.",
    "Wait until it stands under Nearby, or press Search again.",
    "Press Pair beside it.",
];
const ADD_OFF: [&str; 2] = [
    "Turn on Bluetooth and put the device in pairing mode. Its manual says how.",
    "Wait until it stands under Nearby, then press Pair beside it.",
];
const TROUBLE: [&str; 3] = [
    "Check that the device is charged, turned on and close by.",
    "Headphones can still be connected to a phone. Disconnect them there first.",
    "Forget the device, then pair it again.",
];
const BEFORE: [&str; 2] = ["Put the device in pairing mode. Its manual says how.", "Keep it close and turned on."];
const PAIRING_TROUBLE: [&str; 2] = ["Put the device in pairing mode again and keep it close.", "Start pairing again, and answer on both devices."];
const FAILED_AGAIN: [&str; 2] = [
    "It may be connected to another phone or computer. Disconnect it there first.",
    "Check that the device is charged and turned on.",
];
/// After this long without a question or an answer, the page says what to look at.
const SLOW: Duration = Duration::from_secs(10);

fn is_audio(icon: &str) -> bool {
    icon.starts_with("audio-")
}

/// The advice for this device; the line about headphones is only for audio devices.
fn trouble(icon: &str) -> Vec<&'static str> {
    TROUBLE.iter().copied().filter(|line| is_audio(icon) || !line.starts_with("Headphones")).collect()
}

/// What a row of the list says under the name. `cells`: the kind and the battery have their own
/// columns; without them a nearby device's kind and a battery move here.
fn row_sub(device: &Device, busy: Option<&'static str>, cells: bool) -> Option<String> {
    if let Some(busy) = busy {
        return Some(busy.into());
    }
    if !device.paired {
        return (!cells).then(|| kind(&device.icon).map(str::to_string)).flatten();
    }
    let mut sub = if device.connected { "Connected" } else { "Not connected" }.to_string();
    if let Some(percent) = device.battery.filter(|_| !cells) {
        sub.push_str(&format!(", battery {percent}%"));
    }
    Some(sub)
}

/// Paired devices, then the others, each in the order BlueZ listed them.
fn split_devices(devices: &[Device]) -> (Vec<Device>, Vec<Device>) {
    devices.iter().cloned().partition(|d| d.paired)
}

/// "482913" as two groups of three, so it is easier to compare.
fn grouped(number: &str) -> String {
    if number.len() == 6 && number.is_ascii() {
        format!("{} {}", &number[..3], &number[3..])
    } else {
        number.to_string()
    }
}

/// What BlueZ's answer means for a device that is paired already: it need not be put in pairing mode.
fn not_connected(why: &str) -> &str {
    if why.starts_with("The device did not answer.") {
        "The device did not answer. Keep it close and turned on, then connect."
    } else {
        why
    }
}

/// How much room the page has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Room {
    /// The panel takes the list's place.
    Narrow,
    #[default]
    Usual,
    Wide,
}

const USUAL_FROM: i32 = 720;
const WIDE_FROM: i32 = 1280;
/// The widths of the Kind and Battery columns, and of the Pair button with its arrow.
const END: i32 = 104;

fn columns(room: Room, panel: bool) -> Option<(i32, i32)> {
    match (room, panel) {
        (Room::Narrow, _) | (Room::Usual, true) => None,
        (Room::Usual, false) => Some((232, 150)),
        (Room::Wide, true) => Some((430, 240)),
        (Room::Wide, false) => Some((600, 330)),
    }
}

const CSS: &str = "
list.lines.bt > row { min-height: 56px; }
list.lines.bt.tall-rows > row { min-height: 73px; }
list.lines.bt > row.open { background: @row_sel; border-radius: 8px; border-bottom-color: transparent; box-shadow: -12px 0 0 @row_sel, 12px 0 0 @row_sel; }
.bt-code { font-family: 'Noto Serif', serif; font-size: 40px; color: @text_hi; letter-spacing: 1px; line-height: 56px; }
.bt-strip-calm { color: @text_lo; }
entry.bt-entry { background: @window_bg_color; }
";

fn install_css() {
    if let Some(display) = gtk4::gdk::Display::default() {
        let provider = gtk4::CssProvider::new();
        provider.load_from_string(&nizho_shell_common::theme::sizes_follow_font(CSS));
        gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

/// What did not work, and about which device; no device: it concerns the page.
#[derive(Debug, Clone, PartialEq)]
struct Said {
    about: Option<String>,
    title: String,
    text: String,
    pairing: bool,
}

struct Pending {
    ask: Ask,
    /// Dropping it is a refusal, which is what BlueZ is told when the page goes.
    reply: Option<async_channel::Sender<Option<String>>>,
}

struct Inner {
    backend: Arc<dyn Backend>,
    root: gtk4::Box,
    power: gtk4::Switch,
    bar: adw::HeaderBar,
    /// The list and what stands under it.
    column: gtk4::Box,
    main: gtk4::ScrolledWindow,
    panel: gtk4::Box,
    panel_scroll: gtk4::ScrolledWindow,
    panel_body: gtk4::Box,
    room: Cell<Room>,
    /// The device BlueZ is waiting on since then.
    pairing_since: Cell<Option<Instant>>,
    /// Set when a panel is newly opened, so that it starts at its top.
    opened: Cell<bool>,
    /// Set while the switch is moved to match BlueZ, so that is not sent back.
    syncing: Cell<bool>,
    ops: RefCell<Option<Arc<dyn Ops>>>,
    opening: Cell<bool>,
    snapshot: RefCell<Option<Result<Snapshot, &'static str>>>,
    reading: Cell<bool>,
    selected: RefCell<Option<String>>,
    busy: RefCell<HashMap<String, &'static str>>,
    pairing: RefCell<Option<String>>,
    cancelled: Cell<bool>,
    asked: RefCell<Option<Pending>>,
    said: RefCell<Option<Said>>,
    search_until: Cell<Option<Instant>>,
    searched: Cell<bool>,
    shape: RefCell<String>,
    panel_shape: RefCell<String>,
    /// Counts the times the page came on screen; an older timer stops itself.
    shown: Cell<u32>,
}

#[derive(Clone)]
pub struct Bluetooth {
    inner: Rc<Inner>,
}

impl Bluetooth {
    pub fn new(backend: Arc<dyn Backend>) -> Bluetooth {
        install_css();
        let power = parts::switch("Bluetooth", false);
        power.set_sensitive(false);
        let heading = parts::list_title("Bluetooth", Some(&power));
        heading.set_margin_start(12);
        heading.set_height_request(68);
        let bar = adw::HeaderBar::new();
        bar.add_css_class("flat");
        bar.add_css_class("tall");
        bar.set_show_title(false);
        bar.pack_start(&heading);

        let column = gtk4::Box::new(Orientation::Vertical, 0);
        column.set_margin_start(24);
        column.set_margin_end(24);
        column.set_margin_top(4);
        column.set_margin_bottom(24);
        let scroller = |child: &gtk4::Box| gtk4::ScrolledWindow::builder().vexpand(true).hexpand(true)
            .hscrollbar_policy(gtk4::PolicyType::Never).child(child).build();
        let main = scroller(&column);
        let panel_body = gtk4::Box::new(Orientation::Vertical, 0);
        panel_body.set_margin_start(24);
        panel_body.set_margin_end(24);
        panel_body.set_margin_top(18);
        panel_body.set_margin_bottom(24);
        let panel_scroll = scroller(&panel_body);
        let rule = gtk4::Box::new(Orientation::Vertical, 0);
        rule.add_css_class("b-rule");
        let panel = gtk4::Box::new(Orientation::Horizontal, 0);
        panel.add_css_class("pg-panel");
        panel.append(&rule);
        panel.append(&panel_scroll);
        panel.set_visible(false);
        let top = gtk4::Box::new(Orientation::Vertical, 0);
        top.add_css_class("b-rule");
        let both = gtk4::Box::new(Orientation::Horizontal, 0);
        both.append(&main);
        both.append(&panel);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&bar);
        view.set_content(Some(&both));

        let bin = adw::BreakpointBin::new();
        bin.set_size_request(360, 200);
        bin.set_vexpand(true);
        bin.set_hexpand(true);
        bin.set_child(Some(&view));
        bin.add_css_class("b-page");
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse(&format!("max-width: {}px", USUAL_FROM - 1)).expect("condition"));
        let wide = adw::Breakpoint::new(adw::BreakpointCondition::parse(&format!("min-width: {WIDE_FROM}px")).expect("condition"));
        bin.add_breakpoint(narrow.clone());
        bin.add_breakpoint(wide.clone());
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        root.append(&bin);

        let page = Bluetooth {
            inner: Rc::new(Inner {
                backend, root, power, bar, column, main, panel, panel_scroll, panel_body,
                room: Cell::new(Room::Usual),
                pairing_since: Cell::new(None),
                opened: Cell::new(false),
                syncing: Cell::new(false),
                ops: RefCell::new(None),
                opening: Cell::new(false),
                snapshot: RefCell::new(None),
                reading: Cell::new(false),
                selected: RefCell::new(None),
                busy: RefCell::new(HashMap::new()),
                pairing: RefCell::new(None),
                cancelled: Cell::new(false),
                asked: RefCell::new(None),
                said: RefCell::new(None),
                search_until: Cell::new(None),
                searched: Cell::new(false),
                shape: RefCell::new(String::new()),
                panel_shape: RefCell::new(String::new()),
                shown: Cell::new(0),
            }),
        };
        let weak = Rc::downgrade(&page.inner);
        bin.connect_current_breakpoint_notify(move |bin| {
            let Some(inner) = weak.upgrade() else { return };
            let now = bin.current_breakpoint();
            inner.room.set(if now.as_ref() == Some(&wide) { Room::Wide } else if now.as_ref() == Some(&narrow) { Room::Narrow } else { Room::Usual });
            // Widgets must not be added while the size is being worked out.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(inner) = weak.upgrade() {
                    Bluetooth { inner }.render();
                }
            });
        });
        let keys = gtk4::EventControllerKey::new();
        let weak = Rc::downgrade(&page.inner);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(inner) = weak.upgrade() else { return glib::Propagation::Proceed };
            if key == gtk4::gdk::Key::Escape && inner.selected.borrow().is_some() && inner.pairing.borrow().is_none() {
                Bluetooth { inner }.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        page.inner.root.add_controller(keys);
        page.watch_power(&page.inner.power);
        let weak = Rc::downgrade(&page.inner);
        page.inner.root.connect_map(move |_| {
            if let Some(inner) = weak.upgrade() {
                Bluetooth { inner }.appear();
            }
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.root.connect_unmap(move |_| {
            // Folding the columns takes the page off and puts it back at once.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(inner) = weak.upgrade() {
                    if !inner.root.is_mapped() {
                        Bluetooth { inner }.leave();
                    }
                }
            });
        });
        page.render();
        page
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.inner.root
    }

    /// A click or Enter on a row: opens that device, or closes it when it is open.
    pub fn choose(&self, path: &str) {
        let inner = &self.inner;
        // While pairing, the panel belongs to the device being paired.
        if inner.pairing.borrow().is_some() {
            return;
        }
        if inner.selected.borrow().as_deref() == Some(path) {
            return self.close();
        }
        inner.selected.replace(Some(path.to_string()));
        inner.said.replace(None);
        inner.opened.set(true);
        self.render();
    }

    fn close(&self) {
        let was = self.inner.selected.take();
        self.inner.said.replace(None);
        self.render();
        if let Some(path) = was {
            parts::focus_named(self.inner.column.upcast_ref(), &format!("k:row:{path}"));
        }
    }

    pub fn searching(&self) -> bool {
        self.inner.search_until.get().is_some()
    }

    fn watch_power(&self, switch: &gtk4::Switch) {
        let weak = Rc::downgrade(&self.inner);
        switch.connect_active_notify(move |switch| {
            let Some(inner) = weak.upgrade() else { return };
            if inner.syncing.get() {
                return;
            }
            let on = switch.is_active();
            let page = Bluetooth { inner };
            let Some(adapter) = page.adapter() else { return };
            page.inner.searched.set(false);
            if !on {
                page.inner.search_until.set(None);
            }
            page.inner.said.replace(None);
            page.run(move |b| b.set_powered(&adapter.path, on), |page, result| page.power_answer(result));
        });
    }

    fn power_answer(&self, result: Result<(), &'static str>) {
        if let Err(why) = result {
            self.say_page(why);
            // The switch was moved by hand: draw again, though the words may be the same as last time.
            self.inner.shape.borrow_mut().clear();
        }
    }

    /// Runs one request off the interface's thread, then `done` back on it.
    fn run<T: Send + 'static>(&self, job: impl FnOnce(&dyn Ops) -> T + Send + 'static, done: impl FnOnce(&Bluetooth, T) + 'static) {
        let Some(ops) = self.inner.ops.borrow().clone() else { return };
        let page = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(result) = gtk4::gio::spawn_blocking(move || job(ops.as_ref())).await {
                done(&page, result);
                page.read();
                page.render();
            }
        });
    }

    fn appear(&self) {
        let shown = self.inner.shown.get() + 1;
        self.inner.shown.set(shown);
        self.inner.searched.set(false);
        if self.inner.ops.borrow().is_none() {
            self.connect_bus();
        } else {
            self.read();
        }
        let weak = Rc::downgrade(&self.inner);
        glib::timeout_add_local(Duration::from_secs(1), move || match weak.upgrade() {
            Some(inner) if inner.shown.get() == shown && inner.root.is_mapped() => {
                Bluetooth { inner }.read();
                glib::ControlFlow::Continue
            }
            _ => glib::ControlFlow::Break,
        });
    }

    fn connect_bus(&self) {
        if self.inner.opening.replace(true) {
            return;
        }
        let (tx, rx) = async_channel::unbounded::<Request>();
        let weak = Rc::downgrade(&self.inner);
        glib::spawn_future_local(async move {
            while let Ok(request) = rx.recv().await {
                let Some(inner) = weak.upgrade() else { break };
                Bluetooth { inner }.question(request);
            }
        });
        let (page, backend) = (self.clone(), self.inner.backend.clone());
        glib::spawn_future_local(async move {
            let opened = gtk4::gio::spawn_blocking(move || backend.open(tx)).await.unwrap_or(Err(NOT_RUNNING));
            page.inner.opening.set(false);
            match opened {
                Ok(ops) => {
                    page.inner.ops.replace(Some(ops));
                    page.read();
                }
                Err(why) => {
                    page.inner.snapshot.replace(Some(Err(why)));
                    page.render();
                }
            }
        });
    }

    /// Searching and pairing stop when the person leaves.
    fn leave(&self) {
        self.stop_search();
        self.cancel_pairing();
        self.inner.said.replace(None);
        self.inner.selected.replace(None);
        self.render();
    }

    /// A message about the page as a whole.
    fn say_page(&self, why: &str) {
        self.inner.said.replace(Some(Said { about: None, title: why.into(), text: String::new(), pairing: false }));
    }

    /// One reading at a time.
    pub fn read(&self) {
        let Some(ops) = self.inner.ops.borrow().clone() else { return };
        if self.inner.reading.replace(true) {
            return;
        }
        let page = self.clone();
        glib::spawn_future_local(async move {
            let read = gtk4::gio::spawn_blocking(move || ops.snapshot()).await;
            page.inner.reading.set(false);
            if let Ok(read) = read {
                page.inner.snapshot.replace(Some(read));
                page.search_when_due();
                page.render();
            }
        });
    }

    fn search_when_due(&self) {
        let powered = self.adapter().is_some_and(|a| a.powered);
        // Once when the page comes on screen (or Bluetooth comes on); after that, on request.
        if powered && self.inner.root.is_mapped() && !self.inner.searched.replace(true) {
            self.start_search();
        }
        if self.inner.search_until.get().is_some_and(|t| Instant::now() >= t) {
            self.stop_search();
        }
    }

    fn adapter(&self) -> Option<Adapter> {
        self.inner.snapshot.borrow().as_ref()?.as_ref().ok()?.adapter.clone()
    }

    fn start_search(&self) {
        let Some(adapter) = self.adapter() else { return };
        if !adapter.powered || self.inner.pairing.borrow().is_some() {
            return;
        }
        self.inner.search_until.set(Some(Instant::now() + SEARCH_FOR));
        if adapter.discovering {
            return;
        }
        let path = adapter.path.clone();
        self.run(move |b| b.start_discovery(&adapter.path), move |page, result| {
            if let Err(why) = result {
                page.inner.search_until.set(None);
                page.say_page(why);
            } else if !page.inner.root.is_mapped() {
                // The page was left before the search had started, so the stop came too early.
                page.run(move |b| b.stop_discovery(&path), |_, ()| {});
            }
        });
    }

    pub fn stop_search(&self) {
        if self.inner.search_until.take().is_none() {
            return;
        }
        let Some(adapter) = self.adapter() else { return };
        self.run(move |b| b.stop_discovery(&adapter.path), |_, ()| {});
    }

    fn pair(&self, device: Device) {
        if self.inner.pairing.borrow().is_some() {
            return;
        }
        // Searching and pairing get in each other's way on many adapters.
        self.stop_search();
        self.inner.pairing.replace(Some(device.path.clone()));
        self.inner.cancelled.set(false);
        self.inner.said.replace(None);
        self.inner.busy.borrow_mut().insert(device.path.clone(), "Pairing");
        self.inner.selected.replace(Some(device.path.clone()));
        self.inner.pairing_since.set(Some(Instant::now()));
        self.inner.opened.set(true);
        self.render();
        let (path, name) = (device.path.clone(), quoted(&device.name));
        let target = path.clone();
        self.run(move |b| b.pair(&target), move |page, result| {
            page.inner.pairing.replace(None);
            page.inner.busy.borrow_mut().remove(&path);
            page.inner.asked.replace(None);
            let words = match result {
                _ if page.inner.cancelled.get() => None,
                Ok(Paired::Connected) => None,
                Ok(Paired::NotConnected(why)) => Some((format!("{name} is paired but not connected"), not_connected(why))),
                Err(why) => Some((format!("Couldn’t pair {name}"), why)),
            };
            page.inner.said.replace(words.map(|(title, text)| Said { about: Some(path.clone()), title, text: text.into(), pairing: true }));
        });
    }

    fn cancel_pairing(&self) {
        let Some(path) = self.inner.pairing.borrow().clone() else { return };
        self.inner.cancelled.set(true);
        self.inner.asked.replace(None);
        self.run(move |b| b.cancel_pairing(&path), |_, ()| {});
        self.render();
    }

    /// A question from BlueZ about the device being paired.
    fn question(&self, request: Request) {
        if request.ask == Ask::Cancelled {
            self.inner.asked.replace(None);
        } else {
            // The question is about the device being paired: show its page.
            let pairing = self.inner.pairing.borrow().clone();
            if let Some(path) = pairing {
                self.inner.selected.replace(Some(path));
            }
            self.inner.asked.replace(Some(Pending { ask: request.ask, reply: request.reply }));
        }
        self.render();
    }

    fn answer(&self, text: Option<String>) {
        let Some(pending) = self.inner.asked.take() else { return };
        let refused = text.is_none();
        if let Some(reply) = pending.reply {
            let _ = reply.try_send(text);
        }
        if refused {
            self.cancel_pairing();
        }
        self.render();
    }

    fn act_on(&self, path: String, connected: bool) {
        self.inner.busy.borrow_mut().insert(path.clone(), if connected { "Disconnecting" } else { "Connecting" });
        self.inner.said.replace(None);
        self.render();
        let target = path.clone();
        self.run(
            move |b| if connected { b.disconnect(&target) } else { b.connect(&target) },
            move |page, result| {
                page.inner.busy.borrow_mut().remove(&path);
                if let Err(why) = result {
                    let title = if connected { "Couldn’t disconnect" } else { "Couldn’t connect" };
                    let text = why.strip_prefix("Could not connect. ").unwrap_or(why);
                    page.inner.said.replace(Some(Said { about: Some(path.clone()), title: title.into(), text: text.into(), pairing: false }));
                }
            },
        );
    }

    fn ask_forget(&self, device: &Device) {
        let title = format!("Forget {}?", quoted(&device.name));
        let parent = self.inner.root.root().and_downcast::<gtk4::Window>();
        let dialog = adw::MessageDialog::new(parent.as_ref(), Some(&title), Some("This computer will no longer connect to it. To use it again, pair it again."));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("forget", "Forget");
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let (page, path) = (self.clone(), device.path.clone());
        dialog.connect_response(None, move |_, response| {
            if response != "forget" {
                return;
            }
            let Some(adapter) = page.adapter() else { return };
            let path = path.clone();
            page.run(move |b| b.forget(&adapter.path, &path), |page, result| {
                if let Err(why) = result {
                    page.say_page(why);
                }
            });
        });
        dialog.present();
    }

    // ── drawing ─────────────────────────────────────────────────────────────

    fn button(&self, words: &str, kind: Kind, id: &str, enabled: bool, press: impl Fn(&Bluetooth) + 'static) -> gtk4::Button {
        let button = parts::button(words, kind, None);
        button.set_halign(Align::Start);
        button.set_widget_name(&format!("k:{id}"));
        button.set_sensitive(enabled);
        let weak = Rc::downgrade(&self.inner);
        button.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                press(&Bluetooth { inner });
            }
        });
        button
    }

    pub fn render(&self) {
        let inner = &self.inner;
        let snapshot = inner.snapshot.borrow().clone();
        let room = inner.room.get();
        let said = inner.said.borrow().clone();
        let page_said = said.as_ref().filter(|s| s.about.is_none()).map(|s| s.title.clone());
        let snapshot = match snapshot {
            None => return self.without_list("reading", room, &page_said),
            Some(Err(why)) => return self.without_list(why, room, &page_said),
            Some(Ok(snapshot)) => snapshot,
        };
        let Some(adapter) = snapshot.adapter.clone() else { return self.without_list("no-adapter", room, &page_said) };

        inner.syncing.set(true);
        inner.power.set_visible(true);
        inner.power.set_active(adapter.powered);
        inner.power.set_sensitive(true);
        inner.syncing.set(false);

        // The panel is there for the device that was chosen, or the one being paired.
        let chosen = inner.selected.borrow().clone();
        let device = chosen.as_deref().and_then(|w| snapshot.devices.iter().find(|d| d.path == w)).cloned();
        let device = device.filter(|_| adapter.powered);
        if device.is_none() && inner.pairing.borrow().is_none() {
            inner.selected.replace(None);
        }
        let open = device.is_some();
        inner.panel.set_visible(open);
        inner.main.set_visible(!(open && room == Room::Narrow));
        inner.panel.set_hexpand(room == Room::Narrow);
        inner.panel.set_size_request(match room { Room::Narrow => -1, Room::Usual => 400, Room::Wide => 440 }, -1);
        inner.main.set_hexpand(true);
        inner.panel_scroll.set_hexpand(true);

        let busy = inner.busy.borrow().clone();
        let pairing = inner.pairing.borrow().is_some();
        let slow = pairing && inner.asked.borrow().is_none() && inner.pairing_since.get().is_some_and(|t| t.elapsed() >= SLOW);
        let facts = this_computer(&adapter);
        let searching = self.searching();
        let (mine, near) = split_devices(&snapshot.devices);
        let shape = format!("{}|{mine:?}|{near:?}|{busy:?}|{pairing}|{slow}|{searching}|{room:?}|{open}|{:?}|{facts:?}|{page_said:?}",
            adapter.powered, device.as_ref().map(|d| &d.path));
        if *inner.shape.borrow() != shape {
            let focus = parts::focused_name(&inner.column);
            let body = self.body(&adapter, &mine, &near, device.as_ref().map(|d| d.path.as_str()), slow, page_said);
            fill(&inner.column, &body);
            inner.shape.replace(shape);
            if let Some(focus) = focus {
                parts::focus_named(inner.column.upcast_ref(), &focus);
            }
        }
        self.details(device, slow);
    }

    /// Nothing answering, or no adapter: a strip, and what works without Bluetooth.
    fn without_list(&self, what: &str, room: Room, page_said: &Option<String>) {
        let inner = &self.inner;
        inner.power.set_visible(false);
        inner.panel.set_visible(false);
        inner.main.set_visible(true);
        let shape = format!("without|{what}|{room:?}|{page_said:?}");
        if *inner.shape.borrow() == shape {
            return;
        }
        let strip = match what {
            "reading" => None,
            "no-adapter" => Some(parts::strip("warning-circle", "No Bluetooth adapter found",
                "This computer has nothing to connect Bluetooth devices with. A USB Bluetooth adapter can add it.", &[])),
            NOT_RUNNING => Some(parts::strip("warning-circle", "Can’t use Bluetooth",
                "Bluetooth isn’t running on this computer. Try restarting the computer.", &[])),
            why => Some(parts::strip("warning-circle", "Can’t use Bluetooth", why, &[])),
        };
        let body: Vec<gtk4::Widget> = match strip {
            None => vec![parts::paragraph("Asking the Bluetooth service.", "pg-lo").upcast()],
            Some(strip) => {
                let title = parts::group_title("My devices");
                title.set_margin_bottom(8);
                let none = gtk4::ListBox::builder().selection_mode(gtk4::SelectionMode::None).build();
                none.set_css_classes(&["lines", "pg-set", "bt"]);
                let words = parts::paragraph("No devices to show", "pg-lo");
                words.set_valign(Align::Center);
                none.append(&gtk4::ListBoxRow::builder().activatable(false).focusable(false).selectable(false).child(&words).build());
                let mine = stack(0, [title.upcast(), none.upcast()]);
                let wide = room == Room::Wide;
                let columns = side_by_side(room, vec![without_bluetooth().upcast(), related(true, false, wide)]);
                strip.set_margin_bottom(parts::group_gap(wide));
                mine.set_margin_bottom(parts::group_gap(wide));
                vec![strip.upcast(), mine.upcast(), columns]
            }
        };
        fill(&inner.column, &body);
        inner.shape.replace(shape);
    }

    /// The list and what stands under it.
    fn body(&self, adapter: &Adapter, mine: &[Device], near: &[Device], open: Option<&str>, slow: bool, page_said: Option<String>) -> Vec<gtk4::Widget> {
        let inner = &self.inner;
        let room = inner.room.get();
        let panel = open.is_some();
        let cells = columns(room, panel);
        let wide = room == Room::Wide;
        let gap = parts::group_gap(wide);
        let on = adapter.powered;
        let ends = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
        let mut body: Vec<gtk4::Widget> = Vec::new();
        if let Some(said) = page_said {
            let problem = parts::problem(&said, None);
            problem.set_margin_bottom(18);
            body.push(problem.upcast());
        }
        if !on {
            let turn_on = self.button("Turn on Bluetooth", Kind::Ink, "on", true, |page| {
                if let Some(adapter) = page.adapter() {
                    page.inner.searched.set(false);
                    page.run(move |b| b.set_powered(&adapter.path, true), |page, result| page.power_answer(result));
                }
            });
            let strip = parts::strip("bluetooth-slash", "Bluetooth is off", "A Bluetooth mouse or keyboard doesn’t work while this is off.", &[&turn_on]);
            // Off is a choice, not a fault: the sign is not in the warning colour.
            if let Some(sign) = strip.first_child() {
                sign.set_css_classes(&["bt-strip-calm"]);
            }
            strip.set_margin_bottom(gap);
            body.push(strip.upcast());
        } else if mine.is_empty() {
            body.push(nothing_paired(near.is_empty()).upcast());
        }

        if !mine.is_empty() {
            // Off: the devices are named, and none can be opened.
            let cells = if on { cells } else if room == Room::Narrow { None } else { Some((if room == Room::Wide { 780 } else { 382 }, 0)) };
            body.push(heading("My devices", cells.filter(|_| on), "Battery", None, &ends));
            let list = self.list(mine.iter().map(|d| self.row(d, cells, on, open, slow, &ends)).collect(), "My devices", room, panel);
            body.push(list.upcast());
        }
        if on {
            let end: gtk4::Widget = if self.searching() {
                parts::label("Searching…", "pg-lo").upcast()
            } else {
                self.button("Search again", Kind::Quiet, "search", inner.pairing.borrow().is_none(), |page| page.start_search()).upcast()
            };
            let heading = heading("Nearby", cells.filter(|_| !near.is_empty()), "", Some(&end), &ends);
            if !mine.is_empty() {
                heading.set_margin_top(gap);
            }
            body.push(heading);
            let mut rows: Vec<gtk4::ListBoxRow> = near.iter().map(|d| self.row(d, cells, true, open, slow, &ends)).collect();
            if rows.is_empty() {
                let line = gtk4::Box::new(Orientation::Horizontal, 16);
                line.append(&parts::paragraph("No device in view", "pg-text"));
                let what = if self.searching() { "Put it in pairing mode." } else { "Put it in pairing mode, then press Search again." };
                let what = parts::paragraph(what, "pg-lo");
                what.set_hexpand(true);
                line.append(&what);
                rows.push(gtk4::ListBoxRow::builder().activatable(false).focusable(false).selectable(false).child(&line).build());
            }
            body.push(self.list(rows, "Nearby", room, panel).upcast());
        }

        let facts = this_computer(adapter);
        let computer = (!facts.is_empty()).then(|| parts::facts("This computer", &facts, &[], 186, wide).upcast::<gtk4::Widget>());
        let add = parts::help("To add a device", if on { &ADD[..] } else { &ADD_OFF[..] }).upcast::<gtk4::Widget>();
        let below = if !on {
            let left = stack(gap, std::iter::once(add).chain(computer));
            let right = stack(gap, [without_bluetooth().upcast(), related(true, false, wide)]);
            side_by_side(room, vec![left.upcast(), right.upcast()])
        } else if panel && !wide {
            let note = parts::paragraph("Not in the list? Put the device in pairing mode (its manual says how), then search again.", "pg-help");
            note.set_max_width_chars(62);
            stack(26, [note.upcast()].into_iter().chain(computer).chain([related(false, true, wide)])).upcast()
        } else {
            let trouble = (!panel).then(|| parts::help("If a device does not connect", &TROUBLE).upcast::<gtk4::Widget>());
            let related = related(false, true, wide);
            if wide {
                side_by_side(room, [Some(add), trouble, computer, Some(related)].into_iter().flatten().collect())
            } else {
                let left = stack(26, std::iter::once(add).chain(computer));
                let right = stack(26, trouble.into_iter().chain([related]));
                side_by_side(room, vec![left.upcast(), right.upcast()])
            }
        };
        if let Some(last) = body.last() {
            last.set_margin_bottom(if on && panel && !wide { 12 } else { gap });
        }
        body.push(below);
        body
    }

    fn list(&self, rows: Vec<gtk4::ListBoxRow>, name: &str, room: Room, panel: bool) -> gtk4::ListBox {
        let list = gtk4::ListBox::builder().selection_mode(gtk4::SelectionMode::None).build();
        list.set_css_classes(&["lines", "pg-set", "bt"]);
        if room == Room::Wide && !panel {
            list.add_css_class("tall-rows");
        }
        list.update_property(&[Property::Label(name)]);
        for row in rows {
            list.append(&row);
        }
        let weak = Rc::downgrade(&self.inner);
        list.connect_row_activated(move |_, row| {
            if let (Some(inner), Some(path)) = (weak.upgrade(), row.widget_name().strip_prefix("k:row:")) {
                Bluetooth { inner }.choose(path);
            }
        });
        list
    }

    fn row(&self, device: &Device, cells: Option<(i32, i32)>, on: bool, open: Option<&str>, slow: bool, ends: &gtk4::SizeGroup) -> gtk4::ListBoxRow {
        let pairing = self.inner.pairing.borrow().clone();
        let mine = pairing.as_deref() == Some(device.path.as_str());
        let mut busy = self.inner.busy.borrow().get(&device.path).copied();
        if mine && slow {
            busy = Some("Pairing. Still waiting for its answer");
        }
        let name = clean(&device.name);
        let sub = if on { row_sub(device, busy, cells.is_some()) } else { Some("Not connected".into()) };

        let line = gtk4::Box::new(Orientation::Horizontal, 24);
        line.append(&parts::icon(device_icon(&device.icon), 20, "ic"));
        let rest = gtk4::Box::new(Orientation::Horizontal, 16);
        rest.set_hexpand(true);
        let words = gtk4::Box::new(Orientation::Vertical, 0);
        words.set_hexpand(true);
        words.set_valign(Align::Center);
        let title = parts::label(&name, "pg-name");
        title.set_width_chars(1);
        words.append(&title);
        if let Some(sub) = &sub {
            let sub = parts::label(sub, "pg-sub");
            sub.set_width_chars(1);
            words.append(&sub);
        }
        rest.append(&words);
        if let Some((first, second)) = cells {
            rest.append(&cell(kind(&device.icon).unwrap_or(""), first, "pg-lo"));
            if second > 0 {
                let battery = device.battery.filter(|_| device.paired).map(|p| format!("{p}%")).unwrap_or_default();
                rest.append(&cell(&battery, second, "pg-lo"));
            }
        }
        let end = gtk4::Box::new(Orientation::Horizontal, 12);
        end.set_size_request(END, -1);
        // What is in it expands to stand at the right; the box itself must not take from the columns.
        end.set_hexpand(false);
        end.set_valign(Align::Center);
        let arrow = parts::chevron();
        arrow.set_hexpand(true);
        arrow.set_halign(Align::End);
        if on && !mine {
            // The open device has its Pair button in the panel.
            if !device.paired && open != Some(device.path.as_str()) {
                let target = device.clone();
                let pair = self.button("Pair", Kind::Quiet, &format!("pair:{}", device.path), busy.is_none() && pairing.is_none(), move |page| page.pair(target.clone()));
                pair.update_property(&[Property::Label(&format!("Pair {name}"))]);
                pair.set_halign(Align::End);
                pair.set_hexpand(true);
                arrow.set_hexpand(false);
                end.append(&pair);
            }
            end.append(&arrow);
        }
        if on || cells.is_none() {
            ends.add_widget(&end);
            rest.append(&end);
        }
        line.append(&rest);
        let row = gtk4::ListBoxRow::builder().selectable(false).activatable(on).focusable(on).child(&line).build();
        row.set_widget_name(&format!("k:row:{}", device.path));
        if open == Some(device.path.as_str()) {
            row.add_css_class("open");
        }
        let battery = device.battery.filter(|_| device.paired).map(|p| format!("battery {p}%"));
        let spoken = [Some(name), sub, kind(&device.icon).map(str::to_string), battery.filter(|_| cells.is_some())];
        row.update_property(&[Property::Label(&spoken.into_iter().flatten().collect::<Vec<_>>().join(", "))]);
        row
    }

    /// The panel: one device, what can be done with it and what BlueZ says of it.
    fn details(&self, device: Option<Device>, slow: bool) {
        let inner = &self.inner;
        let Some(device) = device else {
            inner.panel_shape.borrow_mut().clear();
            fill(&inner.panel_body, &[]);
            return;
        };
        let wide = inner.room.get() == Room::Wide;
        let pairing = inner.pairing.borrow().clone();
        let mine = pairing.as_deref() == Some(device.path.as_str());
        let asked = inner.asked.borrow().as_ref().map(|p| p.ask.clone()).filter(|_| mine);
        let said = inner.said.borrow().clone().filter(|s| s.about.as_deref() == Some(device.path.as_str()));
        let busy = inner.busy.borrow().get(&device.path).copied();
        let name = clean(&device.name);
        let named = quoted(&device.name);
        let shape = format!("{device:?}|{busy:?}|{said:?}|{mine}|{}|{asked:?}|{slow}|{wide}|{:?}", pairing.is_some(), inner.room.get());
        if *inner.panel_shape.borrow() == shape {
            return;
        }
        let focus = parts::focused_name(&inner.panel_body);
        let mut body: Vec<gtk4::Widget> = Vec::new();

        let head = gtk4::Box::new(Orientation::Horizontal, 8);
        let title = parts::heading(&name, "t-name");
        title.set_wrap(true);
        title.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::None);
        title.set_hexpand(true);
        head.append(&title);
        let close = parts::icon_button("x", "Close");
        close.set_widget_name("k:close");
        close.set_valign(Align::Start);
        let weak = Rc::downgrade(&self.inner);
        close.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Bluetooth { inner }.close();
            }
        });
        if !mine {
            head.append(&close);
        }
        body.push(head.upcast());
        let status = match busy {
            Some("Pairing") if slow => "Pairing. Still waiting for its answer.",
            Some("Pairing") => "Pairing.",
            Some("Connecting") => "Connecting…",
            Some("Disconnecting") => "Disconnecting…",
            _ if device.connected => "Connected.",
            _ if device.paired => "Not connected.",
            _ => "Not paired.",
        };
        let status = parts::paragraph(status, "pg-lo");
        status.set_margin_bottom(16);
        body.push(status.upcast());

        if let Some(said) = &said {
            let problem = parts::problem(&said.title, Some(&said.text));
            problem.set_margin_bottom(16);
            body.push(problem.upcast());
        }
        let failed_pairing = said.as_ref().is_some_and(|s| s.pairing) && !device.paired;
        let mut grab: Option<gtk4::Widget> = None;
        if let Some(ask) = &asked {
            grab = self.question_widgets(ask, &name, &mut body);
        } else if mine {
            if slow {
                let look = parts::paragraph(&format!("Look at {named}. It may ask you to allow this computer."), "pg-help");
                look.set_margin_bottom(16);
                body.push(look.upcast());
            }
            body.push(self.button("Cancel pairing", Kind::Quiet, "cancel", true, |page| page.cancel_pairing()).upcast());
        } else {
            let free = busy.is_none() || busy == Some("Pairing");
            let target = device.clone();
            let main = if !device.paired {
                let words = if failed_pairing { "Pair again" } else { "Pair" };
                self.button(words, Kind::Ink, "pair", free && pairing.is_none(), move |page| page.pair(target.clone()))
            } else {
                let words = if device.connected { "Disconnect" } else { "Connect" };
                let kind = if device.connected { Kind::Quiet } else { Kind::Ink };
                self.button(words, kind, "connect", free, move |page| page.act_on(target.path.clone(), target.connected))
            };
            if device.paired {
                let target = device.clone();
                let forget = self.button("Forget this device", Kind::Quiet, "forget", free, move |page| page.ask_forget(&target));
                body.push(parts::buttons(&[&main, &forget]));
            } else {
                body.push(parts::buttons(&[&main]));
            }
        }

        let facts = parts::facts("Device", &about(&device), &[], 186, wide);
        facts.set_margin_top(parts::group_gap(wide));
        body.push(facts.upcast());
        let mut groups: Vec<gtk4::Widget> = Vec::new();
        if mine {
            groups.push(parts::help("If it does not work", &PAIRING_TROUBLE).upcast());
        } else if failed_pairing {
            groups.push(parts::help("If it fails again", &FAILED_AGAIN).upcast());
        } else {
            match abilities(&device.services).as_slice() {
                [] => {}
                [one] => groups.push(parts::note("What it says it can do", one).upcast()),
                all => groups.push(parts::help("What it says it can do", all).upcast()),
            }
            if device.paired {
                groups.push(parts::help("If it does not connect", &trouble(&device.icon)).upcast());
                if is_audio(&device.icon) {
                    let sound = parts::go("speaker-high", "Volume and microphone", "Sound", "Sound", wide);
                    groups.push(parts::links("Related", vec![sound]).upcast());
                }
            } else {
                groups.push(parts::help("Before you pair", &BEFORE).upcast());
            }
        }
        for group in groups {
            group.set_margin_top(parts::group_gap(wide));
            body.push(group);
        }
        if wide { inner.panel_body.add_css_class(parts::WHOLE_SCREEN) } else { inner.panel_body.remove_css_class(parts::WHOLE_SCREEN) }
        fill(&inner.panel_body, &body);
        inner.panel_shape.replace(shape);
        if inner.opened.replace(false) {
            inner.panel_scroll.vadjustment().set_value(0.0);
            if inner.room.get() == Room::Narrow {
                close.grab_focus();
            }
        }
        if let Some(grab) = grab {
            grab.grab_focus();
        } else if let Some(focus) = focus {
            parts::focus_named(inner.panel_body.upcast_ref(), &focus);
        }
    }

    /// The question BlueZ asked, in the panel. Returns what should get the keyboard.
    fn question_widgets(&self, ask: &Ask, name: &str, body: &mut Vec<gtk4::Widget>) -> Option<gtk4::Widget> {
        let named = quoted(name);
        let lead = |words: &str| parts::paragraph(words, "pg-name");
        let help = |words: &str| {
            let label = parts::paragraph(words, "pg-help");
            label.set_margin_bottom(16);
            label
        };
        let big = |code: &str| {
            let label = parts::paragraph(code, "bt-code");
            label.set_margin_top(8);
            label.set_margin_bottom(8);
            label
        };
        let cancel = self.button("Cancel pairing", Kind::Quiet, "cancel", true, |page| page.answer(None));
        match ask {
            Ask::Confirm(number) => {
                let shown = grouped(number);
                body.push(lead("Does the other device show the same number?").upcast());
                body.push(big(&shown).upcast());
                body.push(help(&format!("Pair only if {named} shows this number. If the numbers differ, cancel.")).upcast());
                let yes = self.button("They match", Kind::Ink, "yes", true, |page| page.answer(Some(String::new())));
                body.push(parts::buttons(&[&yes, &cancel]));
                // A stray Enter must not accept a number nobody compared.
                Some(cancel.upcast())
            }
            Ask::Pin | Ask::Passkey => {
                let passkey = *ask == Ask::Passkey;
                if passkey {
                    body.push(lead(&format!("Type the six-digit code that {named} shows.")).upcast());
                } else {
                    body.push(lead(&format!("Type the PIN for {named}.")).upcast());
                    body.push(parts::paragraph("Its manual gives it; many devices use 0000.", "pg-help").upcast());
                }
                let entry = gtk4::Entry::new();
                entry.set_halign(Align::Start);
                entry.set_size_request(220, -1);
                entry.set_margin_top(14);
                entry.set_margin_bottom(16);
                entry.set_widget_name("k:code");
                entry.add_css_class("bt-entry");
                let label = if passkey { "Code" } else { "PIN" };
                entry.update_property(&[Property::Label(label)]);
                if passkey {
                    entry.set_input_purpose(gtk4::InputPurpose::Digits);
                    entry.set_max_length(6);
                }
                body.push(entry.clone().upcast());
                let typed = entry.clone();
                let pair = self.button("Pair", Kind::Ink, "yes", false, move |page| page.answer(Some(typed.text().to_string())));
                let good = move |text: &str| if passkey { text.len() == 6 && bluez::valid_passkey(text).is_some() } else { bluez::valid_pin(text) };
                let enable = pair.clone();
                entry.connect_changed(move |e| enable.set_sensitive(good(&e.text())));
                let press = pair.clone();
                entry.connect_activate(move |_| {
                    if press.is_sensitive() {
                        press.emit_clicked();
                    }
                });
                body.push(parts::buttons(&[&pair, &cancel]));
                Some(entry.upcast())
            }
            Ask::Show { code, typed } => {
                body.push(lead(&format!("Type this code on {named}, then press Enter there.")).upcast());
                body.push(big(code).upcast());
                if *typed > 0 {
                    body.push(help(&format!("Keys typed: {typed}.")).upcast());
                }
                body.push(cancel.clone().upcast());
                None
            }
            Ask::Cancelled => None,
        }
    }
}

fn fill(into: &gtk4::Box, parts: &[gtk4::Widget]) {
    while let Some(child) = into.first_child() {
        into.remove(&child);
    }
    for part in parts {
        into.append(part);
    }
}

fn stack(gap: i32, parts: impl IntoIterator<Item = gtk4::Widget>) -> gtk4::Box {
    let column = gtk4::Box::new(Orientation::Vertical, gap);
    for part in parts {
        column.append(&part);
    }
    column
}

/// Equal columns; one under the other where the page is narrow.
fn side_by_side(room: Room, parts: Vec<gtk4::Widget>) -> gtk4::Widget {
    if room == Room::Narrow {
        return stack(26, parts).upcast();
    }
    let line = parts::side_by_side(40);
    if room == Room::Wide {
        line.add_css_class(parts::WHOLE_SCREEN);
    }
    for (at, part) in parts.into_iter().enumerate() {
        part.set_valign(Align::Start);
        part.set_hexpand(true);
        line.attach(&part, at as i32, 0, 1, 1);
    }
    line.upcast()
}

fn cell(words: &str, width: i32, class: &str) -> gtk4::Label {
    let label = parts::label(words, class);
    label.set_width_chars(1);
    label.set_max_width_chars(1);
    label.set_size_request(width, -1);
    label.set_valign(Align::Center);
    label
}

/// The line over a list: its title, the columns' names, and what stands at its end.
fn heading(title: &str, cells: Option<(i32, i32)>, battery: &str, end: Option<&gtk4::Widget>, ends: &gtk4::SizeGroup) -> gtk4::Widget {
    let line = gtk4::Box::new(Orientation::Horizontal, 16);
    line.set_height_request(32);
    line.set_margin_bottom(4);
    let title = parts::group_title(title);
    title.set_hexpand(true);
    title.set_valign(Align::Center);
    line.append(&title);
    if let Some((first, second)) = cells {
        line.append(&cell("Kind", first, "pg-h"));
        if second > 0 {
            line.append(&cell(battery, second, "pg-h"));
        }
    }
    let at = gtk4::Box::new(Orientation::Horizontal, 0);
    at.set_size_request(END, -1);
    at.set_hexpand(false);
    if let Some(end) = end {
        end.set_hexpand(true);
        end.set_halign(Align::End);
        end.set_valign(Align::Center);
        at.append(end);
    }
    ends.add_widget(&at);
    line.append(&at);
    line.upcast()
}

fn nothing_paired(nothing_near: bool) -> gtk4::Box {
    let line = gtk4::Box::new(Orientation::Horizontal, 12);
    line.set_margin_bottom(28);
    let icon = parts::icon("bluetooth", 32, "ic-hi");
    icon.set_valign(Align::Start);
    icon.set_margin_top(4);
    line.append(&icon);
    let words = gtk4::Box::new(Orientation::Vertical, 6);
    let title = parts::heading("No paired devices yet", "t-name");
    title.set_ellipsize(gtk4::pango::EllipsizeMode::None);
    title.set_wrap(true);
    words.append(&title);
    words.append(&parts::paragraph(if nothing_near { "Devices you pair stand here." } else { "Choose a device under Nearby, then press Pair." }, "pg-lo"));
    line.append(&words);
    line
}

fn without_bluetooth() -> gtk4::Box {
    parts::note("Without Bluetooth", "Headphones with a cable and a USB mouse or keyboard work as before.")
}

/// The pages a person may want from here.
fn related(sound: bool, phone: bool, wide: bool) -> gtk4::Widget {
    let mut rows = Vec::new();
    if sound {
        rows.push(parts::go("speaker-high", "Volume and microphone", "Sound", "Sound", wide));
    }
    rows.push(parts::go("devices", "Keyboard, mouse and touchpad", "Devices", "Devices", wide));
    if phone {
        rows.push(parts::go("device-mobile", "Link with your phone", "Devices", "Devices/phone", wide));
    }
    parts::links("Related", rows).upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(path: &str, name: &str, paired: bool, connected: bool) -> Device {
        Device { path: path.into(), address: "00:00:5E:00:53:10".into(), name: name.into(), icon: "audio-headphones".into(), paired, connected, ..Device::default() }
    }

    #[test]
    fn a_device_is_told_of_only_by_what_it_reports() {
        let mut d = device("/a", "Buds", true, true);
        assert_eq!(about(&d), [("Kind", "Headphones".to_string()), ("Address", "00:00:5E:00:53:10".into())]);
        d.battery = Some(80);
        d.icon = "unknown-thing".into();
        assert_eq!(about(&d), [("Battery", "80%".to_string()), ("Address", "00:00:5E:00:53:10".into())]);
        d.trusted = Some(true);
        assert_eq!(about(&d)[1], ("Connects without asking", "Yes".to_string()));
        let ids = ["0000110B-0000-1000-8000-00805F9B34FB", "0000111e-0000-1000-8000-00805f9b34fb", "0000fe2c-0000-1000-8000-00805f9b34fb"].map(String::from);
        assert_eq!(abilities(&ids), ["Plays sound from this computer.", "Has a microphone for calls."]);
        // 1115 is the side that uses a shared connection, 1116 the side that gives it.
        let network = |short: &str| abilities(&[format!("0000{short}-0000-1000-8000-00805f9b34fb")]);
        assert!(network("1115").is_empty());
        assert_eq!(network("1116"), ["Can share a network connection."]);
        assert!(this_computer(&Adapter::default()).is_empty());
        let adapter = Adapter { name: "nizho".into(), discoverable: Some(false), ..Adapter::default() };
        assert_eq!(this_computer(&adapter), [("Name others see", "nizho".to_string()), ("Found when others search", "No".into())]);
    }

    #[test]
    fn paired_and_nearby_devices_are_listed_with_their_state_in_plain_text() {
        let mut mine = device("/a", "Mullai\u{1b}\n Buds", true, true);
        mine.battery = Some(80);
        let near = device("/b", "<i>TV</i>", false, false);
        let (paired, nearby) = split_devices(&[near.clone(), mine.clone()]);
        assert_eq!((paired, nearby), (vec![mine.clone()], vec![near.clone()]));
        assert_eq!(row_sub(&mine, None, true).as_deref(), Some("Connected"));
        assert_eq!(row_sub(&mine, None, false).as_deref(), Some("Connected, battery 80%"));
        assert_eq!(row_sub(&near, None, true), None);
        assert_eq!(row_sub(&near, None, false).as_deref(), Some("Headphones"));
        assert_eq!(row_sub(&near, Some("Pairing"), true).as_deref(), Some("Pairing"));
    }

    #[test]
    fn the_advice_about_headphones_is_only_for_audio_and_a_paired_device_is_not_sent_to_pairing_mode() {
        assert_eq!(trouble("audio-headset").len(), 3);
        assert!(trouble("input-mouse").iter().all(|line| !line.starts_with("Headphones")));
        assert_eq!(not_connected("The device did not answer. Put it in pairing mode, keep it close and try again."), "The device did not answer. Keep it close and turned on, then connect.");
        assert_eq!(not_connected("Other."), "Other.");
        assert_eq!(grouped("482913"), "482 913");
        assert_eq!(grouped("0000"), "0000");
    }
}
