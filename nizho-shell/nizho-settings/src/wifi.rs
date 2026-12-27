//! Settings, Wi-Fi: the networks in range, the saved and wired ones, and one
//! network's page: join, disconnect, forget, share, home network and the real
//! hardware address. NetworkManager is read when the page comes on screen, when
//! the person asks, and after a change. While it is shown NetworkManager says
//! when another program changed the connection; nothing here asks by the clock.

use crate::home::{self, Address};
use crate::netlist::{self, Group, NetList, Row};
use crate::ondemand::{self, Click, End, OnDemand, Page};
use crate::parts::{self, Kind};
use crate::phone;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{accessible::Property, Align};
use libadwaita as adw;
use libadwaita::prelude::*;
use nizho_dashboard::checks::{checked_text, home_port_words, now_secs, setting_rows, Row as Check};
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
    /// Whether the running connection is in the firewall's home zone; None when not running or not readable.
    pub counts: Option<bool>,
    pub address: Option<Address>,
    /// NetworkManager's object for it, which forgetting needs.
    pub profile: Option<String>,
}

/// What a person chose for a saved network with a switch of this page.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Choice {
    Home(bool),
    RealAddress(bool),
}

impl Choice {
    fn put(self, saved: &mut Saved) {
        match self {
            Choice::Home(on) => saved.home = on,
            Choice::RealAddress(on) => saved.address = Some(if on { Address::Real } else { Address::MadeUp }),
        }
    }
}

/// How the helper ended, for the page. Without permission nothing changes: the question was closed, the password was wrong, or none was asked.
fn home_saved(ended: home::Marked) -> Result<home::Marked, String> {
    match ended {
        home::Marked::NotAllowed => Err(phone::UNCHANGED.into()),
        home::Marked::Failed(why) => Err(why),
        saved => Ok(saved),
    }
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
    /// As `read`, but at once: without a scan, and `saved` is None.
    fn look(&self) -> Result<Read, ()>;
    fn set_wireless(&self, on: bool) -> Result<(), String>;
    fn join(&self, network: &Network, secret: &Secret, hidden: bool) -> Outcome;
    fn connect_saved(&self, profile: &str) -> Outcome;
    /// Waits until a network that was just joined is stored.
    fn settled(&self);
    /// Whether the network in use wants a sign-in on a web page. Can take a minute.
    fn wants_sign_in(&self) -> Option<bool>;
    fn disconnect(&self) -> Result<(), String>;
    fn forget(&self, profile: &str) -> Result<(), String>;
    fn set_home(&self, uuid: &str, on: bool) -> Result<home::Marked, String>;
    fn set_real_address(&self, uuid: &str, wired: bool, real: bool) -> Result<(), String>;
    fn open_sign_in(&self) -> bool;
    /// Opens the network's own window with every setting NetworkManager has for it.
    fn open_network_window(&self, _uuid: &str) -> bool { false }
    /// Sends the privacy service's answers until the receiver is dropped.
    fn watch(&self, to: mpsc::Sender<StateUpdate>);
    /// Says when the connection changed, for as long as what it returns is kept.
    fn changes(&self, to: mpsc::Sender<()>) -> Option<Box<dyn Send>>;
}

pub struct System;

/// All but the saved networks.
fn with_details(nm: &Nm, listing: Option<Listing>) -> Read {
    let mut ids = HashMap::new();
    for profile in listing.iter().flat_map(|l| &l.networks).filter_map(|n| n.saved.as_ref()) {
        if let Some(uuid) = nm.uuid_of(profile) {
            ids.insert(profile.clone(), uuid);
        }
    }
    Read { link: nm.link(), listing, saved: None, ids }
}

impl Backend for System {
    fn look(&self) -> Result<Read, ()> {
        let nm = Nm::system();
        let listing = nm.list_now().map_err(|_| ())?;
        Ok(with_details(&nm, listing))
    }
    fn read(&self) -> Result<Read, ()> {
        let nm = Nm::system();
        let listing = nm.list().map_err(|_| ())?;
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
                    counts: n.counts,
                })
                .collect()
        });
        Ok(Read { saved, ..with_details(&nm, listing) })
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
    fn settled(&self) {
        Nm::system().settled();
    }
    fn wants_sign_in(&self) -> Option<bool> {
        Nm::system().check_connectivity()
    }
    fn disconnect(&self) -> Result<(), String> {
        Nm::system().disconnect().map_err(Into::into)
    }
    fn forget(&self, profile: &str) -> Result<(), String> {
        Nm::system().forget(profile).map_err(Into::into)
    }
    fn set_home(&self, uuid: &str, on: bool) -> Result<home::Marked, String> {
        home_saved(home::set_home(uuid, on))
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
    fn open_network_window(&self, uuid: &str) -> bool {
        // Plasma's network window, with this network chosen in it.
        std::process::Command::new("kcmshell6").args(["kcm_networkmanagement", "--args", &format!("Uuid={uuid}")]).spawn()
            .map(|mut child| { std::thread::spawn(move || child.wait()); })
            .is_ok()
    }
    fn watch(&self, to: mpsc::Sender<StateUpdate>) {
        nizho_dashboard::dbus::start_worker(to);
    }
    fn changes(&self, to: mpsc::Sender<()>) -> Option<Box<dyn Send>> {
        Some(Box::new(Nm::system().listen(to)?))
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

/// A network's name as it is shown. It comes from a stranger, and can hold nothing that shows.
fn shown_name(name: &str) -> String {
    nizho_shell_common::plain_name(name).unwrap_or_else(|| nm::UNNAMED.into())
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
    dns: Check,
    address: Check,
    firewall: Check,
    phone: &'static str,
    remote: &'static str,
}

fn service(state: Option<&DashboardState>, now: u64) -> Service {
    let rows = state.map_or([Check::Checking; 6], |s| setting_rows(s, now));
    // On and Off are said only while the service answers.
    let on = |switch: &str, of: fn(&DashboardState) -> bool| match state {
        None => Check::Checking.words(),
        Some(s) if !s.available => Check::Unavailable.words(),
        Some(s) => home_port_words(s, switch, of(s), rows[5]),
    };
    Service { dns: rows[0], address: rows[1], firewall: rows[5], phone: on("Phone linking", |s| s.phone_link_at_home), remote: on("Remote login", |s| s.remote_login_at_home) }
}

const HOME_WORDS: &str = "Phone linking and remote login accept connections only on networks you mark as home.";

const REAL_WORDS: &str = "The real address is for networks that let in only registered computers.";

/// The saved entry of a network in range.
fn saved_of<'a>(read: &'a Read, network: &Network) -> Option<&'a Saved> {
    let uuid = read.ids.get(network.saved.as_ref()?)?;
    read.saved.as_ref()?.iter().find(|s| &s.uuid == uuid)
}

/// Said when the network broke off while a password was checked. It does not call
/// the password wrong: a weak signal ends the same way.
pub const NOT_ACCEPTED: &str = "Could not connect. Check the password, or move closer and try again.";
/// Said when another kind of network has the name now; the first when it takes no password.
const CHANGED: &str = "This network changed.";
const CHANGED_TYPE_AGAIN: &str = "This network changed. Type the password again.";

/// What is said about how an attempt ended.
pub fn why_words(outcome: Outcome, security: Security) -> &'static str {
    match outcome {
        Outcome::NotAccepted if security != Security::Enterprise => NOT_ACCEPTED,
        _ => nm::explain(outcome, security),
    }
}

/// The row's second line, and whether it is a failure. `said` is the words about
/// this row and whether they are about a sign-in page.
fn row_line(said: Option<(&str, bool)>) -> Option<(String, bool)> {
    said.map(|(words, sign_in)| {
        let refused = words == NOT_ACCEPTED || words == nm::explain(Outcome::NotAccepted, Security::Enterprise);
        // The whole refusal is in the panel, under the field.
        (if refused { "Could not connect.".into() } else { words.into() }, !sign_in)
    })
}

fn signal_word(signal_of: u8) -> String {
    let word = signal(signal_of).1.trim_end_matches(" signal");
    word[..1].to_uppercase() + &word[1..]
}

fn address_short(address: Option<&Address>) -> &'static str {
    match address {
        Some(Address::MadeUp) => "Made-up address",
        Some(Address::Real) => "Real address",
        Some(Address::Other) => "Set by another program",
        None => "",
    }
}

