//! Settings, Wi-Fi: the networks in range, the saved and wired ones, and one
//! network's page: join, disconnect, forget, share, home network and the real
//! hardware address. NetworkManager is read when the page comes on screen, when
//! the person asks, and after a change; nothing on the page reads it by itself.

use crate::columns::Place;
use crate::home::{self, Address};
use crate::parts::{self, clean, Item, Kind};
use crate::phone;
use crate::split::{Group, Split};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::Align;
use libadwaita as adw;
use libadwaita::prelude::*;
use nizho_dashboard::checks::{checked_text, now_secs, setting_rows, Row};
use nizho_dashboard::state::{DashboardState, StateUpdate};
use nizho_wifi::form::Form;
use nizho_wifi::nm::{self, Link, Listing, Network, Nm, Outcome, Secret, Security};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{mpsc, Arc};

/// A saved network, in range or not.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub uuid: String,
    pub name: String,
    pub wired: bool,
    pub home: bool,
    pub active: bool,
    pub may: home::May,
    pub address: Option<Address>,
    /// NetworkManager's object for it, which forgetting needs.
    pub profile: Option<String>,
}

/// One reading of everything the page shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    /// None when this computer has no Wi-Fi adapter.
    pub listing: Option<Listing>,
    /// None when the saved networks could not be read.
    pub saved: Option<Vec<Saved>>,
    /// Saved profile object to its identifier, for the networks in range.
    pub ids: HashMap<String, String>,
    /// The connection in use. None when there is none or it could not be read.
    pub link: Option<Link>,
}

/// Everything the page asks of the computer. Every call blocks.
pub trait Backend: Send + Sync {
    fn read(&self) -> Result<Read, ()>;
    fn set_wireless(&self, on: bool) -> Result<(), String>;
    fn join(&self, network: &Network, secret: &Secret, hidden: bool) -> Outcome;
    fn connect_saved(&self, profile: &str) -> Outcome;
    fn disconnect(&self) -> Result<(), String>;
    fn forget(&self, profile: &str) -> Result<(), String>;
    fn set_home(&self, uuid: &str, on: bool) -> Result<(), String>;
    fn set_real_address(&self, uuid: &str, wired: bool, real: bool) -> Result<(), String>;
    fn open_sign_in(&self) -> bool;
    /// Sends the privacy service's answers until the receiver is dropped.
    fn watch(&self, to: mpsc::Sender<StateUpdate>);
}

pub struct System;

impl Backend for System {
    fn read(&self) -> Result<Read, ()> {
        let nm = Nm::system();
        let listing = nm.list().map_err(|_| ())?;
        let mut ids = HashMap::new();
        for profile in listing.iter().flat_map(|l| &l.networks).filter_map(|n| n.saved.as_ref()) {
            if let Some(uuid) = nm.uuid_of(profile) {
                ids.insert(profile.clone(), uuid);
            }
        }
        let saved = home::networks().map(|all| {
            all.into_iter()
                .map(|n| Saved {
                    address: home::address(&n.uuid, &n.kind),
                    profile: nm.profile_of(&n.uuid),
                    wired: n.kind == "ethernet",
                    uuid: n.uuid,
                    name: n.name,
                    home: n.home,
                    active: n.active,
                    may: n.may,
                })
                .collect()
        });
        Ok(Read { link: nm.link(), listing, saved, ids })
    }
    fn set_wireless(&self, on: bool) -> Result<(), String> {
        Nm::system().set_wireless(on).map_err(Into::into)
    }
    fn join(&self, network: &Network, secret: &Secret, hidden: bool) -> Outcome {
        Nm::system().join(&network.ssid, network.security, secret, hidden, network.saved.as_deref())
    }
    fn connect_saved(&self, profile: &str) -> Outcome {
        Nm::system().connect_saved(profile)
    }
    fn disconnect(&self) -> Result<(), String> {
        Nm::system().disconnect().map_err(Into::into)
    }
    fn forget(&self, profile: &str) -> Result<(), String> {
        Nm::system().forget(profile).map_err(Into::into)
    }
    fn set_home(&self, uuid: &str, on: bool) -> Result<(), String> {
        match home::set_home(uuid, on) {
            phone::Outcome::Failed(e) => Err(e),
            _ => Ok(()),
        }
    }
    fn set_real_address(&self, uuid: &str, wired: bool, real: bool) -> Result<(), String> {
        home::set_real_address(uuid, if wired { "ethernet" } else { "wifi" }, real).map_err(Into::into)
    }
    fn open_sign_in(&self) -> bool {
        Nm::system().sign_in_page().is_some_and(|page| {
            std::process::Command::new("xdg-open").arg(page).spawn()
                .map(|mut child| { std::thread::spawn(move || child.wait()); })
                .is_ok()
        })
    }
    fn watch(&self, to: mpsc::Sender<StateUpdate>) {
        nizho_dashboard::dbus::start_worker(to);
    }
}

// ── what is shown, worked out without any widget ────────────────────────────

/// Stays the same while a network is rescanned.
pub fn key(network: &Network) -> String {
    let name: String = network.ssid.iter().map(|b| format!("{b:02x}")).collect();
    let kind = match network.security {
        Security::Enterprise => "e",
        Security::Open | Security::Owe => "o",
        _ => "p",
    };
    format!("net:{name}:{kind}")
}

fn open(security: Security) -> bool {
    matches!(security, Security::Open | Security::Owe)
}

/// Company networks and WEP get no code.
pub fn shareable(security: Security) -> bool {
    matches!(security, Security::Open | Security::Owe | Security::Psk | Security::Sae)
}

