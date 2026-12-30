//! Settings, Privacy: the overview, each of the six settings, the activity log
//! and the way to App permissions. What a state means and its words are the
//! dashboard's (nizho_dashboard); a state that could not be checked is said as
//! such and is never drawn as in place.

use crate::activity;
use crate::columns::Place;
use crate::parts::{self, Item, Kind as Button};
use crate::permissions::{self, Permissions};
use crate::split::{Group, Split};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Orientation};
use nizho_dashboard::activity::LogEvent;
use nizho_dashboard::checks::{checked_rows, checked_text, home_port_words, home_row, ipv6_choices, ipv6_missing, missing_choice, now_secs, open_ports, own_name, setting_rows, shut_ports, summary_title, Row};
use nizho_dashboard::dbus::{ask, Ask};
use nizho_dashboard::dns::{self, dns_box_button, dns_box_note, dns_changed_on, dns_changed_words, dns_choice, dns_does, dns_own_lines, dns_server_words, dns_silent_words, dns_vpn_lines, dns_vpn_words, DnsMode, Net, Nets};
use nizho_dashboard::state::{DashboardState, StateUpdate};
use nizho_shell_common::send_port::rejects;
use nizho_shell_common::{BrowserSandbox, DnsStatus};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::Arc;

/// (key, name, what it does (DNS: `dns_does`), the log's category, icon). The order of `setting_rows`.
pub(crate) const SETTINGS: [(&str, &str, &str, &str, &str); 6] = [
    ("dns", "Encrypted DNS", "", "dns", "globe-hemisphere-west"),
    ("mac", "Private network address", nizho_shell_common::PRIVATE_ADDRESS_WORDS, "mac", "wifi-high"),
    ("hostname", "Computer name", nizho_shell_common::COMPUTER_NAME_WORDS, "hostname", "laptop"),
    ("ipv6", "Temporary IPv6 addresses", "Uses temporary IPv6 addresses that change over time.", "ipv6", "clock-counter-clockwise"),
    ("sandbox", "Sandboxed browser", "Opens Firefox in a sandbox. Of your files it sees only Downloads, its own folder, and files you have picked in the file dialog.", "sandbox", "browser"),
    ("firewall", "Firewall", nizho_shell_common::FIREWALL_WORDS, "firewall", "wall"),
];

/// Everything the page asks of the computer. A preview gives its own.
pub trait Backend: Send + Sync {
    /// Sends the service's answers until the receiver is dropped.
    fn watch(&self, to: mpsc::Sender<StateUpdate>);
    fn reapply(&self, to: mpsc::Sender<StateUpdate>);
    /// The networks in use and the DNS server's name.
    fn networks(&self) -> Nets;
    fn choose_dns(&self, mode: DnsMode, net: &Net) -> Result<(), String>;
    /// Gives the computer its default name again. Blocks while the password is asked for.
    fn use_default_name(&self) -> Result<(), String>;
    /// Makes a missing choice again: the computer's name, or this network's `had`.
    fn choose_again(&self, had: &str, net: Option<&Net>) -> Result<(), String>;
    /// Does not ask about this setting's missing choice again.
    fn forget_choice(&self, id: &str, dev: &str) -> Result<(), String>;
    /// Temporary IPv6 addresses on this network again.
    fn use_temporary_addresses(&self, net: &Net) -> Result<(), String>;
    /// Closes the ports of Phone linking and Remote login away from home.
    fn close_ports(&self) -> Result<(), String>;
    /// Opens the ports of Phone linking and Remote login on home networks again, where their switch is on.
    fn open_ports(&self) -> Result<(), String>;
    /// Leaves these open ports open without asking again.
    fn keep_open(&self, ports: &[String]) -> Result<(), String>;
    fn events(&self) -> Result<Vec<LogEvent>, String>;
    /// (name, value) read from the computer for one setting's page. Blocks.
    fn values(&self, key: &str) -> Vec<(String, String)>;
    /// Where the App permissions page reads and writes.
    fn apps(&self) -> Arc<dyn permissions::Backend>;
}

pub struct System;

impl Backend for System {
    fn watch(&self, to: mpsc::Sender<StateUpdate>) {
        nizho_dashboard::dbus::start_worker(to);
    }
    fn reapply(&self, to: mpsc::Sender<StateUpdate>) {
        nizho_dashboard::dbus::call_enforce_all(to);
    }
    fn networks(&self) -> Nets {
        Nets::read()
    }
    fn choose_dns(&self, mode: DnsMode, net: &Net) -> Result<(), String> {
        match mode {
            DnsMode::Allow => dns::set_dns_exception(net, true),
            DnsMode::Restore => dns::set_dns_exception(net, false),
            DnsMode::Resume => dns::resume_encrypted_dns(net),
        }
    }
    fn use_default_name(&self) -> Result<(), String> {
        ask(Ask::DefaultName)
    }
    fn choose_again(&self, had: &str, net: Option<&Net>) -> Result<(), String> {
        net.map_or_else(|| ask(Ask::NameAgain), |net| dns::choose_again(had, net))
    }
    fn forget_choice(&self, id: &str, dev: &str) -> Result<(), String> {
        ask(Ask::Forget(id, dev))
    }
    fn use_temporary_addresses(&self, net: &Net) -> Result<(), String> {
        dns::use_temporary_addresses(net)
    }
    fn close_ports(&self) -> Result<(), String> {
        ask(Ask::ClosePorts)
    }
    fn open_ports(&self) -> Result<(), String> {
        ask(Ask::OpenPorts)
    }
    fn keep_open(&self, ports: &[String]) -> Result<(), String> {
        ask(Ask::KeepOpen(ports))
    }
    fn events(&self) -> Result<Vec<LogEvent>, String> {
        activity::read_log()
    }
    fn values(&self, key: &str) -> Vec<(String, String)> {
        match key {
            "dns" => {
                let server = dns::dns_server_label();
                let server = if server == "the DNS server" { "Not read".into() } else { server };
                let mut out = vec![
                    pair("Server Nizho sets", server),
                    pair("Protocol Nizho sets", "DNS over TLS".into()),
                    pair("Connection in use", dns::active_connection().unwrap_or_else(|| "None".into())),
                ];
                if let Some(names) = nizho_wifi::nm::Nm::system().unencrypted_dns() {
                    out.push(pair("Networks allowed to use unencrypted DNS", if names.is_empty() { "None".into() } else { names.join(", ") }));
                }
                out
            }
            "mac" => match active_devices() {
                Ok(devices) if devices.is_empty() => vec![pair("Address in use", "No Wi-Fi or cable connection".into())],
                Ok(devices) => devices.into_iter().flat_map(|d| [
                    pair(&format!("{}, address in use", d.kind), d.address),
                    pair(&format!("{}, the card's own", d.kind), d.permanent),
                ]).collect(),
                Err(_) => vec![pair("Address in use", "Not read".into())],
            },
            "hostname" => {
                let saved = std::fs::read_to_string("/etc/hostname").ok()
                    .and_then(|t| t.lines().next().map(|l| l.trim().to_string()))
                    .filter(|l| !l.is_empty());
                vec![pair("Saved name", saved.unwrap_or_else(|| "Not read".into())), pair("Name in use", glib::host_name().to_string())]
            }
            "ipv6" => {
                let read = |name: &str| {
                    let value = std::fs::read_to_string(format!("/proc/sys/net/ipv6/conf/{name}/use_tempaddr")).ok();
                    match value.as_deref().map(str::trim) {
                        Some("2") => "Temporary address preferred",
                        Some("1") => "Temporary address made, not preferred",
                        Some(_) => "Off",
                        None => "Not read",
                    }
                    .to_string()
                };
                let mut out = vec![pair("Default for new connections", read("default"))];
                let addresses = std::fs::read_to_string("/proc/net/if_inet6").ok();
                for device in active_devices().unwrap_or_default() {
                    out.push(pair(&format!("{} ({})", device.kind, device.interface), address_words(addresses.as_deref(), &device.interface).into()));
                }
                out
            }
            _ => Vec::new(),
        }
    }
    fn apps(&self) -> Arc<dyn permissions::Backend> {
        Arc::new(permissions::Flatpak)
    }
}

/// What /proc/net/if_inet6 says of a card. A value set in the kernel is not an address: a network's
/// own setting can leave the card without a temporary one. The link address (scope 20), which a card
/// makes for itself on any network, does not count.
fn address_words(table: Option<&str>, card: &str) -> &'static str {
    let Some(table) = table else { return "Not read" };
    // address, card number, prefix, scope, flags (hexadecimal; 1 is IFA_F_TEMPORARY), card
    let flags: Vec<u32> = table.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|f| f.len() == 6 && f[5] == card && f[3] != "20")
        .filter_map(|f| u32::from_str_radix(f[4], 16).ok())
        .collect();
    match flags.iter().any(|f| f & 1 != 0) {
        true => "Temporary address present",
        false if flags.is_empty() => "No IPv6 address from this network",
        false => "No temporary address",
    }
}

struct ActiveDevice {
    kind: &'static str,
    interface: String,
    address: String,
    permanent: String,
}

/// The connected Wi-Fi and cable devices, as NetworkManager reports them (the same
/// properties nizhod compares). Blocks.
fn active_devices() -> Result<Vec<ActiveDevice>, glib::Error> {
    use gtk4::gio;
    const NAME: &str = "org.freedesktop.NetworkManager";
    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)?;
    let proxy = |path: &str, interface: &str| {
        gio::DBusProxy::new_sync(&bus, gio::DBusProxyFlags::DO_NOT_AUTO_START, None, Some(NAME), path, interface, gio::Cancellable::NONE)
    };
    let manager = proxy("/org/freedesktop/NetworkManager", NAME)?;
    let reply = manager.call_sync("GetDevices", None, gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE)?;
    let paths = reply.child_value(0);
    let mut out = Vec::new();
    for i in 0..paths.n_children() {
        let path = paths.child_value(i);
        let Some(path) = path.str() else { continue };
        let device = proxy(path, "org.freedesktop.NetworkManager.Device")?;
        let number = |name: &str| device.cached_property(name).and_then(|v| v.get::<u32>());
        let text = |of: &gio::DBusProxy, name: &str| of.cached_property(name).and_then(|v| v.get::<String>()).unwrap_or_else(|| "Not read".into());
        let (kind, subtype) = match number("DeviceType") {
            Some(1) => ("Cable", "org.freedesktop.NetworkManager.Device.Wired"),
            Some(2) => ("Wi-Fi", "org.freedesktop.NetworkManager.Device.Wireless"),
            _ => continue,
        };
        // 100 is "activated".
        if number("State") != Some(100) {
            continue;
        }
        let hardware = proxy(path, subtype)?;
        out.push(ActiveDevice { kind, interface: text(&device, "Interface"), address: text(&device, "HwAddress"), permanent: text(&hardware, "PermHwAddress") });
    }
    Ok(out)
}

fn pair(name: &str, value: String) -> (String, String) {
    (name.to_string(), value)
}

/// What each setting's check does not reach. In the order of `SETTINGS`.
const NOT_COVERED: [&[&str]; 6] = [
    &[FIREFOX_DNS, "An app that looks names up by itself is not covered by this setting.",
      "A VPN that brings its own DNS server answers the lookups itself.",
      "The server that answers still sees the names it is asked for.",
      "A DNS server set for one network is used only while that network carries the traffic and its automatic DNS is off. It then also gets the names used over a second network."],
    &["A network you set to use the real address, on the Wi-Fi page, sees the card's own.",
      "A network can tell devices apart in other ways than the address.",
      "A connection that is already open keeps its address until it connects again."],
    &["Phone linking, while it is on, announces this computer's name on the network.",
      "A network can be set to get this name in address requests. This check does not watch that.",
      "The check reads the saved name. It does not watch what each app sends."],
    &["This is about IPv6 only. The network chooses this computer's IPv4 address.",
      "The first part of an IPv6 address comes from the network and shows which network this is."],
    &["The check reads the installed files. It does not start a browser to test the sandbox.",
      "Other browsers and other apps are not covered.",
      "Sound, including recording, passes through to the browser."],
    &["Connections this computer starts are allowed.",
      "A network this computer shares, such as a hotspot, has its own rules."],
];

const FIREFOX_DNS: &str = "Firefox can ask a DNS provider of its own first, if you turn that on in Firefox. This page does not show that.";

/// The same for DNS while a server of the person's own, or a VPN's, is the one that is asked.
const NOT_COVERED_OWN: [&str; 3] = [
    FIREFOX_DNS,
    "While you use your own DNS server, a network's sign-in page may not open.",
    "An app that looks names up by itself is not covered by this setting.",
];
const NOT_COVERED_VPN: [&str; 3] = [
    FIREFOX_DNS,
    "An app that looks names up by itself is not covered by this setting.",
    "The server that answers still sees the names it is asked for.",
];

const NOT_FLATPAK: [&str; 2] = [
    "Only Flatpak apps are listed. Programs that came with the system are not limited this way.",
    "An app can get more than this when you allow it in a system window, such as the file dialog.",
];

/// What all six settings together do not do.
const NOT_ALL: [&str; 2] = [
    "Each setting's page says what that setting leaves out.",
    "These settings do not hide what you do from the sites and services you use.",
];

/// What each setting's check looks at (nizhod's enforcers). In the order of `SETTINGS`.
const HOW_CHECKED: [&str; 6] = [
    "The privacy service reads what the system's name service is set to. It does not watch what each app sends. Where a network's own server is the only one asked, it also looks up example.org there at each check. The network can see that.",
    "The privacy service reads Nizho's network settings file and compares the address each connected card uses with the card's own.",
    "The privacy service compares the saved computer name with Nizho's default, or with the one chosen in setup.",
    "The privacy service reads the system's setting for every network card that uses IPv6. Where a card has no temporary address, it also reads that network's own setting.",
    "The privacy service looks for the sandbox options in the file that starts Firefox, and checks that the sandbox program runs.",
    "The privacy service asks the firewall which rules are in use and which are saved. It does not try to connect from outside.",
];

/// What happens when the setting is not as it should be. In the order of `SETTINGS`.
const IF_NOT: [(&str, &str); 6] = [
    ("If a network blocks it", "This page then offers to allow unencrypted DNS on that network only. That network can then see which sites you look up and can change the answers."),
    ("If it changes", "The privacy service puts Nizho's setting back. A network that is already connected gets a made-up address when it connects again."),
    ("If it changes", "Nizho keeps the new name and records it here. It sets a name only when none is saved, or the saved one cannot be used."),
    ("If it changes", "The privacy service sets the system's value again, tells you once and records it here. Where a network's own settings, or a file of an administrator, turn temporary addresses off, they stay off."),
    ("If it changes", "The sandbox comes with the system's files. The privacy service says here that something is wrong, but cannot repair it."),
    ("If it changes", "The privacy service starts the firewall again if it was stopped, sets its default zone back, and tells you. It closes the ports for Phone linking and Remote login while their switches are off, if they are opened as a service or by number. If one is closed on home networks while its switch is on, it stays closed, and this page can open it. Another port you open stays open, and this page asks if you want to keep it."),
];