fn network_row(n: &Network, name: String, portal: bool, no_internet: bool) -> Row {
    let (icon, says) = signal(n.signal);
    let (kind, sub) = if n.in_use {
        let sub = if portal { nm::explain(Outcome::SignIn, n.security) } else if no_internet { nm::NO_INTERNET } else { "Connected" };
        (ondemand::Kind::Connected, Some(sub.to_string()))
    } else if n.saved.is_some() {
        (ondemand::Kind::Saved, None)
    } else if open(n.security) {
        (ondemand::Kind::Open, None)
    } else {
        (ondemand::Kind::Protected, None)
    };
    Row {
        key: key(n),
        kind,
        icon,
        name,
        sub,
        security: security_words(n.security).into(),
        signal: signal_word(n.signal),
        says: Some(says),
        saved: n.saved.is_some(),
        lock: !open(n.security),
        no_password: open(n.security),
        ..Row::default()
    }
}

/// A cable, or a saved network that is not in range.
fn away_row(s: &Saved) -> Row {
    Row {
        key: format!("saved:{}", s.uuid),
        kind: if s.wired { ondemand::Kind::Cable } else { ondemand::Kind::Away },
        icon: if s.wired { "computer-tower" } else { "clock-counter-clockwise" },
        name: shown_name(&s.name),
        security: address_short(s.address.as_ref()).into(),
        signal: match (s.wired, s.active, s.home) {
            (true, true, _) => "Connected",
            (true, false, _) => "Not connected",
            (false, _, true) => "Home network",
            _ => "",
        }.into(),
        ..Row::default()
    }
}

/// The list: the network in use, those nearby, cables, saved ones out of range,
/// and joining by name. `connecting` is the row an attempt runs for; `said` is
/// (the row, the words, whether they are about a sign-in page).
pub fn groups(read: &Read, connecting: Option<&str>, said: Option<(&str, &str, bool)>) -> Vec<Group> {
    let networks = read.listing.as_ref().map(|l| l.networks.as_slice()).unwrap_or(&[]);
    let portal = read.listing.as_ref().is_some_and(|l| l.portal);
    let no_internet = read.listing.as_ref().is_some_and(|l| l.no_internet);
    let off = read.listing.as_ref().is_some_and(|l| l.wifi_off);
    let named = |in_use: bool| nm::shown_names(networks).into_iter().zip(networks).filter(move |(_, n)| n.in_use == in_use);
    let mut out = Vec::new();
    let mut add = |title, rows: Vec<Row>| {
        if !rows.is_empty() {
            out.push(Group { title, rows });
        }
    };
    add(None, named(true).map(|(name, n)| network_row(n, name, portal, no_internet)).collect());
    add(Some("Nearby"), named(false).map(|(name, n)| network_row(n, name, portal, no_internet)).collect());
    let saved = read.saved.as_deref().unwrap_or(&[]);
    add(Some("Cable"), saved.iter().filter(|s| s.wired).map(away_row).collect());
    let seen: Vec<&String> = networks.iter().filter_map(|n| read.ids.get(n.saved.as_ref()?)).collect();
    let away = saved.iter().filter(|s| !s.wired && !seen.contains(&&s.uuid)).map(away_row).collect();
    add(Some(if off { "Saved" } else { "Saved, not in range" }), away);
    let mut more = Vec::new();
    if read.listing.is_some() && !off && !networks.is_empty() {
        more.push(Row { key: "other".into(), kind: ondemand::Kind::Other, icon: "plus", name: "Join another network".into(), ..Row::default() });
    }
    // What counts for every network is reached with no network open or saved, too.
    if read.listing.is_some() || read.saved.is_some() {
        more.push(Row { key: "every".into(), kind: ondemand::Kind::Other, icon: "sliders-horizontal", name: "Settings for every network".into(), ..Row::default() });
    }
    add(Some("More"), more);
    for row in out.iter_mut().flat_map(|g: &mut Group| &mut g.rows) {
        if connecting == Some(row.key.as_str()) {
            row.connecting = true;
            row.failed = false;
            row.sub = Some("Connecting".into());
        } else if let Some((words, failed)) = row_line(said.filter(|s| s.0 == row.key).map(|s| (s.1, s.2))) {
            row.sub = Some(words);
            row.failed = failed;
        }
    }
    out
}

/// What the page as a whole has to say.
fn page_of(read: Option<&Result<Read, ()>>) -> Page {
    match read {
        None => Page::Reading,
        Some(Err(())) => Page::Unreadable,
        Some(Ok(read)) => match &read.listing {
            None => Page::NoAdapter,
            Some(l) if l.wifi_off => Page::Off,
            Some(l) if l.networks.is_empty() => Page::NoneFound,
            Some(_) => Page::Networks,
        },
    }
}

/// The form's own hint reads from the left, and a refusal marks its password field.
fn style_form(widget: &gtk4::Widget, refusal: Option<&str>) {
    if let Some(label) = widget.downcast_ref::<gtk4::Label>().filter(|l| l.has_css_class("caption")) {
        label.set_xalign(0.0);
    }
    if let Some(field) = widget.downcast_ref::<adw::PasswordEntryRow>() {
        let invalid = if refusal.is_some() { gtk4::AccessibleInvalidState::True } else { gtk4::AccessibleInvalidState::False };
        field.update_state(&[gtk4::accessible::State::Invalid(invalid)]);
        field.update_property(&[Property::Description(refusal.unwrap_or(""))]);
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        style_form(&c, refusal);
        child = c.next_sibling();
    }
}

fn clear_passwords(widget: &gtk4::Widget) {
    if let Some(field) = widget.downcast_ref::<adw::PasswordEntryRow>() {
        field.set_text("");
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        clear_passwords(&c);
        child = c.next_sibling();
    }
}

// ── the page ────────────────────────────────────────────────────────────────

struct Inner {
    backend: Arc<dyn Backend>,
    panel: OnDemand,
    list: NetList,
    power: gtk4::Switch,
    again: gtk4::Button,
    /// Set while the switch is moved to match NetworkManager, so that is not sent back.
    syncing: Cell<bool>,
    read: RefCell<Option<Result<Read, ()>>>,
    /// The row the panel is about. None while the panel is closed.
    selected: RefCell<Option<String>>,
    /// The row an attempt to connect is running for.
    connecting: RefCell<Option<String>>,
    condition: Cell<Page>,
    /// Set when the panel closes: the rows take their new order.
    release: Cell<bool>,
    reading: Cell<bool>,
    /// Something changed while a reading ran: it is read once more.
    reread: Cell<bool>,
    looking: Cell<bool>,
    /// The connection changed and the list does not show it yet.
    changed: Cell<bool>,
    /// Counts what was learnt about the connection beside a reading, which is then the older one.
    turns: Cell<u32>,
    /// The network in use for which NetworkManager has looked for the internet since it is up.
    /// What it says before that is not an answer yet. False: asked, and it gave no answer.
    asked: RefCell<Option<(String, bool)>>,
    asking: Cell<bool>,
    /// Running cable connections that were taken off the real address here. What address a cable
    /// uses is not read, so this is kept until the connection ends.
    still_real: RefCell<Vec<String>>,
    /// Counts the attempts to connect.
    tries: Cell<u32>,
    /// What is running now, in words.
    busy: RefCell<Option<&'static str>>,
    /// The choice that is being saved, and the network it is for. Its switch stands there already.
    saving: RefCell<Option<(String, Choice)>>,
    /// (the row it is about, the words, whether to offer the sign-in page)
    said: RefCell<Option<(Option<String>, String, bool)>>,
    /// A saved network whose password was turned down: it is asked for again.
    retype: RefCell<Option<String>>,
    /// The join form of the open row, kept so that what was typed survives a rescan.
    form: RefCell<Option<(String, Rc<Form>, gtk4::Button)>>,
    shape: RefCell<String>,
    /// The privacy service's last answer, and the lines that say how old it is.
    state: RefCell<Option<DashboardState>>,
    ages: RefCell<Vec<gtk4::Label>>,
    /// Counts the times the page came on screen; an older timer stops itself.
    shown: Cell<u32>,
    /// The control that had the keyboard and was switched off for the time of a change.
    lost: RefCell<Option<String>>,
    /// What the message above the rows was made of.
    message: RefCell<String>,
}

#[derive(Clone)]
pub struct Wifi {
    inner: Rc<Inner>,
}