fn signal(signal: u8) -> (&'static str, &'static str) {
    match signal {
        66.. => ("wifi-high", "strong signal"),
        36..=65 => ("wifi-medium", "medium signal"),
        _ => ("wifi-low", "weak signal"),
    }
}

fn security_words(security: Security) -> &'static str {
    match security {
        Security::Open => "No password",
        Security::Owe => "Encrypted, no password",
        Security::Wep => "WEP (old and weak)",
        Security::Psk => "WPA2/WPA3 password",
        Security::Sae => "WPA3 password",
        Security::Enterprise => "User name and password",
    }
}

/// What is known about the connection in use, one line each. What is not reported has no line.
pub fn link_lines(network: &Network, link: Option<&Link>) -> Vec<(&'static str, String)> {
    let says = signal(network.signal).1.trim_end_matches(" signal");
    let mut out = vec![("Signal", format!("{}{}", says[..1].to_uppercase(), &says[1..])), ("Security", security_words(network.security).into())];
    let Some(link) = link else { return out };
    if let Some((band, channel)) = link.frequency.and_then(nm::channel) {
        out.push(("Band and channel", format!("{band}, channel {channel}")));
    }
    if let Some(speed) = link.bitrate {
        out.push(("Link speed", format!("{} Mbit/s", speed / 1000)));
    }
    let mut add = |name, value: &Option<String>| if let Some(value) = value { out.push((name, value.clone())) };
    add("IPv4 address", &link.ipv4);
    add("Router", &link.router);
    add("Address this network sees", &link.used_address);
    if let (Some(used), Some(own)) = (&link.used_address, &link.card_address) {
        out.push(("The card's own address", if used.eq_ignore_ascii_case(own) { "Used here" } else { "Not used here" }.into()));
    }
    if let Some(interface) = &link.interface {
        out.push(("Interface", interface.clone()));
    }
    out
}

/// What the privacy service says about the settings that matter on this page.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Service {
    dns: Row,
    address: Row,
    firewall: Row,
    phone: &'static str,
    remote: &'static str,
}

fn service(state: Option<&DashboardState>, now: u64) -> Service {
    let rows = state.map_or([Row::Checking; 6], |s| setting_rows(s, now));
    // On and Off are said only while the service answers.
    let on = |of: fn(&DashboardState) -> bool| match state {
        None => Row::Checking.words(),
        Some(s) if !s.available => Row::Unavailable.words(),
        Some(s) => if of(s) { "On" } else { "Off" },
    };
    Service { dns: rows[0], address: rows[1], firewall: rows[5], phone: on(|s| s.phone_link_at_home), remote: on(|s| s.remote_login_at_home) }
}

/// The saved networks the home switches are shown for: all but the one that is open.
fn others<'a>(read: &'a Read, open: Option<&str>) -> Vec<&'a Saved> {
    read.saved.iter().flatten().filter(|s| Some(s.uuid.as_str()) != open).collect()
}

const HOME_WORDS: &str = "Phone linking and remote login accept connections only on networks you mark as home.";

const REAL_WORDS: &str = "The real address is for networks that let in only registered computers.";

/// Everything in the first column.
fn first(parts: Vec<gtk4::Widget>) -> Vec<(gtk4::Widget, Place)> {
    parts.into_iter().map(|part| (part, Place::First)).collect()
}

fn network_item(n: &Network) -> Item {
    let (icon, says) = signal(n.signal);
    let mut item = Item::new(&key(n), icon, &clean(&n.name));
    item.icon_says = Some(says);
    item.mark = (!open(n.security)).then_some(("lock-simple", "has a password"));
    if n.in_use {
        item.sub = Some("Connected".into());
        item.strong = true;
    } else if n.saved.is_some() {
        item.end = Some("Saved".into());
    } else if open(n.security) {
        item.end = Some("No password".into());
    }
    item
}

/// The saved entry of a network in range.
fn saved_of<'a>(read: &'a Read, network: &Network) -> Option<&'a Saved> {
    let uuid = read.ids.get(network.saved.as_ref()?)?;
    read.saved.as_ref()?.iter().find(|s| &s.uuid == uuid)
}

/// The list: the network in use, those nearby, cables, saved ones out of range, and joining by name.
pub fn groups(read: &Read) -> Vec<Group> {
    let networks = read.listing.as_ref().map(|l| l.networks.as_slice()).unwrap_or(&[]);
    let mut out = Vec::new();
    let here: Vec<Item> = networks.iter().filter(|n| n.in_use).map(network_item).collect();
    if !here.is_empty() {
        out.push(Group { heading: None, items: here });
    }
    let nearby: Vec<Item> = networks.iter().filter(|n| !n.in_use).map(network_item).collect();
    if !nearby.is_empty() {
        out.push(Group { heading: Some("Nearby"), items: nearby });
    }
    let saved = read.saved.as_deref().unwrap_or(&[]);
    let cables: Vec<Item> = saved.iter().filter(|s| s.wired).map(|s| {
        let mut item = Item::new(&format!("saved:{}", s.uuid), "computer-tower", &clean(&s.name));
        item.end = s.active.then(|| "Connected".into());
        item
    }).collect();
    if !cables.is_empty() {
        out.push(Group { heading: Some("Cable"), items: cables });
    }
    let seen: Vec<&String> = networks.iter().filter_map(|n| read.ids.get(n.saved.as_ref()?)).collect();
    let away: Vec<Item> = saved.iter().filter(|s| !s.wired && !seen.contains(&&s.uuid))
        .map(|s| Item::new(&format!("saved:{}", s.uuid), "wifi-low", &clean(&s.name)))
        .collect();
    if !away.is_empty() {
        out.push(Group { heading: Some("Saved, not in range"), items: away });
    }
    if read.listing.as_ref().is_some_and(|l| !l.wifi_off) {
        out.push(Group { heading: Some("More"), items: vec![Item::new("other", "plus", "Join another network")] });
    }
    out
}

