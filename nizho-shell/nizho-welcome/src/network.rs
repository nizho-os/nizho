//! "Choose your Wi-Fi" and "Get online": shown before the apps when the computer is offline, or
//! its network wants a sign-in. Joining is nizho-wifi's; this only draws and hands it what was typed.

use crate::apps::len;
use gtk4::prelude::*;
use gtk4::{gio, glib, pango, Align, Orientation};
use nizho_shell_common::{dns_pause, DnsStatus};
use nizho_shell_common::{a11y, plain_text};
use nizho_wifi::nm::{self, InUse, Listing, Network, Nm, Online, Outcome, Secret, Security, Via};
use std::cell::Cell;
use std::rc::Rc;

/// The Settings program's Wi-Fi page, for another network and for company networks.
pub const SETTINGS: &str = "nizho-settings-gtk";
const SETTINGS_PAGE: [&str; 2] = ["--page", "Wi-Fi"];
/// How long a closed window's program waits for a join: a little past nizho-wifi's own limits.
const JOIN_LIMIT: std::time::Duration = std::time::Duration::from_secs(130);
pub const NEXT: &str = "Next, you can pick your first apps.";
const WHEN_SIGNED_IN: &str = "The next step opens by itself when you have signed in.";
const WHEN_ONLINE: &str = "The next step opens by itself when you are online.";
const PROMPT: &str = "Type the password for this network.";
const CONNECTING: &str = "Connecting. This can take a moment.";
const REFUSED: &str = "The password was not accepted. Click the eye to check what you typed.";
const SAVED_REFUSED: &str = "The saved password was not accepted. Type it again.";
const NOT_NOW: &str = "Not now";
const NO_INTERNET: &str = "Connected, but no internet was found.";
const NO_INTERNET_SIGN_IN: &str = "Connected, but no internet was found. This network may want you to sign in first.";
const LET: &str = "Let this network look up sites";
const NOT_LOADING: &str = "Page does not load?";
const IF_LET: &str = "If you let it, this network can see the names of the sites you look up. This ends when Nizho finds that the internet works here, or when you disconnect.";
const SIGN_IN: &str = "You are connected, but this network wants you to sign in on its web page.";
const IN_BROWSER: &str = "The page opens in your browser.";
/// As Settings says it.
const NO_PAGE: &str = "Couldn't open the sign-in page. Open your web browser and visit any web page.";
/// How often a passed sign-in page is looked for while one is waited for.
const CHECK_EVERY: u32 = 5;
/// How long a radio that was just switched on is given to find something.
const WAKE_TRIES: u32 = 8;

/// What the window shows while the computer is not online.
#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    Looking,
    Networks(Vec<Network>),
    NoneFound,
    Off,
    NoCard,
}

/// Why the window opens on the Wi-Fi page rather than on the apps.
#[derive(Debug, PartialEq)]
pub enum Start {
    Offline,
    SignIn,
    /// Already on this network, and no internet was found on it.
    NoInternet(String),
}

/// None: the apps. An answer that could not be had is not "offline".
pub fn start_of<E>(in_use: &Result<InUse, E>) -> Option<Start> {
    let now = in_use.as_ref().ok()?;
    match (&now.online, &now.via) {
        (Online::SignIn, _) => Some(Start::SignIn),
        (Online::Limited | Online::Offline, Some(Via::Wifi(name))) => Some(Start::NoInternet(name.clone())),
        (Online::Offline, _) => Some(Start::Offline),
        _ => None,
    }
}

/// What the row says after a join, by what NetworkManager then reports ("limited" or "none").
fn joined_words(online: Option<&Online>) -> &'static str {
    match online {
        Some(Online::Limited | Online::Offline) => NO_INTERNET,
        _ => nm::explain(Outcome::Connected, Security::Open),
    }
}

/// Whether letting this network look up sites may be offered: the connection in use is the row's
/// Wi-Fi network (so not a VPN), and nizhod, which turns encrypted DNS back on, says it is in the
/// state where the tray would offer the same.
fn may_let(name: &str, now: &InUse, dns: Option<&str>) -> bool {
    matches!(&now.via, Some(Via::Wifi(used)) if used == name)
        && matches!(now.online, Online::SignIn | Online::Limited | Online::Offline)
        && dns.map(|d| DnsStatus::from(d.to_string()))
            .is_some_and(|d| matches!(d, DnsStatus::Encrypted | DnsStatus::ServerUnreachable | DnsStatus::Offline))
}

/// Blocks.
fn can_let(name: &str) -> bool {
    let nm = Nm::system();
    nm.in_use().is_ok_and(|now| may_let(name, &now, nm.nizhod_dns().as_deref()))
}

/// The person asked: the network's own DNS on this one connection, then NetworkManager looks
/// again. None when nothing was changed. Blocks.
fn let_look_up(name: &str) -> Option<Online> {
    let nm = Nm::system();
    let mut now = nm.in_use().ok()?;
    if !may_let(name, &now, nm.nizhod_dns().as_deref()) || !dns_pause::pause(&nm.wifi_interface()?) {
        return None;
    }
    // The new setting takes a moment to work.
    for attempt in 0..4 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        nm.check_connectivity();
        now = nm.in_use().ok().unwrap_or(now);
        if matches!(now.online, Online::SignIn | Online::Full) {
            break;
        }
    }
    Some(now.online)
}

/// `name` is the name as NetworkManager's caller cleans it.
pub fn is_named(network: &Network, name: &str) -> bool {
    plain_text(&network.name).trim() == name
}

/// What NetworkManager's list means; None when it could not be had.
pub fn screen_of<E>(listing: Result<Option<Listing>, E>) -> Option<Screen> {
    Some(match listing.ok()? {
        None => Screen::NoCard,
        Some(l) if l.wifi_off => Screen::Off,
        Some(l) if l.networks.is_empty() => Screen::NoneFound,
        Some(mut l) => {
            // A network "in use" is one that wants a sign-in, and nothing else: while the computer
            // is offline NetworkManager can be on one it is still trying.
            if !l.portal {
                l.networks.iter_mut().for_each(|n| n.in_use = false);
            }
            Screen::Networks(l.networks)
        }
    })
}

/// The window goes on to the apps only when the internet is really there: not behind a sign-in
/// page, and not on a network that reaches nothing.
/// With NetworkManager's check off nothing says the internet is there; then only the user's own
/// join, or a page that has nothing to join, moves on.
pub fn goes_on(online: &Online, joined: bool) -> bool {
    *online == Online::Full || (*online == Online::Unchecked && joined)
}

// What follows asks NetworkManager and blocks, for as long as a scan takes: it runs on a worker.

pub fn in_use() -> Option<Start> {
    start_of(&Nm::system().in_use())
}