impl Wifi {
    pub fn new(backend: Arc<dyn Backend>) -> Wifi {
        let power = parts::switch("Wi-Fi", false);
        power.set_sensitive(false);
        let again = parts::icon_button("arrows-clockwise", "Look for networks again");
        let list = NetList::new();
        let panel = OnDemand::new("Wi-Fi", &power, &again, list.widget());
        let page = Wifi {
            inner: Rc::new(Inner {
                backend, panel, list, power, again,
                syncing: Cell::new(false),
                read: RefCell::new(None),
                selected: RefCell::new(None),
                connecting: RefCell::new(None),
                condition: Cell::new(Page::default()),
                release: Cell::new(false),
                reading: Cell::new(false),
                reread: Cell::new(false),
                looking: Cell::new(false),
                changed: Cell::new(false),
                turns: Cell::new(0),
                asked: RefCell::new(None),
                asking: Cell::new(false),
                still_real: RefCell::default(),
                tries: Cell::new(0),
                busy: RefCell::new(None),
                saving: RefCell::new(None),
                said: RefCell::new(None),
                retype: RefCell::new(None),
                form: RefCell::new(None),
                shape: RefCell::new(String::new()),
                message: RefCell::new(String::new()),
                state: RefCell::new(None),
                ages: RefCell::new(Vec::new()),
                shown: Cell::new(0),
                lost: RefCell::new(None),
            }),
        };
        // Weak: the widgets are owned by the page that they would otherwise keep alive.
        let weak = Rc::downgrade(&page.inner);
        page.inner.list.on_chosen(move |key| {
            if let Some(inner) = weak.upgrade() {
                Wifi { inner }.chosen(key);
            }
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.list.on_info(move |key| {
            if let Some(inner) = weak.upgrade() {
                Wifi { inner }.info(key);
            }
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.panel.on_close(move || {
            if let Some(inner) = weak.upgrade() {
                Wifi { inner }.close();
            }
        });
        let list = page.inner.list.clone();
        page.inner.panel.on_narrow(move |narrow| list.set_narrow(narrow));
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
                Wifi { inner }.look_again();
            }
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.panel.widget().connect_map(move |_| {
            if let Some(inner) = weak.upgrade() {
                let page = Wifi { inner };
                page.listen();
                page.scan();
            }
        });
        let weak = Rc::downgrade(&page.inner);
        page.inner.panel.widget().connect_unmap(move |_| {
            // Folding the window takes the page off and puts it back at once.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(inner) = weak.upgrade() {
                    if !inner.panel.widget().is_mapped() {
                        // Leaving the page closes the panel and forgets what was typed.
                        let page = Wifi { inner };
                        page.inner.selected.replace(None);
                        page.inner.release.set(true);
                        page.drop_form();
                        page.render();
                    }
                }
            });
        });
        page.render();
        page
    }

