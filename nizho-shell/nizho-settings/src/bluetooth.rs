//! Settings, Bluetooth: the paired and nearby devices and one device's page:
//! pair (with the number or PIN), connect, disconnect, forget, on and off.
//! BlueZ is read once a second while the page is on the screen; a reading that
//! changes nothing draws nothing, and drawing never asks BlueZ for anything.

use crate::parts::{self, clean, Item, Kind};
use crate::split::{self, Group, Split};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{accessible::Property, Align, Orientation};
use libadwaita as adw;
use libadwaita::prelude::*;
use nizho_bluetooth::bluez::{self, Ask, Bluez, Device, Paired, Request, Snapshot, Step};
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
        "phone" => "device-mobile",
        "computer" => "laptop",
        "video-display" => "monitor",
        _ => "bluetooth",
    }
}

fn status(device: &Device, busy: Option<&'static str>) -> &'static str {
    busy.unwrap_or(if device.connected { "Connected" } else if device.paired { "Not connected" } else { "Not paired" })
}

pub fn groups(devices: &[Device], busy: &HashMap<String, &'static str>) -> Vec<Group> {
    let item = |d: &Device| {
        let mut item = Item::new(&d.path, device_icon(&d.icon), &clean(&d.name));
        item.sub = Some(status(d, busy.get(&d.path).copied()).into());
        item.strong = d.connected;
        item
    };
    let mine: Vec<Item> = devices.iter().filter(|d| d.paired).map(item).collect();
    let near: Vec<Item> = devices.iter().filter(|d| !d.paired).map(item).collect();
    let mut out = Vec::new();
    if !mine.is_empty() {
        out.push(Group { heading: Some("My devices"), items: mine });
    }
    if !near.is_empty() {
        out.push(Group { heading: Some("Nearby"), items: near });
    }
    out
}

// ── the page ────────────────────────────────────────────────────────────────

struct Pending {
    ask: Ask,
    /// Dropping it is a refusal, which is what BlueZ is told when the page goes.
    reply: Option<async_channel::Sender<Option<String>>>,
}

struct Inner {
    backend: Arc<dyn Backend>,
    root: gtk4::Box,
    split: Split,
    power: gtk4::Switch,
    search: gtk4::Button,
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
    /// (the device it is about, the words)
    said: RefCell<Option<(Option<String>, String)>>,
    search_until: Cell<Option<Instant>>,
    searched: Cell<bool>,
    shape: RefCell<String>,
    list: RefCell<Vec<Item>>,
    /// Counts the times the page came on screen; an older timer stops itself.
    shown: Cell<u32>,
}

#[derive(Clone)]
pub struct Bluetooth {
    inner: Rc<Inner>,
}

impl Bluetooth {
    pub fn new(backend: Arc<dyn Backend>) -> Bluetooth {
        let power = parts::switch("Bluetooth", false);
        power.set_sensitive(false);
        let split = Split::new("Bluetooth", Some(&power), None);
        let search = parts::icon_button("arrows-clockwise", "Search for devices");
        if let Some(title) = power.parent().and_downcast::<gtk4::Box>() {
            title.append(&search);
        }
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        let page = Bluetooth {
            inner: Rc::new(Inner {
                backend, root, split, power, search,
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
                list: RefCell::new(Vec::new()),
                shown: Cell::new(0),
            }),
        };
        let weak = Rc::downgrade(&page.inner);
        page.inner.split.on_chosen(move |key| {
            if let Some(inner) = weak.upgrade() {
                inner.selected.replace(Some(key.to_string()));
                inner.said.replace(None);
                Bluetooth { inner }.render();
            }
        });
        page.watch_power(&page.inner.power);
        let weak = Rc::downgrade(&page.inner);
        page.inner.search.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Bluetooth { inner }.start_search();
            }
        });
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

    pub fn split(&self) -> &Split {
        &self.inner.split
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
            self.inner.said.replace(Some((None, why.into())));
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

    fn adapter(&self) -> Option<bluez::Adapter> {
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
                page.inner.said.replace(Some((None, why.into())));
            } else if !page.inner.root.is_mapped() {
                // The page was left before the search had started, so the stop came too early.
                page.run(move |b| b.stop_discovery(&path), |_, ()| {});
            }
        });
    }

    fn stop_search(&self) {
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
        self.render();
        let (path, name) = (device.path.clone(), clean(&device.name));
        let target = path.clone();
        self.run(move |b| b.pair(&target), move |page, result| {
            page.inner.pairing.replace(None);
            page.inner.busy.borrow_mut().remove(&path);
            page.inner.asked.replace(None);
            let words = match result {
                _ if page.inner.cancelled.get() => None,
                Ok(Paired::Connected) => None,
                Ok(Paired::NotConnected(why)) => Some(format!("{name} is paired but not connected. {why}")),
                Err(why) => Some(format!("Couldn't pair {name}. {why}")),
            };
            page.inner.said.replace(words.map(|w| (Some(path.clone()), w)));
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
                self.inner.split.widget().set_show_content(true);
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
                    let what = if connected { "Couldn't disconnect." } else { "Couldn't connect." };
                    page.inner.said.replace(Some((Some(path.clone()), format!("{what} {why}"))));
                }
            },
        );
    }

    fn ask_forget(&self, device: &Device) {
        let body = format!("This computer will no longer connect to {}. To use it again, pair it again.", clean(&device.name));
        let parent = self.inner.root.root().and_downcast::<gtk4::Window>();
        let dialog = adw::MessageDialog::new(parent.as_ref(), Some("Forget this device?"), Some(&body));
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
                    page.inner.said.replace(Some((None, why.into())));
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

    /// A page without the list: off, no adapter, or nothing answering.
    fn whole(&self, what: &str, title: &str, text: &str, switch: Option<bool>) {
        let inner = &self.inner;
        let said = inner.said.borrow().as_ref().map(|s| s.1.clone());
        let shape = format!("whole|{what}|{said:?}");
        if *inner.shape.borrow() == shape {
            return;
        }
        let focus = parts::focused_name(&inner.root);
        while let Some(child) = inner.root.first_child() {
            inner.root.remove(&child);
        }
        let mut body: Vec<gtk4::Widget> = vec![parts::empty("bluetooth", title, text).upcast()];
        body.extend(said.map(|s| parts::paragraph(&s, "t-warn").upcast()));
        let power = switch.map(|on| {
            let power = parts::switch("Bluetooth", on);
            power.set_widget_name("k:power");
            self.watch_power(&power);
            power
        });
        if switch == Some(false) {
            body.push(self.button("Turn on Bluetooth", Kind::Ink, "on", true, |page| {
                if let Some(adapter) = page.adapter() {
                    page.inner.searched.set(false);
                    page.run(move |b| b.set_powered(&adapter.path, true), |page, result| page.power_answer(result));
                }
            }).upcast());
        }
        let view = split::whole_page("Bluetooth", power.as_ref(), &body);
        view.set_vexpand(true);
        inner.root.append(&view);
        inner.shape.replace(shape);
        inner.list.borrow_mut().clear();
        if let Some(focus) = focus {
            parts::focus_named(inner.root.upcast_ref(), &focus);
        }
    }

    pub fn render(&self) {
        let inner = &self.inner;
        let snapshot = inner.snapshot.borrow().clone();
        let snapshot = match snapshot {
            None => return self.whole("reading", "Bluetooth", "Asking the Bluetooth service.", None),
            Some(Err(why)) => return self.whole("unreadable", "Can't use Bluetooth", why, None),
            Some(Ok(snapshot)) => snapshot,
        };
        let Some(adapter) = snapshot.adapter.clone() else {
            return self.whole("no-adapter", "No Bluetooth adapter found", "This computer has nothing to connect Bluetooth devices with.", None);
        };
        if !adapter.powered {
            return self.whole("off", "Bluetooth is off", "A Bluetooth mouse or keyboard doesn't work while this is off.", Some(false));
        }

        if inner.split.widget().parent().is_none() {
            while let Some(child) = inner.root.first_child() {
                inner.root.remove(&child);
            }
            inner.split.widget().set_vexpand(true);
            inner.root.append(inner.split.widget());
            inner.shape.borrow_mut().clear();
            inner.list.borrow_mut().clear();
        }
        inner.syncing.set(true);
        inner.power.set_active(true);
        inner.power.set_sensitive(true);
        inner.syncing.set(false);
        let searching = self.searching();
        inner.search.set_sensitive(!searching && inner.pairing.borrow().is_none());

        let groups = groups(&snapshot.devices, &inner.busy.borrow());
        let all: Vec<Item> = groups.iter().flat_map(|g| g.items.clone()).collect();
        if *inner.list.borrow() != all {
            inner.split.set_list(groups);
            inner.list.replace(all);
        }
        let wanted = inner.selected.borrow().clone();
        let device = wanted.as_deref().and_then(|w| snapshot.devices.iter().find(|d| d.path == w))
            .or_else(|| snapshot.devices.iter().find(|d| d.connected))
            .or_else(|| snapshot.devices.iter().find(|d| d.paired))
            .cloned();
        match &device {
            Some(d) => {
                inner.selected.replace(Some(d.path.clone()));
                inner.split.mark(&d.path);
            }
            None => inner.split.mark(""),
        }
        self.details(device, searching);
    }

    fn details(&self, device: Option<Device>, searching: bool) {
        let inner = &self.inner;
        let pairing = inner.pairing.borrow().clone();
        let asked = inner.asked.borrow().as_ref().map(|p| p.ask.clone());
        let about = device.as_ref().map(|d| d.path.clone());
        // A message about the page as a whole is shown whatever is open.
        let said = inner.said.borrow().as_ref().filter(|s| s.0.is_none() || s.0 == about).map(|s| s.1.clone());
        let busy = about.as_ref().and_then(|p| inner.busy.borrow().get(p).copied());
        let mine = pairing.is_some() && pairing == about;
        let asked = asked.filter(|_| mine);
        let (name, header) = match &device {
            Some(d) => {
                let name = clean(&d.name);
                let header = parts::name_header(device_icon(&d.icon), &name, &format!("{}.", status(d, busy)), "ic-hi");
                (name, header)
            }
            None => {
                let words = if searching { "Searching. Put the device in pairing mode." } else { "Put the device in pairing mode, then search." };
                ("Bluetooth".to_string(), parts::name_header("bluetooth", "No devices yet", words, "ic-hi"))
            }
        };
        let facts = device.as_ref().map(|d| (d.address.clone(), d.connected, d.paired));
        let shape = format!("{about:?}|{name}|{facts:?}|{busy:?}|{said:?}|{mine}|{}|{asked:?}|{searching}", pairing.is_some());
        if *inner.shape.borrow() == shape {
            inner.split.set_header(&name, &header);
            return;
        }
        let focus = parts::focused_name(inner.split.widget());
        let mut body: Vec<gtk4::Widget> = Vec::new();
        if let Some(said) = said {
            body.push(parts::paragraph(&said, "t-warn").upcast());
        }
        let mut grab: Option<gtk4::Widget> = None;
        if let Some(device) = &device {
            if let Some(ask) = &asked {
                grab = self.question_widgets(ask, &name, &mut body);
            } else if mine {
                body.push(self.button("Cancel pairing", Kind::Quiet, "cancel", true, |page| page.cancel_pairing()).upcast());
            } else {
                let free = busy.is_none();
                let target = device.clone();
                let main = if !device.paired {
                    self.button("Pair", Kind::Ink, "pair", free && pairing.is_none(), move |page| page.pair(target.clone()))
                } else {
                    let words = if device.connected { "Disconnect" } else { "Connect" };
                    let kind = if device.connected { Kind::Quiet } else { Kind::Ink };
                    self.button(words, kind, "connect", free, move |page| page.act_on(target.path.clone(), target.connected))
                };
                body.push(parts::buttons(&[&main]));
                body.push(parts::section("Device", vec![parts::fact("Address", &clean(&device.address))]).upcast());
                if device.paired {
                    let target = device.clone();
                    body.push(self.button("Forget this device", Kind::Quiet, "forget", free, move |page| page.ask_forget(&target)).upcast());
                }
            }
        }
        inner.split.set_details(&name, &header, &body);
        inner.shape.replace(shape);
        if let Some(grab) = grab {
            grab.grab_focus();
        } else if let Some(focus) = focus {
            parts::focus_named(inner.split.widget().upcast_ref(), &focus);
        }
    }

    /// The question BlueZ asked, in the details. Returns what should get the keyboard.
    fn question_widgets(&self, ask: &Ask, name: &str, body: &mut Vec<gtk4::Widget>) -> Option<gtk4::Widget> {
        let big = |code: &str| {
            let label = parts::label(code, "t-num");
            label.set_ellipsize(gtk4::pango::EllipsizeMode::None);
            label
        };
        let cancel = self.button("Cancel pairing", Kind::Quiet, "cancel", true, |page| page.answer(None));
        match ask {
            Ask::Confirm(number) => {
                body.push(parts::paragraph("Does the other device show the same number?", "t-lead").upcast());
                body.push(big(number).upcast());
                body.push(parts::paragraph(&format!("Pair only if {name} shows {number}. If the numbers differ, cancel."), "t-text").upcast());
                let yes = self.button("They match", Kind::Ink, "yes", true, |page| page.answer(Some(String::new())));
                body.push(parts::buttons(&[&yes, &cancel]));
                // A stray Enter must not accept a number nobody compared.
                Some(cancel.upcast())
            }
            Ask::Pin | Ask::Passkey => {
                let passkey = *ask == Ask::Passkey;
                let words = if passkey { format!("Type the six-digit code that {name} shows.") }
                            else { format!("Type the PIN for {name}. Its manual gives it; many devices use 0000.") };
                body.push(parts::paragraph(&words, "t-text").upcast());
                let entry = gtk4::Entry::new();
                entry.set_halign(Align::Start);
                entry.set_widget_name("k:code");
                let label = if passkey { "Code" } else { "PIN" };
                entry.set_placeholder_text(Some(label));
                entry.update_property(&[Property::Label(label)]);
                if passkey {
                    entry.set_input_purpose(gtk4::InputPurpose::Digits);
                }
                body.push(entry.clone().upcast());
                let typed = entry.clone();
                let pair = self.button("Pair", Kind::Ink, "yes", false, move |page| page.answer(Some(typed.text().to_string())));
                let good = move |text: &str| if passkey { bluez::valid_passkey(text).is_some() } else { bluez::valid_pin(text) };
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
                body.push(parts::paragraph("Type this code on the device.", "t-lead").upcast());
                body.push(big(code).upcast());
                let mut words = format!("Type {code} on {name}, then press Enter.");
                if *typed > 0 {
                    words.push_str(&format!(" Keys typed: {typed}."));
                }
                body.push(parts::paragraph(&words, "t-text").upcast());
                body.push(cancel.clone().upcast());
                None
            }
            Ask::Cancelled => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(path: &str, name: &str, paired: bool, connected: bool) -> Device {
        Device { path: path.into(), address: "00:00:5E:00:53:10".into(), name: name.into(), icon: "audio-headphones".into(), paired, connected }
    }

    #[test]
    fn paired_and_nearby_devices_are_listed_with_their_state_in_plain_text() {
        let devices = [device("/a", "Mullai\u{1b}\n Buds", true, true), device("/b", "<i>TV</i>", false, false)];
        let groups = groups(&devices, &HashMap::from([("/b".to_string(), "Pairing")]));
        assert_eq!(groups.iter().map(|g| g.heading).collect::<Vec<_>>(), [Some("My devices"), Some("Nearby")]);
        assert_eq!((groups[0].items[0].name.as_str(), groups[0].items[0].sub.as_deref()), ("Mullai Buds", Some("Connected")));
        assert_eq!((groups[1].items[0].name.as_str(), groups[1].items[0].sub.as_deref()), ("<i>TV</i>", Some("Pairing")));
    }
}