/// Pages that belong to a setting: (icon, what is there, the page's name, its address).
type Related = &'static [(&'static str, &'static str, &'static str, &'static str)];
const NETWORKS: (&str, &str, &str, &str) = ("wifi-high", "Networks and home networks", "Wi-Fi", "Wi-Fi");
const APPS: (&str, &str, &str, &str) = ("app-window", "What each app can reach", "App permissions", "Privacy/permissions");
const RELATED: [Related; 6] = [
    &[NETWORKS, APPS],
    &[("wifi-high", "Use the real address on a network", "Wi-Fi", "Wi-Fi")],
    &[("gear-six", "This computer", "General", "General")],
    &[NETWORKS],
    &[APPS],
    &[NETWORKS, ("device-mobile", "Phone linking", "Devices", "Devices/phone"), ("code", "Remote login", "Advanced", "Advanced")],
];

/// What is recorded in the log.
const RECORDED: [&str; 5] = [
    "The privacy service starting",
    "A setting that could not be confirmed",
    "A setting confirmed again",
    "Unencrypted DNS allowed on a connection",
    "Encrypted DNS paused for a sign-in page",
];

/// The lines of `RECORDED` that can be about one setting.
fn recorded(category: &str) -> &'static [&'static str] {
    if category == "dns" { &RECORDED[1..] } else { &RECORDED[1..3] }
}

/// The log holds more than the list, so the list says so first.
fn what_is_recorded(lines: &[&str]) -> Vec<String> {
    std::iter::once("Among other things:").chain(lines.iter().copied()).map(str::to_owned).collect()
}

// ── what is shown, worked out without any widget ────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub title: String,
    pub sub: Option<String>,
    pub end: String,
}