/// `woken`: Wi-Fi was just switched on, and the card needs a moment before it finds anything.
pub fn look(woken: bool) -> Option<Screen> {
    let mut tries = if woken { WAKE_TRIES } else { 1 };
    loop {
        let screen = screen_of(Nm::system().list());
        tries -= 1;
        if screen != Some(Screen::NoneFound) || tries == 0 {
            return screen;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

pub fn turn_on() -> bool {
    Nm::system().set_wireless(true).is_ok()
}

fn sign_in_page() -> Option<String> {
    Nm::system().sign_in_page()
}

fn check() {
    Nm::system().check_connectivity();
}

/// Until the network that was just joined is stored.
fn settled() {
    Nm::system().settled();
}

/// What NetworkManager finds on the network that was just joined.
fn found() -> Option<InUse> {
    let nm = Nm::system();
    nm.check_connectivity();
    nm.in_use().ok()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    /// Joined with no password.
    Open,
    /// Joined with the password that is already saved.
    Saved,
    Password,
    /// Needs a user name and more: the Settings page has the form.
    Elsewhere,
}

pub fn way(security: Security, saved: bool) -> Way {
    match security {
        _ if saved => Way::Saved,
        Security::Enterprise => Way::Elsewhere,
        Security::Open | Security::Owe => Way::Open,
        _ => Way::Password,
    }
}

pub fn signal_icon(signal: u8) -> &'static str {
    match signal {
        50.. => "nizho-wifi-high-symbolic",
        25..=49 => "nizho-wifi-medium-symbolic",
        _ => "nizho-wifi-low-symbolic",
    }
}

fn open_settings() {
    let _ = std::process::Command::new(SETTINGS).args(SETTINGS_PAGE).spawn();
}

fn text(words: &str, classes: &[&str]) -> gtk4::Label {
    let label = gtk4::Label::builder().label(words).xalign(0.0).build();
    for class in classes {
        label.add_css_class(class);
    }
    label
}

fn sign(name: &str, size: i32) -> gtk4::Image {
    gtk4::Image::builder().icon_name(name).pixel_size(size).accessible_role(gtk4::AccessibleRole::Presentation).build()
}

/// What the open row says, and so how it looks.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Say {
    /// Joined, and no internet was found.
    NoNet,
    Nothing,
    /// Asking for the password.
    Prompt,
    Connecting,
    /// Something went wrong.
    Problem,
    /// The password that was typed was not accepted: the field is marked and selected.
    Refused,
    Done,
    SignIn,
}

/// One network: its line, and under it what is asked or said when it is the open one.
struct Row {
    network: Network,
    way: Way,
    place: gtk4::Fixed,
    head: gtk4::Button,
    name: gtk4::Label,
    mark: gtk4::Image,
    said: gtk4::Label,
    field: gtk4::Entry,
    connect: gtk4::Button,
    browser: gtk4::Label,
    portal: gtk4::Button,
    say: Cell<Say>,
    /// The field is shown: a password network, or a saved one whose password was not accepted.
    asks: Cell<bool>,
    open: Cell<bool>,
    /// The network may be let look up sites.
    offer: Cell<bool>,
    allow: gtk4::Button,
    link_line: gtk4::Box,
    link: gtk4::Button,
    note: gtk4::Label,
}

struct Page {
    f: f64,
    width: i32,
    rows: Vec<Row>,
    another: gtk4::Fixed,
    /// The line at the foot.
    next: gtk4::Label,
    busy: Cell<bool>,
    /// A join from this page has worked.
    joined: Cell<bool>,
    /// A sign-in is being looked for.
    waiting: Cell<bool>,
    /// The foot's button, and what it goes on to while it says "Continue".
    not_now: gtk4::Button,
    go_on: GoOn,
    changed: Rc<dyn Fn()>,
}

type GoOn = Rc<std::cell::RefCell<Option<Rc<dyn Fn()>>>>;

impl Page {
    fn l(&self, g: i32, l: i32) -> i32 {
        len(self.f, g, l)
    }

    /// Lays a row out as closed or open.
    fn draw(&self, at: usize) {
        let row = &self.rows[at];
        let (open, say) = (row.open.get(), row.say.get());
        let signs_in = open && say == Say::SignIn;
        let offers = open && row.offer.get() && matches!(say, Say::SignIn | Say::NoNet);
        if say == Say::NoNet {
            row.said.set_label(if offers { NO_INTERNET_SIGN_IN } else { NO_INTERNET });
        }
        let asks = open && row.asks.get() && !signs_in;
        let says = open && say != Say::Nothing;
        row.name.remove_css_class("fa-bold");
        if open {
            row.name.add_css_class("fa-bold");
        }
        row.said.remove_css_class("fa-quiet");
        if say == Say::Prompt {
            row.said.add_css_class("fa-quiet");
        }
        let icon = match say {
            Say::Connecting => Some(("nizho-circle-notch-symbolic", "fa-ok", "fa-turn")),
            Say::Problem | Say::Refused => Some(("nizho-warning-circle-symbolic", "fa-bad", "fa-still")),
            _ => None,
        };
        for class in ["fa-ok", "fa-turn", "fa-bad", "fa-still"] {
            row.mark.remove_css_class(class);
        }
        if let Some((name, colour, turns)) = icon {
            row.mark.set_icon_name(Some(name));
            row.mark.add_css_class(colour);
            row.mark.add_css_class(turns);
        }
        // The words start after the sign when there is one.
        let indent = if icon.is_some() { self.l(23, 28) } else { 0 };
        row.place.move_(&row.said, (88 + indent) as f64, self.l(41, 50) as f64);
        row.said.set_size_request(self.width - 128 - indent, self.l(20, 25));
        row.mark.set_visible(says && icon.is_some());
        row.said.set_visible(says);
        row.field.set_visible(asks);
        row.connect.set_visible(asks);
        row.browser.set_visible(signs_in);
        row.portal.set_visible(signs_in);
        if say == Say::Refused {
            row.field.add_css_class("fa-wrong");
        } else {
            row.field.remove_css_class("fa-wrong");
        }
        row.allow.set_visible(offers && say == Say::NoNet);
        row.link_line.set_visible(offers && say == Say::SignIn);
        row.note.set_visible(offers);
        let mut height = self.l(52, 62);
        if says {
            // A long sentence takes a second line, and what is under it moves down.
            let tall = row.said.measure(Orientation::Vertical, self.width - 128 - indent).1.max(self.l(20, 25));
            let below = (self.l(41, 50) + tall + self.l(10, 10)) as f64;
            height = self.l(41, 50) + tall + 10;
            if asks {
                row.place.move_(&row.field, 88.0, below);
                row.place.move_(&row.connect, (self.width - 40 - self.l(92, 116)) as f64, below);
                height = self.l(126, 150) + tall - self.l(20, 25);
            }
            if signs_in {
                row.place.move_(&row.portal, (self.width - 40 - self.l(156, 196)) as f64, below - 1.0);
                row.place.move_(&row.browser, 88.0, below + self.l(7, 9) as f64);
                height = self.l(126, 150) + tall - self.l(20, 25);
            }
            if offers {
                let (top, x, wide) = if signs_in {
                    let link = below + self.l(40, 50) as f64;
                    row.place.move_(&row.link_line, 88.0, link);
                    (link + self.l(20, 25) as f64, 88.0, self.width - 128 - self.l(176, 216))
                } else {
                    let button = self.l(234, 292);
                    row.place.move_(&row.allow, (self.width - 40 - button) as f64, below);
                    (below, 88.0, self.width - 128 - button - 20)
                };
                row.note.set_size_request(wide, -1);
                row.place.move_(&row.note, x, top);
                let under = row.note.measure(Orientation::Vertical, wide).1.max(self.l(36, 44));
                height = top as i32 + under + if signs_in { self.l(13, 16) } else { self.l(19, 23) };
            }
        }
        row.place.set_size_request(self.width, height);
    }

    fn open(&self, at: usize) {
        for (other, row) in self.rows.iter().enumerate() {
            let was = row.open.replace(other == at);
            if other == at || was {
                self.draw(other);
            }
        }
        let row = &self.rows[at];
        if row.asks.get() && row.say.get() != Say::SignIn {
            row.field.grab_focus();
        }
    }

    fn say(&self, at: usize, say: Say, words: &str) {
        let row = &self.rows[at];
        row.say.set(say);
        row.said.set_label(words);
        row.said.announce(words, gtk4::AccessibleAnnouncementPriority::Medium);
        self.draw(at);
    }

    /// Nothing can be asked twice while a network is being joined. That row keeps its words
    /// readable; the others are greyed.
    fn busy(&self, at: Option<usize>) {
        self.busy.set(at.is_some());
        for (other, row) in self.rows.iter().enumerate() {
            row.place.set_sensitive(at.is_none_or(|at| at == other));
            row.field.set_sensitive(at.is_none());
            row.connect.set_sensitive(at.is_none());
        }
        self.another.set_sensitive(at.is_none());
    }
}

/// The row's network wants a sign-in on its web page.
fn signs_in(page: &Rc<Page>, at: usize) {
    signed_out(page);
    // "Continue" belongs to the no-internet screen only.
    if page.go_on.take().is_some() {
        page.not_now.set_label(NOT_NOW);
    }
    page.say(at, Say::SignIn, SIGN_IN);
    page.open(at);
    ask_offer(page, at);
    page.next.set_label(WHEN_SIGNED_IN);
    if page.waiting.replace(true) {
        return;
    }
    // NetworkManager is asked to look again; what it finds reaches the window as any change does.
    let weak = Rc::downgrade(page);
    glib::timeout_add_seconds_local(CHECK_EVERY, move || match weak.upgrade() {
        Some(page) if page.rows.iter().any(|r| r.say.get() == Say::SignIn) => {
            gio::spawn_blocking(check);
            glib::ControlFlow::Continue
        }
        Some(page) => {
            page.waiting.set(false);
            glib::ControlFlow::Break
        }
        None => glib::ControlFlow::Break,
    });
}

/// Asked beside the window; the button or the link appears when the answer is yes.
fn ask_offer(page: &Rc<Page>, at: usize) {
    let weak = Rc::downgrade(page);
    let name = page.rows[at].name_text();
    glib::spawn_future_local(async move {
        let may = gio::spawn_blocking(move || can_let(&name)).await.unwrap_or(false);
        let Some(page) = weak.upgrade() else { return };
        let row = &page.rows[at];
        if matches!(row.say.get(), Say::SignIn | Say::NoNet) && row.offer.replace(may) != may {
            page.draw(at);
        }
    });
}

/// The row says that no internet was found.
fn no_internet(page: &Rc<Page>, at: usize) {
    page.rows[at].offer.set(false);
    page.say(at, Say::NoNet, NO_INTERNET);
    page.next.set_label(WHEN_ONLINE);
    ask_offer(page, at);
}

/// What the button and the link do. No browser opens: the person presses for that.
fn allow(page: &Rc<Page>, at: usize) {
    let row = &page.rows[at];
    if page.busy.get() || !row.offer.replace(false) {
        return;
    }
    let was = row.say.get();
    let name = row.name_text();
    page.busy(Some(at));
    page.say(at, Say::Connecting, CONNECTING);
    let hold = gtk4::gio::Application::default().map(|app| app.hold());
    let page = page.clone();
    glib::spawn_future_local(async move {
        let online = gio::spawn_blocking(move || let_look_up(&name)).await.ok().flatten();
        drop(hold);
        page.busy(None);
        match online {
            Some(Online::SignIn) => signs_in(&page, at),
            Some(Online::Full | Online::Unchecked) => page.say(at, Say::Done, nm::explain(Outcome::Connected, Security::Open)),
            Some(_) => no_internet(&page, at),
            // Nothing was changed: the row is as it was, and offers it again if it still may.
            None if was == Say::SignIn => signs_in(&page, at),
            None => no_internet(&page, at),
        }
        (page.changed)();
    });
}

/// No row waits for a sign-in any more.
fn signed_out(page: &Page) {
    for (at, row) in page.rows.iter().enumerate() {
        if matches!(row.say.get(), Say::SignIn | Say::NoNet) {
            row.offer.set(false);
            row.say.set(if row.asks.get() { Say::Prompt } else { Say::Nothing });
            row.said.set_label(if row.asks.get() { PROMPT } else { "" });
            page.draw(at);
        }
    }
    page.next.set_label(NEXT);
}

/// What the row's line or its button does.
fn choose(page: &Rc<Page>, at: usize) {
    let row = &page.rows[at];
    if page.busy.get() || matches!(row.say.get(), Say::SignIn | Say::NoNet) {
        return page.open(at);
    }
    match row.way {
        Way::Elsewhere => open_settings(),
        Way::Password => {
            if row.say.get() == Say::Nothing {
                row.say.set(Say::Prompt);
                row.said.set_label(PROMPT);
            }
            page.open(at);
        }
        Way::Saved if row.asks.get() => page.open(at),
        Way::Open | Way::Saved => {
            page.open(at);
            join(page, at);
        }
    }
}

/// Hands the network and what was typed to nizho-wifi, beside the window.
fn join(page: &Rc<Page>, at: usize) {
    if page.busy.get() {
        return;
    }
    let row = &page.rows[at];
    let network = row.network.clone();
    let saved = (row.way == Way::Saved && !row.asks.get()).then(|| network.saved.clone()).flatten();
    let typed = row.asks.get();
    let secret = if typed { Secret::Password(row.field.text().into()) } else { Secret::None };
    if saved.is_none() {
        if let Some(missing) = nm::missing(&network.ssid, network.security, &secret) {
            return page.say(at, Say::Problem, missing);
        }
    }
    signed_out(page);
    page.busy(Some(at));
    page.say(at, Say::Connecting, CONNECTING);
    // NetworkManager keeps a new profile on disk only after it is told to, once it has connected:
    // the program stays until then, also when the window is closed.
    let hold = gtk4::gio::Application::default().map(|app| app.hold());
    let page = page.clone();
    glib::spawn_future_local(async move {
        let security = network.security;
        let work = gio::spawn_blocking(move || {
            let nm = Nm::system();
            match saved {
                Some(profile) => nm.connect_saved(&profile),
                None => nm.join(&network.ssid, network.security, &secret, false, network.saved.as_deref()),
            }
        });
        let outcome = match glib::future_with_timeout(JOIN_LIMIT, work).await {
            Ok(done) => done.unwrap_or(Outcome::Failed),
            Err(_) => Outcome::NoAnswer,
        };
        page.joined.set(page.joined.get() || outcome == Outcome::Connected);
        page.busy(None);
        let row = &page.rows[at];
        // A saved password that no longer works is asked for again. What was typed stays.
        let refused = outcome == Outcome::NotAccepted && security != Security::Enterprise;
        if refused {
            row.asks.set(true);
        }
        match outcome {
            Outcome::SignIn => signs_in(&page, at),
            Outcome::Connected => {
                // The password was taken, so it is not asked for under these words.
                row.asks.set(false);
                page.say(at, Say::Done, nm::explain(outcome, security));
                look_beyond(&page, at);
            }
            _ if refused && typed => page.say(at, Say::Refused, REFUSED),
            // Nothing was typed, so there is nothing to check with the eye.
            _ if refused => page.say(at, Say::Problem, SAVED_REFUSED),
            _ => page.say(at, Say::Problem, nm::explain(outcome, security)),
        }
        if row.asks.get() && !matches!(outcome, Outcome::Connected | Outcome::SignIn) {
            // All of it selected: typing replaces it.
            row.field.grab_focus();
            row.field.select_region(0, -1);
        }
        (page.changed)();
        let _ = gio::spawn_blocking(settled).await;
        drop(hold);
    });
}

/// Joined is not the same as online. Asked beside the window: just after a join the answer can
/// take a minute.
fn look_beyond(page: &Rc<Page>, at: usize) {
    let weak = Rc::downgrade(page);
    glib::spawn_future_local(async move {
        let now = gio::spawn_blocking(found).await.ok().flatten();
        let (Some(page), Some(now)) = (weak.upgrade(), now) else { return };
        let row = &page.rows[at];
        // By now the row may say something newer, or another network may be in use.
        let other = matches!(&now.via, Some(Via::Wifi(name)) if !is_named(&row.network, name));
        if page.busy.get() || row.say.get() != Say::Done || other {
            return;
        }
        match now.online {
            Online::SignIn => signs_in(&page, at),
            ref online if joined_words(Some(online)) == NO_INTERNET => no_internet(&page, at),
            _ => {}
        }
        (page.changed)();
    });
}

impl Row {
    /// The network's name as NetworkManager's caller cleans it.
    fn name_text(&self) -> String {
        plain_text(&self.network.name).trim().to_string()
    }
}

fn row(f: f64, width: i32, network: Network, first: bool) -> Row {
    let l = |g, big| len(f, g, big);
    let way = way(network.security, network.saved.is_some());
    let name = match plain_text(&network.name).trim() {
        "" => "Unnamed network".to_string(),
        name => name.to_string(),
    };

    let inside = gtk4::Fixed::new();
    // The signs sit level with the name's middle at every text size. The name starts at a fixed
    // place, so a sign stops growing before it gets there.
    let middle = l(15, 18) + l(20, 25) / 2;
    let size = l(22, 28).min(32);
    inside.put(&sign(signal_icon(network.signal), size), 8.0, (middle - size / 2 + 1) as f64);
    let title = text(&name, &["fa-net"]);
    title.set_ellipsize(pango::EllipsizeMode::End);
    title.set_max_width_chars(1);
    title.set_size_request(width - 88 - 184, l(20, 25));
    inside.put(&title, 48.0, l(15, 18) as f64);
    let locked = !matches!(network.security, Security::Open | Security::Owe);
    if locked {
        let size = l(18, 23).min(32);
        inside.put(&sign("nizho-lock-simple-symbolic", size), (width - 106).min(width - 77 - size) as f64, (middle - size / 2) as f64);
    } else {
        let none = text("No password", &["fa-small", "fa-quiet"]);
        none.set_xalign(1.0);
        none.set_size_request(l(120, 150), l(20, 25));
        inside.put(&none, (width - 80 - 8 - l(120, 150)) as f64, l(15, 18) as f64);
    }
    let head = gtk4::Button::builder().child(&inside).width_request(width - 80).height_request(l(48, 58)).build();
    head.add_css_class("fa-row");
    a11y::name(&head, &format!("{name}, {}, {}", nm::signal_words(network.signal), if locked { "needs a password" } else { "no password" }));

    let place = gtk4::Fixed::new();
    let line = gtk4::Box::builder().width_request(width - 40 - if first { 40 } else { 88 }).height_request(1).build();
    line.add_css_class("fa-line");
    place.put(&line, if first { 40.0 } else { 88.0 }, 0.0);
    place.put(&head, 40.0, 1.0);

    let size = l(18, 23).min(28);
    let mark = sign("nizho-circle-notch-symbolic", size);
    place.put(&mark, 87.0, (l(41, 50) + (l(20, 25) - size) / 2) as f64);

    let said = text("", &["fa-small"]);
    said.set_wrap(true);
    // Narrower than the space it gets, so that a short sentence asks for one line of height only.
    said.set_max_width_chars(72);
    said.set_size_request(width - 128, l(20, 25));
    place.put(&said, 88.0, l(41, 50) as f64);

    let field = gtk4::Entry::builder()
        .visibility(false)
        .invisible_char('\u{2022}' as u32)
        .input_purpose(gtk4::InputPurpose::Password)
        .width_request(width - 88 - 40 - l(92, 116) - 12)
        .height_request(l(36, 44))
        .secondary_icon_name("nizho-eye-symbolic")
        .build();
    field.add_css_class("fa-field");
    // Larger while hidden: the dots of the approved picture are 6 px, one every 10 px.
    field.add_css_class("fa-dots");
    field.set_icon_tooltip_text(gtk4::EntryIconPosition::Secondary, Some("Show the password"));
    a11y::name(&field, &format!("Password for {name}"));
    field.connect_icon_press(|field, _| {
        let show = !field.property::<bool>("visibility");
        field.set_visibility(show);
        if show {
            field.remove_css_class("fa-dots");
        } else {
            field.add_css_class("fa-dots");
        }
        field.set_icon_from_icon_name(gtk4::EntryIconPosition::Secondary, Some(if show { "nizho-eye-slash-symbolic" } else { "nizho-eye-symbolic" }));
        field.set_icon_tooltip_text(gtk4::EntryIconPosition::Secondary, Some(if show { "Hide the password" } else { "Show the password" }));
    });
    // A new try is not marked as the wrong one.
    field.connect_changed(|field| field.remove_css_class("fa-wrong"));
    place.put(&field, 88.0, l(71, 85) as f64);

    let connect = gtk4::Button::builder().label("Connect").width_request(l(92, 116)).height_request(l(36, 44)).valign(Align::Start).build();
    connect.add_css_class("fa-pill");
    connect.add_css_class("fa-go");
    place.put(&connect, (width - 40 - l(92, 116)) as f64, l(71, 85) as f64);

    let browser = text(IN_BROWSER, &["fa-small", "fa-quiet"]);
    place.put(&browser, 88.0, l(78, 94) as f64);
    let portal = gtk4::Button::builder().label("Open sign-in page").width_request(l(156, 196)).height_request(l(36, 44)).valign(Align::Start).build();
    portal.add_css_class("fa-pill");
    portal.add_css_class("fa-go");
    place.put(&portal, (width - 40 - l(156, 196)) as f64, l(70, 84) as f64);
    let couldnt = browser.clone();
    portal.connect_clicked(move |_| {
        let browser = couldnt.clone();
        glib::spawn_future_local(async move {
            let page = gio::spawn_blocking(sign_in_page).await.ok().flatten();
            let opened = page.is_some_and(|page| gio::AppInfo::launch_default_for_uri(&page, None::<&gio::AppLaunchContext>).is_ok());
            browser.set_wrap(!opened);
            browser.set_max_width_chars(if opened { -1 } else { 48 });
            browser.set_label(if opened { IN_BROWSER } else { NO_PAGE });
        });
    });

    // "Let this network look up sites": a button beside the sentence, or a link under the sign-in button.
    let allow = gtk4::Button::builder().label(LET).width_request(l(234, 292)).height_request(l(36, 44)).valign(Align::Start).build();
    allow.add_css_class("fa-pill");
    allow.add_css_class("fa-go");
    place.put(&allow, 88.0, l(71, 85) as f64);
    let link_line = gtk4::Box::new(Orientation::Horizontal, 4);
    let link = gtk4::Button::builder().label(LET).accessible_role(gtk4::AccessibleRole::Link).build();
    link.add_css_class("fa-link");
    link.add_css_class("fa-small");
    link_line.append(&text(NOT_LOADING, &["fa-small", "fa-quiet"]));
    link_line.append(&link);
    link_line.set_height_request(l(20, 25));
    place.put(&link_line, 88.0, l(111, 135) as f64);
    let note = text(IF_LET, &["fa-small", "fa-quiet"]);
    note.set_wrap(true);
    // Not 1: the list would give the row the height the words take one to a line.
    note.set_max_width_chars(72);
    place.put(&note, 88.0, l(71, 85) as f64);

    for w in [allow.upcast_ref::<gtk4::Widget>(), link_line.upcast_ref(), note.upcast_ref()] {
        w.set_visible(false);
    }
    for w in [mark.upcast_ref::<gtk4::Widget>(), said.upcast_ref(), field.upcast_ref(), connect.upcast_ref(), browser.upcast_ref(), portal.upcast_ref()] {
        w.set_visible(false);
    }
    place.set_size_request(width, l(52, 62));
    Row {
        asks: Cell::new(way == Way::Password),
        open: Cell::new(false),
        say: Cell::new(Say::Nothing),
        way, network, place, head, name: title, mark, said, field, connect, browser, portal,
        offer: Cell::new(false), allow, link_line, link, note,
    }
}

/// "Another network": the Settings page can also join one that does not say its name.
fn another(f: f64, width: i32) -> gtk4::Fixed {
    let l = |g, big| len(f, g, big);
    let inside = gtk4::Fixed::new();
    let size = l(22, 28).min(32);
    inside.put(&sign("nizho-plus-symbolic", size), 8.0, (l(15, 18) + l(20, 25) / 2 - size / 2) as f64);
    inside.put(&text("Another network", &["fa-net"]), 48.0, l(15, 18) as f64);
    let head = gtk4::Button::builder().child(&inside).width_request(width - 80).height_request(l(48, 58)).build();
    head.add_css_class("fa-row");
    head.connect_clicked(|_| open_settings());
    let place = gtk4::Fixed::new();
    let line = gtk4::Box::builder().width_request(width - 128).height_request(1).build();
    line.add_css_class("fa-line");
    place.put(&line, 88.0, 0.0);
    place.put(&head, 40.0, 1.0);
    place.set_size_request(width, l(52, 62));
    place
}

/// The body and the foot, for the window to put under its title.
pub struct Wifi {
    pub scroll: gtk4::ScrolledWindow,
    pub foot: gtk4::Box,
    pub not_now: gtk4::Button,
    pub title: &'static str,
    /// What is shown; `Networks` holds no list here.
    pub kind: Screen,
    /// "Look again" or "Turn on Wi-Fi", where there is one.
    pub action: Option<gtk4::Button>,
    /// Where the button at the foot goes instead of closing the window; it then says "Continue".
    pub go_on: GoOn,
    page: Option<Rc<Page>>,
}

impl Wifi {
    /// May move on where the internet cannot be checked: after a join, or where nothing was there
    /// to join.
    pub fn joined(&self) -> bool {
        self.page.as_ref().is_none_or(|page| page.joined.get())
    }

    /// The row of the network that was already joined says that no internet was found, and the
    /// person may go on. False when it is not in the list.
    pub fn joined_without_internet(&self, name: &str, go_on: Rc<dyn Fn()>) -> bool {
        let Some(page) = &self.page else { return false };
        let Some(at) = page.rows.iter().position(|r| is_named(&r.network, name)) else { return false };
        page.rows[at].asks.set(false);
        page.open(at);
        no_internet(page, at);
        // Nothing goes on by itself here: the button does.
        page.next.set_label(NEXT);
        self.not_now.set_label("Continue");
        self.go_on.replace(Some(go_on));
        true
    }

    /// Gives the keyboard to the field of the first network, to its line, or to the button.
    pub fn focus(&self) {
        match self.page.as_ref().and_then(|p| p.rows.first()) {
            Some(row) if row.open.get() && row.asks.get() && row.say.get() != Say::SignIn => {
                row.field.grab_focus();
            }
            Some(row) => {
                row.head.grab_focus();
            }
            None => {
                self.action.as_ref().unwrap_or(&self.not_now).grab_focus();
            }
        }
    }

    /// The connection changed. A network in use that wants a sign-in gets its row; one that was
    /// left loses it.
    pub fn heard(&self, now: &InUse) {
        let Some(page) = &self.page else { return };
        if page.busy.get() {
            return;
        }
        match (&now.online, &now.via) {
            (Online::SignIn, Some(Via::Wifi(name))) => {
                if let Some(at) = page.rows.iter().position(|r| is_named(&r.network, name)) {
                    if page.rows[at].say.get() != Say::SignIn {
                        signs_in(page, at);
                    }
                }
            }
            (Online::Offline, None) => signed_out(page),
            _ => {}
        }
    }
}

fn foot(f: f64, words: &str) -> (gtk4::Box, gtk4::Label, gtk4::Button) {
    let l = |g, big| len(f, g, big);
    let foot = gtk4::Box::new(Orientation::Vertical, 0);
    foot.set_margin_start(40);
    foot.set_margin_end(40);
    foot.set_margin_bottom(30);
    let line = gtk4::Box::builder().height_request(1).build();
    line.add_css_class("fa-line");
    foot.append(&line);
    let bottom = gtk4::Box::builder().orientation(Orientation::Horizontal).spacing(12).margin_top(l(25, 31)).build();
    let next = wrapping(words, &["fa-body", "fa-quiet"]);
    bottom.append(&next);
    let not_now = gtk4::Button::builder().label(NOT_NOW).width_request(l(96, 120)).height_request(l(44, 52)).valign(Align::Start).build();
    not_now.add_css_class("fa-pill");
    not_now.add_css_class("fa-not-now");
    not_now.set_widget_name("notnow2");
    bottom.append(&not_now);
    foot.append(&bottom);
    (foot, next, not_now)
}

fn wrapping(words: &str, classes: &[&str]) -> gtk4::Label {
    let label = text(words, classes);
    label.set_wrap(true);
    label.set_max_width_chars(1);
    label.set_hexpand(true);
    label
}

fn rule(left: i32) -> gtk4::Box {
    let line = gtk4::Box::builder().height_request(1).margin_start(left).margin_end(40).build();
    line.add_css_class("fa-line");
    line
}

/// The list of networks, and its rows' own state.
fn list(f: f64, width: i32, networks: Vec<Network>, next: &gtk4::Label, not_now: &gtk4::Button, go_on: GoOn, changed: Rc<dyn Fn()>) -> (gtk4::Box, Rc<Page>) {
    let signed_in_needed = networks.iter().position(|n| n.in_use);
    let rows: Vec<Row> = networks.into_iter().enumerate().map(|(at, n)| row(f, width, n, at == 0)).collect();
    let list = gtk4::Box::new(Orientation::Vertical, 0);
    for r in &rows {
        list.append(&r.place);
    }
    let another = another(f, width);
    list.append(&another);
    let page = Rc::new(Page {
        f, width, rows, another, next: next.clone(), not_now: not_now.clone(), go_on, changed,
        busy: Cell::new(false), joined: Cell::new(false), waiting: Cell::new(false),
    });
    for (at, row) in page.rows.iter().enumerate() {
        // The window holds the page; the page's own buttons must not hold it a second time.
        let weak = Rc::downgrade(&page);
        let press = move || {
            if let Some(page) = weak.upgrade() {
                choose(&page, at);
            }
        };
        row.head.connect_clicked(move |_| press());
        let weak = Rc::downgrade(&page);
        row.connect.connect_clicked(move |_| {
            if let Some(page) = weak.upgrade() {
                join(&page, at);
            }
        });
        for button in [&row.allow, &row.link] {
            let weak = Rc::downgrade(&page);
            button.connect_clicked(move |_| {
                if let Some(page) = weak.upgrade() {
                    allow(&page, at);
                }
            });
        }
        let weak = Rc::downgrade(&page);
        row.field.connect_activate(move |_| {
            if let Some(page) = weak.upgrade() {
                join(&page, at);
            }
        });
    }
    // The first network is open when it asks for a password, as in the still. A network in use
    // here is one that wants a sign-in: the computer is not online.
    match signed_in_needed {
        Some(at) => signs_in(&page, at),
        None if page.rows.first().is_some_and(|r| r.way == Way::Password) => {
            page.rows[0].say.set(Say::Prompt);
            page.rows[0].said.set_label(PROMPT);
            page.rows[0].open.set(true);
            page.draw(0);
        }
        None => {}
    }
    (list, page)
}

/// Four empty rows where the networks will be.
fn looking(f: f64, width: i32) -> gtk4::Box {
    let l = |g, big| len(f, g, big);
    let body = gtk4::Box::new(Orientation::Vertical, 0);
    let head = gtk4::Fixed::new();
    let size = l(22, 28).min(32);
    let turn = sign("nizho-circle-notch-symbolic", size);
    turn.add_css_class("fa-ok");
    turn.add_css_class("fa-turn");
    head.put(&turn, 48.0, (l(15, 18) + (l(20, 25) - size) / 2) as f64);
    head.put(&text("Looking for networks", &["fa-net", "fa-bold"]), 88.0, l(15, 18) as f64);
    head.put(&text("This can take a few seconds.", &["fa-small", "fa-quiet"]), 88.0, l(40, 49) as f64);
    head.set_size_request(width, l(73, 90));
    body.append(&head);
    for wide in [72, 92, 76, 108] {
        let row = gtk4::Fixed::new();
        let line = gtk4::Box::builder().width_request(width - 128).height_request(1).build();
        line.add_css_class("fa-line");
        row.put(&line, 88.0, 0.0);
        for (x, w, h) in [(50, 18, 18), (88, l(wide, wide * 5 / 4), 12)] {
            let bone = gtk4::Box::builder().width_request(w).height_request(h).build();
            bone.add_css_class("fa-bone");
            row.put(&bone, x as f64, ((l(52, 62) - h) / 2) as f64);
        }
        row.set_size_request(width, l(52, 62));
        body.append(&row);
    }
    body.append(&another(f, width));
    body
}

/// A way to get online: its sign, its name and what to do.
fn way_row(f: f64, icon: &str, name: &str, what: &str) -> gtk4::Box {
    let l = |g, big| len(f, g, big);
    let row = gtk4::Box::new(Orientation::Horizontal, 0);
    row.set_hexpand(true);
    let picture = sign(icon, l(22, 28).min(32));
    picture.set_halign(Align::Start);
    picture.set_size_request(40, -1);
    row.append(&picture);
    let title = text(name, &["fa-net"]);
    title.set_size_request(l(216, 270), -1);
    title.set_wrap(true);
    title.set_max_width_chars(1);
    row.append(&title);
    row.append(&wrapping(what, &["fa-small", "fa-quiet"]));
    row
}

/// "Get online": no Wi-Fi in range, Wi-Fi off, or no card. `held`: it was asked to switch on and
/// did not.
fn get_online(f: f64, width: i32, kind: &Screen, held: bool) -> (gtk4::Box, Option<gtk4::Button>) {
    let l = |g, big| len(f, g, big);
    const CABLE: [&str; 3] = ["nizho-plugs-symbolic", "Connect a cable", "Put one end in this computer and the other in your router."];
    const PHONE: [&str; 3] = ["nizho-device-mobile-symbolic", "Use your phone by cable", "Connect it by USB, then turn on USB sharing in its hotspot settings."];
    let (icon, head, what, button, ways) = match kind {
        Screen::Off => (
            "nizho-wifi-slash-symbolic",
            "Wi-Fi is switched off",
            // nizho-wifi's own sentence for this.
            if held { "Wi-Fi could not be switched. A hardware switch or airplane mode may be blocking it." } else { "Turn it on to see the networks near you." },
            Some(("Turn on Wi-Fi", l(128, 160))),
            [["nizho-keyboard-symbolic", "Check the keyboard", "Some laptops have a key or a switch that turns Wi-Fi off."], CABLE, PHONE],
        ),
        Screen::NoCard => (
            "nizho-wifi-x-symbolic",
            "No Wi-Fi card found",
            "Nizho found no Wi-Fi it can use here. Connect a cable or your phone instead.",
            None,
            [CABLE, PHONE, ["nizho-usb-symbolic", "Plug in a Wi-Fi adapter", "It goes into a USB port. Some models do not work with Nizho."]],
        ),
        _ => (
            "nizho-magnifying-glass-symbolic",
            "No Wi-Fi found near you",
            "Move closer to your router, or check that it is switched on.",
            Some(("Look again", l(110, 138))),
            [["nizho-device-mobile-symbolic", "Use your phone's hotspot", "Turn it on in the phone's settings, then look again."], CABLE,
             ["nizho-plus-symbolic", "Another network", "For a network that does not show its name."]],
        ),
    };

    let body = gtk4::Box::new(Orientation::Vertical, 0);
    let top = gtk4::Box::builder().orientation(Orientation::Horizontal).height_request(l(95, 118)).margin_start(45).margin_end(40).build();
    let size = l(28, 35).min(40);
    let picture = sign(icon, size);
    picture.set_valign(Align::Center);
    top.append(&picture);
    let words = gtk4::Box::builder().orientation(Orientation::Vertical).spacing(4).valign(Align::Center)
        .margin_start(88 - 45 - size).margin_end(12).hexpand(true).build();
    words.append(&text(head, &["fa-net", "fa-bold"]));
    words.append(&wrapping(what, &["fa-body"]));
    top.append(&words);
    let action = button.map(|(words, wide)| {
        let b = gtk4::Button::builder().label(words).width_request(wide).height_request(l(36, 44)).valign(Align::Center).build();
        b.add_css_class("fa-pill");
        b.add_css_class("fa-go");
        b.set_widget_name("action");
        top.append(&b);
        b
    });
    body.append(&top);
    body.append(&rule(40));
    let hint = text(if *kind == Screen::NoCard { "Ways to get online" } else { "If that does not help" }, &["fa-small", "fa-quiet"]);
    hint.set_margin_start(40);
    hint.set_margin_top(l(11, 12));
    hint.set_margin_bottom(l(10, 11));
    hint.set_height_request(l(20, 25));
    body.append(&hint);
    for (i, [icon, name, what]) in ways.into_iter().enumerate() {
        if i > 0 {
            body.append(&rule(88));
        }
        let height = if i == 0 { l(66, 82) } else { l(65, 81) };
        // The last row of the first page opens Settings; it is the only one that does anything.
        if icon == "nizho-plus-symbolic" {
            let inside = way_row(f, icon, name, what);
            let caret = sign("nizho-caret-right-symbolic", l(16, 20));
            caret.set_margin_end(8);
            inside.append(&caret);
            inside.set_margin_start(8);
            let b = gtk4::Button::builder().child(&inside).height_request(l(48, 58)).margin_start(40).margin_end(40)
                .margin_top((height - l(48, 58)) / 2).margin_bottom(height - l(48, 58) - (height - l(48, 58)) / 2).build();
            b.add_css_class("fa-row");
            a11y::name(&b, &format!("{name}. {what}"));
            b.connect_clicked(|_| open_settings());
            body.append(&b);
        } else {
            let row = way_row(f, icon, name, what);
            row.set_margin_start(48);
            row.set_margin_end(40);
            row.set_height_request(height);
            body.append(&row);
        }
    }
    body.set_width_request(width);
    (body, action)
}

/// `height` is what there is between the title and the foot; `changed` is called after a try to join.
pub fn page(f: f64, width: i32, height: i32, screen: Screen, held: bool, changed: Rc<dyn Fn()>) -> Wifi {
    let (foot, next, not_now) = foot(f, if matches!(screen, Screen::Looking | Screen::Networks(_)) { NEXT } else { WHEN_ONLINE });
    let title = if matches!(screen, Screen::Looking | Screen::Networks(_)) { "Choose your Wi-Fi" } else { "Get online" };
    let (mut kind, mut action, mut page) = (screen.clone(), None, None);
    let go_on = GoOn::default();
    let body = match screen {
        Screen::Looking => looking(f, width),
        Screen::Networks(networks) => {
            kind = Screen::Networks(Vec::new());
            let (body, rows) = list(f, width, networks, &next, &not_now, go_on.clone(), changed);
            page = Some(rows);
            body
        }
        _ => {
            let (body, button) = get_online(f, width, &kind, held);
            action = button;
            body
        }
    };
    let scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .min_content_height(height)
        .max_content_height(height)
        .child(&body)
        .build();
    Wifi { scroll, foot, not_now, title, kind, action, go_on, page }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now(online: Online) -> Result<InUse, ()> {
        Ok(InUse { online, via: None })
    }

    fn one(name: &str, security: Security) -> Network {
        Network { ssid: name.into(), name: name.into(), signal: 60, security, in_use: false, saved: None }
    }

    fn some() -> Result<Option<Listing>, ()> {
        Ok(Some(Listing { networks: vec![one("Home-5G", Security::Psk)], ..Default::default() }))
    }

    #[test]
    fn each_state_of_the_computer_gets_its_own_page() {
        assert_eq!(start_of(&now(Online::Offline)), Some(Start::Offline));
        assert_eq!(start_of(&now(Online::SignIn)), Some(Start::SignIn));
        for online in [Online::Full, Online::Limited, Online::Unchecked] {
            assert_eq!(start_of(&now(online)), None);
        }
        // An answer that could not be had is not "offline".
        assert_eq!(start_of(&Err::<InUse, ()>(())), None);
        let on = |online, via| start_of(&Ok::<_, ()>(InUse { online, via: Some(via) }));
        for online in [Online::Limited, Online::Offline] {
            assert_eq!(on(online, Via::Wifi("Home-5G".into())), Some(Start::NoInternet("Home-5G".into())));
        }
        assert_eq!(on(Online::Limited, Via::Cable), None);
        assert_eq!(on(Online::Offline, Via::Other), Some(Start::Offline));
        for online in [Online::Full, Online::Unchecked] {
            assert_eq!(on(online, Via::Wifi("Home-5G".into())), None);
        }
        assert_eq!(screen_of(Err::<Option<Listing>, ()>(())), None);
        assert_eq!(screen_of(Ok::<_, ()>(None)), Some(Screen::NoCard));
        assert_eq!(screen_of(Ok::<_, ()>(Some(Listing { wifi_off: true, ..Default::default() }))), Some(Screen::Off));
        assert_eq!(screen_of(Ok::<_, ()>(Some(Listing::default()))), Some(Screen::NoneFound));
        assert!(matches!(screen_of(some()), Some(Screen::Networks(n)) if n.len() == 1));
        for portal in [false, true] {
            let used = Network { in_use: true, ..one("Home-5G", Security::Psk) };
            let listing = Listing { networks: vec![used], portal, ..Default::default() };
            assert!(matches!(screen_of(Ok::<_, ()>(Some(listing))), Some(Screen::Networks(n)) if n[0].in_use == portal));
        }
    }

    #[test]
    fn a_sign_in_page_is_not_online() {
        for joined in [false, true] {
            assert!(goes_on(&Online::Full, joined));
            assert!(!goes_on(&Online::SignIn, joined) && !goes_on(&Online::Limited, joined) && !goes_on(&Online::Offline, joined));
        }
        assert!(!goes_on(&Online::Unchecked, false) && goes_on(&Online::Unchecked, true));
    }

    #[test]
    fn a_join_without_internet_says_so() {
        for online in [Online::Limited, Online::Offline] {
            assert_eq!(joined_words(Some(&online)), "Connected, but no internet was found.");
        }
        for online in [Some(Online::Full), Some(Online::Unchecked), None] {
            assert_eq!(joined_words(online.as_ref()), "Connected.");
        }
    }

    #[test]
    fn a_network_is_let_look_up_sites_only_where_nizhod_would_undo_it() {
        let on = |online, via| InUse { online, via };
        let here = || Some(Via::Wifi("Home-5G".into()));
        for online in [Online::SignIn, Online::Limited, Online::Offline] {
            for dns in ["Encrypted", "ServerUnreachable", "Offline"] {
                assert!(may_let("Home-5G", &on(online.clone(), here()), Some(dns)), "{online:?} {dns}");
            }
            // Already off or paused, a VPN's DNS, not known, or nizhod gone.
            for dns in [Some("PausedForSignIn"), Some("ForcedPlaintext"), Some("VpnDns"), Some("Degraded"), Some("Error"), None] {
                assert!(!may_let("Home-5G", &on(online.clone(), here()), dns), "{online:?} {dns:?}");
            }
            // Another network, a cable or a VPN in use, or nothing.
            for via in [Some(Via::Wifi("Other".into())), Some(Via::Cable), Some(Via::Other), None] {
                assert!(!may_let("Home-5G", &on(online.clone(), via), Some("Encrypted")));
            }
        }
        for online in [Online::Full, Online::Unchecked] {
            assert!(!may_let("Home-5G", &on(online, here()), Some("Encrypted")));
        }
    }

    /// Needs a display: run it in a hidden session.
    #[test]
    #[ignore]
    fn only_a_joined_network_with_no_internet_offers_continue() {
        gtk4::init().unwrap();
        let listed = Screen::Networks(vec![one("Home-5G", Security::Psk)]);
        let page = page(1.0, 688, 400, listed, false, Rc::new(|| {}));
        assert_eq!(page.not_now.label().as_deref(), Some("Not now"));
        assert!(!page.joined_without_internet("Another", Rc::new(|| {})));
        assert!(page.go_on.borrow().is_none());
        assert_eq!(page.not_now.label().as_deref(), Some("Not now"));
        assert!(page.joined_without_internet("Home-5G", Rc::new(|| {})));
        assert_eq!(page.not_now.label().as_deref(), Some("Continue"));
        assert!(page.go_on.borrow().is_some());
        // The open row is as tall as it says, offer and all: no empty room under it.
        let rows = page.page.as_ref().unwrap();
        rows.rows[0].offer.set(true);
        rows.draw(0);
        let place = &rows.rows[0].place;
        assert_eq!(place.measure(Orientation::Vertical, -1).1, place.size_request().1);
        // A sign-in page shows up after all: that screen's button is "Not now".
        page.heard(&InUse { online: Online::SignIn, via: Some(Via::Wifi("Home-5G".into())) });
        assert_eq!(page.not_now.label().as_deref(), Some("Not now"));
        assert!(page.go_on.borrow().is_none());
    }

    /// What is typed goes to NetworkManager over the bus and nowhere else.
    #[test]
    fn a_password_never_reaches_a_command_line_or_a_log() {
        let code = include_str!("network.rs").split("#[cfg(test)]").next().unwrap();
        assert_eq!(code.matches("Command::new").count(), 1);
        assert!(code.contains("Command::new(SETTINGS).args(SETTINGS_PAGE).spawn()"));
        // The only address handed to the browser is NetworkManager's own sign-in page.
        assert_eq!(code.matches("launch_default_for_uri").count(), 1);
        for way_out in ["print!", "println!", "eprint!", "g_message", "g_warning", "g_debug", "log::", "tracing::", "dbg!", "env::set_var"] {
            assert!(!code.contains(way_out), "{way_out}");
        }
    }

    /// A scan takes seconds and a join longer: nothing that asks NetworkManager may run on the
    /// window's thread.
    #[test]
    fn the_window_never_waits_for_networkmanager() {
        let code = include_str!("network.rs").split("#[cfg(test)]").next().unwrap();
        let window = include_str!("main.rs");
        assert!(code.contains("let work = gio::spawn_blocking(move || {\n            let nm = Nm::system();"));
        // in_use, look, turn_on, sign_in_page, check, settled, found, can_let, let_look_up, and the worker that joins.
        assert_eq!(code.matches("Nm::system()").count(), 10);
        for (source, call) in [
            (window, "network::in_use"), (window, "network::look"), (window, "network::turn_on"),
            (code, "gio::spawn_blocking(sign_in_page)"), (code, "gio::spawn_blocking(check)"),
            (code, "gio::spawn_blocking(settled)"), (code, "gio::spawn_blocking(found)"),
            (code, "gio::spawn_blocking(move || can_let(&name))"), (code, "gio::spawn_blocking(move || let_look_up(&name))"),
        ] {
            let all = source.matches(call).count();
            let beside = if call.starts_with("gio::") { all } else {
                ["", "move || "].iter().map(|before| source.matches(&format!("spawn_blocking({before}{call}")).count()).sum()
            };
            assert!(all > 0 && all == beside, "{call}: {beside} of {all} on a worker");
        }
        assert_eq!(code.matches("sign_in_page").count() - code.matches(".sign_in_page()").count(), 2);
        assert_eq!(code.matches("check()").count(), 1, "called only by its own definition");
    }

    #[test]
    fn every_sign_these_pages_name_is_shipped() {
        let icons = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../nizho-settings/icons/hicolor/scalable/actions");
        let mut named = 0;
        for source in [include_str!("network.rs"), include_str!("main.rs")] {
            for part in source.split("\"nizho-").skip(1) {
                let name = part.split('"').next().unwrap();
                if let Some(sign) = name.strip_suffix("-symbolic") {
                    assert!(icons.join(format!("nizho-{sign}-symbolic.svg")).is_file(), "{sign}");
                    named += 1;
                }
            }
        }
        assert!(named > 15, "{named}");
    }

    #[test]
    fn each_kind_of_network_is_joined_its_own_way() {
        assert_eq!(way(Security::Psk, false), Way::Password);
        assert_eq!(way(Security::Sae, false), Way::Password);
        assert_eq!(way(Security::Wep, false), Way::Password);
        assert_eq!(way(Security::Open, false), Way::Open);
        assert_eq!(way(Security::Owe, false), Way::Open);
        assert_eq!(way(Security::Enterprise, false), Way::Elsewhere);
        assert_eq!(way(Security::Psk, true), Way::Saved);
        assert_eq!([signal_icon(90), signal_icon(40), signal_icon(10)], ["nizho-wifi-high-symbolic", "nizho-wifi-medium-symbolic", "nizho-wifi-low-symbolic"]);
    }
}