    /// Follows the privacy service and the connection while the page is on the screen. The page is
    /// drawn again only when what it says about the settings changes, or the connection does.
    fn listen(&self) {
        let (to, from) = mpsc::channel();
        self.inner.backend.watch(to);
        let shown = self.inner.shown.get() + 1;
        self.inner.shown.set(shown);
        let (tell, changes) = mpsc::channel();
        // Kept by the timer: the listening ends with it.
        let listening = Rc::new(RefCell::new(None));
        let (keep, backend) = (Rc::downgrade(&listening), self.inner.backend.clone());
        glib::spawn_future_local(async move {
            let on = gtk4::gio::spawn_blocking(move || backend.changes(tell)).await.ok().flatten();
            if let Some(keep) = keep.upgrade() {
                keep.replace(on);
            }
        });
        let weak = Rc::downgrade(&self.inner);
        let (ticks, said) = (Cell::new(0u32), Cell::new(self.service()));
        glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            // Returning drops the receiver, which ends the service's worker.
            let Some(inner) = weak.upgrade() else { return glib::ControlFlow::Break };
            if inner.shown.get() != shown || !inner.panel.widget().is_mapped() {
                return glib::ControlFlow::Break;
            }
            while let Ok(update) = from.try_recv() {
                if let StateUpdate::Full(state) = update {
                    inner.state.replace(Some(*state));
                }
            }
            let _on = &listening;
            if changes.try_iter().count() > 0 {
                inner.changed.set(true);
            }
            let page = Wifi { inner };
            // What runs may still change things: its end is waited for.
            if page.inner.changed.get() && page.inner.busy.borrow().is_none() {
                page.look();
            }
            let now = page.service();
            ticks.set(ticks.get() + 1);
            // Once a second the age of the check moves on; it can also grow too old.
            if said.replace(now) != now {
                page.render();
            }
            if ticks.get() % 4 == 0 {
                page.show_ages();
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

    /// Forgets the join form and whatever was typed into it.
    fn drop_form(&self) {
        let dropped = self.inner.form.borrow_mut().take();
        if let Some((_, form, _)) = dropped {
            // The keyboard leaves the fields before they can go away: a field that
            // is freed while it has the focus crashes at the next focus change.
            if let Some(window) = form.root.root() {
                if window.focus().is_some_and(|at| at.is_ancestor(&form.root)) {
                    window.set_focus(None::<&gtk4::Widget>);
                }
            }
            // The closed panel still holds the fields: what was typed goes now.
            clear_passwords(form.root.upcast_ref());
            self.inner.retype.replace(None);
            self.inner.shape.borrow_mut().clear();
        }
    }

    /// A name is no proof: when another kind of network has it now, what was typed for the one
    /// before goes, and the person decides again. Gives the row that the keyboard belongs in then.
    fn check_form(&self, networks: &[Network]) -> Option<String> {
        let inner = &self.inner;
        if inner.busy.borrow().is_some() {
            return None;
        }
        let (row, form) = inner.form.borrow().as_ref().map(|f| (f.0.clone(), f.1.clone()))?;
        let typing = || form.root.root().and_then(|r| r.focus()).is_some_and(|f| f.is_ancestor(&form.root));
        let Some(now) = networks.iter().find(|n| key(n) == row) else {
            // Out of range for a moment, or replaced by one that is another row.
            let named = row.strip_prefix("net:")?.rsplit_once(':')?.0;
            let instead = networks.iter().map(key).find(|k| k.strip_prefix("net:").and_then(|k| k.rsplit_once(':')).is_some_and(|k| k.0 == named))?;
            let typing = typing();
            self.drop_form();
            inner.selected.replace(None);
            inner.release.set(true);
            inner.said.replace(Some((Some(instead.clone()), CHANGED.into(), false)));
            self.announce(CHANGED);
            return typing.then_some(instead);
        };
        if now.security == form.security() {
            return None;
        }
        let typed = matches!(form.result().1, Secret::Password(typed) if !typed.is_empty());
        let typing = typing();
        let retype = inner.retype.borrow().clone();
        self.drop_form();
        inner.retype.replace(retype);
        if typed {
            inner.said.replace(Some((Some(row), CHANGED_TYPE_AGAIN.into(), false)));
            self.announce(CHANGED_TYPE_AGAIN);
        }
        if typing {
            self.focus_panel();
        }
        None
    }

    pub fn widget(&self) -> &adw::ToolbarView {
        self.inner.panel.widget()
    }

    /// The list and the panel; folded with the window's sidebar.
    pub fn panel_view(&self) -> &adw::OverlaySplitView {
        self.inner.panel.view()
    }

    /// A click or Enter on a row.
    fn chosen(&self, key: &str) {
        let Some(row) = self.inner.list.find(key).filter(|r| !r.gone) else { return };
        let (open, connecting) = (self.inner.selected.borrow().clone(), self.inner.connecting.borrow().clone());
        match ondemand::click(open.as_deref(), connecting.as_deref(), key, row.kind) {
            Click::Open => self.open(key),
            Click::Close => self.close(),
            Click::Connect => self.connect_saved_row(key),
            Click::Nothing => {}
        }
    }

    fn info(&self, key: &str) {
        let (open, connecting) = (self.inner.selected.borrow().clone(), self.inner.connecting.borrow().clone());
        match ondemand::info(open.as_deref(), connecting.as_deref(), key) {
            Click::Close => self.close(),
            Click::Nothing => {}
            _ => self.open(key),
        }
    }

    fn open(&self, key: &str) {
        if self.inner.selected.borrow().as_deref() != Some(key) {
            self.drop_form();
        }
        if self.said(Some(key)).is_none() {
            self.inner.said.replace(None);
        }
        self.inner.selected.replace(Some(key.to_string()));
        self.render();
        self.focus_panel();
    }

    /// The keyboard goes to the first thing to type in, else to the name: never
    /// to a button that changes something.
    fn focus_panel(&self) {
        let weak = Rc::downgrade(&self.inner);
        glib::idle_add_local_once(move || {
            let Some(inner) = weak.upgrade() else { return };
            let Some(open) = inner.selected.borrow().clone() else { return };
            let form = inner.form.borrow().as_ref().filter(|f| f.0 == open && f.1.root.is_sensitive()).map(|f| f.1.clone());
            match form {
                Some(form) => {
                    form.focus();
                    // The cursor after what was typed, not all of it selected.
                    if let Some(text) = form.root.root().and_then(|r| r.focus()).and_downcast::<gtk4::Editable>() {
                        text.set_position(-1);
                    }
                }
                None => inner.panel.focus_name(),
            }
        });
    }

    fn focus_in_panel(&self) -> bool {
        let panel = self.inner.panel.panel();
        panel.root().and_then(|r| r.focus()).is_none_or(|f| f.is_ancestor(panel))
    }

    /// Closes the panel and forgets what was typed; the keyboard goes back to its row.
    fn close(&self) {
        let back = self.focus_in_panel();
        let Some(key) = self.inner.selected.take() else { return };
        self.inner.release.set(true);
        self.drop_form();
        self.render();
        if back {
            self.inner.list.focus(&key);
        }
    }

    fn connect_saved_row(&self, key: &str) {
        if self.inner.busy.borrow().is_some() {
            return;
        }
        let network = match self.inner.read.borrow().as_ref() {
            Some(Ok(read)) => read.listing.iter().flat_map(|l| &l.networks).find(|n| self::key(n) == key).cloned(),
            _ => None,
        };
        let Some((network, profile)) = network.and_then(|n| n.saved.clone().map(|p| (n, p))) else { return };
        // The panel was about another network, which this is about to leave.
        self.close();
        self.connect(key.to_string(), network, move |b| b.connect_saved(&profile));
    }

    /// The home switch of every saved network.
    fn around(&self, read: &Read, busy: bool) -> Option<gtk4::Widget> {
        let lines: Vec<_> = read.saved.iter().flatten().map(|s| {
            let name = shown_name(&s.name);
            let now = matches!(self.saving(&s.uuid), Some(Choice::Home(_))).then_some("Saving.");
            parts::control_saying(&name, Some(home::home_line(s.home, s.may, s.counts, s.active)).filter(|w| ![home::HOME_ON, home::HOME_OFF].contains(w)), now, &self.home_switch(s, &format!("Home network, {name}"), &format!("k:home:{}", s.uuid), busy))
        }).collect();
        (!lines.is_empty()).then(|| parts::explained("Home network on your saved networks", Some(HOME_WORDS), lines).upcast())
    }

    /// The panel about every network: what the privacy service says, and the pages that change it.
    fn every(&self, read: &Read) {
        let busy = self.inner.busy.borrow().is_some();
        let shape = format!("every|{:?}|{:?}|{:?}|{:?}", self.service(), read.saved, self.said(Some("every")), self.inner.busy.borrow());
        self.details(shape, "Settings for every network", "", || {
            let s = self.service();
            let works = parts::explained("Works on home networks", Some(HOME_WORDS), vec![
                parts::link(Some("device-mobile"), "Phone linking", None, s.phone, "Devices/phone"),
                parts::link(Some("code"), "Remote login", None, s.remote, "Advanced"),
            ]);
            let every = parts::section("", vec![
                parts::link(Some("wifi-high"), "Private network address", None, s.address.words(), "Privacy/mac"),
                parts::link(Some("wall"), "Firewall", None, s.firewall.words(), "Privacy/firewall"),
            ]);
            every.append(&self.age(false));
            let mut body: Vec<gtk4::Widget> = Vec::new();
            self.report(Some("every"), matches!(&*self.inner.saving.borrow(), Some((_, Choice::Home(_)))), &mut body);
            body.push(every.upcast());
            body.push(works.upcast());
            body.extend(self.around(read, busy));
            body
        });
    }

    fn scan(&self) {
        let inner = self.inner.clone();
        if inner.reading.replace(true) {
            inner.reread.set(true);
            // What just ended is shown now, not when that reading ends.
            self.render();
            return;
        }
        self.render();
        let backend = inner.backend.clone();
        let turn = inner.turns.get();
        glib::spawn_future_local(async move {
            let mut read = gtk4::gio::spawn_blocking(move || backend.read()).await.unwrap_or(Err(()));
            inner.reading.set(false);
            let page = Wifi { inner };
            // A scan takes seconds: what was learnt meanwhile stays, and is looked at again.
            let older = page.inner.turns.get() != turn;
            if let (true, Ok(read), Some(Ok(now))) = (older, &mut read, &*page.inner.read.borrow()) {
                *read = Read { saved: read.saved.take(), ..now.clone() };
            }
            // Begun before a change that was made here: the saved networks are the older ones, too.
            if let (true, Ok(read), Some(Ok(now))) = (page.inner.reread.get(), &mut read, &*page.inner.read.borrow()) {
                if now.saved.is_some() {
                    read.saved = now.saved.clone();
                }
            }
            page.inner.read.replace(Some(read));
            page.render();
            page.ask_beyond();
            if older {
                page.look();
            }
            if page.inner.reread.take() {
                page.scan();
            }
        });
    }

    /// The connection as it is now. It waits for no scan and not for the saved networks.
    fn look(&self) {
        let inner = self.inner.clone();
        if inner.looking.replace(true) {
            inner.changed.set(true);
            return;
        }
        inner.changed.set(false);
        let backend = inner.backend.clone();
        glib::spawn_future_local(async move {
            let now = gtk4::gio::spawn_blocking(move || backend.look()).await.unwrap_or(Err(()));
            inner.looking.set(false);
            // Halfway through a change there is nothing to show yet.
            if inner.busy.borrow().is_some() {
                inner.changed.set(true);
                return;
            }
            let page = Wifi { inner };
            if let Ok(now) = now {
                page.take(now);
            }
            if page.inner.changed.get() {
                page.look();
            }
        });
    }

    fn take(&self, now: Read) {
        let inner = &self.inner;
        let was = match inner.read.borrow().as_ref() {
            Some(Ok(read)) => read.clone(),
            _ => Read::default(),
        };
        let off = |read: &Read| read.listing.as_ref().map(|l| l.wifi_off);
        let none = now.listing.as_ref().is_some_and(|l| !l.wifi_off && l.networks.is_empty());
        // Just switched on or off, or nothing found yet: that takes a whole reading.
        if off(&was) != off(&now) || none {
            if !inner.reading.get() {
                self.scan();
            }
            return;
        }
        let in_use = |read: &Read| read.listing.iter().flat_map(|l| &l.networks).find(|n| n.in_use).map(key);
        let (before, used) = (in_use(&was), in_use(&now));
        let portal = now.listing.as_ref().is_some_and(|l| l.portal);
        let about = inner.said.borrow().as_ref().and_then(|s| Some((s.0.clone()?, s.2)));
        if let Some((row, sign_in)) = about {
            // A failure is over when its network came up, a sign-in when it is no longer wanted.
            let here = used.as_ref() == Some(&row);
            let over = if sign_in { !here || !portal } else { here && before != used };
            if over {
                inner.said.replace(None);
            }
        }
        if used.is_some() && *inner.retype.borrow() == used {
            inner.retype.replace(None);
        }
        // Nothing is asked for a network that is up, so what was typed for it goes.
        if used.is_some() && inner.form.borrow().as_ref().map(|f| &f.0) == used.as_ref() {
            self.drop_form();
        }
        // A network that was saved elsewhere is not among the saved ones yet.
        let known = |uuid: &String| was.saved.iter().flatten().any(|s| &s.uuid == uuid);
        let new = was.saved.is_some() && !now.ids.values().all(known);
        inner.turns.set(inner.turns.get() + 1);
        inner.read.replace(Some(Ok(Read { saved: was.saved, ..now })));
        self.render();
        self.ask_beyond();
        if new && !inner.reading.get() {
            self.scan();
        }
    }

    fn used(&self) -> Option<String> {
        match self.inner.read.borrow().as_ref() {
            Some(Ok(read)) => read.listing.iter().flat_map(|l| &l.networks).find(|n| n.in_use).map(key),
            _ => None,
        }
    }

    /// Joined is not the same as online. For a network that is newly in use NetworkManager is asked
    /// to look, beside the page: just after a join that can take a minute.
    fn ask_beyond(&self) {
        let used = self.used();
        if self.inner.asked.borrow().as_ref().map(|a| &a.0) != used.as_ref() {
            self.inner.asked.replace(None);
        }
        let known = used.is_none() || self.inner.asked.borrow().is_some();
        if known || self.inner.busy.borrow().is_some() || !self.inner.panel.widget().is_mapped() || self.inner.asking.replace(true) {
            return;
        }
        let inner = self.inner.clone();
        glib::spawn_future_local(async move {
            let backend = inner.backend.clone();
            let looked = gtk4::gio::spawn_blocking(move || backend.wants_sign_in()).await.ok().flatten().is_some();
            Wifi { inner }.answered(used, looked);
        });
    }

    /// The person asked for a new look: at the networks, and beyond the one in use too.
    fn look_again(&self) {
        self.inner.said.replace(None);
        self.inner.asked.replace(None);
        self.scan();
    }

    /// NetworkManager has looked, or gave no answer. What it found is in the next reading.
    fn answered(&self, about: Option<String>, looked: bool) {
        self.inner.asking.set(false);
        if self.used() == about {
            self.inner.asked.replace(about.map(|about| (about, looked)));
        }
        self.look();
    }

    /// NetworkManager said that this network is up: shown before anything else is asked.
    fn mark_joined(&self, joined: &str) {
        self.inner.turns.set(self.inner.turns.get() + 1);
        self.inner.asked.replace(None);
        if let Some(Ok(read)) = &mut *self.inner.read.borrow_mut() {
            read.link = None;
            if let Some(listing) = &mut read.listing {
                (listing.portal, listing.no_internet) = (false, false);
                listing.networks.iter_mut().for_each(|n| n.in_use = key(n) == joined);
            }
        }
    }

    /// What is left after a join, none of which holds up the page. `opened`: the panel was about
    /// this network, so a sign-in that turns out to be wanted is offered there.
    fn joined(&self, network: Network, opened: bool) {
        // Asked below.
        self.inner.asking.set(true);
        self.look();
        let (inner, turn) = (self.inner.clone(), self.inner.tries.get());
        // The program stays until the network is stored, also when the window is closed.
        let hold = gtk4::gio::Application::default().map(|app| app.hold());
        glib::spawn_future_local(async move {
            let backend = inner.backend.clone();
            let _ = gtk4::gio::spawn_blocking(move || backend.settled()).await;
            drop(hold);
            let page = Wifi { inner };
            page.look();
            page.scan();
        });
        let inner = self.inner.clone();
        glib::spawn_future_local(async move {
            let backend = inner.backend.clone();
            let wanted = gtk4::gio::spawn_blocking(move || backend.wants_sign_in()).await.ok().flatten();
            let joined = key(&network);
            Wifi { inner: inner.clone() }.answered(Some(joined.clone()), wanted.is_some());
            let here = matches!(inner.read.borrow().as_ref(), Some(Ok(read)) if read.listing.iter().flat_map(|l| &l.networks).any(|n| n.in_use && key(n) == joined));
            // Another attempt, or another network by now: this answer is not about it.
            if wanted != Some(true) || !here || inner.tries.get() != turn || inner.busy.borrow().is_some() {
                return;
            }
            if opened && inner.selected.borrow().is_none() {
                inner.selected.replace(Some(joined.clone()));
            }
            Wifi { inner }.ended(&joined, &network, Outcome::SignIn);
        });
    }

    /// One change off the interface's thread, then a fresh reading.
    fn act(&self, doing: &'static str, job: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.act_and(doing, job, |_, _, _| {});
    }

    /// One change to a saved network. Its switch keeps the place the person chose while it is saved,
    /// and after that until the reading ends: back in its old place it would ask for a second click,
    /// which undoes the first. Only when it was not saved does it go back.
    fn save(&self, uuid: String, choice: Choice, job: impl FnOnce() -> Result<home::Marked, String> + Send + 'static) {
        if self.inner.busy.borrow().is_some() {
            return;
        }
        self.inner.saving.replace(Some((uuid.clone(), choice)));
        self.act_and("Saving", job, move |inner, marked, about| {
            if let Some(Ok(read)) = &mut *inner.read.borrow_mut() {
                if let Some(saved) = read.saved.iter_mut().flatten().find(|s| s.uuid == uuid) {
                    choice.put(saved);
                    if let (Choice::Home(on), true) = (choice, saved.active) {
                        saved.counts = match marked {
                            home::Marked::Now => Some(on),
                            home::Marked::Later => Some(!on),
                            _ => None,
                        };
                    }
                }
            }
            if let Choice::RealAddress(real) = choice {
                let mut still = inner.still_real.borrow_mut();
                still.retain(|other| *other != uuid);
                if !real { still.push(uuid.clone()) }
            }
            // The line under the switch says it, now and at each later reading; said here only where it does not.
            let in_line = matches!(&*inner.read.borrow(), Some(Ok(read)) if read.saved.iter().flatten().any(|s| s.uuid == uuid
                && [home::HOME_ON_UNREAD, home::HOME_OFF_UNREAD].contains(&home::home_line(s.home, s.may, s.counts, s.active))));
            if marked == home::Marked::Unread && !in_line {
                inner.said.replace(Some((about, home::HOME_UNREAD.into(), false)));
            }
        });
    }

    /// What is being saved for this network now.
    fn saving(&self, uuid: &str) -> Option<Choice> {
        self.inner.saving.borrow().as_ref().filter(|s| s.0 == uuid).map(|s| s.1)
    }

    /// `done_well` gets what the job gave and the row that was open when it began.
    fn act_and<T: Send + 'static>(&self, doing: &'static str, job: impl FnOnce() -> Result<T, String> + Send + 'static, done_well: impl FnOnce(&Inner, T, Option<String>) + 'static) {
        if self.inner.busy.borrow().is_some() {
            return;
        }
        self.inner.busy.replace(Some(doing));
        self.inner.said.replace(None);
        self.render();
        let inner = self.inner.clone();
        // What went wrong is said where it was asked, not in what was opened meanwhile.
        let about = inner.selected.borrow().clone();
        glib::spawn_future_local(async move {
            let done = gtk4::gio::spawn_blocking(job).await.unwrap_or_else(|_| Err("That did not finish.".into()));
            inner.busy.replace(None);
            inner.saving.replace(None);
            match done {
                Ok(given) => done_well(&inner, given, about),
                Err(why) => {
                    inner.said.replace(Some((about, why, false)));
                }
            }
            Wifi { inner }.scan();
        });
    }

    /// One attempt to connect, and what to say about how it ended.
    fn connect(&self, row: String, network: Network, job: impl FnOnce(&dyn Backend) -> Outcome + Send + 'static) {
        if self.inner.busy.borrow().is_some() {
            return;
        }
        self.inner.tries.set(self.inner.tries.get() + 1);
        self.inner.busy.replace(Some("Connecting"));
        self.inner.connecting.replace(Some(row.clone()));
        self.inner.said.replace(None);
        self.render();
        // The field is off until there is an answer; the keyboard stays in the panel.
        if self.inner.selected.borrow().is_some() {
            self.inner.panel.focus_name();
        }
        self.announce("Connecting");
        let (inner, backend) = (self.inner.clone(), self.inner.backend.clone());
        glib::spawn_future_local(async move {
            let outcome = gtk4::gio::spawn_blocking(move || job(backend.as_ref())).await.unwrap_or(Outcome::Failed);
            inner.busy.replace(None);
            inner.connecting.replace(None);
            Wifi { inner }.ended(&row, &network, outcome);
        });
    }

    fn ended(&self, row: &str, network: &Network, outcome: Outcome) {
        let inner = &self.inner;
        let why = why_words(outcome, network.security);
        let joined = key(network);
        let end = match outcome {
            Outcome::Connected => End::Joined,
            Outcome::SignIn => End::SignIn,
            Outcome::NotAccepted if !open(network.security) => End::PasswordWanted,
            _ => End::Failed,
        };
        let before = inner.selected.borrow().clone();
        let back = self.focus_in_panel();
        // Off the screen there is no panel to open.
        let next = ondemand::after(before.as_deref(), row, &joined, end).filter(|_| inner.panel.widget().is_mapped());
        match end {
            End::Joined => {
                inner.retype.replace(None);
                self.drop_form();
                inner.said.replace(None);
                self.mark_joined(&joined);
            }
            End::SignIn => {
                // It comes after the join: by now another network's password may be typed.
                if next.as_ref() == Some(&joined) {
                    self.drop_form();
                }
                inner.said.replace(Some((Some(joined), why.into(), true)));
            }
            End::PasswordWanted => {
                if before.as_deref() != Some(row) {
                    self.drop_form();
                }
                inner.retype.replace(Some(row.to_string()));
                inner.said.replace(Some((Some(row.to_string()), why.into(), false)));
            }
            End::Failed => {
                inner.said.replace(Some((Some(row.to_string()), why.into(), false)));
            }
        }
        inner.selected.replace(next.clone());
        inner.release.set(before.is_some() && next.is_none());
        self.render();
        if let (Some(closed), None) = (&before, &next) {
            if back {
                inner.list.focus(closed);
            }
        }
        if end == End::PasswordWanted && next.is_some() {
            self.focus_panel();
        }
        self.announce(why);
        match end {
            End::Joined => self.joined(network.clone(), before.as_deref() == Some(row)),
            End::SignIn => self.look(),
            End::PasswordWanted | End::Failed => self.scan(),
        }
    }

    fn announce(&self, words: &str) {
        nizho_shell_common::announce(self.inner.panel.widget(), words);
    }

    pub fn render(&self) {
        let inner = &self.inner;
        let read = inner.read.borrow().clone();
        let busy = *inner.busy.borrow();
        let listing = match &read {
            Some(Ok(r)) => r.listing.clone(),
            _ => None,
        };
        let off = listing.as_ref().is_some_and(|l| l.wifi_off);
        inner.syncing.set(true);
        inner.power.set_active(listing.as_ref().is_some_and(|l| !l.wifi_off));
        inner.power.set_sensitive(listing.is_some() && busy.is_none());
        inner.syncing.set(false);
        inner.again.set_visible(!off);
        inner.again.set_sensitive(busy.is_none() && !inner.reading.get());
        if inner.reading.get() { inner.again.add_css_class("wl-turning") } else { inner.again.remove_css_class("wl-turning") }

        let condition = page_of(read.as_ref());
        // Unread, the switch would stand on Off, which is not known.
        inner.power.set_visible(condition != Page::Unreadable);
        let before = inner.condition.replace(condition);
        let instead = self.check_form(listing.as_ref().map(|l| l.networks.as_slice()).unwrap_or(&[]));
        let was = inner.selected.borrow().clone();
        let mut selected = ondemand::page_changed(was.clone(), before, condition);
        let mut read = match read {
            Some(Ok(read)) => read,
            _ => Read::default(),
        };
        if let Some(listing) = &mut read.listing {
            // An answer about the network before says nothing about this one.
            let used = listing.networks.iter().find(|n| n.in_use).map(key);
            listing.no_internet &= matches!((&*inner.asked.borrow(), &used), (Some((asked, true)), Some(used)) if asked == used);
        }
        // A saved entry that is gone has been forgotten: there is nothing to show about it.
        if let (Some(uuid), Some(saved)) = (selected.as_deref().and_then(|s| s.strip_prefix("saved:")), &read.saved) {
            if !saved.iter().any(|s| s.uuid == uuid) {
                selected = None;
            }
        }
        if was.is_some() && selected.is_none() {
            inner.selected.replace(None);
            self.drop_form();
        }

        if let Some(all) = &read.saved {
            inner.still_real.borrow_mut().retain(|uuid| all.iter().any(|s| s.active && s.uuid == *uuid));
        }
        let connecting = inner.connecting.borrow().clone();
        let said = inner.said.borrow().clone();
        let fresh = groups(&read, connecting.as_deref(), said.as_ref().and_then(|s| Some((s.0.as_deref()?, s.1.as_str(), s.2))));
        let held = !inner.release.take() && before == condition && (selected.is_some() || inner.list.keyboard_in_use());
        inner.list.set(if held { netlist::hold(&inner.list.shown(), &fresh) } else { fresh });
        inner.list.mark(selected.as_deref());
        self.message(condition, selected.is_some());

        let Some(selected) = selected else {
            inner.panel.show(false);
            inner.shape.borrow_mut().clear();
            if let Some(row) = instead {
                inner.list.focus(&row);
            }
            return;
        };
        if selected == "other" {
            self.other();
        } else if selected == "every" {
            self.every(&read);
        } else if let Some(uuid) = selected.strip_prefix("saved:") {
            if let Some(saved) = read.saved.iter().flatten().find(|s| s.uuid == uuid) {
                self.away(&read, &selected, saved);
            }
        } else if let Some(listing) = &read.listing {
            // A network that vanished keeps what was last shown about it.
            if let Some(network) = listing.networks.iter().find(|n| key(n) == selected) {
                self.network(&read, listing.portal, &selected, network);
            }
        }
        inner.panel.show(true);
    }

    /// Off, nothing found and the like stand above the rows, never in the panel.
    fn message(&self, condition: Page, panel_open: bool) {
        let inner = &self.inner;
        let busy = *inner.busy.borrow();
        let about = self.said(None).filter(|_| !panel_open);
        let doing = busy.filter(|d| *d != "Connecting" && !panel_open);
        let shape = format!("{condition:?}|{about:?}|{doing:?}|{}", busy.is_some());
        if *inner.message.borrow() == shape {
            return;
        }
        inner.message.replace(shape);
        let idle = busy.is_none();
        let again = |page: &Wifi| page.button("Look for networks again", Kind::Ink, "again", idle, Wifi::look_again);
        let large = |name: &str| parts::icon(name, 44, "ic-hi");
        let block = match condition {
            Page::Networks => None,
            Page::Reading => Some(netlist::message(netlist::notch(44), "Looking for networks.", &[])),
            Page::Unreadable => Some(netlist::message(large("warning-circle"), "Wi-Fi scan unavailable. Check your adapter and look again.", &[again(self)])),
            Page::NoAdapter => Some(netlist::message(large("wifi-x"), "No Wi-Fi adapter found.", &[])),
            Page::Off => {
                let on = self.button("Turn on Wi-Fi", Kind::Ink, "on", idle, |page| {
                    let backend = page.inner.backend.clone();
                    page.act("Switching Wi-Fi", move || backend.set_wireless(true));
                });
                Some(netlist::message(large("wifi-slash"), "Wi-Fi is off.", &[on]))
            }
            Page::NoneFound => {
                let other = self.button("Join another network", Kind::Quiet, "other", idle, |page| page.open("other"));
                Some(netlist::message(large("wifi-x"), "No Wi-Fi networks found.", &[again(self), other]))
            }
        };
        let column = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        if let Some(block) = block {
            column.append(&block);
        }
        let lines = doing.map(|d| (format!("{d}."), "t-text")).into_iter().chain(about.map(|a| (a.0, "t-warn")));
        for (words, class) in lines {
            let line = parts::paragraph(&words, class);
            line.set_margin_start(12);
            line.set_margin_top(8);
            column.append(&line);
        }
        inner.list.set_status(column.first_child().is_some().then(|| column.upcast_ref()));
    }

    /// Fills the panel unless what its controls are made of is unchanged.
    fn details(&self, shape: String, name: &str, sub: &str, body: impl FnOnce() -> Vec<gtk4::Widget>) {
        let inner = &self.inner;
        inner.panel.set_head(name, sub);
        if *inner.shape.borrow() == shape {
            self.show_ages();
            return;
        }
        let panel: gtk4::Widget = inner.panel.panel().clone().upcast();
        let focus = parts::focused_name(&panel);
        let typing = panel.root().and_then(|r| r.focus()).filter(|at| {
            inner.form.borrow().as_ref().is_some_and(|f| at.is_ancestor(&f.1.root))
        }).map(|at| (at.downcast_ref::<gtk4::Editable>().map(|text| text.position()), at));
        // The keyboard leaves a field before the field leaves the panel: see `drop_form`.
        if let Some(window) = panel.root().filter(|_| typing.is_some()) {
            window.set_focus(None::<&gtk4::Widget>);
        }
        inner.ages.borrow_mut().clear();
        inner.panel.set_body(&body());
        inner.shape.replace(shape);
        // While a change runs its switch cannot take the keyboard; it gets it back afterwards,
        // unless the person has gone elsewhere by then.
        let nowhere = panel.root().is_some_and(|root| root.focus().is_none());
        let lost = inner.lost.take().filter(|_| nowhere);
        if let Some((cursor, field)) = typing.filter(|t| t.1.root().is_some()) {
            field.grab_focus();
            // Where it was: with all of it selected the next key would replace what is typed.
            if let (Some(text), Some(cursor)) = (field.downcast_ref::<gtk4::Editable>(), cursor) {
                text.set_position(cursor);
            }
        } else if let Some(focus) = focus.or(lost) {
            if !parts::focus_named(&panel, &focus) {
                inner.lost.replace(Some(focus));
            }
        }
    }

    fn said(&self, about: Option<&str>) -> Option<(String, bool)> {
        self.inner.said.borrow().as_ref().filter(|s| s.0.as_deref() == about).map(|s| (s.1.clone(), s.2))
    }

    /// What was said about this row, with the way to the sign-in page when there is one. `beside`:
    /// what runs is said at the switch it is about.
    fn report(&self, about: Option<&str>, beside: bool, body: &mut Vec<gtk4::Widget>) {
        if let Some(doing) = self.inner.busy.borrow().filter(|_| !beside) {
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

    /// The form of one row, made once while that row stays open.
    fn form(&self, row: &str, network: Option<Network>, submit_words: &str) -> (Rc<Form>, gtk4::Button) {
        if let Some((key, form, button)) = self.inner.form.borrow().as_ref() {
            if key == row {
                return (form.clone(), button.clone());
            }
        }
        let parent = self.inner.panel.widget().root().and_downcast::<gtk4::Window>().unwrap_or_default();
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
                Wifi { inner }.connect(row.clone(), network, move |b| b.join(&target, &secret, hidden));
            })
        };
        let press = submit.clone();
        button.connect_clicked(move |_| press());
        let enable = button.clone();
        form.watch(move |ready| enable.set_sensitive(ready), move || submit());
        self.inner.form.replace(Some((row.to_string(), form.clone(), button.clone())));
        (form, button)
    }