/// The row to open: the one already open while it is listed, else the network in use.
fn choose(read: &Read, wanted: Option<&str>) -> Option<String> {
    let keys: Vec<String> = groups(read).iter().flat_map(|g| g.items.iter().map(|i| i.key.clone())).collect();
    if let Some(wanted) = wanted.filter(|w| keys.iter().any(|k| k == w)) {
        return Some(wanted.into());
    }
    read.listing.as_ref().and_then(|l| l.networks.iter().find(|n| n.in_use)).map(key)
}

// ── the page ────────────────────────────────────────────────────────────────

struct Inner {
    backend: Arc<dyn Backend>,
    split: Split,
    power: gtk4::Switch,
    again: gtk4::Button,
    /// Set while the switch is moved to match NetworkManager, so that is not sent back.
    syncing: Cell<bool>,
    read: RefCell<Option<Result<Read, ()>>>,
    selected: RefCell<Option<String>>,
    reading: Cell<bool>,
    /// What is running now, in words.
    busy: RefCell<Option<&'static str>>,
    /// (the row it is about, the words, whether to offer the sign-in page)
    said: RefCell<Option<(Option<String>, String, bool)>>,
    /// A saved network whose password was turned down: it is asked for again.
    retype: RefCell<Option<String>>,
    /// The join form of the open row, kept so that what was typed survives a rescan.
    form: RefCell<Option<(String, Rc<Form>, gtk4::Button)>>,
    shape: RefCell<String>,
    list: RefCell<Vec<Item>>,
    /// The privacy service's last answer, and the lines that say how old it is.
    state: RefCell<Option<DashboardState>>,
    ages: RefCell<Vec<gtk4::Label>>,
    /// Counts the times the page came on screen; an older timer stops itself.
    shown: Cell<u32>,
    /// The control that had the keyboard and was switched off for the time of a change.
    lost: RefCell<Option<String>>,
}

#[derive(Clone)]
pub struct Wifi {
    inner: Rc<Inner>,
}

impl Wifi {
    pub fn new(backend: Arc<dyn Backend>) -> Wifi {
        let power = parts::switch("Wi-Fi", false);
        power.set_sensitive(false);
        let split = Split::new("Wi-Fi", Some(&power), None);
        let again = parts::icon_button("arrows-clockwise", "Look for networks again");
        if let Some(title) = power.parent().and_downcast::<gtk4::Box>() {
            title.append(&again);
        }
        let page = Wifi {
            inner: Rc::new(Inner {
                backend, split, power, again,
                syncing: Cell::new(false),
                read: RefCell::new(None),
                selected: RefCell::new(None),
                reading: Cell::new(false),
                busy: RefCell::new(None),
                said: RefCell::new(None),
                retype: RefCell::new(None),
                form: RefCell::new(None),
                shape: RefCell::new(String::new()),
                list: RefCell::new(Vec::new()),
                state: RefCell::new(None),
                ages: RefCell::new(Vec::new()),
                shown: Cell::new(0),
                lost: RefCell::new(None),
            }),
        };
        let weak = Rc::downgrade(&page.inner);
        page.inner.split.on_chosen(move |key| {
            if let Some(inner) = weak.upgrade() {
                let page = Wifi { inner };
                if page.inner.selected.borrow().as_deref() != Some(key) {
                    page.drop_form();
                }
                page.inner.selected.replace(Some(key.to_string()));
                page.inner.said.replace(None);
                page.render();
            }
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.power.connect_active_notify(move |switch| {
            let Some(inner) = weak.upgrade() else { return };
            if inner.syncing.get() {
                return;
            }
            let on = switch.is_active();
            let backend = inner.backend.clone();
            Wifi { inner }.act("Switching Wi-Fi", move || backend.set_wireless(on));
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.again.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                inner.said.replace(None);
                Wifi { inner }.scan();
            }
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.split.widget().connect_map(move |_| {
            if let Some(inner) = weak.upgrade() {
                let page = Wifi { inner };
                page.listen();
                page.scan();
            }
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.split.widget().connect_unmap(move |_| {
            // Folding the columns takes the page off and puts it back at once.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(inner) = weak.upgrade() {
                    if !inner.split.widget().is_mapped() {
                        let page = Wifi { inner };
                        page.drop_form();
                        page.render();
                    }
                }
            });
        });
        page.render();
        page
    }

    /// Forgets the join form and whatever was typed into it.
    fn drop_form(&self) {
        if self.inner.form.borrow_mut().take().is_some() {
            self.inner.retype.replace(None);
            self.inner.shape.borrow_mut().clear();
        }
    }

    pub fn widget(&self) -> &adw::NavigationSplitView {
        self.inner.split.widget()
    }

    /// Follows the privacy service while the page is on the screen.
    fn listen(&self) {
        let (to, from) = mpsc::channel();
        self.inner.backend.watch(to);
        let shown = self.inner.shown.get() + 1;
        self.inner.shown.set(shown);
        let weak = Rc::downgrade(&self.inner);
        let ticks = Cell::new(0u32);
        glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            // Returning drops the receiver, which ends the service's worker.
            let Some(inner) = weak.upgrade() else { return glib::ControlFlow::Break };
            if inner.shown.get() != shown || !inner.split.widget().is_mapped() {
                return glib::ControlFlow::Break;
            }
            let mut changed = false;
            while let Ok(update) = from.try_recv() {
                if let StateUpdate::Full(state) = update {
                    inner.state.replace(Some(*state));
                    changed = true;
                }
            }
            ticks.set(ticks.get() + 1);
            // Once a second the age of the check moves on; it can also grow too old.
            if changed || ticks.get() % 4 == 0 {
                Wifi { inner }.render();
            }
            glib::ControlFlow::Continue
        });
    }