impl Line {
    pub fn new(title: &str, end: &str) -> Line {
        Line { title: title.into(), sub: None, end: end.into() }
    }
    pub fn with_sub(mut self, sub: &str) -> Line {
        self.sub = Some(sub.into());
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Reapply,
    ShowActivity,
    Dns,
    /// The computer's default name again.
    Name,
    /// Temporary IPv6 addresses on a network again.
    Ipv6,
    /// A choice that is missing after going back a version: make it again, or not.
    Again,
    Forget,
    /// The open ports of the firewall page.
    ClosePorts,
    OpenPorts,
    KeepOpen,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Text(String),
    Warning(String),
    Small(String),
    /// (what it does, its words, the one main button).
    Buttons(Vec<(Action, String, bool)>),
    Section(String, Vec<Line>),
    /// A heading over lines that are sentences.
    Sentences(String, Vec<String>),
    /// A heading over lines that open in place: (the page they belong to, each line's title and what it shows).
    Folds(String, &'static str, Vec<(String, Vec<String>)>),
    /// Lines that open another page: (icon, what is there, what is at the end, its address).
    Links(String, Vec<(&'static str, String, String, String)>),
    /// The list of apps and what each may use (its own widget).
    Apps,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub icon: &'static str,
    pub title: String,
    pub sub: String,
    pub warn: bool,
}

pub struct Model {
    pub list: [Vec<Item>; 3],
    pub head: Head,
    pub body: Vec<Block>,
    /// What stands beside it, or after it in a narrower window.
    pub side: Vec<(Block, Place)>,
}

/// What the page knows. `state` is None until the service's first answer.
#[derive(Default)]
pub struct Known {
    pub state: Option<DashboardState>,
    pub events: Option<Result<Vec<LogEvent>, String>>,
    /// The open setting's key and what was read for it.
    pub values: Option<(String, Vec<(String, String)>)>,
    /// The networks in use, read when the DNS page has something to say about one.
    pub networks: Option<Nets>,
    pub busy: bool,
    /// How the last button went.
    pub said: Option<String>,
}

/// The DNS choice on offer and the network it would change.
fn dns_offer(known: &Known) -> Option<(DnsMode, &Net)> {
    let state = known.state.as_ref().filter(|s| s.available)?;
    let mode = dns_choice(state)?;
    Some((mode, known.networks.as_ref()?.for_choice(state, mode)?))
}

/// The question about a choice that is missing after going back a version: the words, what it was and
/// its network, None for the computer's name. Only from a check that can be relied on.
fn question(known: &Known, category: &str, now: u64) -> Option<(dns::Again, String, Option<Net>)> {
    let state = known.state.as_ref().filter(|s| s.check_is_fresh_at(now))?;
    let (had, dev) = missing_choice(state, category)?;
    if category == "hostname" {
        let name = state.settings.iter().find(|e| e.get("id").is_some_and(|v| v == "hostname"))?.get("in_use")?;
        let words = dns::Again {
            question: format!("The name \u{201c}{had}\u{201d} that this computer had before is not set now. Do you want it again?"),
            yes: format!("Use \u{201c}{had}\u{201d} again"), no: format!("Keep \u{201c}{name}\u{201d}"),
        };
        return Some((words, had.into(), None));
    }
    let nets = known.networks.as_ref()?;
    let net = nets.list.iter().find(|n| n.dev == dev)?;
    Some((dns::again_words(had, net, &nets.server)?, had.into(), Some(net.clone())))
}

/// The network temporary IPv6 addresses can be turned on for again, when they are off on one.
fn ipv6_offer(known: &Known) -> Option<&Net> {
    let nets = known.networks.as_ref()?;
    ipv6_choices(known.state.as_ref().filter(|s| s.available)?).iter().filter(|e| !e.contains_key("file")).find_map(|e| nets.list.iter().find(|n| Some(&n.dev) == e.get("dev")))
}

fn needs_attention(row: Row) -> bool {
    matches!(row, Row::Attention | Row::Paused | Row::Blocked)
}

fn rows(known: &Known, now: u64) -> [Row; 6] {
    match &known.state {
        Some(state) => setting_rows(state, now),
        None => [Row::Checking; 6],
    }
}

/// Whether a setting needs attention.
#[cfg(test)]
pub fn attention(known: &Known, now: u64) -> bool {
    rows(known, now).iter().any(|r| needs_attention(*r))
}

fn list(known: &Known, rows: [Row; 6]) -> [Vec<Item>; 3] {
    let mut overview = Item::new("overview", "shield-check", "All settings");
    if rows.iter().any(|r| needs_attention(*r)) {
        let in_place = rows.iter().filter(|r| **r == Row::Configured).count();
        overview.end = Some(format!("{in_place} of 6"));
    }
    let settings = SETTINGS.iter().zip(rows).map(|((key, name, _, _, icon), row)| {
        let mut item = Item::new(key, icon, name);
        match row {
            Row::Configured => item.mark = Some(("check", "in place")),
            // The words are said by the line under the name.
            Row::Changed => {
                item.mark = Some(("ring", ""));
                item.sub = Some(changed_words(known, key).into());
            }
            Row::Missing => {
                item.mark = Some(("ring", ""));
                item.sub = Some(row.words().into());
            }
            r if needs_attention(r) => item.mark = Some(("warning-circle", "needs attention")),
            // Under the name, so that neither is cut short.
            r => item.sub = Some(r.words().into()),
        }
        item
    }).collect();
    let more = vec![
        Item::new("activity", "clock-counter-clockwise", "Activity"),
        Item::new("permissions", "app-window", "App permissions"),
    ];
    [vec![overview], settings, more]
}

/// The line under the name of a setting the person changed.
pub(crate) fn changed_words(known: &Known, key: &str) -> &'static str {
    known.state.as_ref().filter(|_| key == "dns").map_or(Row::Changed.words(), dns_changed_words)
}

/// The short line under a name, and the longer sentence when the check cannot be relied on.
fn checked(known: &Known, now: u64) -> (String, Option<String>) {
    let Some(state) = &known.state else { return ("Asking the privacy service.".into(), None) };
    let text = checked_text(state, now);
    if state.check_is_fresh_at(now) {
        (text, None)
    } else {
        ("Not confirmed.".into(), Some(text))
    }
}

/// The latest events: of one setting, or (`None`) of any, with the setting's name.
fn recent(known: &Known, now: u64, category: Option<&str>, most: usize) -> Vec<Line> {
    recent_where(known, now, category.is_none(), |c| category.is_none_or(|want| c == want), most)
}

fn recent_where(known: &Known, now: u64, named: bool, wanted: impl Fn(&str) -> bool, most: usize) -> Vec<Line> {
    let Some(Ok(events)) = &known.events else { return Vec::new() };
    let today = glib::DateTime::from_unix_local(now as i64).ok();
    events.iter().rev()
        .filter(|e| wanted(&e.cat))
        .filter_map(|e| {
            let at = glib::DateTime::from_unix_local(e.ts as i64).ok()?;
            let when = format!("{}, {}", activity::day_name(&at, today.as_ref()?), activity::time_of(e.ts));
            Some(if named {
                Line::new(&nizho_dashboard::activity::category_label(&e.cat), &when).with_sub(&e.msg)
            } else {
                // One setting's history: what happened, and when.
                Line::new(&e.msg, &when)
            })
        })
        .take(most)
        .collect()
}

/// The overview's "In use now": the values the three settings about this network
/// and this computer read, without the second address of a card.
fn overview_values(backend: &dyn Backend) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = backend.values("dns").into_iter().filter(|v| v.0 != "Protocol Nizho sets").collect();
    out.extend(backend.values("mac").into_iter().filter(|v| !v.0.ends_with("the card's own")));
    out.extend(backend.values("hostname").into_iter().filter(|v| v.0 == "Saved name").map(|v| pair("Saved computer name", v.1)));
    out
}

fn reapply(main: bool) -> (Action, String, bool) {
    (Action::Reapply, "Re-apply settings".into(), main)
}

/// Shown for the firewall instead of the words the other settings share: Re-apply cannot be relied on here.
const FIREWALL_NOTE: &str = "Nizho could not confirm the firewall's rules. One reason can be a port opened with another program. Nizho can leave such a port open, and Re-apply settings may not close it.";

/// "Port 22 (TCP)", "Ports 1714 to 1764 (TCP and UDP)", from "22/tcp" or "1714-1764/tcp 1714-1764/udp".
fn port_words(ports: &str) -> String {
    let mut all: Vec<(String, Vec<String>)> = Vec::new();
    for (range, kind) in ports.split_whitespace().filter_map(|p| p.split_once('/')) {
        let (range, kind) = (range.replace('-', " to "), kind.to_uppercase());
        match all.iter_mut().find(|p| p.0 == range) {
            Some((_, kinds)) => if !kinds.contains(&kind) { kinds.push(kind) },
            None => all.push((range, vec![kind])),
        }
    }
    let many = all.len() > 1 || all.first().is_some_and(|p| p.0.contains(' '));
    let words: Vec<String> = all.iter().map(|(range, kinds)| format!("{range} ({})", kinds.join(" and "))).collect();
    format!("{} {}", if many { "Ports" } else { "Port" }, words.join(", "))
}

fn of<'a>(e: &'a HashMap<String, String>, key: &str) -> &'a str { e.get(key).map(String::as_str).unwrap_or_default() }

/// The other open ports, the ones the person kept or the ones they did not.
fn other_ports(state: &DashboardState, kept: bool) -> Vec<&HashMap<String, String>> {
    open_ports(state).into_iter().filter(|e| !e.contains_key("for") && (of(e, "chosen") == "yes") == kept).collect()
}

/// The ports the page asks about now, as nizhod names them, and whether they stay after a restart. The ones
/// that close with the restart come first: the answer is another one.
/// Last come the ones that are saved and not open before the restart.
fn asked_about(state: &DashboardState) -> (Vec<String>, bool) {
    let ports = other_ports(state, false);
    let saved = !ports.iter().any(|e| of(e, "saved") != "yes");
    let open = ports.iter().any(|e| (of(e, "saved") == "yes") == saved && !waits(e));
    (ports.iter().filter(|e| (of(e, "saved") == "yes") == saved && waits(e) != open).map(|e| of(e, "port").to_string()).collect(), saved)
}

/// Saved, and not open before the restart.
fn waits(e: &HashMap<String, String>) -> bool { of(e, "in_use") == "closed" }

/// ("Port 8080 (TCP)", "is", "it"), and who can try to connect.
fn ports_said(ports: &[&HashMap<String, String>]) -> (String, &'static str, &'static str, String) {
    let names = port_words(&ports.iter().map(|e| of(e, "ports")).collect::<Vec<_>>().join(" "));
    let (is, it) = if names.starts_with("Ports") { ("are", "them") } else { ("is", "it") };
    let all = |zones: &str| ports.iter().all(|e| of(e, "zones") == zones);
    let on = if all("away") { "On networks you have not marked as home" } else if all("home") { "On networks you marked as home" } else { "On the networks you use" };
    let then = if ports.iter().all(|e| waits(e)) { "then " } else { "" };
    let who = format!("{on}, other computers can {then}try to connect to {it}. Nizho can't tell which app uses {it}.");
    (names, is, it, who)
}

/// A range can reach the port of Remote login or Phone linking while that switch is off. nizhod leaves it open
/// and names the switch ("Remote login=22/tcp"); the page says so before anything is kept. The same on networks
/// not marked as home while the switch is on, which is for home networks ("Remote login@22/tcp").
fn ports_reach(ports: &[&HashMap<String, String>]) -> Vec<String> {
    [('=', "off in Settings."), ('@', "on for home networks only.")].into_iter().filter_map(|(how, end)| {
        let mut switches: Vec<(&str, bool)> = Vec::new();
        for (switch, port) in ports.iter().flat_map(|e| of(e, "covers").split(", ")).filter_map(|c| c.split_once(how)) {
            if !switches.iter().any(|s| s.0 == switch) { switches.push((switch, port.contains('-'))); }
        }
        let named: Vec<String> = switches.iter().map(|(switch, range)| format!("{} for {switch}", if *range { "ports" } else { "the port" })).collect();
        if named.is_empty() { return None; }
        Some(if how == '=' { format!("This includes {}, which {} {end}", named.join(" and "), if named.len() > 1 { "are" } else { "is" }) }
            else { format!("This includes {}, which Settings opens on home networks only.", named.join(" and ")) })
    }).collect()
}

/// The lines about one of the other open ports.
fn port_lines(e: &HashMap<String, String>) -> Vec<Line> {
    vec![
        Line::new("Open on", match of(e, "zones") { "away" => "Networks not marked as home", "home" => "Networks marked as home", _ => "Every network" }),
        Line::new("Open for", if waits(e) { "From the next restart" } else if of(e, "saved") == "yes" { "Until it is closed, also after a restart" } else { "Until the next restart" }),
        Line::new("Where it was set", if of(e, "chosen") == "yes" { "Outside Nizho Settings, then kept here" } else { "Outside Nizho Settings" }),
    ]
}

/// What is open away from home, one part for each switch: (its sentence, its heading, its lines).
fn port_parts(state: &DashboardState) -> Vec<(String, String, Vec<Line>)> {
    let open: Vec<_> = open_ports(state).into_iter().filter(|e| e.contains_key("for")).collect();
    let get = |e: &HashMap<String, String>, key: &str| of(e, key).to_string();
    let mut switches: Vec<String> = open.iter().map(|e| get(e, "for")).collect();
    switches.dedup();
    switches.into_iter().map(|switch| {
        let its: Vec<_> = open.iter().filter(|e| get(e, "for") == switch).collect();
        let ports = port_words(&its.iter().map(|e| get(e, "ports")).collect::<Vec<_>>().join(" "));
        let (verb, them, on) = (if ports.starts_with("Ports") { "are" } else { "is" }, if ports.starts_with("Ports") { "them" } else { "it" }, its.iter().any(|e| get(e, "in_use") == "open"));
        let saved = its.iter().any(|e| get(e, "saved") == "yes");
        let sentence = if on {
            format!("{ports} {verb} open on networks you have not marked as home, so other computers there can try to connect. The switch for {switch} opens {them} on home networks only.")
        } else {
            format!("{ports} {verb} set to open after a restart on networks you have not marked as home. The switch for {switch} opens {them} on home networks only.")
        };
        let time = if !on { "From the next restart" } else if saved { "Until it is closed, also after a restart" } else { "Until the next restart" };
        (sentence, ports, vec![Line::new("Open on", "Networks not marked as home"), Line::new("Open for", time), Line::new(&format!("{switch} opens {them} on"), "Home networks only")])
    }).collect()
}

/// What somebody closed at home, one part for each switch that is on: (its sentence, its heading, its lines,
/// whether it is closed now).
fn shut_parts(state: &DashboardState) -> Vec<(String, String, Vec<Line>, bool)> {
    shut_ports(state).into_iter().map(|e| {
        let (switch, ports, shut) = (of(e, "for"), port_words(of(e, "ports")), waits(e));
        let (is, it) = if ports.starts_with("Ports") { ("are", "them") } else { ("is", "it") };
        let sentence = if shut {
            format!("{ports} {is} closed on networks you marked as home, although {switch} is on. Other devices there can't connect to {it}. Nizho leaves {it} closed. To use {switch} there, open {it} here.")
        } else {
            format!("{ports} {is} set to close on networks you marked as home after the next restart, although {switch} is on. Nizho does not change that. To use {switch} there after the restart, keep {it} open here.")
        };
        let time = if !shut { "From the next restart" } else if of(e, "saved") == "yes" { "Until the next restart" } else { "Until opened again, also after a restart" };
        (sentence, ports, vec![Line::new("Closed on", "Networks marked as home"), Line::new("Closed for", time), Line::new(switch, "On")], shut)
    }).collect()
}

const PASSWORD: &str = "Asks for an administrator password.";

pub fn model(known: &Known, open: &str, now: u64) -> Model {
    let rows = rows(known, now);
    let (sub, unsure) = checked(known, now);
    let (mut body, mut side) = (Vec::new(), Vec::new());
    if let Some(said) = &known.said {
        body.push(Block::Text(said.clone()));
    }
    let setting = SETTINGS.iter().position(|s| s.0 == open);
    let head = if let Some(i) = setting {
        let (_, name, does, category, icon) = SETTINGS[i];
        // How it is now; that a choice is missing is asked about above it.
        let row = known.state.as_ref().map_or(rows[i], |s| checked_rows(s, now)[i]);
        let bad = needs_attention(row);
        body.extend(unsure.map(Block::Warning));
        if let Some((words, ..)) = question(known, category, now) {
            body.push(Block::Text(words.question));
            body.push(Block::Buttons(vec![(Action::Again, words.yes, true), (Action::Forget, words.no, false)]));
            if category == "hostname" { body.push(Block::Small(PASSWORD.into())); }
        }
        // Which server is asked: only from a reading that can be relied on.
        let fresh = known.state.as_ref().filter(|s| category == "dns" && s.check_is_fresh_at(now));
        let nets = known.networks.clone().unwrap_or_default();
        // A server of the person's own, or a VPN's, is asked: the page is about that one.
        let own = fresh.map(|s| dns_own_lines(s, &nets)).filter(|l| !l.is_empty());
        let vpn = fresh.zip(known.networks.as_ref()).and_then(|(s, nets)| Some((dns_vpn_words(s, nets)?, dns_vpn_lines(s, nets))));
        let elsewhere_asked = own.is_some() || vpn.is_some();
        // These three have a sentence of their own below.
        let told = category == "dns" && matches!(row, Row::Vpn | Row::OffHere | Row::Paused);
        let does = if category == "dns" { dns_does(known.state.as_ref().unwrap_or(&DashboardState::default()), now) } else { does };
        let port = known.state.as_ref().is_some_and(|s| s.transfer_port);
        // Where temporary IPv6 addresses are off, and what says so: (in the sentence, in the list, its state, its place).
        let off: Vec<(String, String, bool, String)> = known.state.as_ref().filter(|_| category == "ipv6" && row == Row::Changed).map(ipv6_choices).unwrap_or_default().into_iter().map(|e| {
            let off = e.get("in_use").is_some_and(|v| v == "off");
            match e.get("file") {
                Some(file) if e.contains_key("dev") => (format!("on {}", nets.quoted(e)), format!("On {}", nets.quoted(e)), off, format!("By an administrator, in {file}")),
                Some(file) => ("for the whole computer".into(), "This computer".into(), off, format!("By an administrator, in {file}")),
                None => (format!("on {}", nets.quoted(e)), format!("On {}", nets.quoted(e)), off, format!("In the settings of {}", nets.quoted(e))),
            }
        }).collect();
        for (at, _, off, _) in &off {
            body.push(Block::Text(format!("Temporary IPv6 addresses are {} {at}. Sites and networks can recognise this computer by its IPv6 address for longer.", if *off { "off" } else { "not preferred" })));
        }
        // Set up, but this network has given none.
        let missing = known.state.as_ref().filter(|_| category == "ipv6" && row == Row::NoTemporary).map(ipv6_missing).unwrap_or_default();
        if !missing.is_empty() {
            let on: Vec<String> = missing.iter().map(|e| nets.quoted(e)).collect();
            body.push(Block::Text(format!("Temporary IPv6 addresses are turned on, but this computer has none on {}. Some networks hand out the addresses themselves, and then no temporary one is made. Sites and networks can recognise this computer by its IPv6 address for longer.", on.join(" and "))));
        }
        // A port that somebody opened: said, and left to the person.
        let ports = known.state.as_ref().filter(|s| category == "firewall" && row == Row::Attention && s.check_is_fresh_at(now)).map(port_parts).unwrap_or_default();
        body.extend(ports.iter().map(|p| Block::Text(p.0.clone())));
        if !ports.is_empty() {
            // Who opened it is not known; an older version of Nizho can have.
            let it = if ports.len() > 1 || ports[0].1.starts_with("Ports") { "them" } else { "it" };
            body.push(Block::Text(format!("The switch in Settings does not open {it} there. Nizho leaves {it} open. If you do not need {it} on other networks, close {it} here.")));
        }
        // Any other one: asked about, or kept.
        let others = known.state.as_ref().filter(|s| category == "firewall" && matches!(row, Row::Attention | Row::Changed) && s.check_is_fresh_at(now));
        let asks = others.map(asked_about).filter(|a| !a.0.is_empty());
        let others: Vec<_> = others.map(|s| [other_ports(s, false), other_ports(s, true)].concat()).unwrap_or_default();
        if let Some((named, saved)) = &asks {
            let asked: Vec<_> = others.iter().filter(|e| named.iter().any(|n| n == of(e, "port"))).copied().collect();
            let (names, is, it, who) = ports_said(&asked);
            let later = asked.iter().all(|e| waits(e));
            body.push(Block::Text(if later { format!("{names} {is} set to open after the next restart, and Nizho Settings did not set that. {who}") } else { format!("{names} {is} open, and Nizho Settings did not open {it}. {who}") }));
            body.extend(ports_reach(&asked).into_iter().map(Block::Text));
            let keep = if later { format!("Nizho changes nothing. If you or an app you use set that, keep {it}, and Nizho stops asking about {it}") }
                else { format!("Nizho leaves {it} open. If you or an app you use opened {it}, keep {it}, and Nizho stops asking about {it}") };
            body.push(Block::Text(if *saved { format!("{keep}. This page can't close {it} yet. To close {it}, use the app or command that {}.", if later { "set that".into() } else { format!("opened {it}") }) }
                else { format!("{keep} until the restart. If not, restart the computer, and the {}, unless an app opens {it} again.", if it == "it" { "port closes" } else { "ports close" }) }));
        }
        if row == Row::Changed && !others.is_empty() {
            let (_, _, it, _) = ports_said(&others);
            let one = it == "it";
            // The open ones, then the ones the restart opens.
            for later in [false, true] {
                let these: Vec<_> = others.iter().filter(|e| waits(e) == later).copied().collect();
                if these.is_empty() { continue; }
                let (names, is, it, who) = ports_said(&these);
                body.push(Block::Text(if later { format!("{names} {is} set to open after the next restart, and you kept that. {who}") } else { format!("{names} {is} open, and you kept {it} open. {who}") }));
            }
            body.extend(ports_reach(&others).into_iter().map(Block::Text));
            body.push(Block::Text(if others.iter().all(|e| of(e, "saved") != "yes") { format!("To go back to the default, restart the computer. The {} with the restart, unless an app opens {it} again.", if one { "port closes" } else { "ports close" }) }
                else if others.iter().all(|e| waits(e)) { "To go back to the default, use the app or command that set that.".into() }
                else { format!("To go back to the default, close {it} with the app or command that opened {it}.") }));
        }
        // Closed at home while its switch is on: said, and offered to open.
        let shut = known.state.as_ref().filter(|s| category == "firewall" && matches!(row, Row::Attention | Row::Changed) && s.check_is_fresh_at(now)).map(shut_parts).unwrap_or_default();
        body.extend(shut.iter().map(|p| Block::Text(p.0.clone())));
        let open_again = (!shut.is_empty()).then(|| {
            let named = shut.iter().map(|p| p.1.replacen('P', "p", 1)).collect::<Vec<_>>().join(" and ");
            if shut.iter().any(|p| p.3) { format!("Open {named}") } else { format!("Keep {named} open") }
        });
        if !elsewhere_asked && !told && off.is_empty() && missing.is_empty() && ports.is_empty() && others.is_empty() && shut.is_empty() { body.push(Block::Text(if category == "firewall" { rejects(does, port) } else { does.into() })); }
        // What is closed at home is no reason for a warning, so that keeps its own words.
        let note = if elsewhere_asked || !ports.is_empty() || !others.is_empty() || (row == Row::Changed && !shut.is_empty()) { None } else if category == "firewall" && row == Row::Attention { Some(FIREWALL_NOTE) } else { row.note() };
        body.extend(note.map(|n| Block::Text(n.into())));
        body.extend(fresh.and_then(|s| dns_silent_words(s, &nets)).map(Block::Warning));
        body.extend(fresh.and_then(|s| dns_server_words(s, &nets)).map(Block::Text));
        if let Some((words, _)) = &vpn { body.extend(words.iter().cloned().map(Block::Text)); }
        // The DNS choice belongs to the DNS setting, and only when the network it is for is known.
        let mut way_back = Vec::new();
        if let Some((mode, net)) = dns_offer(known).filter(|_| category == "dns") {
            let status = &known.state.as_ref().expect("available").dns_status;
            if own.is_none() { body.push(Block::Text(dns_box_note(status, mode, net, &nets.server))); }
            let button = Block::Buttons(vec![(Action::Dns, dns_box_button(mode, net, &nets.server), mode == DnsMode::Resume)]);
            // Under the lines that say what is in use now.
            if own.is_some() { way_back.push(button) } else { body.push(button) }
        }
        if row == Row::Attention {
            let mut buttons: Vec<_> = asks.iter().map(|(_, saved)| (Action::KeepOpen, if *saved { "Keep open" } else { "Keep open until restart" }.to_string(), true)).collect();
            if !ports.is_empty() {
                let named = ports.iter().map(|p| p.1.replacen('P', "p", 1)).collect::<Vec<_>>().join(" and ");
                buttons.push((Action::ClosePorts, if asks.is_some() { format!("Close {named}") } else { "Close".into() }, asks.is_none()));
            }
            if buttons.is_empty() { buttons.push(reapply(true)); }
            buttons.extend(open_again.map(|label| (Action::OpenPorts, label, false)));
            buttons.push((Action::ShowActivity, "Show activity".into(), false));
            body.push(Block::Buttons(buttons));
            body.push(Block::Small(PASSWORD.into()));
        } else if let Some(label) = open_again {
            body.push(Block::Buttons(vec![(Action::OpenPorts, label, true)]));
            body.push(Block::Small(PASSWORD.into()));
        }
        body.extend(ports.into_iter().map(|(_, title, lines)| Block::Section(title, lines)));
        body.extend(shut.into_iter().map(|(_, title, lines, _)| Block::Section(title, lines)));
        // One that was kept is part of what is in use now; several are listed one by one.
        let alone = row == Row::Changed && others.len() == 1;
        if !alone { body.extend(others.iter().map(|e| Block::Section(port_words(of(e, "ports")), port_lines(e)))); }
        let asked = own.or(vpn.map(|v| v.1)).map(|l| l.iter().map(|(n, v)| Line::new(n, v)).collect());
        let mut now_lines: Vec<Line> = asked.or_else(|| Some(known.values.as_ref().filter(|v| v.0 == category).map(|v| v.1.iter().map(|(n, v)| Line::new(n, v)).collect()).unwrap_or_default())).unwrap_or_default();
        if let Some((name, default, setup)) = known.state.as_ref().filter(|_| category == "hostname" && row == Row::Changed).and_then(own_name) {
            // The name in use differs from the saved one only until the computer starts again.
            let live = known.values.as_ref().filter(|v| v.0 == category).and_then(|v| v.1.iter().find(|v| v.0 == "Name in use")).map_or(name, |v| v.1.as_str());
            now_lines = vec![Line::new("In use", live)];
            if live != name { now_lines.push(Line::new("Saved name, in use after a restart", name)); }
            now_lines.push(Line::new(if setup { "Chosen in setup" } else { "Nizho's default" }, default));
            now_lines.push(Line::new("Where it was set", "Outside Nizho Settings"));
            way_back = vec![Block::Buttons(vec![(Action::Name, format!("Use \u{201c}{default}\u{201d} again"), false)]), Block::Small(PASSWORD.into())];
        }
        if !off.is_empty() {
            let mut lines: Vec<Line> = off.iter().map(|(_, at, off, _)| Line::new(at, if *off { "Off" } else { "Made, not preferred" })).collect();
            lines.push(Line::new("Nizho's default", "On"));
            lines.extend(off.iter().map(|(.., by)| Line::new("Where it was set", by)));
            lines.append(&mut now_lines);
            now_lines = lines;
            way_back.extend(ipv6_offer(known).map(|net| Block::Buttons(vec![(Action::Ipv6, format!("Turn on again on \u{201c}{}\u{201d}", net.name), false)])));
        }
        // What the service itself reports, shown only from a reading that can be relied on.
        if let Some(state) = known.state.as_ref().filter(|s| s.available && s.check_is_fresh_at(now)) {
            match category {
                "sandbox" => {
                    let mode = match state.browser_sandbox {
                        BrowserSandbox::Persistent => "Keeps your profile",
                        BrowserSandbox::Ephemeral => "New profile each time",
                        _ => "Not confirmed",
                    };
                    now_lines.push(Line::new("Firefox in its sandbox", mode));
                }
                "firewall" => {
                    let row = home_row(state, row);
                    if row == Row::Changed && !others.is_empty() && asks.is_none() && known.state.as_ref().is_some_and(|s| s.firewall) {
                        for (later, title) in [(false, "In use"), (true, "After the next restart")] {
                            let these: Vec<_> = others.iter().filter(|e| waits(e) == later).copied().collect();
                            if these.is_empty() { continue; }
                            let names = ports_said(&these);
                            now_lines.push(Line::new(title, &format!("{} {} open", names.0, names.1)));
                        }
                        let names = ports_said(&others);
                        now_lines.push(Line::new("Nizho's default", &format!("{} {} closed", names.0, names.1)));
                    }
                    if alone {
                        let [on, time, set] = <[Line; 3]>::try_from(port_lines(others[0])).expect("three lines");
                        now_lines.extend([set, on, time]);
                    }
                    if matches!(row, Row::Configured | Row::Changed) {
                        let open = state.phone_link_at_home || state.remote_login_at_home;
                        let name = if open_ports(state).is_empty() { "Incoming connections" } else { "Other incoming connections" };
                        now_lines.push(Line::new(name, &rejects(if open { "Rejected, except what is on below" } else { "Rejected" }, state.transfer_port)));
                    }
                    now_lines.push(Line::new("Phone linking on home networks", home_port_words(state, "Phone linking", state.phone_link_at_home, row)));
                    now_lines.push(Line::new("Remote login on home networks", home_port_words(state, "Remote login", state.remote_login_at_home, row)));
                }
                _ => {}
            }
        }
        if !now_lines.is_empty() {
            body.push(Block::Section("Now".into(), now_lines));
        }
        body.extend(way_back);
        let lately = recent(known, now, Some(category), 4);
        match &known.events {
            Some(Ok(_)) if lately.is_empty() => body.push(Block::Section("Lately".into(), vec![Line::new("Changes in the activity log", "None")])),
            _ if !lately.is_empty() => body.push(Block::Section("Lately".into(), lately)),
            _ => {}
        }
        // What happened to the others. How they are now is in the list beside this.
        let elsewhere = recent_where(known, now, true, |c| c != category && SETTINGS.iter().any(|s| s.3 == c), 3);
        if !elsewhere.is_empty() && !elsewhere_asked {
            body.push(Block::Section("Lately in the other settings".into(), elsewhere));
        }
        if row != Row::Attention {
            body.push(Block::Buttons(vec![(Action::ShowActivity, "Show activity".to_string(), false)]));
        }
        let not_covered = if row == Row::Vpn { &NOT_COVERED_VPN } else if elsewhere_asked { &NOT_COVERED_OWN } else { NOT_COVERED[i] };
        side.push((Block::Sentences("Not covered".into(), not_covered.iter().map(|t| t.to_string()).collect()), Place::Second));
        let mut how = vec![("How it is checked".to_string(), vec![HOW_CHECKED[i].to_string()])];
        if !elsewhere_asked { how.push((IF_NOT[i].0.into(), vec![IF_NOT[i].1.into()])); }
        how.push(("What gets recorded".into(), what_is_recorded(recorded(category))));
        side.push((Block::Folds("How it works".into(), category, how), Place::Second));
        side.push((Block::Links("Related".into(), RELATED[i].iter().map(|r| (r.0, r.1.into(), r.2.into(), r.3.into())).collect()), Place::Second));
        // Never "Configured" for a state that was not confirmed.
        Head {
            icon: if bad { "warning-circle" } else { icon },
            title: if bad { format!("{name} needs attention") } else { name.into() },
            sub: match row {
                Row::Checking => "Checking…".into(),
                Row::Stale | Row::Unavailable => sub,
                Row::Changed | Row::Blocked => match fresh.and_then(|s| dns_changed_on(s, &nets)) {
                    Some(on) => format!("{on} {sub}"),
                    None if row == Row::Changed => format!("{}. {sub}", row.words()),
                    None => sub,
                },
                Row::Attention => sub,
                r => format!("{}. {sub}", r.words()),
            },
            warn: bad,
        }
    } else if open == "activity" {
        match &known.events {
            Some(events) => {
                body.extend(activity::this_week(events, now));
                body.extend(activity::blocks(events, now));
            }
            None => body.push(Block::Text("Reading the log.".into())),
        }
        if matches!(&known.events, Some(Ok(_))) {
            side.push((Block::Folds(String::new(), "activity", vec![("What gets recorded".into(), what_is_recorded(&RECORDED))]), Place::Second));
        }
        side.push((Block::Sentences("Where it is kept".into(), vec!["The log is the file /var/log/nizho/privacy.jsonl on this computer.".into()]), Place::Second));
        Head { icon: "clock-counter-clockwise", title: "Activity".into(), sub: "What Nizho recorded on this computer.".into(), warn: false }
    } else if open == "permissions" {
        body.push(Block::Apps);
        side.push((Block::Sentences("Not covered".into(), NOT_FLATPAK.iter().map(|t| t.to_string()).collect()), Place::Second));
        side.push((Block::Folds(String::new(), "permissions", vec![("When a change takes effect".into(), vec!["The next time the app starts. Changes are saved for your account only.".into()])]), Place::Second));
        side.push((Block::Links("Related".into(), vec![("browser", "Firefox and its sandbox".into(), "Sandboxed browser".into(), "Privacy/sandbox".into())]), Place::Second));
        Head { icon: "app-window", title: "App permissions".into(), sub: "Apps from App Library, and other Flatpak apps.".into(), warn: false }
    } else {
        body.extend(unsure.map(Block::Warning));
        if let Some((_, values)) = known.values.as_ref().filter(|v| v.0 == "overview" && !v.1.is_empty()) {
            body.push(Block::Section("In use now".into(), values.iter().map(|(n, v)| Line::new(n, v)).collect()));
        }
        match &known.events {
            Some(Ok(events)) if events.is_empty() => side.push((Block::Section("Latest changes".into(), vec![Line::new("Changes in the activity log", "None")]), Place::Second)),
            Some(Ok(_)) => side.push((Block::Section("Latest changes".into(), recent(known, now, None, 8)), Place::Second)),
            _ => {}
        }
        // Not the six settings again: the list beside this marks each one.
        if let Some(state) = known.state.as_ref().filter(|s| s.available) {
            let on = |switch, b| home_port_words(state, switch, b, home_row(state, rows[5]));
            side.push((Block::Links("Home network access".into(), vec![
                ("device-mobile", "Phone linking".into(), on("Phone linking", state.phone_link_at_home).into(), "Devices/phone".into()),
                ("code", "Remote login".into(), on("Remote login", state.remote_login_at_home).into(), "Advanced".into()),
            ]), Place::Second));
            side.push((Block::Buttons(vec![reapply(false)]), Place::First));
            side.push((Block::Small(PASSWORD.into()), Place::First));
        }
        side.push((Block::Sentences("Not covered".into(), NOT_ALL.iter().map(|t| t.to_string()).collect()), Place::First));
        side.push((Block::Folds(String::new(), "overview", vec![("If one is not in place".into(), vec!["It is marked in the list. The privacy service tries to set it again, except for the sandboxed browser, which it can only report.".into(),
            "A computer name you gave stays. So does a DNS server you set for a network, if automatic DNS is off there.".into()])]), Place::First));
        let bad = rows.iter().any(|r| needs_attention(*r));
        // The tick is only for six settings that were just confirmed, in place or as the person set them.
        let all = rows.iter().all(|r| matches!(r, Row::Configured | Row::Changed | Row::OffHere));
        // A choice to decide on is no fault: a ring, as on its row.
        let decide = !bad && rows.contains(&Row::Missing);
        Head { icon: if all { "shield-check" } else if decide { "ring" } else { "warning-circle" }, title: summary_title(&rows), sub, warn: bad }
    };
    Model { list: list(known, rows), head, body, side }
}

// ── the page ────────────────────────────────────────────────────────────────

/// What stands on the page: its address, the two columns' parts, and whether it is busy.
type Shown = (String, Vec<Block>, Vec<(Block, Place)>, bool);

struct Inner {
    backend: Arc<dyn Backend>,
    split: Split,
    known: RefCell<Known>,
    open: RefCell<String>,
    shown_list: RefCell<Option<[Vec<Item>; 3]>>,
    shown_head: RefCell<Option<Head>>,
    shown_body: RefCell<Option<Shown>>,
    sender: RefCell<Option<mpsc::Sender<StateUpdate>>>,
    /// The check and status the networks in use were last read for.
    networks_asked: RefCell<Option<(u64, DnsStatus)>>,
    apps: Permissions,
    /// Counts the times the page came on screen; an older timer stops itself.
    shown: Cell<u32>,
}

#[derive(Clone)]
pub struct Privacy {
    inner: Rc<Inner>,
}

impl Privacy {
    pub fn new(backend: Arc<dyn Backend>) -> Privacy {
        let page = Privacy {
            inner: Rc::new(Inner {
                apps: Permissions::new(backend.apps()),
                backend,
                split: Split::new("Privacy", None, None),
                known: RefCell::new(Known::default()),
                open: RefCell::new("overview".into()),
                shown_list: RefCell::new(None),
                shown_head: RefCell::new(None),
                shown_body: RefCell::new(None),
                sender: RefCell::new(None),
                networks_asked: RefCell::new(None),
                shown: Cell::new(0),
            }),
        };
        let weak = Rc::downgrade(&page.inner);
        page.inner.split.on_chosen(move |key| {
            if let Some(inner) = weak.upgrade() {
                Privacy { inner }.go(key);
            }
        });
        page.render();
        // The service is asked only while the page is on the screen.
        let weak = Rc::downgrade(&page.inner);
        page.inner.split.widget().connect_map(move |_| {
            if let Some(inner) = weak.upgrade() {
                Privacy { inner }.listen();
            }
        });
        page
    }