    /// The field, what is said under it, and Join.
    fn joining(&self, row: &str, network: Option<Network>) -> gtk4::Widget {
        let single = network.as_ref().is_some_and(|n| n.security != Security::Enterprise);
        let (form, join) = self.form(row, network, "Join");
        // Made once and kept: taken out of the column of the last drawing.
        for widget in [form.root.upcast_ref::<gtk4::Widget>(), join.upcast_ref()] {
            if let Some(old) = widget.parent().and_downcast::<gtk4::Box>() {
                old.remove(widget);
            }
        }
        let busy = self.inner.busy.borrow().is_some();
        form.root.set_sensitive(!busy);
        join.set_sensitive(!busy && form.ready());
        let refusal = self.said(Some(row)).filter(|s| !s.1).map(|s| s.0);
        form.root.remove_css_class("refused");
        if single {
            form.root.add_css_class("wl-single");
            if refusal.is_some() {
                form.root.add_css_class("refused");
            }
        }
        style_form(form.root.upcast_ref(), refusal.as_deref());
        let column = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        column.append(&form.root);
        if let Some(words) = &refusal {
            let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            let mark = parts::icon("warning-circle", 16, "ic-danger");
            mark.set_valign(Align::Start);
            line.append(&mark);
            let said = parts::paragraph(words, "wl-danger");
            said.set_hexpand(true);
            line.append(&said);
            column.append(&line);
        } else if self.inner.connecting.borrow().as_deref() == Some(row) {
            column.append(&parts::paragraph("Connecting.", "t-small"));
        }
        join.set_margin_top(6);
        column.append(&join);
        column.upcast()
    }