    fn service(&self) -> Service {
        service(self.inner.state.borrow().as_ref(), now_secs())
    }

    /// A line that says how old the service's answer is, kept current while it is shown.
    fn age(&self, only_fresh: bool) -> gtk4::Label {
        let label = parts::paragraph("", "t-small");
        label.set_widget_name(if only_fresh { "fresh" } else { "any" });
        self.inner.ages.borrow_mut().push(label.clone());
        self.show_ages();
        label
    }

    fn show_ages(&self) {
        let now = now_secs();
        let state = self.inner.state.borrow();
        let words = state.as_ref().map_or_else(|| "Asking the privacy service.".to_string(), |s| checked_text(s, now));
        let fresh = state.as_ref().is_some_and(|s| s.available && s.check_is_fresh_at(now));
        for label in self.inner.ages.borrow().iter() {
            label.set_text(&words);
            label.set_visible(fresh || label.widget_name() != "fresh");
        }
    }

    /// What stands beside every network: the home switches of the others, and what the privacy
    /// service says. `open` is the saved network the page is about.
    fn around(&self, read: &Read, open: Option<&str>, busy: bool) -> (Option<gtk4::Widget>, Vec<(gtk4::Widget, Place)>) {
        let all = others(read, open);
        let homes: Option<gtk4::Widget> = (!all.is_empty()).then(|| {
            let lines = all.iter().map(|s| {
                let name = clean(&s.name);
                parts::control(&name, (s.may != home::May::Yes).then(|| home::home_words(s.home, s.may)), &self.home_switch(s, &format!("Home network, {name}"), &format!("k:home:{}", s.uuid), busy))
            }).collect();
            let title = if open.is_some() { "Home network on your other saved networks" } else { "Home network on your saved networks" };
            parts::explained(title, Some(HOME_WORDS), lines).upcast()
        });
        let s = self.service();
        // The sentence stands once: over the switches, or here when there are none.
        let works = parts::explained("Works on home networks", homes.is_none().then_some(HOME_WORDS), vec![
            parts::link(Some("device-mobile"), "Phone linking", None, s.phone, "Devices/phone"),
            parts::link(Some("code"), "Remote login", None, s.remote, "Advanced"),
        ]);
        let every = parts::section("Settings for every network", vec![
            parts::link(Some("wifi-high"), "Private network address", None, s.address.words(), "Privacy/mac"),
            parts::link(Some("wall"), "Firewall", None, s.firewall.words(), "Privacy/firewall"),
        ]);
        every.append(&self.age(false));
        (homes, vec![(works.upcast(), Place::Any), (every.upcast(), Place::Any)])
    }

    fn scan(&self) {
        let inner = self.inner.clone();
        if inner.reading.replace(true) {
            return;
        }
        self.render();
        let backend = inner.backend.clone();
        glib::spawn_future_local(async move {
            let read = gtk4::gio::spawn_blocking(move || backend.read()).await.unwrap_or(Err(()));
            inner.reading.set(false);
            inner.read.replace(Some(read));
            Wifi { inner }.render();
        });
    }

    /// One change off the interface's thread, then a fresh reading.
    fn act(&self, doing: &'static str, job: impl FnOnce() -> Result<(), String> + Send + 'static) {
        if self.inner.busy.borrow().is_some() {
            return;
        }
        self.inner.busy.replace(Some(doing));
        self.inner.said.replace(None);
        self.render();
        let inner = self.inner.clone();
        glib::spawn_future_local(async move {
            let done = gtk4::gio::spawn_blocking(job).await.unwrap_or_else(|_| Err("That did not finish.".into()));
            inner.busy.replace(None);
            if let Err(why) = done {
                let about = inner.selected.borrow().clone();
                inner.said.replace(Some((about, why, false)));
            }
            Wifi { inner }.scan();
        });
    }

    /// One attempt to connect, and what to say about how it ended.
    fn connect(&self, network_key: Option<String>, network: Network, job: impl FnOnce(&dyn Backend) -> Outcome + Send + 'static) {
        if self.inner.busy.borrow().is_some() {
            return;
        }
        self.inner.busy.replace(Some("Connecting"));
        self.inner.said.replace(None);
        self.render();
        let (inner, backend) = (self.inner.clone(), self.inner.backend.clone());
        glib::spawn_future_local(async move {
            let outcome = gtk4::gio::spawn_blocking(move || job(backend.as_ref())).await.unwrap_or(Outcome::Failed);
            inner.busy.replace(None);
            let why = nm::explain(outcome, network.security);
            match outcome {
                Outcome::Connected => {
                    inner.retype.replace(None);
                    inner.form.replace(None);
                    // A network joined by name appears in the list under its own row.
                    inner.selected.replace(Some(key(&network)));
                }
                Outcome::SignIn => {
                    inner.form.replace(None);
                    inner.selected.replace(Some(key(&network)));
                    inner.said.replace(Some((Some(key(&network)), why.into(), true)));
                }
                _ => {
                    if outcome == Outcome::NotAccepted && network.saved.is_some() && !open(network.security) {
                        inner.retype.replace(network_key.clone());
                    }
                    inner.said.replace(Some((network_key, why.into(), false)));
                }
            }
            Wifi { inner }.scan();
        });
    }