    pub fn widget(&self) -> &libadwaita::NavigationSplitView {
        self.inner.split.widget()
    }

    fn listen(&self) {
        let (to, from) = mpsc::channel();
        self.inner.sender.replace(Some(to.clone()));
        self.inner.backend.watch(to);
        // An answer to Re-apply sent while the page was away went to the old channel.
        self.inner.known.borrow_mut().busy = false;
        let shown = self.inner.shown.get() + 1;
        self.inner.shown.set(shown);
        self.load_events();
        self.load_values();
        let weak = Rc::downgrade(&self.inner);
        let ticks = Cell::new(0u32);
        glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            // Returning drops the receiver, which ends the service's worker.
            let Some(inner) = weak.upgrade() else { return glib::ControlFlow::Break };
            if inner.shown.get() != shown {
                return glib::ControlFlow::Break;
            }
            if !inner.split.widget().is_mapped() {
                inner.sender.replace(None);
                return glib::ControlFlow::Break;
            }
            let page = Privacy { inner };
            let mut changed = false;
            while let Ok(update) = from.try_recv() {
                page.take(update);
                changed = true;
            }
            ticks.set(ticks.get() + 1);
            if ticks.get() % 16 == 0 {
                page.load_values();
                page.load_events();
            }
            // Once a second the age of the check moves on.
            if changed || ticks.get() % 4 == 0 {
                page.render();
            }
            glib::ControlFlow::Continue
        });
    }

    /// Reads what the open setting's page shows about this computer.
    fn load_values(&self) {
        let key = self.inner.open.borrow().clone();
        if key != "overview" && !SETTINGS.iter().any(|s| s.0 == key) {
            return;
        }
        let (inner, backend) = (self.inner.clone(), self.inner.backend.clone());
        glib::spawn_future_local(async move {
            let asked = key.clone();
            let read = move || if asked == "overview" { overview_values(backend.as_ref()) } else { backend.values(&asked) };
            if let Ok(values) = gtk4::gio::spawn_blocking(read).await {
                if *inner.open.borrow() == key {
                    inner.known.borrow_mut().values = Some((key, values));
                    Privacy { inner }.render();
                }
            }
        });
    }

    fn load_events(&self) {
        let (inner, backend) = (self.inner.clone(), self.inner.backend.clone());
        glib::spawn_future_local(async move {
            if let Ok(events) = gtk4::gio::spawn_blocking(move || backend.events()).await {
                inner.known.borrow_mut().events = Some(events);
                Privacy { inner }.render();
            }
        });
    }

    /// One answer from the service.
    pub fn take(&self, update: StateUpdate) {
        let mut known = self.inner.known.borrow_mut();
        match update {
            StateUpdate::Full(state) => {
                let missing = ["dns", "ipv6"].iter().any(|id| missing_choice(&state, id).is_some());
                // Something to say about one network: which networks are in use is read again after
                // each check, because the one with that name can be gone by then.
                let chosen = state.settings.iter().any(|e| e.get("id").is_some_and(|v| v == "dns" || v == "ipv6") && (e.get("chosen").is_some_and(|v| v == "yes") || e.get("in_use").is_some_and(|v| v == "none")));
                let asked = (state.available && (chosen || missing || state.dns_status == DnsStatus::VpnDns || dns_choice(&state).is_some())).then_some((state.last_check, state.dns_status.clone()));
                if asked.is_none() {
                    known.networks = None;
                }
                known.state = Some(*state);
                drop(known);
                let new = self.inner.networks_asked.replace(asked.clone()) != asked;
                if asked.is_some() && new {
                    self.look_up_networks();
                }
            }
            StateUpdate::EnforceResult(result) => {
                known.busy = false;
                known.said = Some(match result {
                    Ok(()) => "Settings re-applied. Statuses update after the next check.".into(),
                    Err(e) => format!("Couldn't re-apply settings: {e}"),
                });
            }
            StateUpdate::Updates(_) => {}
        }
    }

    fn look_up_networks(&self) {
        let (inner, backend) = (self.inner.clone(), self.inner.backend.clone());
        glib::spawn_future_local(async move {
            if let Ok(networks) = gtk4::gio::spawn_blocking(move || backend.networks()).await {
                inner.known.borrow_mut().networks = Some(networks);
                Privacy { inner }.render();
            }
        });
    }

    /// One app's switches on the App permissions page.
    #[allow(dead_code)] // used by the tests
    pub fn show_app(&self, id: &str) {
        self.inner.apps.open(Some(id));
    }

    /// Opens a row, from the list or a button.
    pub fn go(&self, key: &str) {
        self.inner.open.replace(key.to_string());
        self.inner.known.borrow_mut().said = None;
        self.inner.split.mark(key);
        self.load_values();
        self.render();
    }

    fn act(&self, action: Action) {
        match action {
            Action::ShowActivity => self.go("activity"),
            Action::Reapply => {
                let Some(to) = self.inner.sender.borrow().clone() else { return };
                self.inner.known.borrow_mut().busy = true;
                self.inner.backend.reapply(to);
                self.render();
            }
            Action::Dns => {
                let Some((mode, net)) = dns_offer(&self.inner.known.borrow()).map(|(m, n)| (m, n.clone())) else { return };
                self.inner.known.borrow_mut().busy = true;
                self.render();
                self.change(move |backend| backend.choose_dns(mode, &net));
            }
            Action::Again | Action::Forget => {
                let key = self.inner.open.borrow().clone();
                let Some((_, had, net)) = question(&self.inner.known.borrow(), &key, now_secs()) else { return };
                self.inner.known.borrow_mut().busy = true;
                self.render();
                self.change(move |backend| match action {
                    Action::Again => backend.choose_again(&had, net.as_ref()),
                    _ => backend.forget_choice(&key, net.as_ref().map_or("", |n| &n.dev)),
                });
            }
            Action::Ipv6 => {
                let Some(net) = ipv6_offer(&self.inner.known.borrow()).cloned() else { return };
                self.inner.known.borrow_mut().busy = true;
                self.render();
                self.change(move |backend| backend.use_temporary_addresses(&net));
            }
            Action::ClosePorts => {
                self.inner.known.borrow_mut().busy = true;
                self.render();
                self.change(|backend| backend.close_ports());
            }
            Action::OpenPorts => {
                self.inner.known.borrow_mut().busy = true;
                self.render();
                self.change(|backend| backend.open_ports());
            }
            Action::KeepOpen => {
                let ports = self.inner.known.borrow().state.as_ref().map(|s| asked_about(s).0).unwrap_or_default();
                self.inner.known.borrow_mut().busy = true;
                self.render();
                self.change(move |backend| backend.keep_open(&ports));
            }
            Action::Name => {
                self.inner.known.borrow_mut().busy = true;
                self.render();
                self.change(|backend| backend.use_default_name());
            }
        }
    }

    /// Runs a change that blocks and says why if it did not work.
    fn change(&self, how: impl FnOnce(&dyn Backend) -> Result<(), String> + Send + 'static) {
        let (inner, backend) = (self.inner.clone(), self.inner.backend.clone());
        glib::spawn_future_local(async move {
            let result = gtk4::gio::spawn_blocking(move || how(backend.as_ref())).await
                .unwrap_or_else(|_| Err("The change did not finish.".into()));
            let mut known = inner.known.borrow_mut();
            known.busy = false;
            known.said = result.err();
            drop(known);
            inner.networks_asked.replace(None);
            let page = Privacy { inner };
            page.load_values();
            page.load_events();
            page.render();
        });
    }

    pub fn render(&self) {
        let inner = &self.inner;
        let open = inner.open.borrow().clone();
        let (model, busy) = {
            let known = inner.known.borrow();
            (model(&known, &open, now_secs()), known.busy)
        };
        if inner.shown_list.borrow().as_ref() != Some(&model.list) {
            let [overview, settings, more] = model.list.clone();
            inner.split.set_list(vec![
                Group { heading: None, items: overview },
                Group { heading: Some("Settings"), items: settings },
                Group { heading: Some("More"), items: more },
            ]);
            inner.split.mark(&open);
            inner.shown_list.replace(Some(model.list));
        }
        let head_changed = inner.shown_head.borrow().as_ref() != Some(&model.head);
        let body = (open, model.body, model.side, busy);
        let body_changed = inner.shown_body.borrow().as_ref() != Some(&body);
        if !head_changed && !body_changed {
            return;
        }
        let focus = parts::focused_name(inner.split.widget());
        let header = parts::name_header(model.head.icon, &model.head.title, &model.head.sub, if model.head.warn { "ic-warn" } else { "ic-hi" });
        if body_changed {
            let main = body.1.iter().map(|b| (self.widget_for(b, busy), Place::First));
            let side = body.2.iter().map(|(b, place)| (self.widget_for(b, busy), *place));
            inner.split.set_columns(&model.head.title, &header, main.chain(side));
            inner.shown_body.replace(Some(body));
        } else {
            // Only the age of the check moved: the controls stay where they are.
            inner.split.set_header(&model.head.title, &header);
        }
        inner.shown_head.replace(Some(model.head));
        if let Some(name) = focus {
            parts::focus_named(inner.split.widget().upcast_ref(), &name);
        }
    }

    fn widget_for(&self, block: &Block, busy: bool) -> gtk4::Widget {
        match block {
            Block::Text(t) => parts::paragraph(t, "t-text").upcast(),
            Block::Warning(t) => parts::paragraph(t, "t-warn").upcast(),
            Block::Small(t) => parts::paragraph(t, "t-small").upcast(),
            Block::Buttons(list) => {
                let buttons: Vec<gtk4::Button> = list.iter().map(|(action, words, main)| {
                    let button = parts::button(words, if *main { Button::Ink } else { Button::Quiet }, None);
                    button.set_widget_name(&format!("k:{action:?}"));
                    button.set_sensitive(!busy || *action == Action::ShowActivity);
                    let (weak, action) = (Rc::downgrade(&self.inner), *action);
                    button.connect_clicked(move |_| {
                        if let Some(inner) = weak.upgrade() {
                            Privacy { inner }.act(action);
                        }
                    });
                    button
                }).collect();
                parts::buttons(&buttons.iter().collect::<Vec<_>>())
            }
            Block::Sentences(title, lines) => parts::section(title, lines.iter().map(|t| parts::sentence(t)).collect()).upcast(),
            Block::Folds(title, page, lines) => parts::section(title, lines.iter().map(|(name, texts)| {
                parts::folded(page, name, &texts.iter().map(String::as_str).collect::<Vec<_>>())
            }).collect()).upcast(),
            Block::Links(title, lines) => parts::section(title, lines.iter()
                .map(|(icon, name, end, to)| parts::link(Some(icon), name, None, end, to)).collect()).upcast(),
            Block::Apps => self.inner.apps.widget().clone().upcast(),
            Block::Section(title, lines) => {
                let facts = lines.iter().map(|line| match &line.sub {
                    Some(sub) => {
                        let end = parts::label(&line.end, "t-dim");
                        end.set_ellipsize(gtk4::pango::EllipsizeMode::None);
                        parts::control(&line.title, Some(sub), &end)
                    }
                    None => parts::roomy_fact(&line.title, &line.end),
                }).collect();
                let section = parts::section(title, facts);
                section.set_orientation(Orientation::Vertical);
                section.set_valign(Align::Start);
                section.upcast()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nizho_shell_common::SandboxStatus;

    const NOW: u64 = 1_766_480_000;

    fn all_good() -> DashboardState {
        DashboardState {
            available: true, dns_status: DnsStatus::Encrypted, mac_randomization: true, hostname_privacy: true,
            ipv6_privacy: true, firewall: true, sandbox_status: SandboxStatus::Active,
            browser_sandbox: BrowserSandbox::Persistent, last_check: NOW - 12, ..Default::default()
        }
    }

    fn known(state: Option<DashboardState>) -> Known {
        Known { state, ..Default::default() }
    }

    fn marks(model: &Model) -> Vec<Option<&'static str>> {
        model.list[1].iter().map(|i| i.mark.map(|m| m.1)).collect()
    }

    fn texts(model: &Model) -> String {
        format!("{:?} {:?} {:?}", model.head, model.body, model.side)
    }

    #[test]
    fn six_settings_in_place_are_marked_and_counted() {
        let m = model(&known(Some(all_good())), "overview", NOW);
        assert_eq!(marks(&m), [Some("in place"); 6]);
        assert_eq!((m.head.title.as_str(), m.head.sub.as_str()), ("6 of 6 settings in place", "Checked 12 s ago."));
        assert_eq!(m.list[0][0].end, None);
        assert!(m.side.contains(&(Block::Buttons(vec![reapply(false)]), Place::First)));
        // The list says it; the page does not say it again.
        assert!(!texts(&m).contains("Configured"));
    }

    #[test]
    fn nothing_unchecked_is_ever_shown_as_in_place() {
        let gone = DashboardState::default();
        let old = DashboardState { last_check: NOW - 600, ..all_good() };
        let future = DashboardState { last_check: NOW + 600, ..all_good() };
        let never = DashboardState { last_check: 0, ..all_good() };
        for state in [None, Some(gone), Some(old), Some(future), Some(never)] {
            let k = known(state);
            for open in SETTINGS.iter().map(|s| s.0).chain(["overview"]) {
                let m = model(&k, open, NOW);
                assert_eq!(marks(&m), [None; 6], "{open}");
                let all = texts(&m);
                assert!(!all.contains("Configured") && !all.contains("6 of 6"), "{open}: {all}");
                assert!(!attention(&k, NOW));
                assert_ne!(m.head.icon, "shield-check", "{open}");
            }
        }
        // With no answer the home network switches are not reported as off.
        let m = model(&known(Some(DashboardState::default())), "overview", NOW);
        assert_eq!(m.head.title, "Can't check right now");
        assert!(!texts(&m).contains("Phone linking") && !texts(&m).contains("Configured") && !texts(&m).contains("Re-apply"));
    }

    #[test]
    fn a_setting_that_needs_attention_says_so_and_offers_the_way_on() {
        let state = DashboardState { hostname_privacy: false, ..all_good() };
        let k = known(Some(state));
        assert!(attention(&k, NOW));
        let m = model(&k, "hostname", NOW);
        assert_eq!(m.head.title, "Computer name needs attention");
        assert!(m.body.iter().any(|b| matches!(b, Block::Buttons(x) if x[0].0 == Action::Reapply && x[1].0 == Action::ShowActivity)));
        assert_eq!(m.list[0][0].end.as_deref(), Some("5 of 6"));
        assert_eq!(marks(&m)[2], Some("needs attention"));
    }

    #[test]
    fn the_dns_choice_and_the_resume_button_follow_the_service() {
        for (status, words) in [
            (DnsStatus::ServerUnreachable, "Allow on this network only"),
            (DnsStatus::PausedForSignIn, "Turn encrypted DNS back on"),
            (DnsStatus::ForcedPlaintext, "Use dns.quad9.net on \u{201c}Cafe\u{201d}"),
        ] {
            let mut k = known(Some(DashboardState { dns_status: status, ..all_good() }));
            let button = |m: &Model| m.body.iter().any(|b| matches!(b, Block::Buttons(x) if x.iter().any(|x| x.0 == Action::Dns)));
            // No button until the connection it would change is known.
            assert!(!button(&model(&k, "dns", NOW)));
            k.networks = Some(in_use("Cafe"));
            let m = model(&k, "dns", NOW);
            assert!(button(&m) && texts(&m).contains(words), "{words}");
            assert!(!button(&model(&k, "firewall", NOW)));
        }
        // An offer read for another state is not acted on.
        let mut k = known(Some(all_good()));
        k.networks = Some(in_use("Cafe"));
        assert!(!texts(&model(&k, "dns", NOW)).contains("Allow on this"));
    }

    fn in_use(name: &str) -> Nets {
        Nets { list: vec![Net { dev: "wlan0".into(), name: name.into(), uuid: "u1".into(), main: true, open: Some(false) }], server: "dns.quad9.net".into(), ..Default::default() }
    }

    #[test]
    fn with_two_networks_the_button_changes_the_one_that_was_allowed() {
        // The network that was not allowed carries the connections and stands first.
        let entry = |dev: &str, here: &str| [("id", "dns"), ("dev", dev), ("here", here), ("here_own", if here.is_empty() { "" } else { "10.0.2.53" }), ("own", "10.0.2.53"), ("usual", "yes"), ("other", "no"), ("default", "dns.quad9.net")]
            .map(|(k, v)| (k.to_string(), v.to_string())).into();
        let mut k = known(Some(DashboardState { dns_status: DnsStatus::ForcedPlaintext, settings: vec![entry("wlan0", ""), entry("enp1s0", "allowed")], ..all_good() }));
        let mut nets = in_use("Cafe");
        nets.list.push(Net { dev: "enp1s0".into(), name: "Home".into(), uuid: "u2".into(), main: false, open: Some(false) });
        k.networks = Some(nets);
        let text = texts(&model(&k, "dns", NOW));
        assert!(text.contains("Use dns.quad9.net on \u{201c}Home\u{201d}") && !text.contains("\u{201c}Cafe\u{201d}"), "{text}");
        assert!(text.contains("Names are looked up at 10.0.2.53, the server of \u{201c}Home\u{201d}, and at dns.quad9.net, and the first answer is used. The lookups at the server of \u{201c}Home\u{201d} are not encrypted"), "{text}");
        assert!(text.contains("Also in use") && !text.contains("No other server") && !text.contains("Other networks use"), "{text}");
        assert_eq!(dns_offer(&k).unwrap().1.uuid, "u2");
    }

    #[test]
    fn what_allowing_it_means_is_said_before_the_button() {
        let mut k = known(Some(DashboardState { dns_status: DnsStatus::ServerUnreachable, ..all_good() }));
        let mut nets = in_use("Cafe");
        nets.list[0].open = Some(true);
        k.networks = Some(nets);
        let text = texts(&model(&k, "dns", NOW));
        let button = text.find("Allow on this network only").expect("the button");
        for words in ["only at that network's own server", "can change the answers", "Nizho looks up example.org there", "has no password"] {
            assert!(text.find(words).is_some_and(|at| at < button), "{words}: {text}");
        }
        // And where the check is explained.
        assert!(text.contains("The network can see that."), "{text}");
    }

    /// What nizhod says about DNS on one network (nizhod/src/record.rs).
    fn dns_entry(typed_used: &str, own: &str, usual: &str) -> Vec<HashMap<String, String>> {
        vec![[("id", "dns"), ("default", "dns.quad9.net"), ("typed", "10.0.2.53"), ("typed_used", typed_used), ("own", own), ("usual", usual), ("other", "no"), ("alone", if own.is_empty() || usual == "yes" { "no" } else { "yes" })]
            .map(|(k, v)| (k.to_string(), v.to_string())).into()]
    }

    fn own_dns(here: &str, server: &str, encrypted: &str) -> Vec<HashMap<String, String>> {
        let mut e = dns_entry("yes", server, "no");
        e[0].extend([("dev", "wlan0"), ("here", here), ("here_own", server), ("encrypted", encrypted), ("chosen", "yes"), ("test", "answered")].map(|(k, v)| (k.to_string(), v.to_string())));
        if here == "allowed" { e[0].insert("typed".into(), String::new()); }
        e
    }

    #[test]
    fn the_dns_page_names_a_typed_server_that_is_not_used() {
        let state = DashboardState { settings: dns_entry("no", "", "yes"), ..all_good() };
        let page = |state: &DashboardState, key: &str| texts(&model(&known(Some(state.clone())), key, NOW));
        let words = "A DNS server is set for this network (10.0.2.53), but it is not used. Names are looked up at dns.quad9.net.";
        assert!(page(&state, "dns").contains(words), "{}", page(&state, "dns"));
        assert!(!page(&state, "firewall").contains(words) && !page(&state, "overview").contains(words));
        // Nizho's own server is still the one that is asked: in place.
        assert_eq!(marks(&model(&known(Some(state.clone())), "dns", NOW))[0], Some("in place"));
        // An old check says nothing about where names go now.
        for settings in [state.settings, own_dns("typed", "10.0.2.53", "no")] {
            let old = DashboardState { last_check: NOW - 600, settings, ..all_good() };
            assert!(!page(&old, "dns").contains("Names are looked up") && !page(&old, "dns").contains("In use on"));
        }
    }

    /// The words of the approved pictures b1 and b2.
    #[test]
    fn a_dns_server_of_your_own_is_a_change_and_no_fault() {
        for (status, server, encrypted, list, head, how, value) in [
            (DnsStatus::ForcedPlaintext, "192.168.1.5", "no", "Changed, not encrypted", "Changed from default on \u{201c}Home\u{201d}. Not encrypted. Checked 12 s ago.",
                "These lookups are not encrypted, so that network can see which sites you look up.", "192.168.1.5, not encrypted"),
            (DnsStatus::Encrypted, "dns.example.net", "yes", "Changed from default", "Changed from default on \u{201c}Home\u{201d}. Checked 12 s ago.",
                "Lookups are encrypted on the way to it.", "dns.example.net, encrypted"),
        ] {
            let k = Known { networks: Some(in_use("Home")), ..known(Some(DashboardState { dns_status: status, settings: own_dns("typed", server, encrypted), ..all_good() })) };
            assert!(!attention(&k, NOW));
            let m = model(&k, "dns", NOW);
            assert_eq!((m.head.title.as_str(), m.head.sub.as_str(), m.head.icon, m.head.warn), ("Encrypted DNS", head, "globe-hemisphere-west", false));
            assert_eq!(m.body[0], Block::Text(format!("Names are looked up at {server}, the server set for \u{201c}Home\u{201d}. {how} Other networks use dns.quad9.net, encrypted.")));
            assert_eq!(m.body[1], Block::Section("Now".into(), vec![
                Line::new("In use on \u{201c}Home\u{201d}", value),
                Line::new("If it does not answer", "Names are not found. No other server is asked"),
                Line::new("Nizho's default", "dns.quad9.net, encrypted"),
                Line::new("Where it was set", "In the settings of \u{201c}Home\u{201d}")]));
            assert_eq!(m.body[2], Block::Buttons(vec![(Action::Dns, "Use dns.quad9.net on \u{201c}Home\u{201d}".into(), false)]));
            let row = &m.list[1][0];
            assert_eq!((row.sub.as_deref(), row.mark, row.spoken()), (Some(list), Some(("ring", "")), format!("Encrypted DNS, {list}")));
            assert!(!texts(&m).contains("Requires system DNS") && !texts(&m).contains("needs attention"));
            assert_eq!(dns_does(k.state.as_ref().unwrap(), NOW), if encrypted == "yes" { "Requires system DNS lookups to be encrypted." } else { "System DNS lookups are not encrypted on this network." });
            // The overview counts it as neither.
            let o = model(&k, "overview", NOW);
            assert_eq!((o.head.title.as_str(), o.head.icon, o.head.warn, o.list[0][0].end.as_deref()), ("5 of 6 in place, 1 changed", "shield-check", false, None));
        }
        // Allowed with the button: the network's own server, and the same way back.
        let k = Known { networks: Some(in_use("Cafe")), ..known(Some(DashboardState { dns_status: DnsStatus::ForcedPlaintext, settings: own_dns("allowed", "10.0.2.3", "no"), ..all_good() })) };
        let all = texts(&model(&k, "dns", NOW));
        assert!(all.contains("Names are looked up at 10.0.2.3, the server of \u{201c}Cafe\u{201d}. These lookups are not") && all.contains("Use dns.quad9.net on"), "{all}");
    }

    #[test]
    fn your_server_that_does_not_answer_is_said_with_the_way_back() {
        let mut settings = own_dns("typed", "192.168.1.5", "no");
        settings[0].insert("test".into(), "failed".into());
        let k = Known { networks: Some(in_use("Home")), ..known(Some(DashboardState { dns_status: DnsStatus::ForcedPlaintext, settings, ..all_good() })) };
        let m = model(&k, "dns", NOW);
        assert_eq!(m.body[0], Block::Warning("Nizho's last test lookup at 192.168.1.5 failed, so website names may not load. Nizho keeps your choice until you change it.".into()));
        assert!(m.body.contains(&Block::Buttons(vec![(Action::Dns, "Use dns.quad9.net on \u{201c}Home\u{201d}".into(), false)])));
        assert!(attention(&k, NOW) && m.head.title == "Encrypted DNS needs attention" && marks(&m)[0] == Some("needs attention"));
    }

    #[test]
    fn each_setting_page_says_what_is_in_use_what_it_does_not_cover_and_what_changed() {
        let mut k = known(Some(all_good()));
        k.events = Some(Ok(Vec::new()));
        for (key, ..) in SETTINGS {
            k.values = Some((key.to_string(), vec![("Read".into(), format!("value of {key}"))]));
            let m = model(&k, key, NOW);
            let all = texts(&m);
            assert!(all.contains(&format!("value of {key}")) && all.contains("Not covered") && all.contains("Changes in the activity log"), "{key}: {all}");
            assert!(m.body.iter().any(|b| matches!(b, Block::Buttons(x) if x.iter().any(|x| x.0 == Action::ShowActivity))), "{key}");
            let wifi = m.side.iter().any(|b| matches!(&b.0, Block::Links(_, x) if x.iter().any(|x| x.3 == "Wi-Fi")));
            assert_eq!(wifi, !matches!(key, "hostname" | "sandbox"), "{key}");
            assert!(all.contains("How it is checked") && !all.contains("The other settings now"), "{key}: {all}");
        }
        // What was read for one setting is not shown on another.
        k.values = Some(("dns".into(), vec![("Read".into(), "only dns".into())]));
        assert!(!texts(&model(&k, "mac", NOW)).contains("only dns"));
        // An old or missing check reports nothing as rejected or running.
        let old = known(Some(DashboardState { last_check: NOW - 600, ..all_good() }));
        assert!(!texts(&model(&old, "firewall", NOW)).contains("Rejected"));
        assert!(!texts(&model(&old, "sandbox", NOW)).contains("Firefox in its sandbox"));
    }

    #[test]
    fn a_setting_page_shows_the_other_settings_events_but_not_their_state() {
        let event = |ago: u64, cat: &str| nizho_dashboard::activity::parse_log_line(&format!(r#"{{"ts":{},"cat":"{cat}","ev":"recovered","msg":"Setting confirmed again"}}"#, NOW - ago)).unwrap();
        let mut k = known(Some(all_good()));
        // The service starting is not about a setting.
        k.events = Some(Ok(vec![event(900, "system"), event(600, "dns")]));
        let m = model(&k, "dns", NOW);
        assert!(!texts(&m).contains("Lately in the other settings"));
        assert_eq!(texts(&m).matches("Configured").count(), 1, "only its own state");
        k.events = Some(Ok([900, 800, 700].map(|ago| event(ago, "firewall")).into_iter().chain([event(600, "dns")]).collect()));
        let m = model(&k, "dns", NOW);
        assert!(m.body.iter().any(|b| matches!(b, Block::Section(t, x) if t == "Lately in the other settings" && x[0].title == "Firewall")));
    }

    #[test]
    fn every_link_goes_to_a_page_there_is() {
        for (_, _, _, to) in RELATED.iter().flat_map(|r| r.iter()) {
            let (page, part) = crate::address::resolve(to);
            assert!(["Wi-Fi", "Privacy", "General", "Devices", "Advanced"].contains(&page), "{to}");
            assert_eq!(page == "Privacy", part != crate::address::Part::Top, "{to}");
        }
    }

    #[test]
    fn an_empty_log_shows_what_it_would_record() {
        let mut k = known(Some(all_good()));
        k.events = Some(Ok(Vec::new()));
        let all = texts(&model(&k, "activity", NOW));
        for want in ["No events recorded yet.", "What gets recorded", "/var/log/nizho/privacy.jsonl"] {
            assert!(all.contains(want), "{want}: {all}");
        }
        assert!(!all.contains("Settings now") && !all.contains("Configured"));
        k.events = Some(Err("denied".into()));
        assert!(!texts(&model(&k, "activity", NOW)).contains("What gets recorded"));
    }

    #[test]
    fn the_overview_shows_what_is_in_use_and_the_latest_changes_from_any_day() {
        let mut k = known(Some(all_good()));
        k.values = Some(("overview".into(), vec![("Connection in use".into(), "Cafe".into())]));
        let line = format!(r#"{{"ts":{},"cat":"dns","ev":"recovered","msg":"Setting confirmed again"}}"#, NOW - 3 * 86_400);
        k.events = Some(Ok(vec![nizho_dashboard::activity::parse_log_line(&line).unwrap()]));
        let all = texts(&model(&k, "overview", NOW));
        for want in ["In use now", "Cafe", "Latest changes", "Setting confirmed again"] {
            assert!(all.contains(want), "{want}: {all}");
        }
        k.events = Some(Ok(Vec::new()));
        assert!(texts(&model(&k, "overview", NOW)).contains("Changes in the activity log"));
        // A log that cannot be read is not reported as having no changes.
        k.events = Some(Err("denied".into()));
        assert!(!texts(&model(&k, "overview", NOW)).contains("Latest changes"));
    }

    #[test]
    fn the_overview_reads_the_values_it_names() {
        struct Fake;
        impl Backend for Fake {
            fn watch(&self, _: mpsc::Sender<StateUpdate>) {}
            fn reapply(&self, _: mpsc::Sender<StateUpdate>) {}
            fn networks(&self) -> Nets { Nets::default() }
            fn choose_dns(&self, _: DnsMode, _: &Net) -> Result<(), String> { Ok(()) }
            fn use_default_name(&self) -> Result<(), String> { Ok(()) }
            fn choose_again(&self, _: &str, _: Option<&Net>) -> Result<(), String> { Ok(()) }
            fn forget_choice(&self, _: &str, _: &str) -> Result<(), String> { Ok(()) }
            fn close_ports(&self) -> Result<(), String> { Ok(()) }
            fn open_ports(&self) -> Result<(), String> { Ok(()) }
            fn keep_open(&self, _: &[String]) -> Result<(), String> { Ok(()) }
            fn use_temporary_addresses(&self, _: &Net) -> Result<(), String> { Ok(()) }
            fn events(&self) -> Result<Vec<LogEvent>, String> { Ok(Vec::new()) }
            fn apps(&self) -> Arc<dyn permissions::Backend> { unreachable!() }
            fn values(&self, key: &str) -> Vec<(String, String)> {
                match key {
                    "dns" => vec![pair("Server Nizho sets", "s".into()), pair("Protocol Nizho sets", "p".into())],
                    "mac" => vec![pair("Wi-Fi, address in use", "a".into()), pair("Wi-Fi, the card's own", "b".into())],
                    _ => vec![pair("Saved name", "n".into()), pair("Name in use", "n".into())],
                }
            }
        }
        let names: Vec<String> = overview_values(&Fake).into_iter().map(|v| v.0).collect();
        assert_eq!(names, ["Server Nizho sets", "Wi-Fi, address in use", "Saved computer name"]);
    }

    #[test]
    fn the_words_about_each_setting_are_true_of_what_is_set() {
        let words = |key: &str| texts(&model(&known(Some(all_good())), key, NOW));
        assert!(words("mac").contains("kept for each saved cable connection"), "{}", words("mac"));
        assert!(!words("mac").contains("new made-up address each time you connect"));
        assert!(words("hostname").contains("A network can be set to get this name in address requests"), "{}", words("hostname"));
        assert!(!words("ipv6").contains("IPv4 addresses do not change") && words("ipv6").contains("IPv6 only"));
        assert!(words("firewall").contains("except phone linking and remote login at home"));
    }

    /// Sentences a test in a virtual machine proved untrue (26 Dec), and what is said now.
    #[test]
    fn what_was_proved_untrue_is_not_said_any_more() {
        let words = |key: &str| texts(&model(&known(Some(all_good())), key, NOW));
        let said = |key: &str, new: &str, old: &str| {
            let all = words(key);
            assert!(all.contains(new) && (old.is_empty() || !all.contains(old)), "{key}: {new}: {all}");
        };
        said("ipv6", "Where a card has no temporary address, it also reads that network's own setting.", "");
        said("ipv6", "Where a network's own settings, or a file of an administrator, turn temporary addresses off, they stay off.", "sets it again on every card");
        said("firewall", "The privacy service starts the firewall again if it was stopped, sets its default zone back, and tells you.", "puts its own rules back");
        said("firewall", "If one is closed on home networks while its switch is on, it stays closed, and this page can open it.", "");
        said("firewall", "Another port you open stays open, and this page asks if you want to keep it.", "");
        said("firewall", "while they are on. A port opened with another program can stay open.", "may not be rejected");
    }

    /// The words of the approved picture a2.
    #[test]
    fn a_computer_name_of_your_own_is_a_change_and_no_fault() {
        let entry = |name: &str, default: &str, chosen: &str, setup: &str| vec![[("id", "hostname"), ("scope", ""), ("in_use", name), ("default", default), ("chosen", chosen), ("setup", setup)]
            .into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()];
        let state = |settings| DashboardState { settings, ..all_good() };
        let mut k = known(Some(state(entry("asha-laptop", "nizho", "yes", "no"))));
        k.values = Some(("hostname".into(), vec![("Saved name".into(), "asha-laptop".into()), ("Name in use".into(), "asha-laptop".into())]));
        assert!(!attention(&k, NOW));
        let m = model(&k, "hostname", NOW);
        assert_eq!((m.head.title.as_str(), m.head.sub.as_str(), m.head.icon, m.head.warn), ("Computer name", "Changed from default. Checked 12 s ago.", "laptop", false));
        assert_eq!(m.body[..4], [
            Block::Text("Nizho keeps the name you give this computer, and leaves it out when it asks a network for an address.".into()),
            Block::Section("Now".into(), vec![Line::new("In use", "asha-laptop"), Line::new("Nizho's default", "nizho"), Line::new("Where it was set", "Outside Nizho Settings")]),
            Block::Buttons(vec![(Action::Name, "Use \u{201c}nizho\u{201d} again".into(), false)]),
            Block::Small("Asks for an administrator password.".into())]);
        let row = &m.list[1][2];
        assert_eq!((row.sub.as_deref(), row.mark), (Some("Changed from default"), Some(("ring", ""))));
        assert_eq!(model(&k, "overview", NOW).head.title, "5 of 6 in place, 1 changed");
        // Only the file was changed: the old name is still in use, and that is said.
        k.values.as_mut().unwrap().1[1].1 = "nizho".into();
        assert!(texts(&model(&k, "hostname", NOW)).contains("Saved name, in use after a restart"));
        // A name chosen in setup is not called Nizho's.
        let k = known(Some(state(entry("study", "kitchen", "yes", "yes"))));
        let all = texts(&model(&k, "hostname", NOW));
        assert!(all.contains("Chosen in setup") && !all.contains("Nizho's default\"") && all.contains("Use \u{201c}kitchen\u{201d} again"), "{all}");
        // The default, an old check, and a computer without a usable name offer no such button.
        for s in [state(entry("nizho", "nizho", "no", "no")), DashboardState { last_check: NOW - 600, ..state(entry("study", "nizho", "yes", "no")) }, DashboardState { hostname_privacy: false, ..all_good() }] {
            let all = texts(&model(&known(Some(s)), "hostname", NOW));
            assert!(!all.contains("Use \u{201c}"), "{all}");
        }
    }

    #[test]
    fn temporary_addresses_turned_off_are_a_change_with_the_way_back() {
        let entry = |more: &[(&str, &str)]| [("id", "ipv6"), ("chosen", "yes"), ("in_use", "off")].iter().chain(more).map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>();
        let long = "Sites and networks can recognise this computer by its IPv6 address for longer.";
        let mut k = known(Some(DashboardState { settings: vec![entry(&[("dev", "wlan0")])], ..all_good() }));
        k.networks = Some(in_use("Home"));
        k.values = Some(("ipv6".into(), vec![("Wi-Fi (wlan0)".into(), "No temporary address".into())]));
        assert!(!attention(&k, NOW));
        let m = model(&k, "ipv6", NOW);
        assert_eq!((m.head.title.as_str(), m.head.sub.as_str(), m.head.warn), ("Temporary IPv6 addresses", "Changed from default. Checked 12 s ago.", false));
        assert_eq!(m.body[..3], [
            Block::Text(format!("Temporary IPv6 addresses are off on \u{201c}Home\u{201d}. {long}")),
            Block::Section("Now".into(), vec![Line::new("On \u{201c}Home\u{201d}", "Off"), Line::new("Nizho's default", "On"),
                Line::new("Where it was set", "In the settings of \u{201c}Home\u{201d}"), Line::new("Wi-Fi (wlan0)", "No temporary address")]),
            Block::Buttons(vec![(Action::Ipv6, "Turn on again on \u{201c}Home\u{201d}".into(), false)])]);
        assert_eq!((m.list[1][3].sub.as_deref(), m.list[1][3].mark), (Some("Changed from default"), Some(("ring", ""))));
        // A file is the administrator's: said, and no button that could not undo it.
        let k = Known { networks: Some(in_use("Home")), ..known(Some(DashboardState { settings: vec![entry(&[("file", "/etc/sysctl.d/50-mine.conf")])], ..all_good() })) };
        let all = texts(&model(&k, "ipv6", NOW));
        assert!(all.contains(&format!("off for the whole computer. {long}")) && all.contains("in /etc/sysctl.d/50-mine.conf") && !all.contains("Turn on again"), "{all}");
        // The same for a file that names one card.
        let k = Known { networks: Some(in_use("Home")), ..known(Some(DashboardState { settings: vec![entry(&[("dev", "wlan0"), ("file", "/etc/sysctl.d/50-mine.conf")])], ..all_good() })) };
        let all = texts(&model(&k, "ipv6", NOW));
        assert!(all.contains(&format!("off on \u{201c}Home\u{201d}. {long}")) && all.contains("in /etc/sysctl.d/50-mine.conf") && !all.contains("Turn on again") && !all.contains("whole computer"), "{all}");
        // Set up, and this network has given none: no tick, no fault, nothing to turn on again.
        let none = [("id", "ipv6"), ("chosen", "no"), ("in_use", "none"), ("dev", "wlan0")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let mut k = known(Some(DashboardState { settings: vec![none], ..all_good() }));
        k.networks = Some(in_use("Home"));
        k.values = Some(("ipv6".into(), vec![("Wi-Fi (wlan0)".into(), "No temporary address".into())]));
        let m = model(&k, "ipv6", NOW);
        assert_eq!((m.head.sub.as_str(), m.head.warn, m.list[1][3].sub.as_deref(), m.list[1][3].mark), ("No temporary address. Checked 12 s ago.", false, Some("No temporary address"), None));
        let all = texts(&m);
        assert!(all.contains("this computer has none on \u{201c}Home\u{201d}. Some networks hand out the addresses themselves") && all.contains(long), "{all}");
        assert!(!all.contains("Turn on again") && !all.contains("Uses temporary IPv6 addresses that change over time."), "{all}");
        assert_eq!(model(&k, "overview", NOW).head.title, "5 of 6 settings in place");
        // On, or not confirmed: nothing of it.
        for s in [all_good(), DashboardState { ipv6_privacy: false, ..all_good() }] {
            assert!(!texts(&model(&known(Some(s)), "ipv6", NOW)).contains("for longer"));
        }
    }

    #[test]
    fn a_choice_that_is_missing_after_going_back_is_asked_about() {
        let entry = |id: &str, more: &[(&str, &str)]| [("id", id), ("chosen", "no")].iter().chain(more).map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>();
        let settings = vec![entry("hostname", &[("in_use", "nizho"), ("default", "nizho"), ("missing", "asha-laptop")]), entry("dns", &[("dev", "wlan0"), ("missing", "typed 192.168.1.5  plain")])];
        let k = Known { networks: Some(in_use("Home")), ..known(Some(DashboardState { settings: settings.clone(), ..all_good() })) };
        let m = model(&k, "hostname", NOW);
        assert_eq!(m.body[..2], [Block::Text("The name \u{201c}asha-laptop\u{201d} that this computer had before is not set now. Do you want it again?".into()),
            Block::Buttons(vec![(Action::Again, "Use \u{201c}asha-laptop\u{201d} again".into(), true), (Action::Forget, "Keep \u{201c}nizho\u{201d}".into(), false)])]);
        assert_eq!((m.list[1][2].sub.as_deref(), m.list[1][2].mark), (Some("Your choice is missing"), Some(("ring", ""))));
        let all = texts(&model(&k, "dns", NOW));
        assert!(all.contains("The DNS server 192.168.1.5 that was set for \u{201c}Home\u{201d} before") && all.contains("Use 192.168.1.5 again") && all.contains("Keep dns.quad9.net"), "{all}");
        assert!(!texts(&model(&k, "ipv6", NOW)).contains("Do you want it again"));
        // An old check, or the network is not known: no question that could be about something else.
        let old = known(Some(DashboardState { settings, last_check: NOW - 600, ..all_good() }));
        assert!(!texts(&model(&old, "hostname", NOW)).contains("Do you want it again") && !texts(&model(&old, "dns", NOW)).contains("Do you want it again"));
        assert_eq!(model(&old, "hostname", NOW).list[1][2].sub.as_deref(), Some("Not recently checked"));
        // Nothing is orange and nothing has a tick: there is something to decide.
        let m = model(&k, "overview", NOW);
        assert_eq!((m.head.title.as_str(), m.head.icon, m.head.warn), ("4 of 6 in place, 2 to decide", "ring", false));
        // The page itself says how the setting is now.
        assert_eq!((model(&k, "hostname", NOW).head.sub.as_str(), model(&k, "hostname", NOW).head.warn), ("Configured. Checked 12 s ago.", false));
        // An administrator gives this computer its name, and only the name asks for the password.
        assert_eq!(model(&k, "hostname", NOW).body[2], Block::Small(PASSWORD.into()));
        assert!(!texts(&model(&k, "dns", NOW)).contains(PASSWORD));
        // One that needs attention is counted there alone.
        let bad = Known { networks: Some(in_use("Home")), state: Some(DashboardState { hostname_privacy: false, ..k.state.clone().unwrap() }), ..known(None) };
        assert_eq!(model(&bad, "overview", NOW).head.title, "4 of 6 in place, 1 to decide, 1 needs attention");
    }

    #[test]
    fn a_port_closed_at_home_while_its_switch_is_on_is_said_and_can_be_opened() {
        let port = |scope: &str, of: &str, ports: &str, now: &str, saved: &str| -> HashMap<String, String> { [("id", "firewall"), ("in_use", now), ("for", of), ("ports", ports), ("saved", saved), ("port", scope), ("zones", "home"), ("chosen", "yes"), ("rest", "closed")].map(|(k, v)| (k.to_string(), v.to_string())).into() };
        let known = |good: bool, settings: Vec<HashMap<String, String>>| known(Some(DashboardState { firewall: good, phone_link_at_home: true, settings, ..all_good() }));
        let k = known(true, vec![port("ssh home", "Remote login", "22/tcp", "closed", "no")]);
        let m = model(&k, "firewall", NOW);
        assert_eq!((m.head.title.as_str(), m.head.warn, m.head.sub.as_str()), ("Firewall", false, "Changed from default. Checked 12 s ago."));
        assert_eq!(m.body[..5], [
            Block::Text("Port 22 (TCP) is closed on networks you marked as home, although Remote login is on. Other devices there can't connect to it. Nizho leaves it closed. To use Remote login there, open it here.".into()),
            Block::Buttons(vec![(Action::OpenPorts, "Open port 22 (TCP)".into(), true)]),
            Block::Small(PASSWORD.into()),
            Block::Section("Port 22 (TCP)".into(), vec![Line::new("Closed on", "Networks marked as home"), Line::new("Closed for", "Until opened again, also after a restart"), Line::new("Remote login", "On")]),
            Block::Section("Now".into(), vec![Line::new("Incoming connections", "Rejected, except what is on below"), Line::new("Phone linking on home networks", "On"), Line::new("Remote login on home networks", "On, port closed")]),
        ]);
        // The first page of Privacy says it at the switch too, and nothing is orange.
        let first = model(&k, "overview", NOW);
        assert!(texts(&first).contains("On, port closed") && !first.head.warn, "{}", texts(&first));
        // Until the restart; and one that only closes with it.
        let one = |now: &str, saved: &str| texts(&model(&known(true, vec![port("kdeconnect home", "Phone linking", "1714-1764/tcp 1714-1764/udp", now, saved)]), "firewall", NOW));
        assert!(one("closed", "yes").contains("Until the next restart") && one("closed", "yes").contains("Open ports 1714 to 1764 (TCP and UDP)"));
        let later = one("open", "no");
        assert!(later.contains("Ports 1714 to 1764 (TCP and UDP) are set to close on networks you marked as home after the next restart, although Phone linking is on. Nizho does not change that. To use Phone linking there after the restart, keep them open here."), "{later}");
        assert!(later.contains("Keep ports 1714 to 1764 (TCP and UDP) open") && later.contains("From the next restart") && !later.contains("port closed"));
        // Beside a port away from home, which needs attention: one row of buttons, and each says which port.
        let mut away = port("22/tcp", "Remote login", "22/tcp", "open", "no");
        (away.insert("zones".into(), "away".into()), away.insert("chosen".into(), "no".into()));
        let m = model(&known(false, vec![away.clone(), port("kdeconnect home", "Phone linking", "1714-1764/tcp 1714-1764/udp", "closed", "no")]), "firewall", NOW);
        assert!(m.body.contains(&Block::Buttons(vec![(Action::ClosePorts, "Close".into(), true), (Action::OpenPorts, "Open ports 1714 to 1764 (TCP and UDP)".into(), false), (Action::ShowActivity, "Show activity".into(), false)])), "{:?}", m.body);
        // An old check says nothing about ports.
        let mut old = k;
        old.state.as_mut().unwrap().last_check = NOW - 600;
        assert!(!texts(&model(&old, "firewall", NOW)).contains("is closed on networks"));
    }

    #[test]
    fn an_open_port_of_a_switch_that_is_on_is_shown_and_can_be_closed() {
        let port = |scope: &str, of: &str, ports: &str, now: &str, saved: &str| [("id", "firewall"), ("in_use", now), ("for", of), ("ports", ports), ("saved", saved), ("scope", scope)].map(|(k, v)| (k.to_string(), v.to_string())).into();
        let firewall = |settings: Vec<HashMap<String, String>>| model(&known(Some(DashboardState { firewall: false, settings, ..all_good() })), "firewall", NOW);
        let m = firewall(vec![port("22/tcp", "Remote login", "22/tcp", "open", "no")]);
        assert_eq!((m.head.title.as_str(), m.head.warn), ("Firewall needs attention", true));
        assert_eq!(m.body[..5], [
            Block::Text("Port 22 (TCP) is open on networks you have not marked as home, so other computers there can try to connect. The switch for Remote login opens it on home networks only.".into()),
            Block::Text("The switch in Settings does not open it there. Nizho leaves it open. If you do not need it on other networks, close it here.".into()),
            Block::Buttons(vec![(Action::ClosePorts, "Close".into(), true), (Action::ShowActivity, "Show activity".into(), false)]),
            Block::Small(PASSWORD.into()),
            Block::Section("Port 22 (TCP)".into(), vec![Line::new("Open on", "Networks not marked as home"), Line::new("Open for", "Until the next restart"), Line::new("Remote login opens it on", "Home networks only")])]);
        let all = texts(&firewall(vec![port("kdeconnect", "Phone linking", "1714-1764/tcp 1714-1764/udp", "open", "yes"), port("ssh", "Remote login", "22/tcp", "closed", "yes")]));
        assert!(all.contains("Ports 1714 to 1764 (TCP and UDP) are open on networks") && all.contains("Until it is closed, also after a restart"), "{all}");
        assert!(all.contains("Port 22 (TCP) is set to open after a restart") && all.contains("From the next restart"), "{all}");
        assert!(all.contains("The switch in Settings does not open them there. Nizho leaves them open. If you do not need them on other networks, close them here."), "{all}");
        assert_eq!(port_words("1714/tcp 1716/udp"), "Ports 1714 (TCP), 1716 (UDP)");
        // Beside another port the buttons say which is which.
        let mut other: HashMap<String, String> = port("8080/tcp away", "", "8080/tcp", "open", "no");
        other.remove("for");
        other.insert("port".into(), "8080/tcp away".into());
        let m = firewall(vec![port("22/tcp", "Remote login", "22/tcp", "open", "no"), other]);
        assert!(m.body.contains(&Block::Buttons(vec![(Action::KeepOpen, "Keep open until restart".into(), true), (Action::ClosePorts, "Close port 22 (TCP)".into(), false), (Action::ShowActivity, "Show activity".into(), false)])), "{:?}", m.body);
        // Nothing to close: the usual words and button.
        let all = texts(&firewall(vec![]));
        assert!(all.contains("Re-apply settings") && !all.contains("Close"), "{all}");
    }

    /// One of the other open ports, as nizhod publishes it.
    fn open_port(port: &str, zones: &str, saved: &str, kept: &str) -> HashMap<String, String> {
        [("id", "firewall"), ("in_use", "open"), ("ports", port), ("port", &format!("{port} {zones}")), ("zones", zones), ("saved", saved), ("chosen", kept), ("rest", "closed")].map(|(k, v)| (k.to_string(), v.to_string())).into()
    }

    #[test]
    fn another_open_port_is_asked_about_as_in_the_approved_pictures() {
        let page = |kept: bool, settings: Vec<HashMap<String, String>>| model(&known(Some(DashboardState { firewall: kept, phone_link_at_home: true, settings, ..all_good() })), "firewall", NOW);
        // c1: it closes with the restart.
        let m = page(false, vec![open_port("8080/tcp", "away", "no", "no")]);
        let now = |first: Vec<Line>| Block::Section("Now".into(), first.into_iter().chain([Line::new("Other incoming connections", "Rejected, except what is on below"), Line::new("Phone linking on home networks", "On"), Line::new("Remote login on home networks", "Off")]).collect());
        assert_eq!((m.head.title.as_str(), m.head.sub.as_str()), ("Firewall needs attention", "Checked 12 s ago."));
        assert_eq!(m.body[..6], [
            Block::Text("Port 8080 (TCP) is open, and Nizho Settings did not open it. On networks you have not marked as home, other computers can try to connect to it. Nizho can't tell which app uses it.".into()),
            Block::Text("Nizho leaves it open. If you or an app you use opened it, keep it, and Nizho stops asking about it until the restart. If not, restart the computer, and the port closes, unless an app opens it again.".into()),
            Block::Buttons(vec![(Action::KeepOpen, "Keep open until restart".into(), true), (Action::ShowActivity, "Show activity".into(), false)]),
            Block::Small(PASSWORD.into()),
            Block::Section("Port 8080 (TCP)".into(), vec![Line::new("Open on", "Networks not marked as home"), Line::new("Open for", "Until the next restart"), Line::new("Where it was set", "Outside Nizho Settings")]),
            now(vec![])]);
        // c3: it stays after a restart.
        let m = page(false, vec![open_port("8080/tcp", "away", "yes", "no")]);
        assert_eq!(m.body[1..3], [
            Block::Text("Nizho leaves it open. If you or an app you use opened it, keep it, and Nizho stops asking about it. This page can't close it yet. To close it, use the app or command that opened it.".into()),
            Block::Buttons(vec![(Action::KeepOpen, "Keep open".into(), true), (Action::ShowActivity, "Show activity".into(), false)])]);
        assert!(texts(&m).contains("Until it is closed, also after a restart"));
        // c2: kept.
        let m = page(true, vec![open_port("8080/tcp", "away", "no", "yes")]);
        assert_eq!((m.head.title.as_str(), m.head.sub.as_str(), m.head.warn, m.list[1][5].mark, m.list[1][5].sub.as_deref()), ("Firewall", "Changed from default. Checked 12 s ago.", false, Some(("ring", "")), Some("Changed from default")));
        assert_eq!(m.body[..3], [
            Block::Text("Port 8080 (TCP) is open, and you kept it open. On networks you have not marked as home, other computers can try to connect to it. Nizho can't tell which app uses it.".into()),
            Block::Text("To go back to the default, restart the computer. The port closes with the restart, unless an app opens it again.".into()),
            now(vec![Line::new("In use", "Port 8080 (TCP) is open"), Line::new("Nizho's default", "Port 8080 (TCP) is closed"), Line::new("Where it was set", "Outside Nizho Settings, then kept here"), Line::new("Open on", "Networks not marked as home"), Line::new("Open for", "Until the next restart")])]);
        // Several: one question at a time, and each has its lines. Only what is named is kept.
        let state = DashboardState { firewall: false, settings: vec![open_port("8080/tcp", "away", "yes", "no"), open_port("9000/udp", "away home", "no", "no"), open_port("5000/tcp", "home", "no", "no"), open_port("7000/tcp", "home", "no", "yes")], ..all_good() };
        assert_eq!(asked_about(&state), (vec!["9000/udp away home".into(), "5000/tcp home".into()], false));
        let all = texts(&model(&known(Some(state)), "firewall", NOW));
        for said in ["Ports 9000 (UDP), 5000 (TCP) are open, and Nizho Settings did not open them. On the networks you use, other computers can try to connect to them.", "and the ports close, unless an app opens them again.", "Every network", "Networks marked as home", "Port 7000 (TCP)", "then kept here"] {
            assert!(all.contains(said), "{said}: {all}");
        }
        // A range that reaches the port of a switch that is off: said before the button, and for a kept one.
        let wide = |port: &str, covers: &str, kept: &str| { let mut p = open_port(port, "away", "no", kept); p.insert("covers".into(), covers.into()); p };
        let m = page(false, vec![wide("20-25/tcp", "Remote login=22/tcp", "no")]);
        assert_eq!(m.body[1], Block::Text("This includes the port for Remote login, which is off in Settings.".into()));
        assert!(matches!(m.body[3], Block::Buttons(_)), "{:?}", m.body);
        let all = texts(&page(false, vec![wide("1-65535/tcp", "Phone linking=1714-1764/tcp, Remote login=22/tcp", "no"), wide("1-65535/udp", "Phone linking=1714-1764/udp", "no")]));
        assert!(all.contains("This includes ports for Phone linking and the port for Remote login, which are off in Settings."), "{all}");
        assert!(texts(&page(true, vec![wide("1700-1720/udp", "Phone linking=1714-1764/udp", "yes")])).contains("This includes ports for Phone linking, which is off in Settings."));
        assert!(!texts(&page(false, vec![open_port("8080/tcp", "away", "no", "no")])).contains("This includes"));
        // The switch is on, for home networks: the range makes it reachable on the others too.
        let m = page(false, vec![wide("20-25/tcp", "Remote login@22/tcp", "no")]);
        assert_eq!(m.body[1], Block::Text("This includes the port for Remote login, which Settings opens on home networks only.".into()));
        let all = texts(&page(false, vec![wide("1-65535/tcp", "Phone linking=1714-1764/tcp, Remote login@22/tcp", "no")]));
        assert!(all.contains("This includes ports for Phone linking, which is off in Settings.") && all.contains("This includes the port for Remote login, which Settings opens on home networks only."), "{all}");
        // Saved and not open before the restart: said as it is, asked about after the ones that are open.
        let waits = |port: &str, kept: &str| { let mut p = open_port(port, "home", "yes", kept); p.insert("in_use".into(), "closed".into()); p };
        let m = page(false, vec![waits("9000/udp", "no")]);
        assert_eq!(m.body[..5], [
            Block::Text("Port 9000 (UDP) is set to open after the next restart, and Nizho Settings did not set that. On networks you marked as home, other computers can then try to connect to it. Nizho can't tell which app uses it.".into()),
            Block::Text("Nizho changes nothing. If you or an app you use set that, keep it, and Nizho stops asking about it. This page can't close it yet. To close it, use the app or command that set that.".into()),
            Block::Buttons(vec![(Action::KeepOpen, "Keep open".into(), true), (Action::ShowActivity, "Show activity".into(), false)]),
            Block::Small(PASSWORD.into()),
            Block::Section("Port 9000 (UDP)".into(), vec![Line::new("Open on", "Networks marked as home"), Line::new("Open for", "From the next restart"), Line::new("Where it was set", "Outside Nizho Settings")])]);
        let state = DashboardState { firewall: false, settings: vec![waits("9000/udp", "no"), open_port("8080/tcp", "away", "yes", "no")], ..all_good() };
        assert_eq!(asked_about(&state), (vec!["8080/tcp away".into()], true));
        let m = page(true, vec![waits("9000/udp", "yes")]);
        assert_eq!(m.body[..3], [
            Block::Text("Port 9000 (UDP) is set to open after the next restart, and you kept that. On networks you marked as home, other computers can then try to connect to it. Nizho can't tell which app uses it.".into()),
            Block::Text("To go back to the default, use the app or command that set that.".into()),
            now(vec![Line::new("After the next restart", "Port 9000 (UDP) is open"), Line::new("Nizho's default", "Port 9000 (UDP) is closed"), Line::new("Where it was set", "Outside Nizho Settings, then kept here"), Line::new("Open on", "Networks marked as home"), Line::new("Open for", "From the next restart")])]);
        let all = texts(&page(true, vec![waits("9000/udp", "yes"), open_port("8080/tcp", "away", "yes", "yes")]));
        assert!(all.contains("Port 8080 (TCP) is open, and you kept it open.") && all.contains("Port 9000 (UDP) is set to open after the next restart, and you kept that."), "{all}");
        // Something else is wrong too: nothing is said about the other connections.
        let mut port = open_port("8080/tcp", "away", "no", "no");
        port.insert("rest".into(), "unknown".into());
        let all = texts(&page(false, vec![port]));
        assert!(!all.contains("Other incoming connections") && all.contains("Not confirmed"), "{all}");
    }

    #[test]
    fn what_nizho_keeps_is_said_as_it_is() {
        let words = |key: &str| texts(&model(&known(Some(all_good())), key, NOW));
        assert!(words("hostname").contains("Nizho keeps the name you give this computer"));
        assert!(words("dns").contains("A DNS server set for one network is used only while that network carries the traffic and its automatic DNS is off. It then also gets the names used over a second network."));
    }

    #[test]
    fn a_card_has_a_temporary_address_only_when_the_kernel_lists_one() {
        // address, card number, prefix, scope, flags (01 is temporary), card
        let table = "fe800000000000000000000000000001 02 40 20 80   wlan0\n\
                     20010db8000000000000000000000001 02 40 00 00   wlan0\n\
                     20010db800000000000000000000beef 02 40 00 01   wlan0\n\
                     fe800000000000000000000000000002 03 40 20 80    eth0\n\
                     20010db8000000000000000000000002 03 40 00 00    eth0\n\
                     fe800000000000000000000000000003 04 40 20 80    usb0\n\
                     00000000000000000000000000000001 01 80 10 80      lo\n";
        assert_eq!(address_words(Some(table), "wlan0"), "Temporary address present");
        assert_eq!(address_words(Some(table), "eth0"), "No temporary address");
        // Every card makes a link address (fe80) for itself: the network gave this one none.
        assert_eq!(address_words(Some(table), "usb0"), "No IPv6 address from this network");
        assert_eq!(address_words(Some(table), "eth1"), "No IPv6 address from this network");
        assert_eq!(address_words(None, "wlan0"), "Not read");
    }

    #[test]
    fn off_is_said_only_while_the_firewall_is_confirmed() {
        let ends = |state: DashboardState, open: &str| {
            let m = model(&known(Some(state)), open, NOW);
            let mut out = Vec::new();
            for b in m.body.iter().chain(m.side.iter().map(|s| &s.0)) {
                match b {
                    Block::Section(_, lines) => out.extend(lines.iter().filter(|l| l.title.ends_with("on home networks")).map(|l| l.end.clone())),
                    Block::Links(title, links) if title == "Home network access" => out.extend(links.iter().map(|l| l.2.clone())),
                    _ => {}
                }
            }
            out
        };
        for open in ["firewall", "overview"] {
            assert_eq!(ends(all_good(), open), ["Off", "Off"], "{open}");
            assert_eq!(ends(DashboardState { remote_login_at_home: true, ..all_good() }, open), ["Off", "On"], "{open}");
            assert_eq!(ends(DashboardState { firewall: false, ..all_good() }, open), ["Not confirmed", "Not confirmed"], "{open}");
        }
        // On is not known either once the check is old.
        assert_eq!(ends(DashboardState { last_check: NOW - 600, remote_login_at_home: true, ..all_good() }, "overview"), ["Not confirmed", "Not confirmed"]);
    }

    #[test]
    fn a_firewall_that_needs_attention_does_not_promise_that_reapply_helps() {
        let unconfirmed = known(Some(DashboardState { firewall: false, hostname_privacy: false, ..all_good() }));
        let all = texts(&model(&unconfirmed, "firewall", NOW));
        assert!(all.contains("Nizho could not confirm the firewall's rules. One reason can be a port opened with another program. Nizho can leave such a port open, and Re-apply settings may not close it."), "{all}");
        assert!(!all.contains("Try Re-apply settings below"), "{all}");
        // The other settings keep theirs.
        assert!(texts(&model(&unconfirmed, "hostname", NOW)).contains("Try Re-apply settings below"));
    }

    #[test]
    fn rejected_is_not_said_alone_while_something_is_open_at_home() {
        let value = |phone: bool, remote: bool| {
            let m = model(&known(Some(DashboardState { phone_link_at_home: phone, remote_login_at_home: remote, ..all_good() })), "firewall", NOW);
            m.body.iter().find_map(|b| match b {
                Block::Section(_, lines) => lines.iter().find(|l| l.title == "Incoming connections").map(|l| l.end.clone()),
                _ => None,
            }).expect("the line")
        };
        assert_eq!(value(false, false), "Rejected");
        for (phone, remote) in [(true, false), (false, true), (true, true)] {
            assert_eq!(value(phone, remote), "Rejected, except what is on below");
        }
        let all = texts(&model(&known(Some(DashboardState { transfer_port: true, ..all_good() })), "firewall", NOW));
        assert!(all.contains("Rejected, except one port that Phone Transfer has open now"), "{all}");
        assert!(all.contains("while they are on, and one port that Phone Transfer has open now."), "{all}");
        assert!(!texts(&model(&known(Some(all_good())), "firewall", NOW)).contains("Phone Transfer has open"));
    }

    #[test]
    fn the_list_of_what_is_recorded_says_it_is_not_all_of_it() {
        let mut k = known(Some(all_good()));
        k.events = Some(Ok(Vec::new()));
        assert!(texts(&model(&k, "activity", NOW)).contains("Among other things:"));
    }
}