    fn other(&self) {
        let shape = format!("other|{:?}|{:?}", self.said(Some("other")), self.inner.busy.borrow());
        let name = "Join another network";
        self.details(shape, name, "For a network that hides its name.", || vec![self.joining("other", None)]);
    }

    /// A network in range.
    fn network(&self, read: &Read, portal: bool, row: &str, n: &Network) {
        // The same as in its row.
        let all = read.listing.as_ref().map(|l| l.networks.as_slice()).unwrap_or(&[]);
        let name = nm::shown_names(all).into_iter().zip(all).find(|(_, other)| key(other) == row).map_or_else(|| shown_name(&n.name), |(name, _)| name);
        let busy = self.inner.busy.borrow().is_some();
        let saved = saved_of(read, n).cloned();
        let retype = self.inner.retype.borrow().as_deref() == Some(row);
        let says = signal(n.signal).1;
        let says = format!("{}{}", says[..1].to_uppercase(), &says[1..]);
        let words = if n.in_use { format!("Connected. {says}.") } else if n.saved.is_some() { format!("Saved. {says}.") } else { format!("Not connected. {says}.") };
        let lines = link_lines(n, read.link.as_ref().filter(|_| n.in_use));
        let no_internet = n.in_use && !portal && read.listing.as_ref().is_some_and(|l| l.no_internet);
        let shape = format!("{row}|{}|{:?}|{:?}|{lines:?}|{retype}|{portal}|{no_internet}|{:?}|{:?}|{:?}", n.in_use, n.saved, read.saved, self.said(Some(row)), self.inner.busy.borrow(), self.service());
        self.details(shape, &name, &words, || {
            let mut body: Vec<gtk4::Widget> = Vec::new();
            let mut buttons = Vec::new();
            let needs_form = !n.in_use && (retype || (n.saved.is_none() && !open(n.security)));
            // With a field, what happens is said under it.
            if !needs_form {
                self.report(Some(row), saved.as_ref().is_some_and(|s| self.saving(&s.uuid).is_some()), &mut body);
            }
            if n.in_use {
                if portal && !self.said(Some(row)).is_some_and(|s| s.1) {
                    body.push(parts::paragraph("This network needs you to sign in on a web page.", "t-warn").upcast());
                    body.push(self.sign_in_button());
                }
                if no_internet {
                    body.push(parts::paragraph(nm::NO_INTERNET, "t-warn").upcast());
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
                    page.connect(row, network, move |b| match &target.saved {
                        Some(profile) => b.connect_saved(profile),
                        None => b.join(&target, &Secret::None, false),
                    });
                }));
            }
            if !buttons.is_empty() {
                body.push(parts::buttons(&buttons.iter().collect::<Vec<_>>()));
            }
            if needs_form {
                body.push(self.joining(row, Some(n.clone())));
            }
            let (security, details): (Vec<_>, Vec<_>) = lines.iter().partition(|line| line.0 == "Security");
            let mut facts: Vec<_> = security.iter().map(|(name, value)| parts::fact(name, value)).collect();
            if n.in_use {
                let age = self.age(true);
                facts.push(parts::link(None, "Encrypted DNS", Some(&age), self.service().dns.words(), "Privacy/dns"));
            }
            body.push(parts::section(if n.in_use { "On this network" } else { "About this network" }, facts).upcast());
            if let Some(saved) = &saved {
                body.push(self.choices(saved, read.link.as_ref(), busy));
            } else if read.saved.is_none() {
                body.push(parts::paragraph("The saved networks could not be read.", "t-warn").upcast());
            } else if n.saved.is_none() {
                body.push(parts::paragraph("Home network and address choices appear here once it is saved.", "t-small").upcast());
            }
            if let Some(profile) = &n.saved {
                body.push(self.forget_button(&name, profile.clone(), busy).upcast());
            }
            let facts = details.iter().map(|(name, value)| parts::fact(name, value)).collect();
            body.push(parts::section("Details", facts).upcast());
            body
        });
    }

    /// A saved network that is not in the list of those in range, or a cable.
    fn away(&self, read: &Read, row: &str, saved: &Saved) {
        let name = shown_name(&saved.name);
        let busy = self.inner.busy.borrow().is_some();
        let words = match (saved.wired, saved.active) {
            (true, true) => "Cable. Connected.",
            (true, false) => "Cable. Not connected.",
            _ => "Saved. Not in range now.",
        };
        let shape = format!("{row}|{:?}|{:?}|{:?}|{:?}", read.saved, self.said(Some(row)), self.inner.busy.borrow(), self.service());
        self.details(shape, &name, words, || {
            let mut body: Vec<gtk4::Widget> = Vec::new();
            self.report(Some(row), self.saving(&saved.uuid).is_some(), &mut body);
            body.push(self.choices(saved, read.link.as_ref(), busy));
            if let Some(profile) = saved.profile.as_ref().filter(|_| !saved.wired) {
                body.push(self.forget_button(&name, profile.clone(), busy).upcast());
            }
            body
        });
    }

    fn home_switch(&self, saved: &Saved, says: &str, name: &str, busy: bool) -> gtk4::Switch {
        let at_home = parts::switch(says, match self.saving(&saved.uuid) { Some(Choice::Home(on)) => on, _ => saved.home });
        at_home.set_widget_name(name);
        // One marked before that rule can still be turned off.
        at_home.set_sensitive(!busy && (saved.may.allowed() || saved.home));
        let (weak, uuid) = (Rc::downgrade(&self.inner), saved.uuid.clone());
        at_home.connect_active_notify(move |s| {
            let Some(inner) = weak.upgrade() else { return };
            let (on, uuid, backend) = (s.is_active(), uuid.clone(), inner.backend.clone());
            Wifi { inner }.save(uuid.clone(), Choice::Home(on), move || backend.set_home(&uuid, on));
        });
        at_home
    }

    /// Whether the running connection uses the real address although a made-up one is saved.
    fn still_real(&self, saved: &Saved, link: Option<&Link>) -> bool {
        if !saved.active || saved.address != Some(Address::MadeUp) {
            return false;
        }
        if saved.wired {
            return self.inner.still_real.borrow().contains(&saved.uuid);
        }
        matches!(link, Some(Link { used_address: Some(used), card_address: Some(own), .. }) if used.eq_ignore_ascii_case(own))
    }

    /// Home network and real hardware address, each saved with the network.
    fn choices(&self, saved: &Saved, link: Option<&Link>, busy: bool) -> gtk4::Widget {
        let at_home = self.home_switch(saved, "Home network", "k:home", busy);
        let saving = self.saving(&saved.uuid);
        let now = matches!(saving, Some(Choice::Home(_))).then_some("Saving.");
        let mut facts = vec![parts::control_saying("Home network", Some(home::home_line(saved.home, saved.may, saved.counts, saved.active)), now, &at_home)];
        if let Some(address) = &saved.address {
            let real = parts::switch("Use this computer's real address", match saving { Some(Choice::RealAddress(on)) => on, _ => *address == Address::Real });
            real.set_widget_name("k:real");
            real.set_sensitive(!busy);
            let (weak, uuid, wired) = (Rc::downgrade(&self.inner), saved.uuid.clone(), saved.wired);
            real.connect_active_notify(move |s| {
                if let Some(inner) = weak.upgrade() {
                    Wifi { inner }.change_address(uuid.clone(), wired, s.is_active());
                }
            });
            let now = matches!(saving, Some(Choice::RealAddress(_))).then_some("Saving.");
            facts.push(parts::control_saying("Use this computer's real address", Some(&format!("{} {REAL_WORDS}", if self.still_real(saved, link) { home::STILL_REAL } else { home::address_words(address, saved.wired) })), now, &real));
        }
        let (weak, uuid) = (Rc::downgrade(&self.inner), saved.uuid.clone());
        facts.push(parts::opens_window("More network settings", "DNS server, IPv6, fixed address. Opens another window.", move || {
            let Some(inner) = weak.upgrade() else { return };
            let page = Wifi { inner };
            if !page.inner.backend.open_network_window(&uuid) {
                let about = page.inner.selected.borrow().clone();
                page.inner.said.replace(Some((about, "The network's window did not open.".into(), false)));
                page.render();
            }
        }));
        let section = parts::section("Choices for this network", facts);
        section.append(&parts::paragraph("A DNS server you set there is used on this network only, and may not be encrypted.", "t-small"));
        section.upcast()
    }

    /// Asks first before a network is shown the real address.
    fn change_address(&self, uuid: String, wired: bool, real: bool) {
        let save = {
            let (backend, page) = (self.inner.backend.clone(), self.clone());
            move || page.save(uuid.clone(), Choice::RealAddress(real), move || backend.set_real_address(&uuid, wired, real).map(|()| home::Marked::Now))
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
                    target.close();
                    target.act("Forgetting", move || backend.forget(&profile));
                }
            });
        })
    }

    fn ask(&self, heading: &str, body: &str, yes: &str, then: impl Fn(bool) + 'static) {
        let parent = self.inner.panel.widget().root().and_downcast::<gtk4::Window>();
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

    #[test]
    fn a_password_question_that_was_cancelled_is_not_a_choice_that_was_saved() {
        for saved in [home::Marked::Now, home::Marked::Later, home::Marked::Unread] {
            assert_eq!(home_saved(saved.clone()), Ok(saved));
        }
        assert_eq!(home_saved(home::Marked::NotAllowed), Err(phone::UNCHANGED.into()));
        assert_eq!(home_saved(home::Marked::Failed("why".into())), Err("why".into()));
    }

    fn read() -> Read {
        fake::Wifi::new("wifi").read_now()
    }

    fn list(read: &Read) -> Vec<Group> {
        groups(read, None, None)
    }

    fn titles(groups: &[Group]) -> Vec<Option<&str>> {
        groups.iter().map(|g| g.title).collect()
    }

    fn named<'a>(groups: &'a [Group], name: &str) -> &'a Row {
        groups.iter().flat_map(|g| &g.rows).find(|r| r.name == name).unwrap_or_else(|| panic!("no {name}"))
    }

    #[test]
    fn the_list_has_every_network_once_and_saved_ones_that_are_away() {
        let groups = list(&read());
        assert_eq!(titles(&groups), [None, Some("Nearby"), Some("Cable"), Some("Saved, not in range"), Some("More")]);
        assert_eq!(groups[3].rows.len(), 1);
        assert_eq!(groups[3].rows[0].name, "Old Library");
        assert_eq!(groups[0].rows[0].sub.as_deref(), Some("Connected"));
        assert_eq!(named(&groups, "Banyan-5G").kind, ondemand::Kind::Saved);
        assert_eq!(named(&groups, "Hostel Block C").kind, ondemand::Kind::Protected);
        assert_eq!(named(&groups, "Wired connection 1").signal, "Not connected");
    }

    #[test]
    fn a_row_says_what_is_happening_to_it() {
        let read = read();
        let key = named(&list(&read), "Banyan-5G").key.clone();
        let busy = groups(&read, Some(&key), None);
        assert!(named(&busy, "Banyan-5G").connecting);
        assert_eq!(named(&busy, "Banyan-5G").sub.as_deref(), Some("Connecting"));
        for (words, line) in [(NOT_ACCEPTED, "Could not connect."), ("Could not connect to this network.", "Could not connect to this network.")] {
            let failed = groups(&read, None, Some((&key, words, false)));
            let row = named(&failed, "Banyan-5G");
            assert_eq!((row.sub.as_deref(), row.failed), (Some(line), true));
        }
    }

    #[test]
    fn a_sign_in_page_is_said_on_the_connected_row() {
        let groups = list(&fake::Wifi::new("portal").read_now());
        assert_eq!(groups[0].rows[0].sub.as_deref(), Some("Connected, but this network needs you to sign in on a web page."));
        assert!(!groups[0].rows[0].failed);
    }

    #[test]
    fn a_password_turned_down_is_not_called_wrong() {
        for security in [Security::Psk, Security::Sae, Security::Wep] {
            assert_eq!(why_words(Outcome::NotAccepted, security), NOT_ACCEPTED);
        }
        assert!(why_words(Outcome::NotAccepted, Security::Enterprise).contains("user name"));
        assert_eq!(why_words(Outcome::NoAnswer, Security::Psk), nm::explain(Outcome::NoAnswer, Security::Psk));
    }

    #[test]
    fn the_page_says_what_it_is() {
        let of = |view: &str| page_of(Some(&Ok(fake::Wifi::new(view).read_now())));
        assert_eq!((of("wifi"), of("off"), of("no-adapter")), (Page::Networks, Page::Off, Page::NoAdapter));
        assert_eq!((page_of(None), page_of(Some(&Err(())))), (Page::Reading, Page::Unreadable));
        let mut none = read();
        none.listing.as_mut().unwrap().networks.clear();
        assert_eq!(page_of(Some(&Ok(none.clone()))), Page::NoneFound);
        assert_eq!(titles(&list(&none)), [Some("Cable"), Some("Saved, not in range"), Some("More")]);
    }

    #[test]
    fn a_network_name_is_shown_as_plain_text() {
        let mut read = read();
        read.listing.as_mut().unwrap().networks[1].name = "<b>x</b>\n\u{202e}y".into();
        assert_eq!(list(&read)[1].rows[0].name, "<b>x</b>y");
    }

    #[test]
    fn company_networks_get_no_share_and_there_is_no_hotspot_row() {
        assert!(!shareable(Security::Enterprise) && !shareable(Security::Wep));
        assert!(list(&read()).iter().flat_map(|g| &g.rows).all(|r| !r.name.contains("otspot")));
    }

    #[test]
    fn settings_for_every_network_need_no_network() {
        let keys = |read: &Read| list(read).last().map(|g| g.rows.iter().map(|r| r.key.clone()).collect::<Vec<_>>()).unwrap_or_default();
        assert_eq!(keys(&read()), ["other", "every"]);
        let mut bare = fake::Wifi::new("off").read_now();
        bare.saved = Some(Vec::new());
        assert_eq!(keys(&bare), ["every"]);
    }

    #[test]
    fn wifi_off_offers_no_joining() {
        let off = list(&fake::Wifi::new("off").read_now());
        assert_eq!(titles(&off), [Some("Cable"), Some("Saved"), Some("More")]);
        assert!(off.iter().flat_map(|g| &g.rows).all(|r| r.key != "other"));
    }

    #[test]
    fn an_open_network_says_it_has_no_password() {
        let groups = list(&read());
        let guest = named(&groups, "Filter Kaapi Guest");
        assert!(guest.no_password && !guest.lock);
        assert_eq!((guest.security.as_str(), guest.kind), ("No password", ondemand::Kind::Open));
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
        let s = service(Some(&DashboardState { firewall: false, phone_link_at_home: false, ..good.clone() }), NOW);
        assert_eq!([s.phone, s.remote], ["Not confirmed"; 2], "off is said only while the firewall is confirmed");
        let s = service(Some(&DashboardState::default()), NOW);
        assert_eq!([s.dns.words(), s.address.words(), s.firewall.words(), s.phone, s.remote], ["Unavailable"; 5]);
        let s = service(None, NOW);
        assert_eq!([s.dns.words(), s.firewall.words(), s.phone], ["Checking…"; 3]);
        let old = service(Some(&DashboardState { last_check: NOW - 600, ..good }), NOW);
        assert_eq!(old.dns.words(), "Not recently checked");
    }
}