    pub fn render(&self) {
        let inner = &self.inner;
        let read = inner.read.borrow().clone();
        let busy = *inner.busy.borrow();
        let listing = match &read {
            Some(Ok(r)) => r.listing.clone(),
            _ => None,
        };
        inner.syncing.set(true);
        inner.power.set_active(listing.as_ref().is_some_and(|l| !l.wifi_off));
        inner.power.set_sensitive(listing.is_some() && busy.is_none());
        inner.syncing.set(false);
        inner.again.set_sensitive(busy.is_none() && !inner.reading.get() && listing.as_ref().is_none_or(|l| !l.wifi_off));

        let read = match read {
            Some(Ok(read)) => read,
            None => return self.plain("reading", "Looking for networks."),
            Some(Err(())) => {
                inner.split.set_list(Vec::new());
                inner.list.borrow_mut().clear();
                let again = self.button("Look again", Kind::Ink, "again", busy.is_none(), |page| page.scan());
                return self.unopened(&Read::default(), "Wi-Fi scan unavailable. Check your adapter and look again.", vec![again]);
            }
        };

        let groups = groups(&read);
        let all: Vec<Item> = groups.iter().flat_map(|g| g.items.clone()).collect();
        if *inner.list.borrow() != all {
            inner.split.set_list(groups);
            inner.list.replace(all);
        }
        let selected = choose(&read, inner.selected.borrow().as_deref());
        match &selected {
            Some(key) => inner.split.mark(key),
            None => inner.split.mark(""),
        }
        inner.selected.replace(selected.clone());

        let Some(selected) = selected else {
            let (words, buttons) = match &read.listing {
                None => ("No Wi-Fi adapter found.", Vec::new()),
                Some(l) if l.wifi_off => ("Wi-Fi is off.", vec![self.button("Turn on Wi-Fi", Kind::Ink, "on", busy.is_none(), |page| {
                    let backend = page.inner.backend.clone();
                    page.act("Switching Wi-Fi", move || backend.set_wireless(true));
                })]),
                Some(l) if l.networks.is_empty() => ("No Wi-Fi networks found.", Vec::new()),
                Some(_) => ("Not connected. Choose a network in the list.", Vec::new()),
            };
            return self.unopened(&read, words, buttons);
        };
        if selected == "other" {
            return self.other();
        }
        if let Some(uuid) = selected.strip_prefix("saved:") {
            if let Some(saved) = read.saved.iter().flatten().find(|s| s.uuid == uuid) {
                return self.away(&read, &selected, saved);
            }
            return;
        }
        if let Some(listing) = &read.listing {
            if let Some(network) = listing.networks.iter().find(|n| key(n) == selected) {
                self.network(&read, listing.portal, &selected, network);
            }
        }
    }

    /// Fills the details unless what they are made of is unchanged.
    fn details(&self, shape: String, name: &str, header: gtk4::Box, body: impl FnOnce() -> Vec<(gtk4::Widget, Place)>) {
        let inner = &self.inner;
        if *inner.shape.borrow() == shape {
            inner.split.set_header(name, &header);
            self.show_ages();
            return;
        }
        let focus = parts::focused_name(inner.split.widget());
        inner.ages.borrow_mut().clear();
        inner.split.set_columns(name, &header, body());
        inner.shape.replace(shape);
        // While a change runs its switch cannot take the keyboard; it gets it back afterwards,
        // unless the person has gone elsewhere by then.
        let nowhere = inner.split.widget().root().is_some_and(|root| root.focus().is_none());
        let lost = inner.lost.take().filter(|_| nowhere);
        if let Some(focus) = focus.or(lost) {
            if !parts::focus_named(inner.split.widget().upcast_ref(), &focus) {
                inner.lost.replace(Some(focus));
            }
        }
    }

    fn said(&self, about: Option<&str>) -> Option<(String, bool)> {
        self.inner.said.borrow().as_ref().filter(|s| s.0.as_deref() == about).map(|s| (s.1.clone(), s.2))
    }

    /// What was said about this row, with the way to the sign-in page when there is one.
    fn report(&self, about: Option<&str>, body: &mut Vec<gtk4::Widget>) {
        if let Some(doing) = *self.inner.busy.borrow() {
            body.push(parts::paragraph(&format!("{doing}."), "t-text").upcast());
        }
        if let Some((words, sign_in)) = self.said(about) {
            body.push(parts::paragraph(&words, "t-warn").upcast());
            if sign_in {
                body.push(self.sign_in_button());
            }
        }
    }

    fn sign_in_button(&self) -> gtk4::Widget {
        let button = self.button("Open sign-in page", Kind::Ink, "signin", true, |page| {
            let backend = page.inner.backend.clone();
            page.act("Opening the sign-in page", move || {
                backend.open_sign_in().then_some(()).ok_or_else(|| "Couldn't open the sign-in page. Open your web browser and visit any web page.".into())
            });
        });
        button.upcast()
    }

    fn button(&self, words: &str, kind: Kind, id: &str, enabled: bool, press: impl Fn(&Wifi) + 'static) -> gtk4::Button {
        let button = parts::button(words, kind, None);
        button.set_halign(Align::Start);
        button.set_widget_name(&format!("k:{id}"));
        button.set_sensitive(enabled);
        let weak = Rc::downgrade(&self.inner);
        button.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                press(&Wifi { inner });
            }
        });
        button
    }

    /// No network is open, but the saved ones could be read.
    fn unopened(&self, read: &Read, words: &str, buttons: Vec<gtk4::Button>) {
        let busy = self.inner.busy.borrow().is_some();
        let about = self.said(None);
        let shape = format!("none|{words}|{about:?}|{:?}|{:?}|{:?}", self.inner.busy.borrow(), read.saved, self.service());
        let header = parts::name_header("wifi-high", "Wi-Fi", words, "ic-hi");
        self.details(shape, "Wi-Fi", header, || {
            let mut body: Vec<gtk4::Widget> = Vec::new();
            self.report(None, &mut body);
            body.extend(buttons.into_iter().map(|b| b.upcast()));
            let (homes, rest) = self.around(read, None, busy);
            body.extend(homes);
            let mut body = first(body);
            body.extend(rest);
            body
        });
    }

    /// The details with nothing read.
    fn plain(&self, what: &str, words: &str) {
        let about = self.said(None);
        let shape = format!("{what}|{words}|{about:?}|{:?}", self.inner.busy.borrow());
        let header = parts::name_header("wifi-high", "Wi-Fi", words, "ic-hi");
        self.details(shape, "Wi-Fi", header, || {
            let mut body: Vec<gtk4::Widget> = Vec::new();
            self.report(None, &mut body);
            first(body)
        });
    }

    /// The form of one row, made once while that row stays open.
    fn form(&self, row: &str, network: Option<Network>, submit_words: &str) -> (Rc<Form>, gtk4::Button) {
        if let Some((key, form, button)) = self.inner.form.borrow().as_ref() {
            if key == row {
                return (form.clone(), button.clone());
            }
        }
        let parent = self.inner.split.widget().root().and_downcast::<gtk4::Window>().unwrap_or_default();
        let form = Rc::new(Form::new(network, parent));
        let button = parts::button(submit_words, Kind::Ink, None);
        button.set_halign(Align::Start);
        button.set_widget_name("k:join");
        let submit: Rc<dyn Fn()> = {
            let (weak, form, row) = (Rc::downgrade(&self.inner), Rc::downgrade(&form), row.to_string());
            Rc::new(move || {
                let (Some(inner), Some(form)) = (weak.upgrade(), form.upgrade()) else { return };
                if !form.ready() {
                    return;
                }
                let (network, secret, hidden) = form.result();
                let target = network.clone();
                Wifi { inner }.connect(Some(row.clone()), network, move |b| b.join(&target, &secret, hidden));
            })
        };
        let press = submit.clone();
        button.connect_clicked(move |_| press());
        let enable = button.clone();
        form.watch(move |ready| enable.set_sensitive(ready), move || submit());
        self.inner.form.replace(Some((row.to_string(), form.clone(), button.clone())));
        (form, button)
    }

    fn other(&self) {
        let busy = self.inner.busy.borrow().is_some();
        let shape = format!("other|{:?}|{:?}", self.said(Some("other")), self.inner.busy.borrow());
        let header = parts::name_header("plus", "Join another network", "For a network that hides its name.", "ic-hi");
        self.details(shape, "Join another network", header, || {
            let (form, join) = self.form("other", None, "Join");
            form.root.set_sensitive(!busy);
            let mut body: Vec<gtk4::Widget> = Vec::new();
            self.report(Some("other"), &mut body);
            body.push(form.root.clone().upcast());
            body.push(join.upcast());
            first(body)
        });
    }

    /// A network in range.
    fn network(&self, read: &Read, portal: bool, row: &str, n: &Network) {
        let name = clean(&n.name);
        let busy = self.inner.busy.borrow().is_some();
        let saved = saved_of(read, n).cloned();
        let retype = self.inner.retype.borrow().as_deref() == Some(row);
        let (icon, says) = signal(n.signal);
        let says = format!("{}{}", says[..1].to_uppercase(), &says[1..]);
        let words = if n.in_use { format!("Connected. {says}.") } else if n.saved.is_some() { format!("Saved. {says}.") } else { format!("Not connected. {says}.") };
        let header = parts::name_header(icon, &name, &words, "ic-hi");
        let lines = link_lines(n, read.link.as_ref().filter(|_| n.in_use));
        let shape = format!("{row}|{}|{:?}|{:?}|{lines:?}|{retype}|{portal}|{:?}|{:?}|{:?}", n.in_use, n.saved, read.saved, self.said(Some(row)), self.inner.busy.borrow(), self.service());
        self.details(shape, &name, header, || {
            let mut body: Vec<gtk4::Widget> = Vec::new();
            self.report(Some(row), &mut body);
            let mut buttons = Vec::new();
            let needs_form = !n.in_use && (retype || (n.saved.is_none() && !open(n.security)));
            if n.in_use {
                if portal && !self.said(Some(row)).is_some_and(|s| s.1) {
                    body.push(parts::paragraph("This network needs you to sign in on a web page.", "t-warn").upcast());
                    body.push(self.sign_in_button());
                }
                if shareable(n.security) {
                    let share = parts::button("Share", Kind::Ink, Some("qr-code"));
                    share.set_widget_name("k:share");
                    share.set_action_name(Some("app.show-page"));
                    share.set_action_target_value(Some(&"Wi-Fi/share".to_variant()));
                    buttons.push(share);
                }
                buttons.push(self.button("Disconnect", Kind::Quiet, "disconnect", !busy, |page| {
                    let backend = page.inner.backend.clone();
                    page.act("Disconnecting", move || backend.disconnect());
                }));
            } else if !needs_form {
                let network = n.clone();
                let row = row.to_string();
                buttons.push(self.button("Connect", Kind::Ink, "connect", !busy, move |page| {
                    let (network, row) = (network.clone(), row.clone());
                    let target = network.clone();
                    page.connect(Some(row), network, move |b| match &target.saved {
                        Some(profile) => b.connect_saved(profile),
                        None => b.join(&target, &Secret::None, false),
                    });
                }));
            }
            if !buttons.is_empty() {
                body.push(parts::buttons(&buttons.iter().collect::<Vec<_>>()));
            }
            if needs_form {
                let (form, join) = self.form(row, Some(n.clone()), "Join");
                form.root.set_sensitive(!busy);
                body.push(form.root.clone().upcast());
                body.push(join.upcast());
            }
            if let Some(saved) = &saved {
                body.push(self.choices(saved, busy, n.in_use));
            } else if read.saved.is_none() {
                body.push(parts::paragraph("The saved networks could not be read.", "t-warn").upcast());
            } else if n.saved.is_none() {
                body.push(parts::paragraph("Home network and address choices appear here once it is saved.", "t-small").upcast());
            }
            if let Some(profile) = &n.saved {
                body.push(self.forget_button(&name, profile.clone(), busy).upcast());
            }
            let (homes, rest) = self.around(read, saved.as_ref().map(|s| s.uuid.as_str()), busy);
            body.extend(homes);
            let mut body = first(body);
            let facts = lines.iter().map(|(name, value)| parts::fact(name, value)).collect();
            body.push((parts::section(if n.in_use { "Now" } else { "About this network" }, facts).upcast(), Place::Second));
            body.extend(rest);
            body
        });
    }

    /// A saved network that is not in the list of those in range, or a cable.
    fn away(&self, read: &Read, row: &str, saved: &Saved) {
        let name = clean(&saved.name);
        let busy = self.inner.busy.borrow().is_some();
        let (icon, words) = match (saved.wired, saved.active) {
            (true, true) => ("computer-tower", "Cable. Connected."),
            (true, false) => ("computer-tower", "Cable. Not connected."),
            _ => ("wifi-low", "Saved. Not in range now."),
        };
        let header = parts::name_header(icon, &name, words, "ic-hi");
        let shape = format!("{row}|{:?}|{:?}|{:?}|{:?}", read.saved, self.said(Some(row)), self.inner.busy.borrow(), self.service());
        self.details(shape, &name, header, || {
            let mut body: Vec<gtk4::Widget> = Vec::new();
            self.report(Some(row), &mut body);
            body.push(self.choices(saved, busy, false));
            if let Some(profile) = saved.profile.as_ref().filter(|_| !saved.wired) {
                body.push(self.forget_button(&name, profile.clone(), busy).upcast());
            }
            let (homes, rest) = self.around(read, Some(&saved.uuid), busy);
            body.extend(homes);
            let mut body = first(body);
            body.extend(rest);
            body
        });
    }

    fn home_switch(&self, saved: &Saved, says: &str, name: &str, busy: bool) -> gtk4::Switch {
        let at_home = parts::switch(says, saved.home);
        at_home.set_widget_name(name);
        // One marked before that rule can still be turned off.
        at_home.set_sensitive(!busy && (saved.may.allowed() || saved.home));
        let (weak, uuid) = (Rc::downgrade(&self.inner), saved.uuid.clone());
        at_home.connect_active_notify(move |s| {
            let Some(inner) = weak.upgrade() else { return };
            let (on, uuid, backend) = (s.is_active(), uuid.clone(), inner.backend.clone());
            Wifi { inner }.act("Saving", move || backend.set_home(&uuid, on));
        });
        at_home
    }

    /// Home network and real hardware address, each saved with the network. The DNS line says
    /// what is so on the network in use.
    fn choices(&self, saved: &Saved, busy: bool, in_use: bool) -> gtk4::Widget {
        let at_home = self.home_switch(saved, "Home network", "k:home", busy);
        let mut facts = vec![parts::control("Home network", Some(home::home_words(saved.home, saved.may)), &at_home)];
        if let Some(address) = &saved.address {
            let real = parts::switch("Use this computer's real address", *address == Address::Real);
            real.set_widget_name("k:real");
            real.set_sensitive(!busy);
            let (weak, uuid, wired) = (Rc::downgrade(&self.inner), saved.uuid.clone(), saved.wired);
            real.connect_active_notify(move |s| {
                if let Some(inner) = weak.upgrade() {
                    Wifi { inner }.change_address(uuid.clone(), wired, s.is_active());
                }
            });
            facts.push(parts::control("Use this computer's real address", Some(&format!("{} {REAL_WORDS}", home::address_words(address, saved.wired))), &real));
        }
        if in_use {
            let age = self.age(true);
            facts.push(parts::link(None, "Encrypted DNS", Some(&age), self.service().dns.words(), "Privacy/dns"));
        }
        parts::section("Choices for this network", facts).upcast()
    }

    /// Asks first before a network is shown the real address.
    fn change_address(&self, uuid: String, wired: bool, real: bool) {
        let save = {
            let (backend, page) = (self.inner.backend.clone(), self.clone());
            move || page.act("Saving", move || backend.set_real_address(&uuid, wired, real))
        };
        if !real {
            return save();
        }
        let body = format!("{} It takes effect the next time this network connects, and the privacy status then shows the private network address as not confirmed.", home::ADDRESS_COST);
        let page = self.clone();
        self.ask("Use the real address here?", &body, "Use real address", move |yes| {
            if yes {
                save.clone()();
            } else {
                // Put the switch back to what is saved.
                page.inner.shape.borrow_mut().clear();
                page.render();
            }
        });
    }

    fn forget_button(&self, name: &str, profile: String, busy: bool) -> gtk4::Button {
        let name = name.to_string();
        self.button("Forget this network", Kind::Quiet, "forget", !busy, move |page| {
            let body = format!("This computer will delete the saved password for {name} and stop joining it by itself.");
            let (target, profile) = (page.clone(), profile.clone());
            page.ask("Forget this network?", &body, "Forget", move |yes| {
                if yes {
                    let (backend, profile) = (target.inner.backend.clone(), profile.clone());
                    target.act("Forgetting", move || backend.forget(&profile));
                }
            });
        })
    }

    fn ask(&self, heading: &str, body: &str, yes: &str, then: impl Fn(bool) + 'static) {
        let parent = self.inner.split.widget().root().and_downcast::<gtk4::Window>();
        let dialog = adw::MessageDialog::new(parent.as_ref(), Some(heading), Some(body));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("yes", yes);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(None, move |_, response| then(response == "yes"));
        dialog.present();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_net as fake;

    fn read() -> Read {
        fake::Wifi::new("wifi").read_now()
    }

    #[test]
    fn the_list_has_every_network_once_and_saved_ones_that_are_away() {
        let groups = groups(&read());
        let headings: Vec<_> = groups.iter().map(|g| g.heading).collect();
        assert_eq!(headings, [None, Some("Nearby"), Some("Cable"), Some("Saved, not in range"), Some("More")]);
        assert_eq!(groups[3].items.len(), 1);
        assert_eq!(groups[3].items[0].name, "Old Library");
        // The network in use is open until another is chosen.
        assert_eq!(choose(&read(), None), Some(groups[0].items[0].key.clone()));
    }

    #[test]
    fn a_network_name_is_shown_as_plain_text() {
        let mut read = read();
        read.listing.as_mut().unwrap().networks[1].name = "<b>x</b>\n\u{202e}y".into();
        assert_eq!(groups(&read)[1].items[0].name, "<b>x</b>y");
    }

    #[test]
    fn company_networks_get_no_share_and_there_is_no_hotspot_row() {
        assert!(!shareable(Security::Enterprise) && !shareable(Security::Wep));
        assert!(!format!("{:?}", groups(&read()).iter().flat_map(|g| &g.items).map(|i| &i.name).collect::<Vec<_>>()).contains("otspot"));
    }

    #[test]
    fn wifi_off_offers_no_joining() {
        let off = fake::Wifi::new("off").read_now();
        assert!(groups(&off).iter().all(|g| g.heading != Some("More") && g.heading != Some("Nearby")));
        assert_eq!(choose(&off, None), None);
    }

    #[test]
    fn a_value_that_is_not_reported_has_no_line() {
        let network = |read: &Read| read.listing.as_ref().unwrap().networks[0].clone();
        let read = read();
        let names = |link: Option<&Link>| link_lines(&network(&read), link).into_iter().map(|l| l.0).collect::<Vec<_>>();
        assert_eq!(names(read.link.as_ref()), ["Signal", "Security", "Band and channel", "Link speed", "IPv4 address", "Router", "Address this network sees", "The card's own address", "Interface"]);
        assert_eq!(names(None), ["Signal", "Security"]);
        assert_eq!(names(Some(&Link { used_address: Some("02:00:00:00:00:01".into()), ..Link::default() })), ["Signal", "Security", "Address this network sees"]);
        let own = |used: &str| link_lines(&network(&read), Some(&Link { used_address: Some(used.into()), card_address: Some("AA:BB".into()), ..Link::default() })).pop().unwrap().1;
        assert_eq!((own("aa:bb").as_str(), own("02:00").as_str()), ("Used here", "Not used here"));
    }

    #[test]
    fn configured_and_on_are_said_only_from_an_answer_that_is_recent() {
        const NOW: u64 = 1_766_480_000;
        let good = DashboardState { last_check: NOW - 5, ..fake::state() };
        let s = service(Some(&good), NOW);
        assert_eq!([s.dns.words(), s.address.words(), s.firewall.words(), s.phone, s.remote], ["Configured", "Configured", "Configured", "On", "Off"]);
        let s = service(Some(&DashboardState::default()), NOW);
        assert_eq!([s.dns.words(), s.address.words(), s.firewall.words(), s.phone, s.remote], ["Unavailable"; 5]);
        let s = service(None, NOW);
        assert_eq!([s.dns.words(), s.firewall.words(), s.phone], ["Checking…"; 3]);
        let old = service(Some(&DashboardState { last_check: NOW - 600, ..good }), NOW);
        assert_eq!(old.dns.words(), "Not recently checked");
    }

    #[test]
    fn the_home_switches_leave_out_the_network_that_is_open() {
        let read = read();
        let names = |open| others(&read, open).iter().map(|s| s.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(Some("1")), ["Banyan-5G", "Wired connection 1", "Old Library"]);
        assert_eq!(names(None).len(), 4);
    }

    #[test]
    fn an_open_network_says_it_has_no_password() {
        let items: Vec<Item> = groups(&read()).into_iter().flat_map(|g| g.items).collect();
        let guest = items.iter().find(|i| i.name == "Filter Kaapi Guest").expect("the open one");
        assert_eq!(guest.end.as_deref(), Some("No password"));
    }
}
