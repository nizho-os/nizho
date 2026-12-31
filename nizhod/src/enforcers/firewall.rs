use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use nizho_shell_common::send_port::{is_rule as is_send_rule, Opening, SendPort};
use tokio::time::Instant;

use crate::config::Config;
use crate::error::NizhodError;
use crate::firewalld_ask::{Asked, Firewalld};
use crate::record::{Entry, Is, Store};
use crate::state::SharedState;
use super::AsyncEnforcer;

/// The Nizho zone (shipped in /usr/lib/firewalld/zones/nizho.xml): rejects
/// unsolicited incoming connections; replies to the computer's own
/// connections are still allowed. Every network the user has not marked as
/// home uses it. Its one exception is the port of a Phone Transfer that is running.
const ZONE: &str = "nizho";

/// The zone of networks the user marked as home (NetworkManager sets
/// connection.zone; see nizho-home-network). The same rules as `nizho`, plus
/// `MDNS`, and the exceptions below while the user has turned them on.
const HOME: &str = "nizho-home";

/// The zone NetworkManager uses for a network this computer shares (a hotspot or a shared cable).
/// Nizho ships its own definition (system/firewalld/nm-shared.xml): DHCP and DNS only.
const SHARED: &str = "nm-shared";

/// Where firewalld saves a zone once something changed it. Without the file there the zone is as
/// shipped, so it has no saved rich rule to look for.
const SAVED_ZONES: &str = "/etc/firewalld/zones";

/// An incoming opening the user can allow, on home networks only.
struct Exception {
    /// firewalld's service name.
    service: &'static str,
    /// What that service must be defined as; a widened definition is unconfirmed.
    ports: &'static [&'static str],
    /// Holds the word "on" while the user allows it (written by the helper).
    flag: PathBuf,
    /// What it is for, the name of its switch in Settings, and the page and address where that is.
    what: &'static str,
    switch: &'static str,
    page: &'static str,
    address: &'static str,
}

/// firewalld's own service for KDE Connect: 1714-1764 tcp and udp.
const KDECONNECT: &str = "kdeconnect";
pub const KDECONNECT_PORTS: &[&str] = &["1714-1764/tcp", "1714-1764/udp"];
/// firewalld's own service for the SSH server.
const SSH: &str = "ssh";
pub const SSH_PORTS: &[&str] = &["22/tcp"];

/// firewalld's own service for finding printers and other devices: 5353 udp, to the two mDNS group addresses only.
/// Always allowed on home networks, and never needed: somebody who takes it out keeps it out.
const MDNS: &str = "mdns";
/// The home zone's description in the file of the image, and the one it had before MDNS came in. firewalld saves
/// the whole zone once something changed it, and the saved copy hides the file of the image.
const HOME_TEXT: &str = "Networks marked as home. Rejects incoming connections this computer did not ask for, except phone linking and remote login while you have them on, and the messages by which printers and other devices are found (mDNS).";
const HOME_TEXT_BEFORE: &str = "Networks marked as home. Rejects incoming connections this computer did not ask for, except phone linking and remote login while you have them on.";
/// The line in the list of changes.
const PRINTERS: &str = "Printers and other devices can be found on home networks now";

const SET_UP: &str = "/var/lib/nizho-firstboot-done";
const NETWORKS: &str = "/etc/NetworkManager/system-connections";

/// (category, event, text, what the person is told and the page of Settings the notice opens)
type EventLog = Arc<dyn Fn(&str, &str, &str, Option<(&str, &str)>) + Send + Sync>;

/// The full firewall-cmd check runs when firewalld reports a change and at least this often.
pub const FULL_CHECK_EVERY: Duration = Duration::from_secs(600);
/// While nobody is listening for firewalld's signals, the full check runs this often instead.
pub const UNWATCHED_CHECK_EVERY: Duration = Duration::from_secs(60);

/// What one full check found.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    confirmed: bool,
    /// False when a firewall-cmd call failed or took too long, so nothing is known.
    answered: bool,
    /// The answers themselves, when they show something no repair can fix (`AsyncEnforcer::finding`).
    seen: Option<String>,
    /// Nothing but the ports in `left` keeps it from being confirmed.
    rest: bool,
    /// `MDNS` is let in on home networks now.
    printers: bool,
}

/// The last full check: when it ran, what it found, and what the flag files and Phone Transfer allowed then.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LastCheck {
    at: Instant,
    found: Found,
    allowed: Option<Vec<&'static str>>,
    opening: Option<Opening>,
}

/// Does this minute's observation need the full firewall-cmd check? Yes when firewalld reported a
/// change, there is no earlier result, the earlier check got no answer (a slow firewalld sends no
/// signal when it is ready), the flag files now say something else, or it is `every` old.
fn needs_full_check(last: Option<&LastCheck>, now: Instant, changed: bool,
                    allowed: &Option<Vec<&'static str>>, every: Duration) -> bool {
    match last {
        None => true,
        Some(l) => changed || !l.found.answered || &l.allowed != allowed || now.duration_since(l.at) >= every,
    }
}

/// Whether "1716/tcp" or "1714-1720/tcp" lies in "1714-1764/tcp".
fn within(port: &str, range: &str) -> bool {
    matches!((read_port(port), read_port(range)), (Some(p), Some(r)) if p.2 == r.2 && r.0 <= p.0 && p.0 <= p.1 && p.1 <= r.1)
}

/// (1714, 1764, "tcp") for "1714-1764/tcp".
fn read_port(text: &str) -> Option<(u16, u16, &str)> {
    let (ports, kind) = text.split_once('/')?;
    let (from, to) = ports.split_once('-').unwrap_or((ports, ports));
    Some((from.parse().ok()?, to.parse().ok()?, kind))
}

/// Whether "20-25/tcp" holds at least one port of "22/tcp".
fn holds(range: &str, port: &str) -> bool {
    matches!((read_port(range), read_port(port)), (Some(r), Some(p)) if p.2 == r.2 && r.0 <= r.1 && p.0 <= p.1 && r.0 <= p.1 && p.0 <= r.1)
}

/// Whether --list-services or --list-all names this service.
fn lists_service(answer: &str, service: &str) -> bool {
    let list = answer.lines().find_map(|l| l.trim().strip_prefix("services:")).unwrap_or(answer);
    list.split_whitespace().any(|s| s == service)
}

/// The open ports --list-all names, as "8080/tcp".
fn ports_in(answer: &str) -> impl Iterator<Item = &str> {
    answer.lines().find_map(|l| l.trim().strip_prefix("ports:")).unwrap_or("").split_whitespace()
}

/// A --list-all answer with one more service.
fn with_service(answer: &str, service: &str) -> String {
    answer.lines().map(|l| if l.trim().starts_with("services:") { format!("{l} {service}\n") } else { format!("{l}\n") }).collect()
}

/// The answers `check` collected (in its order) as they would be without these ports, and with the ones
/// that are closed although their switch is on.
fn without<'a>(answers: &[String], ports: impl Iterator<Item = &'a Left>) -> Vec<String> {
    let mut out = answers.to_vec();
    for l in ports {
        let out_of = |text: &str, field: &str| text.lines().map(|line| match line.trim().strip_prefix(field) {
            Some(list) => format!("  {field} {}\n", list.split_whitespace().filter(|w| *w != l.name).collect::<Vec<_>>().join(" ")),
            None => format!("{line}\n"),
        }).collect::<String>();
        let field = if l.name.contains('/') { "ports:" } else { "services:" };
        if l.shut() {
            // As if it were open there.
            if !lists_service(&out[2], &l.name) { out[2] = with_service(&out[2], &l.name); }
            if !lists_service(&out[8], &l.name) { out[8] = format!("{} {}", out[8].trim_end(), l.name); }
            continue;
        }
        if l.zones.contains("away") {
            out[1] = out_of(&out[1], field);
            out[7] = out[7].split_whitespace().filter(|w| *w != l.name).collect::<Vec<_>>().join(" ");
        }
        if l.zones.contains("home") { out[2] = out_of(&out[2], field); }
    }
    out
}

/// firewall-cmd's answers with the words of each line sorted: firewalld keeps some lists as sets.
fn in_order(text: &str) -> String {
    text.lines().map(|l| {
        let mut words: Vec<&str> = l.split_whitespace().collect();
        words.sort_unstable();
        words.join(" ") + "\n"
    }).collect()
}

pub struct FirewallEnforcer {
    firewall_cmd: String,
    /// firewalld on the system bus. What can be asked there is asked there; `firewall-cmd` is started for
    /// every change, and for a question firewalld did not answer in a way that can be read.
    bus: Option<Firewalld>,
    nft: String,
    firewalld_conf: PathBuf,
    systemctl: String,
    home_network: String,
    exceptions: Vec<Exception>,
    send_port: SendPort,
    saved_zones: PathBuf,
    /// The file that is there once setup is finished, and NetworkManager's saved networks.
    set_up: PathBuf,
    networks: PathBuf,
    log: EventLog,
    /// Set when firewalld reported a change; the next observation runs the full check.
    changed: Arc<AtomicBool>,
    last: Mutex<Option<LastCheck>>,
    full_every: Duration,
    /// True while the watcher is subscribed to firewalld's signals.
    watching: Arc<AtomicBool>,
    unwatched_every: Duration,
    /// The ports of an exception the last check found open by their number where they may not be.
    by_hand: Mutex<Vec<ByHand>>,
    /// The same where their switch is on, on networks that are not marked as home: left open and shown.
    left: Mutex<Vec<Left>>,
    record: Store,
    /// This start of the computer: a port that closes with it is kept for as long.
    boot: String,
    /// How long firewalld gets to stop or start by itself before it is looked at again.
    look_again: Duration,
    /// The exceptions Nizho itself closed, their switch being off, and when: a switch that is turned on
    /// opens the port first and says "on" a moment later, and a check can come in between.
    closed_here: Mutex<HashMap<&'static str, Instant>>,
    /// What was told, and when: a program that opens a port again and again makes one notice.
    told: Mutex<HashMap<String, Instant>>,
}

/// A port of an exception, opened by its number and not as the service: (exception, zone, "22/tcp").
type ByHand = (usize, &'static str, String);

/// A port somebody else opened, so it is left open, shown and told once: the one of an exception on
/// networks not marked as home while its switch is on, or any other. With `of` and "home" it is the other way
/// round: the port of a switch that is on, closed on home networks by somebody else. It is left closed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Left {
    /// The exception it belongs to.
    of: Option<usize>,
    /// "22/tcp", or the exception's service.
    name: String,
    /// On networks not marked as home, on home networks, or on both.
    zones: &'static str,
    /// The person said that this one stays open.
    kept: bool,
    /// In the rules in use, and in the saved ones.
    now: bool,
    saved: bool,
}

impl Left {
    /// Closed on home networks, now or from the next restart, although its switch is on.
    fn shut(&self) -> bool { self.of.is_some() && self.zones == "home" }

    fn scope(&self) -> String { if self.shut() { format!("{} home", self.name) } else if self.of.is_some() { self.name.clone() } else { format!("{} {}", self.name, self.zones) } }
}

/// "Port 8080 (TCP)" for "8080/tcp".
fn port_name(port: &str) -> String {
    let (range, kind) = port.split_once('/').unwrap_or((port, ""));
    match range.split_once('-') {
        Some((from, to)) => format!("Ports {from} to {to} ({})", kind.to_uppercase()),
        None => format!("Port {range} ({})", kind.to_uppercase()),
    }
}

/// What a flag file says. Only the word `on` (surrounding whitespace
/// ignored) allows the exception; a missing file or any other content is
/// off. A file that exists but cannot be read leaves consent unknown, which
/// is treated as off for enforcement and is never reported as confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flag { On, Off, Unreadable }

fn read_flag(path: &Path) -> Flag {
    match std::fs::read(path) {
        Ok(bytes) if String::from_utf8_lossy(&bytes).trim() == "on" => Flag::On,
        Ok(_) => Flag::Off,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Flag::Off,
        Err(_) => Flag::Unreadable,
    }
}

impl FirewallEnforcer {
    pub fn new(cfg: &Config) -> Self {
        let mut new = Self::with_parts("firewall-cmd", &cfg.phone_link.state_path, &cfg.remote_login.state_path,
                                       Arc::new(crate::log::log_put_back));
        new.bus = Some(Firewalld::new(crate::firewalld_watch::system_connector()));
        new
    }

    fn with_parts(firewall_cmd: &str, phone_flag: &str, ssh_flag: &str, log: EventLog) -> Self {
        let exceptions = vec![
            Exception {
                service: KDECONNECT,
                ports: KDECONNECT_PORTS,
                flag: phone_flag.into(),
                what: "phone linking",
                switch: "Phone linking",
                page: "Devices",
                address: "Devices/phone",
            },
            Exception {
                service: SSH,
                ports: SSH_PORTS,
                flag: ssh_flag.into(),
                what: "remote login",
                switch: "Remote login",
                page: "Advanced",
                address: "Advanced",
            },
        ];
        let send_port = SendPort::default();
        Self { firewall_cmd: firewall_cmd.into(), bus: None, nft: "nft".into(), firewalld_conf: "/etc/firewalld/firewalld.conf".into(), systemctl: "systemctl".into(), home_network: "/usr/libexec/nizho-home-network".into(), exceptions, send_port,
               saved_zones: SAVED_ZONES.into(), set_up: SET_UP.into(), networks: NETWORKS.into(), log,
               changed: Arc::new(AtomicBool::new(false)), last: Mutex::new(None), full_every: FULL_CHECK_EVERY,
               watching: Arc::new(AtomicBool::new(false)), unwatched_every: UNWATCHED_CHECK_EVERY,
               by_hand: Mutex::default(), left: Mutex::default(), record: crate::record::store(),
               boot: std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().into(), look_again: Duration::from_millis(500), closed_here: Mutex::default(), told: Mutex::default() }
    }

    /// The flag the firewalld watcher sets to say "check now".
    /// The flag the watcher keeps true while it is subscribed.
    pub fn watching_flag(&self) -> Arc<AtomicBool> { self.watching.clone() }

    /// How old the last full check may get: ten minutes with the watcher up, a minute without it.
    fn check_every(&self) -> Duration {
        if self.watching.load(Ordering::SeqCst) { self.full_every } else { self.unwatched_every }
    }

    pub fn changed_flag(&self) -> Arc<AtomicBool> { self.changed.clone() }

    /// Are firewalld's rules for incoming connections in the kernel? firewalld itself only tells what it once set,
    /// and rules removed past it (`nft flush ruleset`) send no signal. `None`: that can not be told, or firewalld
    /// is set to another way of making rules.
    async fn in_kernel(&self) -> Option<bool> {
        let conf = std::fs::read_to_string(&self.firewalld_conf).unwrap_or_default();
        if conf.lines().any(|l| l.split_once('=').is_some_and(|(k, v)| k.trim() == "FirewallBackend" && v.trim() != "nftables")) { return None; }
        let out = crate::command::run_any_exit(&self.nft, &["list", "chain", "inet", "firewalld", "filter_INPUT"], Duration::from_secs(5)).await.ok()?;
        if out.status.success() { return Some(chain_rejects(&String::from_utf8_lossy(&out.stdout))); }
        String::from_utf8_lossy(&out.stderr).contains("No such file or directory").then_some(false)
    }

    /// `in_kernel`, but not fooled by the moment in which firewalld replaces its rules.
    async fn rules_are_gone(&self) -> bool {
        if self.in_kernel().await != Some(false) { return false; }
        tokio::time::sleep(self.look_again).await;
        self.in_kernel().await == Some(false)
    }

    /// Lets firewalld put its rules into the kernel again.
    async fn load_rules_again(&self) -> Result<(), NizhodError> {
        if !self.rules_are_gone().await { return Ok(()); }
        self.fw(&["--reload"]).await?;
        let restarted = match self.in_kernel().await {
            Some(false) => crate::command::run(&self.systemctl, &["restart", "firewalld"]).await.map(drop),
            _ => Ok(()),
        };
        self.check_home_cables();
        restarted?;
        if self.in_kernel().await == Some(false) {
            return Err(NizhodError::Enforce("the firewall's rules are still missing".into()));
        }
        self.put_back("The firewall's rules were missing, so Nizho loaded them again", "The rules of the firewall were missing. Nizho loaded them again.", "Privacy/firewall");
        Ok(())
    }

    /// firewalld started its cards anew, so a cable at home does not count as home until its address is renewed.
    /// `check` moves it back at once. It runs beside the repair, which has its own time limit, and its failure
    /// changes nothing there: NetworkManager runs it again with the next connection.
    fn check_home_cables(&self) {
        let program = self.home_network.clone();
        tokio::spawn(async move {
            // Longer than the 30 s the script waits for another check to end.
            if let Err(e) = crate::command::run_within(&program, &["check"], Duration::from_secs(45)).await {
                tracing::warn!("home networks not checked after the firewall's restart: {e}");
            }
        });
    }

    /// firewalld's answer in the words of `firewall-cmd`. A question is put to firewalld itself where that
    /// is possible (firewalld_ask.rs): `firewall-cmd` is a Python program, and a full check needs twelve answers.
    async fn fw(&self, args: &[&str]) -> Result<String, NizhodError> {
        if let Some(bus) = &self.bus {
            match bus.answer(args).await {
                Asked::Answer(text) => return Ok(text),
                // firewall-cmd would wait for the same firewalld, and the check has no time left for both.
                Asked::Late => return Err(NizhodError::Enforce("firewalld took too long to answer".into())),
                Asked::Not => {}
            }
        }
        let out = crate::command::run_patient(&self.firewall_cmd, args).await?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Services of a zone, runtime or permanent configuration.
    async fn zone_services(&self, zone: &str, permanent: bool) -> Result<Vec<String>, NizhodError> {
        let z = format!("--zone={zone}");
        let mut args = vec![z.as_str(), "--list-services"];
        if permanent { args.insert(0, "--permanent"); }
        Ok(self.fw(&args).await?.split_whitespace().map(str::to_owned).collect())
    }

    /// Removes a service from a zone, in use first, then saved. `done` is set as soon as one is out, also
    /// when the next command fails.
    async fn remove_from(&self, zone: &str, service: &str, done: &mut bool) -> Result<(), NizhodError> {
        let z = format!("--zone={zone}");
        let remove = format!("--remove-service={service}");
        if self.zone_services(zone, false).await?.iter().any(|s| s == service) {
            self.fw(&[&z, &remove]).await?;
            *done = true;
        }
        if self.zone_services(zone, true).await?.iter().any(|s| s == service) {
            self.fw(&["--permanent", &z, &remove]).await?;
            *done = true;
        }
        Ok(())
    }

    /// Ports of a zone opened by their number, runtime or permanent configuration.
    async fn zone_ports(&self, zone: &str, permanent: bool) -> Result<Vec<String>, NizhodError> {
        let z = format!("--zone={zone}");
        let mut args = vec![z.as_str(), "--list-ports"];
        if permanent { args.insert(0, "--permanent"); }
        Ok(self.fw(&args).await?.split_whitespace().map(str::to_owned).collect())
    }

    /// Closes a port opened by its number, in use and saved. `done` as above.
    async fn close_port(&self, zone: &str, port: &str, done: &mut bool) -> Result<(), NizhodError> {
        let (z, remove) = (format!("--zone={zone}"), format!("--remove-port={port}"));
        self.fw(&[&z, &remove]).await?;
        *done = true;
        if self.zone_ports(zone, true).await?.iter().any(|p| p == port) { self.fw(&["--permanent", &z, &remove]).await?; }
        Ok(())
    }

    /// Writes down what Nizho changed back, and tells the person: the same at most every ten minutes.
    fn put_back(&self, msg: &str, say: &str, page: &str) {
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        let again = told.get(msg).is_some_and(|at| at.elapsed() < crate::reconcile::RETRY_EVERY);
        if !again { told.insert(msg.to_string(), Instant::now()); }
        (self.log)("firewall", "put-back", msg, (!again).then_some((say, page)));
    }

    /// Whether Nizho itself closed this one a moment ago, before its switch said "on". Checked again at
    /// least every minute.
    fn closed_here(&self, service: &str) -> bool {
        self.closed_here.lock().unwrap_or_else(|e| e.into_inner()).get(service).is_some_and(|at| at.elapsed() < Duration::from_secs(300))
    }

    /// Opens the exceptions whose switch is on on home networks, in use and saved, where they are not.
    async fn open_at_home(&self, x: &Exception, done: &mut bool) -> Result<(), NizhodError> {
        let (home, add) = (format!("--zone={HOME}"), format!("--add-service={}", x.service));
        if !self.zone_services(HOME, true).await?.iter().any(|s| s == x.service) {
            self.fw(&["--permanent", &home, &add]).await?;
            *done = true;
        }
        if !self.zone_services(HOME, false).await?.iter().any(|s| s == x.service) {
            self.fw(&[&home, &add]).await?;
            *done = true;
        }
        Ok(())
    }

    /// Makes each exception that is off absent from both zones. While its flag is on nothing is opened
    /// here: Settings opened it, and one that is closed now was closed by somebody (`left_open` shows
    /// it). A rule found while the flag is off is drift (for example added by hand with
    /// firewall-cmd) and is removed and told. The same for its ports opened by
    /// number, which the check has listed. While the flag is on, a rule in the
    /// default zone is somebody's own and stays: `left_open` shows it.
    async fn enforce_exceptions(&self) -> Result<(), NizhodError> {
        let by_hand = std::mem::take(&mut *self.by_hand.lock().unwrap_or_else(|e| e.into_inner()));
        for (i, x) in self.exceptions.iter().enumerate() {
            let flag = read_flag(&x.flag);
            if flag == Flag::On {
                if self.closed_here(x.service) { self.open_at_home(x, &mut false).await?; }
                continue;
            }
            let mut done = false;
            let result: Result<(), NizhodError> = async {
                for zone in [ZONE, HOME] { self.remove_from(zone, x.service, &mut done).await?; }
                for (_, zone, port) in by_hand.iter().filter(|b| b.0 == i) { self.close_port(zone, port, &mut done).await?; }
                Ok(())
            }.await;
            // Told as soon as one is closed, also when a later command failed.
            if done {
                self.closed_here.lock().unwrap_or_else(|e| e.into_inner()).insert(x.service, Instant::now());
                let why = if flag == Flag::Unreadable { format!("and the setting for {} could not be read", x.what) } else { format!("while {} is off", x.switch) };
                self.put_back(&format!("The port for {} was open {why}, so Nizho closed it", x.what),
                    &format!("The port for {} was open {why}. Nizho closed it. The switch is in Settings, under {}.", x.what, x.page), x.address);
            }
            result?;
        }
        Ok(())
    }

    /// Removes Phone Transfer rules the state file does not allow (left by a killed helper, or copied
    /// into the saved configuration, which is never allowed). No other rich rule is touched.
    async fn remove_send_leftovers(&self) -> Result<(), NizhodError> {
        // The lists run at the same time: one after another they can outlast the time enforce is given.
        let mut lists = Vec::new();
        for zone in [ZONE, HOME, SHARED] {
            lists.push((zone, false));
            if self.saved_zones.join(format!("{zone}.xml")).exists() { lists.push((zone, true)); }
        }
        let listed = futures_util::future::join_all(lists.into_iter().map(|(zone, permanent)| async move {
            let z = format!("--zone={zone}");
            let mut list = vec![z.as_str(), "--list-rich-rules"];
            if permanent { list.insert(0, "--permanent"); }
            (zone, permanent, self.fw(&list).await)
        }))
        .await;
        let mut logged = false;
        for (zone, permanent, rules) in listed {
            let z = format!("--zone={zone}");
            let rules = match rules {
                Ok(rules) => rules,
                // NetworkManager's zone may not be there; ours must be.
                Err(_) if zone == SHARED => continue,
                Err(e) => return Err(e),
            };
            for rule in rules.lines().map(str::trim).filter(|r| is_send_rule(r)) {
                // Read just before removing: a transfer may have started since the listing.
                if !permanent && self.send_port.read().is_some_and(|o| o.zone == zone && o.rule() == rule) {
                    continue;
                }
                let remove = format!("--remove-rich-rule={rule}");
                let mut args = vec![z.as_str(), remove.as_str()];
                if permanent { args.insert(0, "--permanent"); }
                self.fw(&args).await?;
                if !logged {
                    (self.log)("firewall", "drift", "A rule left open by Phone Transfer was found, so it was removed", None);
                    logged = true;
                }
            }
        }
        Ok(())
    }

    /// Whether the saved rules of one of our zones hold a Phone Transfer rule, which is never allowed.
    /// firewall-cmd is asked only when the zone's saved file could hold one, so this usually costs nothing.
    async fn send_rule_is_saved(&self) -> Result<bool, NizhodError> {
        for zone in [ZONE, HOME, SHARED] {
            match std::fs::read_to_string(self.saved_zones.join(format!("{zone}.xml"))) {
                Ok(text) if !text.contains("<destination ") => continue,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                _ => {}
            }
            let rules = self.fw(&["--permanent", &format!("--zone={zone}"), "--list-rich-rules"]).await?;
            if rules.lines().any(|l| is_send_rule(l.trim())) { return Ok(true); }
        }
        Ok(false)
    }

    /// Whether a rule Phone Transfer no longer needs is in use: `enforce` removes those. `answers` are those
    /// of `check_against`, without the rule of a transfer that is running.
    async fn send_rule_is_left(&self, answers: &[String], opening: Option<&Opening>) -> bool {
        let [zones, now, home_now, ..] = answers else { return false };
        if [now, home_now].iter().any(|a| a.lines().any(|l| is_send_rule(l.trim()))) { return true; }
        if !zone_is_active(zones, SHARED) { return false; }
        let running = opening.filter(|o| o.zone == SHARED).map(Opening::rule);
        self.fw(&[&format!("--zone={SHARED}"), "--list-rich-rules"]).await
            .is_ok_and(|rules| rules.lines().map(str::trim).any(|l| is_send_rule(l) && Some(l) != running.as_deref()))
    }

    /// Whether the home zone was saved from the file of a version without MDNS.
    fn home_copy_is_older(&self) -> bool {
        std::fs::read_to_string(self.saved_zones.join(format!("{HOME}.xml"))).is_ok_and(|text| text.contains(HOME_TEXT_BEFORE))
    }

    /// Adds MDNS to such a copy, in use and saved, once: the new description, which comes last, says that it is done.
    async fn renew_home_copy(&self) -> Result<(), NizhodError> {
        if !self.home_copy_is_older() { return Ok(()); }
        let (home, add, text) = (format!("--zone={HOME}"), format!("--add-service={MDNS}"), format!("--set-description={HOME_TEXT}"));
        if !lists_service(&self.zone_services(HOME, true).await?.join(" "), MDNS) { self.fw(&["--permanent", &home, &add]).await?; }
        if !lists_service(&self.zone_services(HOME, false).await?.join(" "), MDNS) { self.fw(&[&home, &add]).await?; }
        self.fw(&["--permanent", &home, &text]).await?;
        if !self.tell_printers(true) { (self.log)("firewall", "opened", PRINTERS, None); }
        Ok(())
    }

    /// The first time this version looks at the firewall: tells the person that home networks let in MDNS now.
    /// Only where that is a change: on a computer that was set up before, with a network marked as home. On a new
    /// one nizhod runs before setup is finished, and setup says it. Returns whether it was told.
    fn tell_printers(&self, let_in: bool) -> bool {
        if self.record.printers_seen() { return false; }
        let tell = let_in && self.set_up.exists() && self.has_home_network();
        if tell {
            (self.log)("firewall", "opened", PRINTERS, Some(("Printers and other devices can now be found on networks you marked as home. For that the firewall lets in their messages there (mDNS).", "Privacy/firewall")));
        }
        self.record.set_printers_seen();
        tell
    }

    /// Whether one of the saved networks is marked as home (nizho-home-network).
    fn has_home_network(&self) -> bool {
        let mark = format!("zone={HOME}");
        std::fs::read_dir(&self.networks).into_iter().flatten().flatten()
            .any(|file| std::fs::read_to_string(file.path()).is_ok_and(|text| text.lines().any(|line| line.trim() == mark)))
    }

    /// What systemd says about firewalld: whether it runs, and the word for it.
    async fn firewalld(&self) -> Result<(bool, String), NizhodError> {
        let state = crate::command::run_any_exit(&self.systemctl, &["is-active", "firewalld"], Duration::from_secs(5)).await?;
        Ok((state.status.success(), String::from_utf8_lossy(&state.stdout).trim().to_string()))
    }

    /// An open port as Settings shows it.
    fn entry(&self, l: &Left, rest: bool, at_home: &[&str]) -> Entry {
        let x = l.of.map(|i| &self.exceptions[i]);
        let yes = |on: bool| if on { "yes" } else { "no" }.to_string();
        let mut more: std::collections::BTreeMap<&'static str, String> = [("origin", "outside".into()), ("saved", yes(l.saved)), ("zones", l.zones.into()), ("port", l.scope()),
            ("ports", x.filter(|_| !l.name.contains('/')).map_or(l.name.clone(), |x| x.ports.join(" "))),
            // What a message about it is told for (record.rs): "saved", or this start of the computer.
            ("until", self.keeps(l)),
            // Whether everything else is closed as it should be.
            ("rest", if rest { "closed" } else { "unknown" }.into())].into();
        if let Some(x) = x { more.insert("for", x.switch.into()); }
        // A wider range is left open (opened_by_number), so the page says which switch it reaches: one that is
        // off, "Remote login=22/tcp", or, away from home, one that is on for home networks, "Remote login@22/tcp".
        let covers: Vec<String> = self.exceptions.iter().filter(|_| l.of.is_none())
            .filter_map(|x| if !at_home.contains(&x.service) { Some((x, '=')) } else if l.zones.contains("away") { Some((x, '@')) } else { None })
            .flat_map(|(x, how)| x.ports.iter().filter(|p| holds(&l.name, p)).map(move |p| format!("{}{how}{p}", x.switch))).collect();
        if !covers.is_empty() { more.insert("covers", covers.join(", ")); }
        Entry {
            id: "firewall", scope: l.scope(), label: x.map_or_else(|| port_name(&l.name), |x| x.what.into()), default: if l.shut() { "open" } else { "closed" }.into(), in_use: if l.now { "open" } else { "closed" }.into(),
            chosen: l.kept, state: if l.kept { Is::Changed } else { Is::Attention }, more,
        }
    }

    async fn enforce_zone(&self) -> Result<(), NizhodError> {
        let (mut running, mut word) = self.firewalld().await?;
        if word == "deactivating" {
            // A restart, or somebody is stopping it: which one shows a moment later. In a restart it is
            // inactive for an instant too, so it is looked at once more then.
            let mut looks = 10;
            while word == "deactivating" && looks > 0 {
                tokio::time::sleep(self.look_again).await;
                (running, word) = self.firewalld().await?;
                looks -= 1;
            }
            if !running {
                tokio::time::sleep(self.look_again).await;
                (running, word) = self.firewalld().await?;
            }
        }
        if !running {
            crate::command::run(&self.systemctl, &["start", "firewalld"]).await?;
            // On its way up by itself: nobody has to be told.
            if word != "activating" {
                self.put_back("The firewall was not running, so Nizho started it", "The firewall was not running. Nizho started it again.", "Privacy/firewall");
            }
        }
        let out = self.fw(&["--get-default-zone"]).await?;
        if out.trim() != ZONE {
            self.fw(&["--set-default-zone", ZONE]).await?;
            let was = super::dns::shown(out.trim());
            self.put_back(&format!("The firewall's default zone was \u{201c}{was}\u{201d}, so Nizho changed it back"),
                &format!("The firewall's main setting, its default zone, was \u{201c}{was}\u{201d}. Nizho changed it back to \u{201c}{ZONE}\u{201d}."), "Privacy/firewall");
        }
        // Interfaces the user moved to another zone are left alone; they show
        // up as "Needs attention" instead of being silently changed back.
        Ok(())
    }

    /// The services allowed in the home zone right now, or None while any
    /// setting cannot be read (consent unknown).
    fn allowed_at_home(&self) -> Option<Vec<&'static str>> {
        let mut on = Vec::new();
        for x in &self.exceptions {
            match read_flag(&x.flag) {
                Flag::Unreadable => return None,
                Flag::On => on.push(x.service),
                Flag::Off => {}
            }
        }
        Some(on)
    }

    /// While a network is shared, devices on it may reach DHCP and DNS here and nothing else,
    /// both now and after a firewalld reload. A running transfer's rule is left out of the rules in use, never
    /// of the saved ones.
    async fn shared_is_narrow(&self, opening: Option<&Opening>) -> Result<bool, NizhodError> {
        let zone = format!("--zone={SHARED}");
        let now = [zone.as_str(), "--list-all"];
        let saved = ["--permanent", zone.as_str(), "--list-all"];
        let (now, saved, dhcp, dns) = tokio::try_join!(
            self.fw(&now),
            self.fw(&saved),
            self.fw(&["--info-service=dhcp"]),
            self.fw(&["--info-service=dns"]),
        )?;
        let now = match opening {
            Some(o) if o.zone == SHARED => without_rich_rule(&now, &o.rule()),
            _ => now,
        };
        Ok(shared_zone_is_narrow(&now) && shared_zone_is_narrow(&saved)
            && service_is_narrow(&dhcp, &["67/udp"]) && service_is_narrow(&dns, &["53/tcp", "53/udp"]))
    }

    /// What was found, and the Phone Transfer opening it was judged against.
    async fn check(&self) -> (Found, Option<Opening>) {
        let before = self.send_port.read();
        let found = self.check_against(before.as_ref()).await;
        if !found.confirmed {
            // The helper writes the file before it opens the port and removes it after closing, so a
            // failure with a changed file may only be a transfer starting or ending mid-check.
            let after = self.send_port.read();
            if after != before {
                return (self.check_against(after.as_ref()).await, after);
            }
        }
        (found, before)
    }

    async fn check_against(&self, opening: Option<&Opening>) -> Found {
        let allowed = self.allowed_at_home();
        // Check runtime rules, not just the zones' names: firewall-config and
        // other applications can add exceptions without changing the names.
        let home = format!("--zone={HOME}");
        let home_list_all = [home.as_str(), "--list-all"];
        let home_saved = ["--permanent", home.as_str(), "--list-services"];
        let answers: [Result<String, NizhodError>; 9] = tokio::join!(
            self.fw(&["--get-active-zones"]),
            self.fw(&["--zone=nizho", "--list-all"]),
            self.fw(&home_list_all),
            self.fw(&["--direct", "--get-all-rules"]),
            self.fw(&["--direct", "--get-all-passthroughs"]),
            self.fw(&["--list-all-policies"]),
            self.fw(&["--info-service=dhcpv6-client"]),
            self.fw(&["--permanent", "--zone=nizho", "--list-services"]),
            self.fw(&home_saved),
        ).into();
        let mut all: Result<Vec<String>, NizhodError> = answers.into_iter().collect();
        // The rule of a running transfer is allowed in its own zone; without it the answers read as before.
        if let (Ok(all), Some(o)) = (&mut all, opening) {
            for (answer, zone) in [(1, ZONE), (2, HOME)] {
                if o.zone == zone { all[answer] = without_rich_rule(&all[answer], &o.rule()); }
            }
        }
        if let Ok(answers) = &mut all {
            if let Err(e) = self.count_numbers(allowed.as_deref().unwrap_or_default(), answers).await { all = Err(e); }
        }
        let (all, left) = match all {
            Ok(all) => match self.left_open(allowed.as_deref().unwrap_or_default(), &all).await { Ok(left) => (Ok(all), left), Err(e) => (Err(e), Vec::new()) },
            Err(e) => (Err(e), Vec::new()),
        };
        *self.left.lock().unwrap_or_else(|e| e.into_inner()) = left.clone();
        let by_hand = match &all { Ok(all) => self.opened_by_number(allowed.as_deref().unwrap_or_default(), &all[1], &all[2]), Err(_) => Vec::new() };
        let closes = !by_hand.is_empty();
        *self.by_hand.lock().unwrap_or_else(|e| e.into_inner()) = by_hand;
        let saved_rule = self.send_rule_is_saved().await;
        let judged = match (&allowed, &all, &saved_rule) {
            (_, Err(_), _) | (_, _, Err(_)) => None,
            (None, Ok(_), _) | (_, Ok(_), Ok(true)) => Some(false),
            // What the person kept open counts as they want it.
            (Some(allowed), Ok(all), _) => self.judge(allowed, &without(all, left.iter().filter(|l| l.kept)), opening).await.ok()
                // A port that only waits for the restart is in no answer.
                .map(|good| good && !left.iter().any(|l| !l.now && !l.kept && l.name.contains('/'))),
        };
        let rest = match (&allowed, &all, &saved_rule) {
            (Some(allowed), Ok(all), Ok(false)) if judged == Some(false) && !left.is_empty() => self.judge(allowed, &without(all, left.iter()), opening).await.unwrap_or(false),
            _ => judged == Some(true),
        };
        let seen = match &all {
            Ok(all) if judged == Some(false) && !matches!(saved_rule, Ok(true))
                && !closes && !self.can_be_repaired(allowed.as_deref().unwrap_or_default(), all)
                && !self.send_rule_is_left(all, opening).await => {
                // Differs after every start of firewalld, so a restart is a reason to repair again.
                let id = crate::command::run(&self.systemctl, &["show", "--property=InvocationID", "--value", "firewalld"]).await;
                let id = id.map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).into_owned());
                Some(format!("{allowed:?}\n{}{id}", all.iter().map(|a| in_order(a)).collect::<String>()))
            }
            // Also when an answer is missing: firewalld may be stopped, and enforce() starts it.
            _ => None,
        };
        let printers = all.as_ref().is_ok_and(|all| lists_service(&all[2], MDNS));
        Found { confirmed: judged == Some(true), answered: judged.is_some(), seen, rest, printers }
    }

    /// An exception whose ports are all open by their number on home networks is open there, whatever the
    /// name says. `answers` is what `check` collected.
    async fn count_numbers(&self, allowed: &[&str], answers: &mut [String]) -> Result<(), NizhodError> {
        for x in self.exceptions.iter().filter(|x| allowed.contains(&x.service)) {
            let all_in = |ports: &[&str]| x.ports.iter().all(|r| ports.iter().any(|p| within(r, p)));
            if !lists_service(&answers[2], x.service) && all_in(&ports_in(&answers[2]).collect::<Vec<_>>()) { answers[2] = with_service(&answers[2], x.service); }
            if !lists_service(&answers[8], x.service) {
                let saved = self.zone_ports(HOME, true).await?;
                if all_in(&saved.iter().map(String::as_str).collect::<Vec<_>>()) { answers[8] = format!("{} {}", answers[8].trim_end(), x.service); }
            }
        }
        Ok(())
    }

    /// What somebody opened and Nizho leaves: of the exceptions with their switch on, on networks not marked
    /// as home, by name or number; and every other port, by number, on both kinds of network. And what somebody
    /// closed: an exception with its switch on that is not open on home networks.
    async fn left_open(&self, allowed: &[&str], answers: &[String]) -> Result<Vec<Left>, NizhodError> {
        let mut out = Vec::new();
        for (of, x) in self.exceptions.iter().enumerate().filter(|(_, x)| allowed.contains(&x.service)) {
            let (now, saved) = (lists_service(&answers[1], x.service), lists_service(&answers[7], x.service));
            if now || saved { out.push(Left { of: Some(of), name: x.service.into(), zones: "away", kept: false, now, saved }); }
            let (now, saved) = (lists_service(&answers[2], x.service), lists_service(&answers[8], x.service));
            if now && saved { self.closed_here.lock().unwrap_or_else(|e| e.into_inner()).remove(x.service); }
            // Closed is less than the switch allows, so it is no fault of the firewall.
            else if !self.closed_here(x.service) { out.push(Left { of: Some(of), name: x.service.into(), zones: "home", kept: true, now, saved }); }
            for port in ports_in(&answers[1]).filter(|p| x.ports.iter().any(|r| within(p, r))) {
                out.push(Left { of: Some(of), name: port.into(), zones: "away", kept: false, now: true, saved: false });
            }
        }
        let of = |port: &str| self.exceptions.iter().find(|x| x.ports.iter().any(|r| within(port, r)));
        for port in ports_in(&answers[1]).filter(|p| of(p).is_none()) {
            out.push(Left { of: None, name: port.into(), zones: "away", kept: false, now: true, saved: false });
        }
        for port in ports_in(&answers[2]).filter(|p| of(p).is_none_or(|x| allowed.contains(&x.service))) {
            match out.iter_mut().find(|l| l.of.is_none() && l.name == port) {
                Some(l) => l.zones = "away home",
                None => out.push(Left { of: None, name: port.into(), zones: "home", kept: false, now: true, saved: false }),
            }
        }
        // The saved ports: whether an open one stays, and the ones that are not open yet and open with the restart.
        for (zone, word) in [(ZONE, "away"), (HOME, "home")] {
            let saved = self.zone_ports(zone, true).await?;
            for l in out.iter_mut().filter(|l| l.zones.contains(word)) { l.saved |= saved.contains(&l.name); }
            for port in &saved {
                if out.iter().any(|l| l.name == *port && l.zones.contains(word)) { continue; }
                let x = self.exceptions.iter().position(|x| x.ports.iter().any(|r| within(port, r)));
                match (x, out.iter_mut().find(|l| l.of.is_none() && l.name == *port && !l.now)) {
                    // The port of a switch that is off opens with the restart and is closed then.
                    (Some(x), _) if !allowed.contains(&self.exceptions[x].service) => (),
                    // At home the switch that is on opens it anyway.
                    (Some(_), _) if word == "home" => (),
                    (Some(x), _) => out.push(Left { of: Some(x), name: port.clone(), zones: "away", kept: false, now: false, saved: true }),
                    (None, Some(l)) => l.zones = "away home",
                    (None, None) => out.push(Left { of: None, name: port.clone(), zones: if word == "away" { "away" } else { "home" }, kept: false, now: false, saved: true }),
                }
            }
        }
        let kept = self.record.kept_ports();
        for l in out.iter_mut().filter(|l| l.of.is_none()) { l.kept = kept.get(&l.scope()).is_some_and(|k| *k == self.keeps(l)); }
        // A saved port that is closed now, and one of an earlier start of the computer, are asked about again.
        self.record.forget_ports(|scope, how| if how == "saved" { !out.iter().any(|l| l.scope() == scope && l.saved) } else { how != self.boot });
        Ok(out)
    }

    /// How long a port that is kept now stays kept: as long as it is saved, or until the restart.
    fn keeps(&self, l: &Left) -> String { if l.saved { "saved".into() } else { self.boot.clone() } }

    /// The exceptions' ports that are open by their number in the rules in use while their switch is off.
    /// A wider range is somebody's own and is left open.
    fn opened_by_number(&self, allowed: &[&str], away: &str, home: &str) -> Vec<ByHand> {
        let mut out = Vec::new();
        for (zone, answer) in [(ZONE, away), (HOME, home)] {
            for port in ports_in(answer) {
                let of = self.exceptions.iter().position(|x| x.ports.iter().any(|p| within(port, p)));
                if let Some(i) = of.filter(|i| !allowed.contains(&self.exceptions[*i].service)) {
                    out.push((i, zone, port.to_string()));
                }
            }
        }
        out
    }

    /// Whether the answers `check_against` collected (in its order) show something `enforce` puts right: another
    /// default zone, or one of the exceptions open while its switch is off, or closed by Nizho itself just
    /// before its switch was on.
    fn can_be_repaired(&self, allowed: &[&str], answers: &[String]) -> bool {
        let [zones, now, home_now, _, _, _, _, saved, home_saved] = answers else { return true };
        let other_default = zones.lines().any(|l| l.ends_with(" (default)") && l != "nizho (default)");
        other_default || self.exceptions.iter().any(|x| {
            let home = allowed.contains(&x.service);
            if home { return self.closed_here(x.service) && [home_now, home_saved].into_iter().any(|answer| !lists_service(answer, x.service)); }
            [home_now, home_saved, now, saved].into_iter().any(|answer| lists_service(answer, x.service))
        })
    }

    /// Whether the answers `check_against` collected (in its order) leave only what is allowed open.
    async fn judge(&self, allowed: &[&str], answers: &[String], opening: Option<&Opening>) -> Result<bool, NizhodError> {
        let [z, r, rh, d, t, p, h, perm, perm_home] = answers else { return Ok(false) };
        // MDNS may be there on home networks, and only there.
        let mut at_home = allowed.to_vec();
        if lists_service(rh, MDNS) { at_home.push(MDNS); }
        // firewalld always lists the default zone, marked, also when no network is in it.
        let base = z.lines().any(|l| l == "nizho (default)")
            && only_zones_active(z, &[ZONE, HOME, SHARED])
            && restrictive_zone(r, &[])
            && restrictive_zone(rh, &at_home)
            && d.trim().is_empty()
            && t.trim().is_empty()
            && !has_inbound_policy(p)
            && dhcp_service_is_narrow(h);
        if !base { return Ok(false); }
        if zone_is_active(z, SHARED) && !self.shared_is_narrow(opening).await? { return Ok(false); }
        // The saved (permanent) rules must agree too, or a firewalld reload
        // would change what is open.
        for x in &self.exceptions {
            if perm.split_whitespace().any(|s| s == x.service) { return Ok(false); }
            if perm_home.split_whitespace().any(|s| s == x.service) != allowed.contains(&x.service) { return Ok(false); }
        }
        // A service definition can be overridden without changing its name.
        for x in self.exceptions.iter().filter(|x| allowed.contains(&x.service)) {
            let info = self.fw(&[&format!("--info-service={}", x.service)]).await?;
            if !service_is_narrow(&info, x.ports) { return Ok(false); }
        }
        if [rh, perm_home].iter().any(|a| lists_service(a, MDNS)) && !mdns_service_is_narrow(&self.fw(&[&format!("--info-service={MDNS}")]).await?) { return Ok(false); }
        Ok(true)
    }
}

#[async_trait::async_trait]
impl AsyncEnforcer for FirewallEnforcer {
    fn name(&self) -> &'static str { "firewall" }

    async fn enforce(&self) -> Result<(), NizhodError> {
        // We are about to change the firewall: the check that follows must be a full one.
        self.changed.store(true, Ordering::SeqCst);
        self.enforce_zone().await?;
        self.load_rules_again().await?;
        self.enforce_exceptions().await?;
        self.remove_send_leftovers().await?;
        self.renew_home_copy().await
    }

    /// Closes the ports of Phone linking and Remote login on networks that are not marked as home, because
    /// the person asked for it. At home their switches decide.
    async fn close_ports(&self) -> Result<(), NizhodError> {
        self.changed.store(true, Ordering::SeqCst);
        for x in &self.exceptions {
            let mut done = false;
            let result: Result<(), NizhodError> = async {
                self.remove_from(ZONE, x.service, &mut done).await?;
                let (now, saved) = (self.zone_ports(ZONE, false).await?, self.zone_ports(ZONE, true).await?);
                for port in now.iter().filter(|p| x.ports.iter().any(|r| within(p, r))) { self.close_port(ZONE, port, &mut done).await?; }
                for port in saved.iter().filter(|p| !now.contains(p) && x.ports.iter().any(|r| within(p, r))) {
                    self.fw(&["--permanent", &format!("--zone={ZONE}"), &format!("--remove-port={port}")]).await?;
                    done = true;
                }
                Ok(())
            }.await;
            if done { (self.log)("firewall", "closed", &format!("The port for {} was closed on networks that are not marked as home", x.what), None); }
            result?;
        }
        Ok(())
    }

    /// Opens the ports of Phone linking and Remote login on home networks again, because the person asked for
    /// it, and only where their switch is on.
    async fn open_ports(&self) -> Result<(), NizhodError> {
        self.changed.store(true, Ordering::SeqCst);
        for x in self.exceptions.iter().filter(|x| read_flag(&x.flag) == Flag::On) {
            let mut done = false;
            let result = self.open_at_home(x, &mut done).await;
            if done { (self.log)("firewall", "opened", &format!("The port for {} was opened on home networks", x.what), None); }
            result?;
        }
        Ok(())
    }

    async fn keep_open(&self, ports: &[String]) -> Result<(), NizhodError> {
        let left = self.left.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mine: Vec<&Left> = left.iter().filter(|l| l.of.is_none() && ports.contains(&l.scope())).collect();
        if mine.is_empty() || ports.iter().any(|p| !mine.iter().any(|l| l.scope() == *p)) { return Err(NizhodError::Enforce("no such open port".into())); }
        self.record.keep_ports(mine.iter().map(|l| (l.scope(), self.keeps(l))).collect());
        self.changed.store(true, Ordering::SeqCst);
        for l in mine { (self.log)("firewall", "kept", &format!("{} kept open", port_name(&l.name)), None); }
        Ok(())
    }

    async fn update_state(&self, state: &SharedState) {
        // The flag files and Phone Transfer's state file are read every time (cheap). The firewall-cmd checks run only when needed.
        let allowed_now = self.allowed_at_home();
        let opening_now = self.send_port.read();
        let changed = self.changed.swap(false, Ordering::SeqCst);
        let now = Instant::now();
        // Taken out while the check runs: one that is cut off leaves no older result to rely on.
        let last = self.last.lock().unwrap_or_else(|e| e.into_inner()).take();
        let last = match last {
            Some(l) if l.opening == opening_now
                && !needs_full_check(Some(&l), now, changed, &allowed_now, self.check_every()) => l,
            _ => {
                let (found, opening) = self.check().await;
                LastCheck { found, at: Instant::now(), allowed: allowed_now.clone(), opening }
            }
        };
        // Asked every time: this is one short call, and nobody reports it.
        let gone = last.found.answered && self.rules_are_gone().await;
        let (on, rest) = (last.found.confirmed && !gone, last.found.rest && !gone);
        // An older copy of the home zone gets MDNS in the repair, which tells it then.
        if last.found.answered && !self.home_copy_is_older() { self.tell_printers(last.found.printers); }
        // A check without an answer knows of no port.
        let left = if last.found.answered { self.left.lock().unwrap_or_else(|e| e.into_inner()).clone() } else { Vec::new() };
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(last);
        let at_home = allowed_now.unwrap_or_default();
        let open = |service: &str| at_home.contains(&service) && !left.iter().any(|l| l.shut() && !l.now && l.name == service);
        let mut s = state.write().await;
        s.firewall = on;
        s.settings.retain(|e| e.id != "firewall");
        s.settings.extend(left.iter().map(|l| self.entry(l, rest, &at_home)));
        // Whether the port is open there, known also while some other port is open.
        s.phone_link_at_home = rest && open(KDECONNECT);
        s.remote_login_at_home = rest && open(SSH);
    }

    fn finding(&self) -> Option<String> {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.found.seen.clone()
    }

    /// `judge` asks for a running firewalld, our default zone, each exception right in both zones, in the
    /// rules in use and in the saved ones, and no rule left behind by Phone Transfer in either. A home zone
    /// saved by an earlier version is not wrong, so `judge` says nothing about it.
    fn check_covers_repair(&self) -> bool { !self.home_copy_is_older() }
}

/// The kernel's own list of firewalld's chain for incoming connections: it is in use and turns away what no zone took.
fn chain_rejects(text: &str) -> bool {
    text.contains("hook input") && text.lines().any(|l| l.split_whitespace().any(|w| w == "reject"))
}

/// `firewall-cmd --get-active-zones` lists each zone name on an unindented
/// line, followed by indented "interfaces:"/"sources:" lines. Configured only
/// when at least one zone is active and every active zone is one of ours.
fn only_zones_active(text: &str, ours: &[&str]) -> bool {
    let zones: Vec<&str> = text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with(char::is_whitespace))
        .map(|l| l.split_whitespace().next().unwrap_or(""))
        .collect();
    !zones.is_empty() && zones.iter().all(|z| ours.contains(z))
}

fn zone_is_active(text: &str, zone: &str) -> bool {
    text.lines().any(|l| !l.starts_with(char::is_whitespace) && l.split_whitespace().next() == Some(zone))
}

/// The zone listing without `rule`, when it is the line right after "rich rules: ". Any other rich
/// rule, or a second copy, stays and keeps the zone unconfirmed.
fn without_rich_rule(text: &str, rule: &str) -> String {
    text.replacen(&format!("rich rules: \n\t{rule}\n"), "rich rules: \n", 1)
}

// The shared zone passes traffic on (target ACCEPT), so what keeps this computer closed is its
// final reject rule: that rule must be the only one, and nothing but dhcp and dns may come before it.
fn shared_zone_is_narrow(text: &str) -> bool {
    let field = |name: &str| text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key == name).then_some(value.trim())
    });
    let rules: Vec<&str> = text.lines().map(str::trim).filter(|l| l.starts_with("rule ")).collect();
    field("target") == Some("ACCEPT")
        && field("services").is_some_and(|v| v.split_whitespace().all(|s| s == "dhcp" || s == "dns"))
        && ["ports", "protocols", "source-ports", "forward-ports", "rich rules"]
            .iter().all(|key| field(key) == Some(""))
        && rules == [r#"rule priority="32767" reject"#]
        && !text.lines().any(|l| l.trim_start().starts_with("port="))
}

// Missing fields or multiline rules are unconfirmed, never a successful check.
// The zone must hold dhcpv6-client and exactly the allowed exceptions; no
// other service is ever acceptable.
fn restrictive_zone(text: &str, allowed: &[&str]) -> bool {
    let field = |name: &str| text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key == name).then_some(value.trim())
    });
    field("target") == Some("%%REJECT%%")
        && field("services").is_some_and(|v| {
            let services: Vec<&str> = v.split_whitespace().collect();
            services.iter().all(|s| *s == "dhcpv6-client" || allowed.contains(s))
                && allowed.iter().all(|a| services.contains(a))
        })
        && ["ports", "protocols", "source-ports", "forward-ports", "rich rules"]
            .iter().all(|key| field(key) == Some(""))
        && !text.lines().any(|l| l.trim_start().starts_with("rule "))
        && !text.lines().any(|l| l.trim_start().starts_with("port="))
}

// Service definitions can be overridden without changing the service name.
fn dhcp_service_is_narrow(text: &str) -> bool {
    let field = |name: &str| text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key == name).then_some(value.trim())
    });
    field("ports") == Some("546/udp")
        && field("destination") == Some("ipv6:fe80::/64")
        && ["protocols", "source-ports"].iter().all(|key| field(key) == Some(""))
        && ["helpers", "modules", "includes"].iter().all(|key| field(key).unwrap_or("").is_empty())
}

// The same for MDNS: one port, and only packets sent to the two mDNS group addresses.
fn mdns_service_is_narrow(text: &str) -> bool {
    let field = |name: &str| text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key == name).then_some(value.trim())
    });
    let mut to: Vec<&str> = field("destination").unwrap_or("").split_whitespace().collect();
    to.sort_unstable();
    field("ports") == Some("5353/udp")
        && to == ["ipv4:224.0.0.251", "ipv6:ff02::fb"]
        && ["protocols", "source-ports"].iter().all(|key| field(key) == Some(""))
        && ["helpers", "modules", "includes"].iter().all(|key| field(key).unwrap_or("").is_empty())
}

// An exception's service must be exactly its documented ports, with nothing
// else attached.
fn service_is_narrow(text: &str, expected: &[&str]) -> bool {
    let field = |name: &str| text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key == name).then_some(value.trim())
    });
    field("ports").is_some_and(|v| {
        let mut ports: Vec<&str> = v.split_whitespace().collect();
        ports.sort_unstable();
        let mut want = expected.to_vec();
        want.sort_unstable();
        ports == want
    })
        && ["protocols", "source-ports"].iter().all(|key| field(key) == Some(""))
        && ["destination", "helpers", "modules", "includes"].iter().all(|key| field(key).unwrap_or("").is_empty())
}

// An independent policy can let traffic in around the zone. Disabled policies
// do nothing. An active policy into this computer (egress HOST or ANY) is
// acceptable only if it opens no ports, services or protocols and its rules
// only accept ICMP message types: that is Fedora's allow-host-ipv6, which IPv6
// needs (neighbour discovery, router advertisements). Anything else, or
// anything we can't parse, is unconfirmed.
fn has_inbound_policy(text: &str) -> bool {
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        if !line.starts_with(char::is_whitespace) { blocks.push(vec![line]); }
        else if let Some(b) = blocks.last_mut() { b.push(line); }
        else { return true; }
    }
    blocks.iter().any(|b| !policy_is_harmless(b))
}

fn policy_is_harmless(block: &[&str]) -> bool {
    if block[0].contains("(disabled)") { return true; }
    let field = |name: &str| block[1..].iter().find_map(|l| {
        let (k, v) = l.trim().split_once(':')?;
        (k == name).then_some(v.trim())
    });
    let into_host = field("egress-zones").is_none_or(|v| v.split_whitespace().any(|z| z == "HOST" || z == "ANY"));
    let from_host = field("ingress-zones") == Some("HOST");
    if from_host || !into_host { return true; }
    let opens_nothing = ["services", "ports", "protocols", "source-ports", "forward-ports"]
        .iter().all(|k| field(k) == Some(""))
        && field("target").is_some_and(|t| t != "ACCEPT");
    // Judge rich rules by their keywords (whitespace-separated), never by
    // substrings: ICMP type names such as "mld-listener-report" contain "port".
    let only_icmp = block[1..].iter().filter(|l| l.trim_start().starts_with("rule ")).all(|l| {
        let words: Vec<&str> = l.split_whitespace().collect();
        words.last() == Some(&"accept")
            && words.iter().any(|w| *w == "icmp-type")
            && words.iter().all(|w| matches!(w.split('=').next(), Some("rule" | "family" | "icmp-type" | "name" | "accept")))
    });
    opens_nothing && only_icmp
}

#[cfg(test)]
mod tests {
    use super::*;
    const CLOSED: &str = "nizho (active)\n  target: %%REJECT%%\n  services: dhcpv6-client\n  ports: \n  protocols: \n  source-ports: \n  forward-ports: \n  rich rules: \n";
    #[test]
    fn service_overrides_cannot_open_extra_ports() {
        let service = "dhcpv6-client\n  ports: 546/udp\n  protocols: \n  source-ports: \n  helpers: \n  destination: ipv6:fe80::/64\n  includes: \n";
        assert!(dhcp_service_is_narrow(service));
        assert!(!dhcp_service_is_narrow(&service.replace("546/udp", "546/udp 22/tcp")));
        assert!(!dhcp_service_is_narrow(&service.replace("includes: ", "includes: ssh")));
        assert!(!dhcp_service_is_narrow(""));
    }
    #[test]
    fn zone_name_does_not_prove_restrictive_rules() {
        assert!(restrictive_zone(CLOSED, &[]));
        for (old, new) in [("%%REJECT%%", "ACCEPT"), ("services: dhcpv6-client", "services: dhcpv6-client ssh"), ("ports: ", "ports: 8080/tcp"), ("protocols: ", "protocols: tcp"), ("source-ports: ", "source-ports: 22/tcp")] {
            assert!(!restrictive_zone(&CLOSED.replace(old, new), &[]));
        }
        assert!(!restrictive_zone(&format!("{CLOSED}    rule family=ipv4 accept\n"), &[]));
        assert!(!restrictive_zone("nizho\n", &[]));
    }
    // As printed by `firewall-cmd --list-all-policies` on Fedora 44 (VM, 2026-10-05).
    const FEDORA_POLICIES: &str = "allow-host-ipv6 (active)\n  priority: -15000\n  target: CONTINUE\n  ingress-zones: ANY\n  egress-zones: HOST\n  services: \n  ports: \n  protocols: \n  masquerade: no\n  forward-ports: \n  source-ports: \n  icmp-blocks: \n  rich rules: \n\trule family=\"ipv6\" icmp-type name=\"neighbour-advertisement\" accept\n\trule family=\"ipv6\" icmp-type name=\"neighbour-solicitation\" accept\n\trule family=\"ipv6\" icmp-type name=\"router-advertisement\" accept\n\trule family=\"ipv6\" icmp-type name=\"redirect\" accept\n\
gateway-world-to-HOST (disabled)\n  target: CONTINUE\n  ingress-zones: external public\n  egress-zones: HOST\n  services: ssh\n  ports: \n  protocols: \n  forward-ports: \n  source-ports: \n  rich rules: \n";

    // Captured verbatim from `firewall-cmd --list-all-policies` in an Nizho VM
    // (Fedora 44, 2026-10-11). Includes mld-listener-report, whose name contains
    // "port" and once made the check fail.
    const REAL_F44: &str = include_str!("testdata/fedora44-list-all-policies.txt");

    #[test]
    fn the_real_fedora_44_policy_listing_is_harmless() {
        assert!(REAL_F44.contains("mld-listener-report"));
        assert!(!has_inbound_policy(REAL_F44));
    }

    #[test]
    fn rich_rules_are_judged_by_keyword_not_substring() {
        let rule = |r: &str| REAL_F44.replacen("\trule family=\"ipv6\" icmp-type name=\"redirect\" accept", r, 1);
        for opened in [
            "\trule family=\"ipv4\" port port=\"22\" protocol=\"tcp\" accept",
            "\trule family=\"ipv4\" service name=\"ssh\" accept",
            "\trule family=\"ipv4\" source address=\"10.0.0.0/8\" accept",
            "\trule family=\"ipv6\" icmp-type name=\"echo-request\" source address=\"::/0\" accept",
            "\trule family=\"ipv4\" forward-port port=\"80\" protocol=\"tcp\" to-port=\"8080\" accept",
            "\trule family=\"ipv4\" accept",
        ] {
            assert!(has_inbound_policy(&rule(opened)), "{opened}");
        }
    }

    #[test]
    fn fedoras_ipv6_control_policy_and_disabled_policies_are_harmless() {
        assert!(!has_inbound_policy(FEDORA_POLICIES));
        assert!(!has_inbound_policy(""));
        assert!(!has_inbound_policy("outbound (active)\n  ingress-zones: HOST\n  egress-zones: ANY\n  services: ssh\n"));
    }

    #[test]
    fn an_active_policy_that_opens_anything_inbound_is_unconfirmed() {
        let opened = FEDORA_POLICIES.replace("allow-host-ipv6 (active)\n  priority: -15000\n  target: CONTINUE\n  ingress-zones: ANY\n  egress-zones: HOST\n  services: ",
                                               "allow-host-ipv6 (active)\n  priority: -15000\n  target: CONTINUE\n  ingress-zones: ANY\n  egress-zones: HOST\n  services: ssh");
        assert!(has_inbound_policy(&opened));
        for (old, new) in [("target: CONTINUE", "target: ACCEPT"), ("  ports: \n", "  ports: 22/tcp\n"),
                           ("name=\"redirect\" accept", "name=\"redirect\" accept\n\trule family=\"ipv4\" port port=\"22\" protocol=\"tcp\" accept"),
                           ("gateway-world-to-HOST (disabled)", "gateway-world-to-HOST (active)")] {
            assert!(has_inbound_policy(&FEDORA_POLICIES.replacen(old, new, 1)), "{new}");
        }
        assert!(has_inbound_policy("custom\n"), "unknown shape is unconfirmed");
        assert!(has_inbound_policy("  orphan: line\n"));
    }
    const SHARED_CLOSED: &str = "nm-shared (active)\n  target: ACCEPT\n  interfaces: wlan0\n  services: dhcp dns\n  ports: \n  protocols: \n  source-ports: \n  forward-ports: \n  rich rules: \n\trule priority=\"32767\" reject\n";

    #[test]
    fn a_shared_network_may_reach_dhcp_and_dns_only() {
        assert!(shared_zone_is_narrow(SHARED_CLOSED));
        // NetworkManager's own definition also lets ssh and ping in.
        for bad in [
            SHARED_CLOSED.replace("services: dhcp dns", "services: dhcp dns ssh"),
            SHARED_CLOSED.replace("protocols: ", "protocols: icmp ipv6-icmp"),
            SHARED_CLOSED.replace("ports: \n  protocols", "ports: 8080/tcp\n  protocols"),
            SHARED_CLOSED.replace("\trule priority=\"32767\" reject\n", ""),
            SHARED_CLOSED.replace("\trule priority", "\trule family=\"ipv4\" accept\n\trule priority"),
            String::new(),
        ] {
            assert!(!shared_zone_is_narrow(&bad), "{bad}");
        }
        assert!(zone_is_active("nizho (default)\n  interfaces: enp1s0\nnm-shared\n  interfaces: wlan0\n", SHARED));
        assert!(!zone_is_active("nizho (default)\n  interfaces: nm-shared\n", SHARED));
    }

    /// The zone file that ships is the one the check accepts.
    #[test]
    fn the_shipped_shared_zone_holds_dhcp_dns_and_the_final_reject() {
        let xml = include_str!("../../../system/firewalld/nm-shared.xml");
        let services: Vec<&str> = xml.lines().filter_map(|l| l.trim().strip_prefix("<service name=\"")?.split('"').next()).collect();
        assert_eq!(services, ["dhcp", "dns"]);
        assert!(xml.contains("<rule priority=\"32767\">") && xml.contains("<reject/>"));
        assert!(!xml.contains("<port") && !xml.contains("<protocol"));
    }

    #[test]
    fn every_active_zone_must_be_the_nizho_zone() {
        assert!(only_zones_active("nizho (default)\n  interfaces: wlp2s0\n", &["nizho", "nizho-home"]));
        assert!(!only_zones_active("nizho\n  interfaces: wlp2s0\nhome\n  interfaces: enp3s0\n", &["nizho", "nizho-home"]));
        assert!(!only_zones_active("FedoraWorkstation (default)\n  interfaces: wlp2s0\n", &["nizho", "nizho-home"]));
        assert!(!only_zones_active("", &["nizho", "nizho-home"]));
        assert!(only_zones_active("nizho (default)\n  interfaces: wlp2s0\nnizho-home\n  interfaces: enp3s0\n", &["nizho", "nizho-home"]), "a home network is ours too");
    }

    // ---- exceptions: phone linking (KDE Connect) and remote login (SSH) ----
    fn zone_with(services: &str) -> String { CLOSED.replace("services: dhcpv6-client", &format!("services: dhcpv6-client{services}")) }
    const KDE_INFO: &str = "kdeconnect\n  ports: 1714-1764/tcp 1714-1764/udp\n  protocols: \n  source-ports: \n  helpers: \n  destination: \n  includes: \n";
    const MDNS_INFO: &str = "mdns\n  ports: 5353/udp\n  protocols: \n  source-ports: \n  modules: \n  destination: ipv4:224.0.0.251 ipv6:ff02::fb\n  includes: \n  helpers: \n";
    const SSH_INFO: &str = "ssh\n  ports: 22/tcp\n  protocols: \n  source-ports: \n  helpers: \n  destination: \n  includes: \n";

    #[test]
    fn a_zone_holds_exactly_the_allowed_exceptions() {
        assert!(restrictive_zone(&zone_with(" kdeconnect"), &[KDECONNECT]));
        assert!(!restrictive_zone(&zone_with(" kdeconnect"), &[]), "rule found while off");
        assert!(!restrictive_zone(&zone_with(""), &[KDECONNECT]), "on but the rule is missing");
        assert!(restrictive_zone(&zone_with(""), &[]));
        assert!(!restrictive_zone(&zone_with(" kdeconnect ssh"), &[KDECONNECT]), "nothing else beyond the baseline");
        assert!(restrictive_zone(&zone_with(" kdeconnect ssh"), &[KDECONNECT, SSH]));
        assert!(restrictive_zone(&zone_with(" ssh"), &[SSH]));
        assert!(!restrictive_zone(&zone_with(" ssh"), &[KDECONNECT, SSH]));
        assert!(!restrictive_zone(&zone_with(" kdeconnect").replace("ports: \n", "ports: 1714-1764/tcp\n"), &[KDECONNECT]));
        assert!(!restrictive_zone(&zone_with(" kdeconnect-extra"), &[KDECONNECT]));
    }

    #[test]
    fn an_exception_definition_must_be_its_documented_ports_and_nothing_more() {
        assert!(service_is_narrow(KDE_INFO, KDECONNECT_PORTS));
        assert!(service_is_narrow(&KDE_INFO.replace("1714-1764/tcp 1714-1764/udp", "1714-1764/udp 1714-1764/tcp"), KDECONNECT_PORTS));
        assert!(!service_is_narrow(&KDE_INFO.replace("1764/udp", "1764/udp 22/tcp"), KDECONNECT_PORTS));
        assert!(!service_is_narrow(&KDE_INFO.replace("1714-1764/udp", "1714-65535/udp"), KDECONNECT_PORTS));
        assert!(!service_is_narrow(&KDE_INFO.replace("includes: ", "includes: ssh"), KDECONNECT_PORTS));
        assert!(!service_is_narrow(&KDE_INFO.replace("protocols: ", "protocols: tcp"), KDECONNECT_PORTS));
        assert!(!service_is_narrow("", KDECONNECT_PORTS));
        assert!(service_is_narrow(SSH_INFO, SSH_PORTS));
        assert!(!service_is_narrow(&SSH_INFO.replace("22/tcp", "22/tcp 2222/tcp"), SSH_PORTS));
        assert!(!service_is_narrow(&SSH_INFO.replace("destination: ", "destination: ipv4:0.0.0.0/0"), SSH_PORTS));
    }

    // A stand-in for firewall-cmd that keeps each zone's runtime and saved
    // services in files, so enforce and update_state run their real code
    // without touching the machine's firewall.
    mod with_fake_firewall {
        use super::*;
        use std::path::{Path, PathBuf};
        use std::sync::Mutex;

        // A test writes a script and runs it straight away. One fixture at a time keeps the fixtures from
        // forking during each other's writes; tests elsewhere are handled in `zones`.
        static FIXTURE_LOCK: Mutex<()> = Mutex::new(());

        struct Fixture {
            dir: PathBuf,
            events: Arc<Mutex<Vec<String>>>,
            /// What the person is told, with the page of the switch.
            told: Arc<Mutex<Vec<String>>>,
            enforcer: FirewallEnforcer,
            _serial: std::sync::MutexGuard<'static, ()>,
        }

        impl Fixture {
            /// Each of the four lists is the services beyond dhcpv6-client, one per line.
            fn new(name: &str, home_runtime: &str, home_permanent: &str) -> Self {
                Self::zones(name, "", "", home_runtime, home_permanent)
            }
            fn zones(name: &str, runtime: &str, permanent: &str, home_runtime: &str, home_permanent: &str) -> Self {
                let serial = FIXTURE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let dir = std::env::temp_dir().join(format!("nizhod-fw-test-{}-{name}", std::process::id()));
                let _ = std::fs::remove_dir_all(&dir);
                std::fs::create_dir_all(&dir).unwrap();
                for (file, text) in [("nizho-runtime", runtime), ("nizho-permanent", permanent),
                                     ("nizho-home-runtime", home_runtime), ("nizho-home-permanent", home_permanent),
                                     ("kdeconnect-info", KDE_INFO), ("ssh-info", SSH_INFO), ("mdns-info", MDNS_INFO), ("invocation", "first\n"), ("uptime", "1000.57 4000.00\n"),
                                     ("active-zones", "nizho (default)\n  interfaces: wlp2s0\n")] {
                    std::fs::write(dir.join(file), text).unwrap();
                }
                let policies = concat!(env!("CARGO_MANIFEST_DIR"), "/src/enforcers/testdata/fedora44-list-all-policies.txt");
                let script = format!(r#"#!/bin/sh
[ "$1" = --ready ] && exit 0
d='{dir}'
# Every start is counted, and how many run at the same time while "count-peak" is there.
echo "${{0##*/}}" >> "$d/started"
if [ -e "$d/count-peak" ]; then echo + >> "$d/peak"; trap 'echo - >> "$d/peak"' EXIT; sleep 0.05; fi
case "${{0##*/}} $*" in
  "nft "*) [ ! -e "$d/no-rules" ] || {{ echo "Error: No such file or directory" >&2; exit 1; }}
    printf 'table inet firewalld {{\n\tchain filter_INPUT {{\n\t\ttype filter hook input priority filter + 10; policy accept;\n\t\treject with icmpx admin-prohibited\n\t}}\n}}\n'; exit 0 ;;
  "systemctl restart "*) [ -e "$d/restart-dull" ] || rm -f "$d/no-rules"; exit 0 ;;
  "systemctl show "*) cat "$d/invocation"; exit 0 ;;
  "home-network "*) # what it was asked, and whether the rules were back by then
    echo "$* $([ -e "$d/no-rules" ] && echo no-rules || echo rules)" >> "$d/home-checks"; [ ! -e "$d/home-fails" ]; exit $? ;;
  "systemctl is-active "*) # "words" holds what it says next, one word for each time it is asked
    if [ -s "$d/words" ]; then w=$(head -n 1 "$d/words"); sed -i 1d "$d/words"; echo "$w"; [ "$w" = active ]; exit $?; fi
    [ ! -e "$d/stopped" ]; exit $? ;;
  "systemctl start "*) echo start >> "$d/starts"
    case "$(cat "$d/stopped")" in fails) exit 1 ;; dies) exit 0 ;; esac
    rm "$d/stopped"; exit 0 ;;
esac
echo "$*" >> "$d/calls"
[ ! -e "$d/down" ] || exit 252
case "$(cat "$d/stopped" 2>/dev/null) $*" in
  "fails "*|"off "*) exit 252 ;;
  # it lives as long as the repair lasts: what only a check asks gets no answer
  "dies "*--get-active-zones*|"dies "*--list-all*|"dies "*--direct*|"dies "*--info-service*) exit 252 ;;
esac
[ ! -e "$d/slow" ] || sleep 2
case "$*" in *--permanent*--remove-*) [ ! -e "$d/saved-stuck" ] || exit 1 ;; esac
zone=nizho; kind=runtime
for a in "$@"; do
  case "$a" in --permanent) kind=permanent ;; --zone=*) zone=${{a#--zone=}} ;; esac
done
list="$d/$zone-$kind"
# A test can act in the middle of a check or a sweep: $d/<name> is run once.
hook() {{ if [ -f "$d/$1" ]; then mv "$d/$1" "$d/$1.run"; . "$d/$1.run"; fi; }}
case "$*" in
  *--reload*) [ -e "$d/reload-dull" ] || rm -f "$d/no-rules" ;;
  *--get-default-zone*) cat "$d/default" 2>/dev/null || echo nizho ;;
  *--set-default-zone*) rm "$d/default"; printf 'nizho (default)\n  interfaces: wlp2s0\n' > "$d/active-zones" ;;
  *--permanent*--list-ports*) cat "$d/$zone-saved-ports" 2>/dev/null || : ;;
  *--list-ports*) cat "$d/$zone-ports" 2>/dev/null || : ;;
  *--remove-port=*) f="$d/$zone-ports"; [ $kind = runtime ] || f="$d/$zone-saved-ports"
    for a in "$@"; do case "$a" in --remove-port=*) tr ' ' '\n' < "$f" | grep -vx "${{a#--remove-port=}}" | tr '\n' ' ' > "$f.new"; mv "$f.new" "$f" ;; esac; done ;;
  *--get-active-zones*) cat "$d/active-zones" ;;
  *--list-services*) cat "$list" ;;
  *--list-all-policies*) cat '{policies}' ;;
  *--list-rich-rules*) if [ -f "$d/slow-lists" ]; then echo begin >> "$d/overlap"; sleep 0.5; echo end >> "$d/overlap"; fi; cat "$list-rich" 2>/dev/null; hook on-list-rich-$zone ;;
  *--remove-rich-rule=*) for a in "$@"; do case "$a" in --remove-rich-rule=*) grep -vxF -e "${{a#--remove-rich-rule=}}" "$list-rich" > "$list-rich.new"; mv "$list-rich.new" "$list-rich" ;; esac; done ;;
  *--zone=nm-shared*--list-all*) printf 'nm-shared (active)\n  target: ACCEPT\n  services: dhcp dns\n  ports: \n  protocols: \n  source-ports: \n  forward-ports: \n  rich rules: \n'; sed 's/^/\t/' "$list-rich" 2>/dev/null; printf '\trule priority="32767" reject\n' ;;
  *--list-all*) hook before-list-$zone; printf '%s (active)\n  target: %%%%REJECT%%%%\n  services: dhcpv6-client %s\n  ports: %s\n  protocols: \n  source-ports: \n  forward-ports: \n  rich rules: \n' "$zone" "$(tr "\n" " " < "$d/$zone-runtime" 2>/dev/null)" "$(cat "$d/$zone-ports" 2>/dev/null)"; sed 's/^/\t/' "$d/$zone-runtime-rich" 2>/dev/null; hook after-list-$zone ;;
  *--direct*) ;;
  *--info-service=dhcpv6-client*) printf 'dhcpv6-client\n  ports: 546/udp\n  protocols: \n  source-ports: \n  helpers: \n  destination: ipv6:fe80::/64\n  includes: \n' ;;
  *--info-service=*) s=${{1#--info-service=}}; cat "$d/$s-info" ;;
  *--set-description=*) for a in "$@"; do case "$a" in --set-description=*) printf '<zone><description>%s</description></zone>\n' "${{a#--set-description=}}" > "$d/zones/$zone.xml" ;; esac; done ;;
  *--permanent*--add-service=mdns*) [ ! -e "$d/home-stuck" ] || exit 1; echo mdns >> "$list" ;;
  *--add-service=*) for a in "$@"; do case "$a" in --add-service=*) echo "${{a#--add-service=}}" >> "$list" ;; esac; done ;;
  *--remove-service=*) for a in "$@"; do case "$a" in --remove-service=*) grep -vx "${{a#--remove-service=}}" "$list" > "$list.new"; mv "$list.new" "$list" ;; esac; done
    [ ! -e "$d/fighter" ] || echo ssh > "$d/nizho-runtime" ;;
  *) exit 1 ;;
esac
"#, dir = dir.display(), policies = policies);
                let cmd = dir.join("firewall-cmd");
                std::fs::write(&cmd, script).unwrap();
                std::fs::set_permissions(&cmd, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
                // A test elsewhere in this program may have forked while the script was open for writing;
                // until that child execs, running the script fails with "Text file busy" (26). The lock
                // above cannot stop that, so wait here until it runs.
                while std::process::Command::new(&cmd).arg("--ready").status().is_err_and(|e| e.raw_os_error() == Some(26)) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::os::unix::fs::symlink(&cmd, dir.join("systemctl")).unwrap();
                std::os::unix::fs::symlink(&cmd, dir.join("nft")).unwrap();
                std::os::unix::fs::symlink(&cmd, dir.join("home-network")).unwrap();
                let events = Arc::new(Mutex::new(Vec::new()));
                let sink = events.clone();
                let told = Arc::new(Mutex::new(Vec::new()));
                let said = told.clone();
                let log: EventLog = Arc::new(move |cat, ev, msg, tell| {
                    sink.lock().unwrap().push(format!("{cat}/{ev}: {msg}"));
                    if let Some((say, page)) = tell { said.lock().unwrap().push(format!("{say} [{page}]")); }
                });
                let mut enforcer = FirewallEnforcer::with_parts(cmd.to_str().unwrap(), dir.join("phone-link").to_str().unwrap(),
                                                            dir.join("remote-login").to_str().unwrap(), log);
                enforcer.record = Store::at(&dir.join("record.toml"));
                enforcer.boot = "boot-1".into();
                enforcer.look_again = Duration::from_millis(1);
                enforcer.systemctl = dir.join("systemctl").to_str().unwrap().into();
                enforcer.nft = dir.join("nft").to_str().unwrap().into();
                enforcer.home_network = dir.join("home-network").to_str().unwrap().into();
                enforcer.firewalld_conf = dir.join("firewalld.conf");
                let owner = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(&dir).unwrap());
                enforcer.send_port = SendPort { state: dir.join("send-port"), owner, uptime: dir.join("uptime") };
                std::fs::create_dir(dir.join("zones")).unwrap();
                enforcer.saved_zones = dir.join("zones");
                std::fs::create_dir(dir.join("networks")).unwrap();
                (enforcer.set_up, enforcer.networks) = (dir.join("set-up"), dir.join("networks"));
                Self { dir, events, told, enforcer, _serial: serial }
            }
            fn flag(&self, content: &str) { std::fs::write(self.dir.join("phone-link"), content).unwrap(); }
            fn ssh_flag(&self, content: &str) { std::fs::write(self.dir.join("remote-login"), content).unwrap(); }
            fn list(&self, which: &str) -> Vec<String> {
                std::fs::read_to_string(self.dir.join(which)).unwrap().split_whitespace().map(str::to_owned).collect()
            }
            async fn confirmed(&self) -> bool { self.enforcer.check().await.0.confirmed }
            fn told(&self) -> Vec<String> { self.told.lock().unwrap().clone() }
            fn events(&self) -> Vec<String> { self.events.lock().unwrap().clone() }
        }
        impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }

        /// The home zone's file saved from the one an earlier version came with.
        fn saved_before(f: &Fixture) {
            std::fs::write(f.dir.join("zones/nizho-home.xml"), format!("<zone><description>{HOME_TEXT_BEFORE}</description></zone>\n")).unwrap();
        }

        #[tokio::test]
        async fn printers_can_be_found_on_home_networks_only() {
            // Beside the switches: both off, then one on.
            let f = Fixture::new("mdns-home", "mdns\n", "mdns\n");
            assert!(f.confirmed().await);
            f.flag("on\n");
            std::fs::write(f.dir.join("nizho-home-runtime"), "kdeconnect\nmdns\n").unwrap();
            std::fs::write(f.dir.join("nizho-home-permanent"), "kdeconnect\nmdns\n").unwrap();
            assert!(f.confirmed().await);
            assert_eq!(f.enforcer.left.lock().unwrap().clone(), []);
            drop(f);
            let f = Fixture::zones("mdns-away", "mdns\n", "mdns\n", "mdns\n", "mdns\n");
            assert!(!f.confirmed().await, "every other network stays closed");
        }

        #[tokio::test]
        async fn a_widened_mdns_service_is_never_confirmed() {
            for (old, new) in [("5353/udp", "5353/udp 22/tcp"), ("5353/udp", "5353/tcp"), ("ipv4:224.0.0.251 ipv6:ff02::fb", ""), ("ipv6:ff02::fb", "ipv6:::/0"),
                               ("includes: ", "includes: ssh"), ("protocols: ", "protocols: tcp"), ("source-ports: ", "source-ports: 1/udp")] {
                for (now, saved) in [("mdns\n", "mdns\n"), ("", "mdns\n")] {
                    let f = Fixture::new("mdns-wide", now, saved);
                    std::fs::write(f.dir.join("mdns-info"), MDNS_INFO.replace(old, new)).unwrap();
                    assert!(!f.confirmed().await, "{old} -> {new}, in use: {now:?}");
                }
            }
        }

        #[tokio::test]
        async fn mdns_somebody_took_out_stays_out() {
            let f = Fixture::new("mdns-out", "", "");
            std::fs::write(f.dir.join("zones/nizho-home.xml"), format!("<zone><description>{HOME_TEXT}</description></zone>\n")).unwrap();
            assert!(f.confirmed().await && f.enforcer.check_covers_repair());
            f.enforcer.enforce().await.unwrap();
            assert!(f.list("nizho-home-runtime").is_empty() && f.list("nizho-home-permanent").is_empty());
            assert!(f.events().is_empty());
        }

        #[tokio::test]
        async fn a_home_zone_saved_by_an_earlier_version_gets_mdns_once() {
            let f = Fixture::new("mdns-older", "", "");
            saved_before(&f);
            // Not wrong, so nothing is orange; but the first pass after a start has to run the repair.
            assert!(f.confirmed().await && !f.enforcer.check_covers_repair());
            f.enforcer.enforce().await.unwrap();
            assert_eq!((f.list("nizho-home-runtime"), f.list("nizho-home-permanent")), (vec!["mdns".to_string()], vec!["mdns".to_string()]));
            assert!(f.list("nizho-runtime").is_empty() && f.list("nizho-permanent").is_empty());
            assert!(f.confirmed().await && f.enforcer.check_covers_repair());
            assert_eq!(f.events(), ["firewall/opened: Printers and other devices can be found on home networks now"]);
            assert!(f.told().is_empty(), "nobody has a home network here");
            // Taken out by somebody after that, it is not put back.
            std::fs::write(f.dir.join("nizho-home-runtime"), "").unwrap();
            std::fs::write(f.dir.join("nizho-home-permanent"), "").unwrap();
            f.enforcer.enforce().await.unwrap();
            assert!(f.list("nizho-home-runtime").is_empty() && f.list("nizho-home-permanent").is_empty());
        }

        #[tokio::test]
        async fn an_older_home_zone_is_tried_again_when_the_firewall_did_not_answer() {
            let f = Fixture::new("mdns-older-down", "", "");
            saved_before(&f);
            std::fs::write(f.dir.join("down"), "").unwrap();
            assert!(f.enforcer.enforce().await.is_err() && !f.enforcer.check_covers_repair());
            std::fs::remove_file(f.dir.join("down")).unwrap();
            f.enforcer.enforce().await.unwrap();
            assert_eq!(f.list("nizho-home-permanent"), ["mdns"]);
            assert!(f.enforcer.check_covers_repair());
        }

        const PRINTERS_SAY: &str = "Printers and other devices can now be found on networks you marked as home. For that the firewall lets in their messages there (mDNS). [Privacy/firewall]";
        const PRINTERS_LINE: &str = "firewall/opened: Printers and other devices can be found on home networks now";

        fn home_network(f: &Fixture) {
            std::fs::write(f.dir.join("networks/house.nmconnection"), "[connection]\nid=house\nzone=nizho-home\n").unwrap();
        }

        /// What nizhod does at its start: a check, the repair where the check does not vouch for it, a check.
        async fn start(f: &Fixture) {
            let state: SharedState = Default::default();
            f.enforcer.changed.store(true, Ordering::SeqCst);
            f.enforcer.update_state(&state).await;
            if !f.enforcer.check_covers_repair() { f.enforcer.enforce().await.unwrap(); }
            f.enforcer.update_state(&state).await;
        }

        #[tokio::test]
        async fn after_the_update_people_are_told_once_that_home_networks_let_in_mdns() {
            // With the home zone saved by an earlier version, and with the file of the image in use.
            for older in [true, false] {
                let list = if older { "" } else { "mdns\n" };
                let mut f = Fixture::new("mdns-told", list, list);
                if older { saved_before(&f); }
                std::fs::write(f.dir.join("set-up"), "").unwrap();
                home_network(&f);
                start(&f).await;
                assert_eq!((f.told(), f.events()), (vec![PRINTERS_SAY.to_string()], vec![PRINTERS_LINE.to_string()]), "older copy: {older}");
                // Not after a restart, and not when the older copy comes back with an earlier version.
                f.enforcer.record = Store::at(&f.dir.join("record.toml"));
                start(&f).await;
                saved_before(&f);
                start(&f).await;
                assert_eq!(f.told().len(), 1);
            }
        }

        #[tokio::test]
        async fn a_new_installation_is_not_told_about_mdns() {
            let f = Fixture::new("mdns-new", "mdns\n", "mdns\n");
            start(&f).await;
            assert!(f.enforcer.record.printers_seen());
            // Setup is finished and a network is marked as home later.
            std::fs::write(f.dir.join("set-up"), "").unwrap();
            home_network(&f);
            start(&f).await;
            assert!(f.told().is_empty() && f.events().is_empty());
        }

        #[tokio::test]
        async fn nobody_is_told_about_mdns_where_it_changes_nothing() {
            // No network is marked as home; or somebody closed it there before.
            for (at_home, list) in [(false, "mdns\n"), (true, "")] {
                let f = Fixture::new("mdns-nothing", list, list);
                std::fs::write(f.dir.join("set-up"), "").unwrap();
                std::fs::write(f.dir.join("networks/cafe.nmconnection"), "[connection]\nid=zone=nizho-home\n").unwrap();
                if at_home { home_network(&f); }
                start(&f).await;
                assert!(f.told().is_empty() && f.events().is_empty());
            }
        }

        #[tokio::test]
        async fn the_firewall_has_to_answer_before_mdns_counts_as_seen() {
            let f = Fixture::new("mdns-unanswered", "mdns\n", "mdns\n");
            std::fs::write(f.dir.join("set-up"), "").unwrap();
            home_network(&f);
            std::fs::write(f.dir.join("down"), "").unwrap();
            f.enforcer.update_state(&Default::default()).await;
            assert!(f.told().is_empty() && !f.enforcer.record.printers_seen());
            std::fs::remove_file(f.dir.join("down")).unwrap();
            start(&f).await;
            assert_eq!(f.told(), [PRINTERS_SAY]);
        }

        #[tokio::test]
        async fn a_port_phone_transfer_left_open_is_closed_also_when_the_home_zone_cannot_be_saved() {
            let f = Fixture::new("mdns-stuck", "", "");
            saved_before(&f);
            let left = r#"rule family="ipv4" destination address="192.168.1.20" port port="42167" protocol="tcp" accept"#;
            assert!(is_send_rule(left), "the test's own rule");
            std::fs::write(f.dir.join("nizho-runtime-rich"), format!("{left}\n")).unwrap();
            std::fs::write(f.dir.join("home-stuck"), "").unwrap();
            assert!(f.enforcer.enforce().await.is_err());
            assert_eq!(std::fs::read_to_string(f.dir.join("nizho-runtime-rich")).unwrap(), "");
        }

        #[test]
        fn the_zones_in_the_image_differ_only_by_mdns() {
            let zone = |name: &str| std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../system/firewalld").join(name)).unwrap();
            let services = |xml: &str| -> Vec<String> { xml.lines().filter_map(|l| Some(l.trim().strip_prefix("<service name=\"")?.split('"').next()?.to_string())).collect() };
            assert_eq!(services(&zone("nizho.xml")), ["dhcpv6-client"]);
            assert_eq!(services(&zone("nizho-home.xml")), ["dhcpv6-client", "mdns"]);
            // What tells a copy saved before from one saved after.
            assert!(zone("nizho-home.xml").contains(&format!("<description>{HOME_TEXT}</description>")) && !HOME_TEXT.contains(HOME_TEXT_BEFORE));
        }

        #[tokio::test]
        async fn flag_on_and_service_present_is_confirmed_and_left_alone() {
            let f = Fixture::new("on-present", "kdeconnect\n", "kdeconnect\n");
            f.flag("on\n");
            assert!(f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert_eq!(f.list("nizho-home-runtime"), ["kdeconnect"]);
            assert!(f.events().is_empty());
        }

        #[tokio::test]
        async fn a_port_closed_at_home_while_its_switch_is_on_stays_closed_and_opens_only_when_asked() {
            // In use, saved: closed in both, in use only, saved only.
            for (tag, now, saved) in [("shut", "", ""), ("shut-now", "", "ssh\n"), ("shut-saved", "ssh\n", "")] {
                let mut f = Fixture::zones(tag, "", "", "ssh\nkdeconnect\n", "ssh\nkdeconnect\n");
                f.flag("on");
                f.ssh_flag("on");
                let d = Daemon::start(&mut f).await;
                assert!(d.healthy().await && shown(&d).await.is_empty());
                let put = |file: &str, ssh: &str| std::fs::write(f.dir.join(file), format!("kdeconnect\n{ssh}")).unwrap();
                put("nizho-home-runtime", now);
                put("nizho-home-permanent", saved);
                d.signal().await;
                for _ in 0..12 { d.minute().await; }
                assert_eq!((f.list("nizho-home-runtime").len(), f.list("nizho-home-permanent").len()), (1 + now.len() / 4, 1 + saved.len() / 4), "{tag}: not opened by itself");
                let word = |on: &str| if on.is_empty() { "closed" } else { "open" };
                assert_eq!(shown(&d).await, [["ssh home", word(now), if saved.is_empty() { "no" } else { "yes" }, "Remote login", "22/tcp"].map(String::from)], "{tag}");
                {
                    let s = d.state.read().await;
                    let e = &s.settings[0];
                    assert_eq!((e.map()["default"].as_str(), e.map()["chosen"].as_str(), e.map()["zones"].as_str(), e.label.as_str()), ("open", "yes", "home", "remote login"));
                    // Closed is no fault of the firewall, and the other switch is not touched by it.
                    assert_eq!((s.firewall, s.phone_link_at_home, s.remote_login_at_home), (true, true, !now.is_empty()), "{tag}");
                }
                assert!(f.events().is_empty(), "{tag}: {:?}", f.events());
                // Asked for: open at home, now and saved, and nowhere else.
                d.enforcers[0].open_ports().await.unwrap();
                d.signal().await;
                assert_eq!((f.list("nizho-home-runtime"), f.list("nizho-home-permanent")), (vec!["kdeconnect".to_string(), "ssh".into()], vec!["kdeconnect".to_string(), "ssh".into()]));
                assert!(f.list("nizho-runtime").is_empty() && f.list("nizho-permanent").is_empty());
                assert!(shown(&d).await.is_empty() && d.healthy().await && d.state.read().await.remote_login_at_home);
                assert_eq!(f.events(), ["firewall/opened: The port for remote login was opened on home networks"]);
                assert!(f.told().is_empty());
            }
        }

        #[tokio::test]
        async fn asked_to_open_ports_only_those_of_a_switch_that_is_on_open() {
            let f = Fixture::new("open-off", "", "");
            std::fs::create_dir(f.dir.join("phone-link")).unwrap();
            f.enforcer.open_ports().await.unwrap();
            assert!(f.list("nizho-home-runtime").is_empty() && f.list("nizho-home-permanent").is_empty() && f.events().is_empty());
            f.ssh_flag("on");
            f.enforcer.open_ports().await.unwrap();
            assert_eq!((f.list("nizho-home-runtime"), f.list("nizho-home-permanent")), (vec!["ssh".to_string()], vec!["ssh".to_string()]));
        }

        #[tokio::test]
        async fn a_port_open_at_home_by_its_number_is_not_said_to_be_closed() {
            let mut f = Fixture::new("by-number-home", "", "");
            f.ssh_flag("on");
            for file in ["nizho-home-ports", "nizho-home-saved-ports"] { std::fs::write(f.dir.join(file), "22/tcp").unwrap(); }
            let d = Daemon::start(&mut f).await;
            assert_eq!(shown(&d).await.iter().map(|e| e[0].as_str()).collect::<Vec<_>>(), ["22/tcp home"], "the port, as one somebody opened");
            assert!(d.state.read().await.remote_login_at_home);
        }

        #[tokio::test]
        async fn a_port_nizho_closed_while_the_switch_was_being_turned_on_is_opened_again() {
            // The helper opens the port and writes "on" a moment later; a check came in between.
            let mut f = Fixture::new("between", "", "");
            let d = Daemon::start(&mut f).await;
            for file in ["nizho-home-runtime", "nizho-home-permanent"] { std::fs::write(f.dir.join(file), "ssh\n").unwrap(); }
            d.signal().await;
            assert!(f.list("nizho-home-runtime").is_empty());
            f.ssh_flag("on");
            d.minute().await;
            assert_eq!((f.list("nizho-home-runtime"), f.list("nizho-home-permanent")), (vec!["ssh".to_string()], vec!["ssh".to_string()]));
            assert!(d.healthy().await && shown(&d).await.is_empty());
            // From then on it is somebody else who closes it.
            for file in ["nizho-home-runtime", "nizho-home-permanent"] { std::fs::write(f.dir.join(file), "").unwrap(); }
            d.signal().await;
            d.minute().await;
            assert!(f.list("nizho-home-runtime").is_empty());
            assert_eq!(shown(&d).await.len(), 1);
        }

        #[tokio::test]
        async fn flag_on_with_a_widened_service_definition_is_not_confirmed() {
            let f = Fixture::new("on-widened", "kdeconnect\n", "kdeconnect\n");
            f.flag("on");
            std::fs::write(f.dir.join("kdeconnect-info"), KDE_INFO.replace("1714-1764/udp", "1-65535/udp")).unwrap();
            assert!(!f.confirmed().await);
        }

        #[tokio::test]
        async fn flag_off_and_service_present_is_drift_reported_and_removed() {
            let f = Fixture::new("off-present", "kdeconnect\n", "kdeconnect\n");
            f.flag("off");
            assert!(!f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert!(f.list("nizho-home-runtime").is_empty());
            assert!(f.list("nizho-home-permanent").is_empty());
            assert_eq!(f.events(), ["firewall/put-back: The port for phone linking was open while Phone linking is off, so Nizho closed it"]);
            assert!(f.confirmed().await);
        }

        #[tokio::test]
        async fn flag_off_and_service_absent_is_confirmed_without_changes_or_events() {
            let f = Fixture::new("off-absent", "", "");
            // no flag files at all
            assert!(f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert!(f.events().is_empty());
            let calls = std::fs::read_to_string(f.dir.join("calls")).unwrap();
            assert!(!calls.contains("--add-service") && !calls.contains("--remove-service"));
        }

        #[tokio::test]
        async fn a_saved_rule_alone_is_drift_while_off() {
            let f = Fixture::new("off-permanent", "", "kdeconnect\n");
            assert!(!f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert!(f.list("nizho-home-permanent").is_empty());
            assert_eq!(f.events().len(), 1);
        }

        #[tokio::test]
        async fn a_flag_file_with_garbage_counts_as_off() {
            for garbage in ["", "yes", "ON", "on please", "\u{0}\u{1}garbage", "off"] {
                let f = Fixture::new("garbage", "kdeconnect\n", "kdeconnect\n");
                f.flag(garbage);
                assert!(!f.confirmed().await, "{garbage:?}");
                f.enforcer.enforce_exceptions().await.unwrap();
                assert!(f.list("nizho-home-runtime").is_empty(), "{garbage:?}");
            }
            let f = Fixture::new("invalid-utf8", "", "");
            std::fs::write(f.dir.join("phone-link"), [0xff, 0xfe, 0x6f]).unwrap();
            assert_eq!(read_flag(&f.dir.join("phone-link")), Flag::Off);
            assert!(f.confirmed().await);
        }

        #[tokio::test]
        async fn an_unreadable_flag_is_never_confirmed_and_closes_the_rule() {
            // A directory where the file should be: it exists but cannot be read as a file.
            let f = Fixture::new("unreadable", "kdeconnect\n", "kdeconnect\n");
            std::fs::create_dir(f.dir.join("phone-link")).unwrap();
            assert_eq!(read_flag(&f.dir.join("phone-link")), Flag::Unreadable);
            assert!(!f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert!(f.list("nizho-home-runtime").is_empty());
            assert!(f.events()[0].contains("could not be read"));
            assert!(!f.confirmed().await, "consent is still unknown, so the check stays unconfirmed");
        }

        #[tokio::test]
        async fn flag_paths_come_from_the_config() {
            assert_eq!(read_flag(Path::new("/nonexistent/nizho/phone-link")), Flag::Off);
            let cfg = Config::default();
            let e = FirewallEnforcer::new(&cfg);
            assert_eq!(e.exceptions[0].flag, PathBuf::from("/etc/nizho/phone-link"));
            assert_eq!(e.exceptions[1].flag, PathBuf::from("/etc/nizho/remote-login"));
        }

        // ---- home networks only ----

        #[tokio::test]
        async fn a_service_opened_away_from_home_while_its_switch_is_on_is_left_open_and_never_confirmed() {
            // Opened by somebody, or left behind by an older Nizho, which opened it on every network.
            let f = Fixture::zones("away", "kdeconnect\n", "kdeconnect\n", "kdeconnect\n", "kdeconnect\n");
            f.flag("on");
            assert!(!f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert_eq!((f.list("nizho-runtime"), f.list("nizho-permanent")), (vec!["kdeconnect".into()], vec!["kdeconnect".into()]));
            assert!(!f.confirmed().await && f.events().is_empty());
            // Asked for: closed there, and kept at home.
            f.enforcer.close_ports().await.unwrap();
            assert!(f.list("nizho-runtime").is_empty() && f.list("nizho-permanent").is_empty());
            assert_eq!(f.list("nizho-home-runtime"), ["kdeconnect"]);
            assert_eq!(f.events(), ["firewall/closed: The port for phone linking was closed on networks that are not marked as home"]);
            assert!(f.confirmed().await);
        }

        /// The published entries: (what, in use, saved, whose switch, its ports).
        async fn shown(d: &Daemon) -> Vec<[String; 5]> {
            d.state.read().await.settings.iter().map(|e| { let m = e.map(); ["port", "in_use", "saved", "for", "ports"].map(|k| m.get(k).cloned().unwrap_or_default()) }).collect()
        }

        #[tokio::test]
        async fn a_port_away_from_home_while_its_switch_is_on_is_shown_and_closed_only_when_asked() {
            let mut f = Fixture::zones("left", "", "", "ssh\n", "ssh\n");
            f.ssh_flag("on");
            let d = Daemon::start(&mut f).await;
            assert!(d.healthy().await && shown(&d).await.is_empty());
            std::fs::write(f.dir.join("nizho-ports"), "22/tcp 8080/tcp 1716/udp").unwrap();
            d.signal().await;
            assert!(!d.healthy().await);
            assert_eq!(f.list("nizho-ports"), ["22/tcp", "8080/tcp"], "phone linking is off, so its port is closed");
            assert_eq!(shown(&d).await, [["22/tcp", "open", "no", "Remote login", "22/tcp"], ["8080/tcp away", "open", "no", "", "8080/tcp"]].map(|e| e.map(String::from)));
            std::fs::write(f.dir.join("nizho-saved-ports"), "22/tcp").unwrap();
            f.enforcer.changed.store(true, Ordering::SeqCst);
            d.signal().await;
            assert_eq!(shown(&d).await[0][2], "yes");
            // No answer: nothing is known, so nothing is shown.
            std::fs::write(f.dir.join("down"), "").unwrap();
            d.signal().await;
            assert!(shown(&d).await.is_empty());
            std::fs::remove_file(f.dir.join("down")).unwrap();
            std::fs::write(f.dir.join("nizho-runtime"), "ssh\n").unwrap();
            d.signal().await;
            assert_eq!(shown(&d).await.len(), 3);
            d.enforcers[0].close_ports().await.unwrap();
            assert_eq!((f.list("nizho-ports"), f.list("nizho-runtime").len(), f.list("nizho-saved-ports").len()), (vec!["8080/tcp".to_string()], 0, 0), "nobody asked about 8080");
            d.signal().await;
            assert_eq!(shown(&d).await.iter().map(|e| e[0].as_str()).collect::<Vec<_>>(), ["8080/tcp away"]);
            assert_eq!(f.list("nizho-home-runtime"), ["ssh"]);
        }

        #[tokio::test]
        async fn another_open_port_is_named_and_counts_as_chosen_once_it_is_kept() {
            let f = Fixture::zones("keep", "", "", "ssh\n", "ssh\n");
            f.ssh_flag("on");
            let put = |file: &str, text: &str| std::fs::write(f.dir.join(file), text).unwrap();
            put("nizho-ports", "8080/tcp");
            // An enforcer of its own for the test, the same files.
            let start = |boot: &str| {
                let (cmd, dir) = (f.dir.join("firewall-cmd"), &f.dir);
                let mut e = FirewallEnforcer::with_parts(cmd.to_str().unwrap(), dir.join("phone-link").to_str().unwrap(), dir.join("remote-login").to_str().unwrap(), f.enforcer.log.clone());
                (e.systemctl, e.record, e.boot) = (dir.join("systemctl").to_str().unwrap().into(), Store::at(&dir.join("record.toml")), boot.into());
                e
            };
            let look = async |e: &FirewallEnforcer| {
                let state: SharedState = Arc::new(tokio::sync::RwLock::new(Default::default()));
                e.changed.store(true, Ordering::SeqCst);
                e.update_state(&state).await;
                let s = state.read().await;
                (s.firewall, s.remote_login_at_home, s.settings.iter().map(|e| format!("{} {} {} {}", e.scope, e.more["saved"], e.more["rest"], if e.chosen { "kept" } else { "asks" })).collect::<Vec<_>>())
            };
            let e = start("boot-1");
            let until = async |e: &FirewallEnforcer| { let state: SharedState = Arc::new(tokio::sync::RwLock::new(Default::default())); e.changed.store(true, Ordering::SeqCst); e.update_state(&state).await; let s = state.read().await; s.settings[0].more.get("until").cloned() };
            assert_eq!(until(&e).await.as_deref(), Some("boot-1"), "what the message is told for: this start of the computer");
            assert_eq!(look(&e).await, (false, true, vec!["8080/tcp away no closed asks".into()]), "and the switches are known all the same");
            // Only what is shown can be kept, and nothing of a switch.
            for no in [vec![], vec!["8081/tcp away"], vec!["8080/tcp"], vec!["8080/tcp away", "22/tcp"]] {
                assert!(e.keep_open(&no.iter().map(|p| p.to_string()).collect::<Vec<_>>()).await.is_err(), "{no:?}");
            }
            assert!(f.events().is_empty());
            e.keep_open(&["8080/tcp away".into()]).await.unwrap();
            assert_eq!(f.events(), ["firewall/kept: Port 8080 (TCP) kept open"]);
            assert_eq!(look(&e).await, (true, true, vec!["8080/tcp away no closed kept".into()]));
            assert_eq!(f.list("nizho-ports"), ["8080/tcp"]);
            // nizhod started again: still kept. The computer started again: asked again.
            assert!(look(&start("boot-1")).await.0);
            // Another port, or the same one on home networks too, is another question.
            put("nizho-ports", "8080/tcp 9000/udp");
            assert_eq!(look(&e).await, (false, true, vec!["8080/tcp away no closed kept".into(), "9000/udp away no closed asks".into()]));
            put("nizho-ports", "8080/tcp");
            put("nizho-home-ports", "8080/tcp 22/tcp");
            assert_eq!(look(&e).await, (false, true, vec!["8080/tcp away home no closed asks".into(), "22/tcp home no closed asks".into()]));
            put("nizho-home-ports", "");
            assert!(look(&e).await.0);
            // It is saved now, so it no longer closes with the restart.
            put("nizho-saved-ports", "8080/tcp");
            assert_eq!(look(&e).await.2, ["8080/tcp away yes closed asks"]);
            assert_eq!(until(&e).await.as_deref(), Some("saved"));
            e.keep_open(&["8080/tcp away".into()]).await.unwrap();
            let e = start("boot-2");
            assert_eq!(look(&e).await, (true, true, vec!["8080/tcp away yes closed kept".into()]), "also after a restart");
            // Closed by somebody and opened again later: asked again.
            for file in ["nizho-ports", "nizho-saved-ports"] { put(file, ""); }
            assert!(look(&e).await.0);
            for file in ["nizho-ports", "nizho-saved-ports"] { put(file, "8080/tcp"); }
            assert!(!look(&e).await.0);
            // Anything else that is wrong is not covered by it.
            e.keep_open(&["8080/tcp away".into()]).await.unwrap();
            assert!(look(&e).await.0);
            put("nizho-runtime", "http\n");
            assert_eq!(look(&e).await, (false, false, vec!["8080/tcp away yes unknown kept".into()]));
            put("nizho-runtime", "");
            put("nizho-saved-ports", "");
            let e = start("boot-3");
            look(&e).await;
            e.keep_open(&["8080/tcp away".into()]).await.unwrap();
            assert!(look(&e).await.0 && !look(&start("boot-4")).await.0, "kept until the restart");
        }

        #[tokio::test]
        async fn a_port_that_is_only_saved_is_shown_before_the_restart_opens_it() {
            let mut f = Fixture::zones("saved-only", "", "", "ssh\n", "ssh\n");
            f.ssh_flag("on");
            let dir = f.dir.clone();
            let put = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
            let d = Daemon::start(&mut f).await;
            assert!(d.healthy().await && shown(&d).await.is_empty());
            // Saved with --permanent and no reload: nothing is open yet, and the restart opens it.
            put("nizho-saved-ports", "8080/tcp");
            put("nizho-home-saved-ports", "9000/udp 8080/tcp");
            d.signal().await;
            let other = |port: &str, now: &str| [port.to_string(), now.into(), "yes".into(), String::new(), port.split(' ').next().unwrap().into()];
            assert_eq!((d.healthy().await, shown(&d).await), (false, vec![other("8080/tcp away home", "closed"), other("9000/udp home", "closed")]));
            assert!(d.state.read().await.remote_login_at_home, "the rest is known all the same");
            // It can be kept, and stays kept when the restart has opened it.
            d.enforcers[0].keep_open(&["8080/tcp away home".into(), "9000/udp home".into()]).await.unwrap();
            d.signal().await;
            assert!(d.healthy().await);
            put("nizho-ports", "8080/tcp");
            put("nizho-home-ports", "9000/udp 8080/tcp");
            d.signal().await;
            assert_eq!((d.healthy().await, shown(&d).await), (true, vec![other("8080/tcp away home", "open"), other("9000/udp home", "open")]));
            // The port of a switch that is on, saved for networks that are not marked as home.
            for file in ["nizho-ports", "nizho-home-ports", "nizho-home-saved-ports"] { put(file, ""); }
            put("nizho-saved-ports", "22/tcp");
            d.signal().await;
            assert_eq!((d.healthy().await, shown(&d).await), (false, vec![["22/tcp".to_string(), "closed".into(), "yes".into(), "Remote login".into(), "22/tcp".into()]]));
            d.enforcers[0].close_ports().await.unwrap();
            d.signal().await;
            assert!(d.healthy().await && f.list("nizho-saved-ports").is_empty());
        }

        #[tokio::test]
        async fn a_saved_rule_in_the_default_zone_alone_is_unconfirmed() {
            let f = Fixture::zones("away-saved", "", "kdeconnect\n", "kdeconnect\n", "kdeconnect\n");
            f.flag("on");
            assert!(!f.confirmed().await);
        }

        #[tokio::test]
        async fn remote_login_has_ssh_at_home_only_and_it_is_closed_when_off() {
            let f = Fixture::new("ssh-on", "ssh\n", "ssh\n");
            f.ssh_flag("on");
            f.enforcer.enforce_exceptions().await.unwrap();
            assert_eq!(f.list("nizho-home-runtime"), ["ssh"]);
            assert_eq!(f.list("nizho-home-permanent"), ["ssh"]);
            assert!(f.list("nizho-runtime").is_empty());
            assert!(f.confirmed().await);
            f.ssh_flag("off");
            assert!(!f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert!(f.list("nizho-home-runtime").is_empty());
            assert_eq!(f.events(), ["firewall/put-back: The port for remote login was open while Remote login is off, so Nizho closed it"]);
            assert!(f.confirmed().await);
        }

        #[tokio::test]
        async fn both_exceptions_on_together() {
            let f = Fixture::new("both", "ssh\nkdeconnect\n", "ssh\nkdeconnect\n");
            f.flag("on");
            f.ssh_flag("on");
            f.enforcer.enforce_exceptions().await.unwrap();
            let mut home = f.list("nizho-home-runtime");
            home.sort();
            assert_eq!(home, ["kdeconnect", "ssh"]);
            assert!(f.confirmed().await);
            std::fs::write(f.dir.join("ssh-info"), SSH_INFO.replace("22/tcp", "22/tcp 23/tcp")).unwrap();
            assert!(!f.confirmed().await, "a widened ssh definition is unconfirmed");
        }

        #[tokio::test]
        async fn ssh_in_the_default_zone_is_closed_there_when_asked_while_remote_login_is_on() {
            let f = Fixture::zones("ssh-away", "ssh\n", "ssh\n", "ssh\n", "ssh\n");
            f.ssh_flag("on");
            assert!(!f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert_eq!(f.list("nizho-runtime"), ["ssh"]);
            f.enforcer.close_ports().await.unwrap();
            assert!(f.list("nizho-runtime").is_empty() && f.list("nizho-permanent").is_empty());
            assert_eq!(f.list("nizho-home-runtime"), ["ssh"]);
            assert!(f.confirmed().await);
        }

        #[tokio::test]
        async fn state_says_which_exceptions_are_on_only_when_confirmed() {
            let f = Fixture::zones("state", "http\n", "", "kdeconnect\n", "kdeconnect\n");
            f.flag("on");
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            assert!(!state.read().await.phone_link_at_home, "not confirmed yet");
            std::fs::write(f.dir.join("nizho-runtime"), "").unwrap();
            f.enforcer.enforce().await.unwrap();
            f.enforcer.update_state(&state).await;
            let s = state.read().await;
            assert!(s.firewall && s.phone_link_at_home && !s.remote_login_at_home);
        }

        fn calls(f: &Fixture) -> usize {
            std::fs::read_to_string(f.dir.join("calls")).map(|t| t.lines().count()).unwrap_or(0)
        }

        // Real time with a short interval: paused time would also fast-forward the timeouts
        // around the firewall-cmd child processes. The ten-minute figure itself is tested below.
        #[tokio::test]
        async fn the_full_check_runs_when_signalled_and_when_the_interval_has_passed() {
            let mut f = Fixture::new("fallback", "", "");
            f.enforcer.full_every = Duration::from_millis(400);
            f.enforcer.watching_flag().store(true, Ordering::SeqCst);
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            let first = calls(&f);
            assert!(first > 0 && state.read().await.firewall);

            // Quiet observations: no firewall-cmd at all, and the last result stands.
            for _ in 0..5 { f.enforcer.update_state(&state).await; }
            assert_eq!(calls(&f), first, "no firewall-cmd call inside the interval");
            assert!(state.read().await.firewall);

            tokio::time::sleep(Duration::from_millis(450)).await;
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), first * 2, "a full check once the interval has passed");

            // A change reported by firewalld forces a check now, and the flag is spent.
            f.enforcer.changed_flag().store(true, Ordering::SeqCst);
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), first * 3);
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), first * 3);
        }

        #[tokio::test]
        async fn without_the_watcher_the_full_check_runs_every_interval_of_the_unwatched_kind() {
            let mut f = Fixture::new("unwatched", "", "");
            f.enforcer.full_every = Duration::from_secs(3600);
            f.enforcer.unwatched_every = Duration::from_millis(200);
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            let first = calls(&f);
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), first, "inside the short interval nothing runs");
            tokio::time::sleep(Duration::from_millis(250)).await;
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), first * 2, "not watching: the short interval applies");
            // Watching again: back to the long one.
            f.enforcer.watching_flag().store(true, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(250)).await;
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), first * 2, "watching: the long interval applies");
        }

        #[test]
        fn the_shipped_fallback_is_ten_minutes() {
            assert_eq!(UNWATCHED_CHECK_EVERY, Duration::from_secs(60));
            assert_eq!(FULL_CHECK_EVERY, Duration::from_secs(600));
        }

        fn last(at: Instant, answered: bool) -> LastCheck {
            LastCheck { at, found: Found { confirmed: answered, answered, seen: None, rest: answered, printers: false }, allowed: Some(vec![]), opening: None }
        }

        #[tokio::test(start_paused = true)]
        async fn ten_minutes_pass_on_a_paused_clock() {
            let ten = FULL_CHECK_EVERY;
            let l = last(Instant::now(), true);
            for _ in 0..9 {
                tokio::time::advance(Duration::from_secs(60)).await;
                assert!(!needs_full_check(Some(&l), Instant::now(), false, &Some(vec![]), ten));
            }
            tokio::time::advance(Duration::from_secs(60)).await;
            assert!(needs_full_check(Some(&l), Instant::now(), false, &Some(vec![]), ten));
        }

        #[tokio::test]
        async fn a_changed_flag_file_or_a_failed_check_is_looked_at_again_at_once() {
            let f = Fixture::zones("flagchange", "http\n", "", "", "");
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            let first = calls(&f);
            // The user turns phone linking on: the exceptions differ, so the full check runs.
            f.flag("on");
            f.enforcer.update_state(&state).await;
            assert!(calls(&f) > first);
            assert!(!state.read().await.firewall, "something else is open, so not confirmed");
            // An answer that is not a confirmation stands until something changes.
            let before = calls(&f);
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), before);
            assert!(!state.read().await.firewall, "and it is never turned into a confirmation");
            // No answer at all: every observation checks again until there is one.
            std::fs::write(f.dir.join("down"), "").unwrap();
            f.enforcer.changed_flag().store(true, Ordering::SeqCst);
            for _ in 0..2 {
                let before = calls(&f);
                f.enforcer.update_state(&state).await;
                assert!(calls(&f) > before);
            }
        }

        #[tokio::test]
        async fn a_check_that_was_cut_off_leaves_no_older_confirmation_behind() {
            let f = Fixture::new("cutoff", "", "");
            f.enforcer.watching_flag().store(true, Ordering::SeqCst);
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            assert!(state.read().await.firewall);
            std::fs::write(f.dir.join("nizho-ports"), "8080/tcp").unwrap();
            std::fs::write(f.dir.join("slow"), "").unwrap();
            f.enforcer.changed_flag().store(true, Ordering::SeqCst);
            assert!(tokio::time::timeout(Duration::from_millis(200), f.enforcer.update_state(&state)).await.is_err());
            std::fs::remove_file(f.dir.join("slow")).unwrap();
            f.enforcer.update_state(&state).await;
            assert!(!state.read().await.firewall, "the port is open and the last finished check is older than that");
        }

        // ---- a repair that does not help ----

        /// The firewall control alone, under the real reconcile code, with a clock the test moves.
        struct Daemon { enforcers: Vec<Box<dyn AsyncEnforcer>>, changed: Arc<AtomicBool>, state: SharedState }

        impl Daemon {
            async fn start(f: &mut Fixture) -> Self {
                let idle = FirewallEnforcer::with_parts("false", "", "", Arc::new(|_, _, _, _| {}));
                let e = std::mem::replace(&mut f.enforcer, idle);
                e.watching_flag().store(true, Ordering::SeqCst);
                let d = Self { changed: e.changed_flag(), enforcers: vec![Box::new(e)], state: Default::default() };
                crate::reconcile::reconcile(&d.enforcers, &d.state, false).await;
                d
            }
            async fn healthy(&self) -> bool { self.state.read().await.firewall }
            /// One round of the main loop, a minute later. The clock only stands still while it is moved:
            /// a paused clock would also run out the time limits of the firewall-cmd processes.
            async fn minute(&self) {
                tokio::time::pause();
                tokio::time::advance(Duration::from_secs(60)).await;
                tokio::time::resume();
                crate::reconcile::reconcile(&self.enforcers, &self.state, false).await;
            }
            /// What the watcher does when firewalld reports a change.
            async fn signal(&self) {
                self.changed.store(true, Ordering::SeqCst);
                crate::reconcile::reconcile_only(&self.enforcers, &self.state, false, Some("firewall")).await;
            }
        }

        /// The helper programs started so far, by name, and the most that ran at the same time.
        fn started(dir: &Path, name: &str) -> usize {
            std::fs::read_to_string(dir.join("started")).map(|t| t.lines().filter(|l| *l == name).count()).unwrap_or(0)
        }
        fn most_at_once(dir: &Path) -> usize {
            let (mut now, mut most) = (0usize, 0usize);
            for c in std::fs::read_to_string(dir.join("peak")).unwrap_or_default().lines() {
                if c == "+" { now += 1; most = most.max(now); } else { now = now.saturating_sub(1); }
            }
            most
        }

        // ---- firewalld asked over D-Bus, without firewall-cmd ----

        use std::sync::atomic::AtomicUsize;
        use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
        type Settings = HashMap<String, OwnedValue>;
        type Active = HashMap<String, HashMap<String, Vec<String>>>;

        /// firewalld on a bus of the test's own. It answers from the files the stand-in for firewall-cmd
        /// keeps, so both say the same about the same firewall. With the file "odd" its lists have another
        /// shape, with "renamed" the ports of a zone have a name of a later version, with "hang" it takes its
        /// time, with "down" it is not running.
        #[derive(Clone)]
        struct Fake { dir: PathBuf, asked: Arc<AtomicUsize> }

        fn value<'a, T: Into<Value<'a>>>(v: T) -> OwnedValue { v.into().try_to_owned().unwrap() }

        impl Fake {
            fn words(&self, file: &str) -> Vec<String> {
                std::fs::read_to_string(self.dir.join(file)).unwrap_or_default().split_whitespace().map(str::to_owned).collect()
            }
            fn lines(&self, file: &str) -> Vec<String> {
                std::fs::read_to_string(self.dir.join(file)).unwrap_or_default().lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect()
            }
            fn ports(&self, file: &str) -> Vec<(String, String)> {
                self.words(file).iter().filter_map(|p| p.split_once('/')).map(|(p, k)| (p.to_owned(), k.to_owned())).collect()
            }
            async fn asked(&self) -> zbus::fdo::Result<()> {
                self.asked.fetch_add(1, Ordering::SeqCst);
                if self.dir.join("hang").exists() { tokio::time::sleep(Duration::from_secs(5)).await; }
                if self.dir.join("down").exists() { return Err(zbus::fdo::Error::Failed("NOT_RUNNING".into())); }
                Ok(())
            }
            /// A list, left out when it is empty, as firewalld does.
            fn put<'a, T: Into<Value<'a>>>(&self, s: &mut Settings, name: &str, list: Vec<T>) where Vec<T>: Into<Value<'a>> {
                if list.is_empty() { return; }
                s.insert(name.into(), if self.dir.join("odd").exists() { value("odd") } else { value(list) });
            }
            fn zone(&self, zone: &str, kind: &str) -> Settings {
                let mut s = Settings::new();
                let (mut services, mut rules) = (self.lines(&format!("{zone}-{kind}")), self.lines(&format!("{zone}-{kind}-rich")));
                if zone == SHARED {
                    s.insert("target".into(), value("ACCEPT"));
                    services = vec!["dhcp".into(), "dns".into()];
                    rules.push(r#"rule priority="32767" reject"#.into());
                } else {
                    s.insert("target".into(), value("%%REJECT%%"));
                    services.insert(0, "dhcpv6-client".into());
                }
                self.put(&mut s, "services", services);
                self.put(&mut s, if self.dir.join("renamed").exists() { "port_list" } else { "ports" }, self.ports(&if kind == "runtime" { format!("{zone}-ports") } else { format!("{zone}-saved-ports") }));
                self.put(&mut s, "rules_str", rules);
                for (name, yes) in [("masquerade", false), ("forward", true), ("icmp_block_inversion", false)] { s.insert(name.into(), value(yes)); }
                for name in ["ingress_priority", "egress_priority"] { s.insert(name.into(), value(0i32)); }
                s
            }
            fn active(&self) -> Active {
                let mut zones = Active::new();
                let mut last = String::new();
                for line in self.lines("active-zones") {
                    match line.split_once(':') {
                        Some((kind, list)) if !last.is_empty() => { zones.get_mut(&last).unwrap().insert(kind.to_owned(), list.split_whitespace().map(str::to_owned).collect()); }
                        _ => { last = line.split_whitespace().next().unwrap().to_owned(); zones.insert(last.clone(), HashMap::new()); }
                    }
                }
                zones
            }
        }

        struct Main(Fake);
        #[zbus::interface(name = "org.fedoraproject.FirewallD1")]
        impl Main {
            #[zbus(name = "getDefaultZone")]
            async fn default_zone(&self) -> zbus::fdo::Result<String> {
                self.0.asked().await?;
                Ok(self.0.words("default").first().cloned().unwrap_or_else(|| "nizho".into()))
            }
            #[zbus(name = "getServiceSettings2")]
            async fn service(&self, service: String) -> zbus::fdo::Result<Settings> {
                self.0.asked().await?;
                let info = if service == "dhcpv6-client" { "x\n  ports: 546/udp\n  destination: ipv6:fe80::/64\n".to_string() }
                    else { std::fs::read_to_string(self.0.dir.join(format!("{service}-info"))).map_err(|_| zbus::fdo::Error::Failed("INVALID_SERVICE".into()))? };
                let field = |name: &str| -> Vec<String> { info.lines().find_map(|l| l.trim().strip_prefix(name)?.strip_prefix(':'))
                    .unwrap_or("").split_whitespace().map(str::to_owned).collect() };
                let ports = |name: &str| -> Vec<(String, String)> { field(name).iter().filter_map(|p| p.split_once('/')).map(|(p, k)| (p.to_owned(), k.to_owned())).collect() };
                let mut s = Settings::new();
                self.0.put(&mut s, "ports", ports("ports"));
                self.0.put(&mut s, "source_ports", ports("source-ports"));
                for (name, key) in [("protocols", "protocols"), ("modules", "modules"), ("includes", "includes"), ("helpers", "helpers")] { self.0.put(&mut s, key, field(name)); }
                let to: HashMap<String, String> = field("destination").iter().filter_map(|d| d.split_once(':')).map(|(k, a)| (k.to_owned(), a.to_owned())).collect();
                if !to.is_empty() { s.insert("destination".into(), value(to)); }
                Ok(s)
            }
        }

        struct Zones(Fake);
        #[zbus::interface(name = "org.fedoraproject.FirewallD1.zone")]
        impl Zones {
            #[zbus(name = "getActiveZones")]
            async fn active(&self) -> zbus::fdo::Result<Active> { self.0.asked().await?; Ok(self.0.active()) }
            #[zbus(name = "getZoneSettings2")]
            async fn settings(&self, zone: String) -> zbus::fdo::Result<Settings> { self.0.asked().await?; Ok(self.0.zone(&zone, "runtime")) }
            #[zbus(name = "getServices")]
            async fn services(&self, zone: String) -> zbus::fdo::Result<Vec<String>> { self.0.asked().await?; Ok(self.0.lines(&format!("{zone}-runtime"))) }
            #[zbus(name = "getPorts")]
            async fn ports(&self, zone: String) -> zbus::fdo::Result<Vec<Vec<String>>> {
                self.0.asked().await?;
                Ok(self.0.ports(&format!("{zone}-ports")).into_iter().map(|(p, k)| vec![p, k]).collect())
            }
            #[zbus(name = "getRichRules")]
            async fn rich(&self, zone: String) -> zbus::fdo::Result<Vec<String>> { self.0.asked().await?; Ok(self.0.lines(&format!("{zone}-runtime-rich"))) }
        }

        struct Direct(Fake);
        #[zbus::interface(name = "org.fedoraproject.FirewallD1.direct")]
        impl Direct {
            #[zbus(name = "getAllRules")]
            async fn rules(&self) -> zbus::fdo::Result<Vec<(String, String, String, i32, Vec<String>)>> { self.0.asked().await?; Ok(Vec::new()) }
            #[zbus(name = "getAllPassthroughs")]
            async fn passthroughs(&self) -> zbus::fdo::Result<Vec<(String, Vec<String>)>> { self.0.asked().await?; Ok(Vec::new()) }
        }

        /// The policies of Fedora 44: one that is in use and lets in what IPv6 needs, the others turned off.
        struct Policies(Fake);
        #[zbus::interface(name = "org.fedoraproject.FirewallD1.policy")]
        impl Policies {
            #[zbus(name = "getPolicies")]
            async fn names(&self) -> zbus::fdo::Result<Vec<String>> { self.0.asked().await?; Ok(vec!["allow-host-ipv6".into(), "gateway-lan-to-HOST".into()]) }
            #[zbus(name = "getActivePolicies")]
            async fn active(&self) -> zbus::fdo::Result<Active> {
                self.0.asked().await?;
                Ok([("allow-host-ipv6".to_string(), [("ingress_zones".to_string(), vec!["ANY".to_string()]), ("egress_zones".to_string(), vec!["HOST".to_string()])].into())].into())
            }
            #[zbus(name = "getPolicySettings")]
            async fn settings(&self, policy: String) -> zbus::fdo::Result<Settings> {
                self.0.asked().await?;
                let mut s = Settings::new();
                let host = policy == "allow-host-ipv6";
                s.insert("disable".into(), value(!host));
                s.insert("priority".into(), value(if host { -15000i32 } else { 1000 }));
                s.insert("target".into(), value("CONTINUE"));
                s.insert("masquerade".into(), value(false));
                self.0.put(&mut s, "ingress_zones", if host { vec!["ANY".to_string()] } else { vec!["internal".into(), "home".into()] });
                self.0.put(&mut s, "egress_zones", vec!["HOST".to_string()]);
                if host { self.0.put(&mut s, "rich_rules", vec![r#"rule family="ipv6" icmp-type name="neighbour-advertisement" accept"#.to_string(), r#"rule family="ipv6" icmp-type name="mld-listener-report" accept"#.into()]); }
                else { self.0.put(&mut s, "services", vec!["dhcp".to_string(), "dns".into(), "ssh".into()]); }
                // Something that is in the firewall's own policies only while "policy-opens" is there.
                if host && self.0.dir.join("policy-opens").exists() { self.0.put(&mut s, "services", vec!["ssh".to_string()]); }
                Ok(s)
            }
        }

        struct Saving(Fake);
        #[zbus::interface(name = "org.fedoraproject.FirewallD1.config")]
        impl Saving {
            #[zbus(name = "getZoneByName")]
            async fn zone(&self, zone: String) -> zbus::fdo::Result<OwnedObjectPath> {
                self.0.asked().await?;
                let at = [ZONE, HOME, SHARED].iter().position(|z| *z == zone).ok_or_else(|| zbus::fdo::Error::Failed("INVALID_ZONE".into()))?;
                Ok(zbus::zvariant::ObjectPath::try_from(format!("/org/fedoraproject/FirewallD1/config/zone/{at}")).unwrap().into())
            }
        }

        struct Saved(Fake, &'static str);
        #[zbus::interface(name = "org.fedoraproject.FirewallD1.config.zone")]
        impl Saved {
            #[zbus(name = "getSettings2")]
            async fn settings(&self) -> zbus::fdo::Result<Settings> { self.0.asked().await?; Ok(self.0.zone(self.1, "permanent")) }
        }

        /// The bus and the firewalld on it. Both go when this is dropped.
        struct OnBus { daemon: std::process::Child, firewalld: Option<zbus::Connection>, asked: Arc<AtomicUsize> }
        impl OnBus {
            fn asked(&self) -> usize { self.asked.load(Ordering::SeqCst) }
            /// The whole bus goes away, as when the connection is lost.
            fn stop(&mut self) { self.firewalld = None; let _ = self.daemon.kill(); let _ = self.daemon.wait(); }
        }
        impl Drop for OnBus { fn drop(&mut self) { self.stop(); } }

        impl Fixture {
            /// Puts firewalld on a bus of the test's own and lets the control ask it there, as nizhod does
            /// on the system bus. `limit` is how long an answer may take.
            async fn on_the_bus(&mut self, limit: Duration) -> OnBus {
                let sock = self.dir.join("bus");
                let addr = format!("unix:path={}", sock.display());
                let daemon = std::process::Command::new("dbus-daemon")
                    .args(["--session", "--nofork", &format!("--address={addr}")])
                    .env("XDG_RUNTIME_DIR", &self.dir).env_remove("DBUS_SESSION_BUS_ADDRESS")
                    .stdout(std::process::Stdio::null()).spawn().expect("dbus-daemon");
                for _ in 0..500 { if sock.exists() { break; } std::thread::sleep(Duration::from_millis(10)); }
                let fake = Fake { dir: self.dir.clone(), asked: Arc::default() };
                let mut firewalld = zbus::connection::Builder::address(addr.as_str()).unwrap()
                    .name("org.fedoraproject.FirewallD1").unwrap()
                    .serve_at("/org/fedoraproject/FirewallD1", Main(fake.clone())).unwrap()
                    .serve_at("/org/fedoraproject/FirewallD1", Zones(fake.clone())).unwrap()
                    .serve_at("/org/fedoraproject/FirewallD1", Direct(fake.clone())).unwrap()
                    .serve_at("/org/fedoraproject/FirewallD1", Policies(fake.clone())).unwrap()
                    .serve_at("/org/fedoraproject/FirewallD1/config", Saving(fake.clone())).unwrap();
                for (at, zone) in [ZONE, HOME, SHARED].into_iter().enumerate() {
                    firewalld = firewalld.serve_at(format!("/org/fedoraproject/FirewallD1/config/zone/{at}"), Saved(fake.clone(), zone)).unwrap();
                }
                let firewalld = firewalld.build().await.unwrap();
                self.enforcer.bus = Some(Firewalld::within(Arc::new(move || { let a = addr.clone(); Box::pin(async move {
                    zbus::connection::Builder::address(a.as_str())?.build().await
                }) }), limit));
                OnBus { daemon, firewalld: Some(firewalld), asked: fake.asked }
            }
        }

        #[tokio::test]
        async fn a_full_check_asks_firewalld_itself_and_starts_no_firewall_cmd() {
            // As the image comes: printers can be found on home networks.
            let mut f = Fixture::new("bus-full", "mdns\n", "mdns\n");
            let bus = f.on_the_bus(Duration::from_secs(12)).await;
            std::fs::write(f.dir.join("count-peak"), "").unwrap();
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            assert!(state.read().await.firewall, "confirmed from firewalld's own answers");
            assert!(bus.asked() >= 12, "twelve questions, some of them in more than one call: {}", bus.asked());
            assert_eq!(started(&f.dir, "firewall-cmd"), 0, "each firewall-cmd is a Python program; before, a full check started twelve");
            assert_eq!((started(&f.dir, "nft"), most_at_once(&f.dir)), (1, 1), "one small helper, the kernel's own list; before, nine ran at the same time");

            // What the check noticed before, it notices now: a port opened by hand, in use or only saved.
            for (file, text) in [("nizho-ports", "8080/tcp"), ("nizho-saved-ports", "8081/tcp"), ("nizho-runtime", "http\n"), ("nizho-home-permanent", "mdns\nssh\n"), ("policy-opens", "")] {
                std::fs::write(f.dir.join(file), text).unwrap();
                f.enforcer.changed_flag().store(true, Ordering::SeqCst);
                f.enforcer.update_state(&state).await;
                assert!(!state.read().await.firewall, "{file}");
                if file == "policy-opens" { std::fs::remove_file(f.dir.join(file)).unwrap(); } else { std::fs::write(f.dir.join(file), if file == "nizho-home-permanent" { "mdns\n" } else { "" }).unwrap(); }
                f.enforcer.changed_flag().store(true, Ordering::SeqCst);
                f.enforcer.update_state(&state).await;
                assert!(state.read().await.firewall, "closed again: {file}");
            }
            assert_eq!(started(&f.dir, "firewall-cmd"), 0);
        }

        #[tokio::test]
        async fn a_quiet_hour_starts_one_small_helper_a_minute_and_no_firewall_cmd() {
            let mut f = Fixture::new("bus-hour", "mdns\n", "mdns\n");
            let bus = f.on_the_bus(Duration::from_secs(12)).await;
            let dir = f.dir.clone();
            let d = Daemon::start(&mut f).await;
            assert!(d.healthy().await);
            let (helpers, asked) = (std::fs::read_to_string(dir.join("started")).unwrap().lines().count(), bus.asked());
            for _ in 0..60 { d.minute().await; }
            assert!(d.healthy().await);
            let all = std::fs::read_to_string(dir.join("started")).unwrap().lines().count() - helpers;
            // Before: 72 firewall-cmd (six full checks of twelve) beside the 60 looks at the kernel's list.
            assert_eq!((started(&dir, "firewall-cmd"), all), (0, 60), "child processes in an hour in which nothing happens");
            let full = (bus.asked() - asked) / asked;
            assert_eq!(full, 6, "the full check still runs every ten minutes");
            // A change firewalld reports is looked at at once, as before, and that starts nothing either.
            std::fs::write(dir.join("nizho-ports"), "8080/tcp").unwrap();
            d.signal().await;
            assert!(!d.healthy().await);
            assert_eq!(d.state.read().await.settings.iter().filter(|e| e.id == "firewall").map(|e| e.scope.clone()).collect::<Vec<_>>(), ["8080/tcp away"]);
            assert_eq!(started(&dir, "firewall-cmd"), 0);
        }

        /// What one check found, without the text it keeps to tell one finding from the next.
        async fn found(f: &Fixture) -> (bool, bool, bool, bool, Vec<Left>, Vec<ByHand>) {
            let (found, _) = f.enforcer.check().await;
            (found.confirmed, found.answered, found.rest, found.printers, f.enforcer.left.lock().unwrap().clone(), f.enforcer.by_hand.lock().unwrap().clone())
        }

        #[tokio::test]
        async fn what_firewalld_says_on_the_bus_is_judged_as_what_firewall_cmd_prints() {
            type Change = (&'static str, &'static str);
            const SHARING: &str = "nizho (default)\n  interfaces: enp1s0\nnm-shared\n  interfaces: wlan0\n";
            const DHCP_INFO: &str = "dhcp\n  ports: 67/udp\n  protocols: \n  source-ports: \n  modules: \n  destination: \n  includes: \n  helpers: \n";
            const DNS_INFO: &str = "dns\n  ports: 53/tcp 53/udp\n  protocols: \n  source-ports: \n  modules: \n  destination: \n  includes: \n  helpers: \n";
            let cases: &[(&[Change], bool)] = &[
                (&[], true),
                (&[("nizho-home-runtime", ""), ("nizho-home-permanent", "")], true),
                (&[("nizho-runtime", "http\n")], false),
                (&[("nizho-permanent", "ssh\n")], false),
                (&[("nizho-ports", "8080/tcp")], false),
                (&[("nizho-home-ports", "9000-9010/udp 22/tcp")], false),
                (&[("nizho-saved-ports", "8080/tcp")], false),
                // Of a switch that is off: it opens with the next restart and is closed then.
                (&[("nizho-home-saved-ports", "1714-1764/tcp 1714-1764/udp")], true),
                (&[("phone-link", "on\n"), ("nizho-home-runtime", "kdeconnect\nmdns\n"), ("nizho-home-permanent", "kdeconnect\nmdns\n")], true),
                (&[("phone-link", "on\n"), ("remote-login", "on\n"), ("nizho-home-runtime", "kdeconnect\nmdns\nssh\n"), ("nizho-home-permanent", "kdeconnect\nmdns\nssh\n")], true),
                (&[("phone-link", "on\n")], true),
                (&[("phone-link", "on\n"), ("nizho-home-runtime", "kdeconnect\nmdns\n"), ("nizho-home-permanent", "kdeconnect\nmdns\n"), ("nizho-runtime", "kdeconnect\n")], false),
                (&[("nizho-home-runtime", "kdeconnect\nmdns\n")], false),
                (&[("remote-login", "on\n"), ("nizho-home-runtime", "mdns\nssh\n"), ("nizho-home-permanent", "mdns\nssh\n"), ("ssh-info", "ssh\n  ports: 22/tcp 2222/tcp\n  protocols: \n  source-ports: \n  helpers: \n  destination: \n  includes: \n")], false),
                (&[("mdns-info", "mdns\n  ports: 5353/udp\n  protocols: \n  source-ports: \n  modules: \n  destination: ipv4:224.0.0.251\n  includes: \n  helpers: \n")], false),
                (&[("nizho-runtime-rich", "rule family=\"ipv4\" source address=\"192.168.1.20\" port port=\"8080\" protocol=\"tcp\" accept\n")], false),
                (&[("nizho-home-runtime-rich", "rule family=\"ipv4\" accept\n")], false),
                (&[("active-zones", "nizho (default)\n  interfaces: wlp2s0\ndocker\n  interfaces: docker0\n")], false),
                (&[("active-zones", "public (default)\n  interfaces: wlp2s0\n"), ("default", "public\n")], false),
                (&[("active-zones", "nizho (default)\n  interfaces: wlp2s0\nnizho-home\n  interfaces: enp3s0\n")], true),
                (&[("active-zones", SHARING), ("dhcp-info", DHCP_INFO), ("dns-info", DNS_INFO)], true),
                (&[("active-zones", SHARING), ("dhcp-info", DHCP_INFO), ("dns-info", DNS_INFO), ("nm-shared-runtime-rich", "rule family=\"ipv4\" accept\n")], false),
                (&[("active-zones", SHARING), ("dhcp-info", DHCP_INFO), ("dns-info", "dns\n  ports: 53/tcp 53/udp 22/tcp\n  protocols: \n  source-ports: \n  modules: \n  destination: \n  includes: \n  helpers: \n")], false),
                (&[("down", "")], false),
            ];
            for (n, (changes, good)) in cases.iter().enumerate() {
                let mut f = Fixture::new(&format!("same-{n}"), "mdns\n", "mdns\n");
                for (file, text) in *changes { std::fs::write(f.dir.join(file), text).unwrap(); }
                let by_firewall_cmd = found(&f).await;
                assert_eq!(by_firewall_cmd.0, *good, "{changes:?}");
                let before = started(&f.dir, "firewall-cmd");
                let bus = f.on_the_bus(Duration::from_secs(12)).await;
                assert_eq!(found(&f).await, by_firewall_cmd, "{changes:?}");
                assert!(bus.asked() > 0);
                // firewall-cmd is still needed where firewalld is not running, and for the saved rules of a
                // shared network, to which it adds what NetworkManager knows.
                let shared = changes.iter().any(|c| c.1 == SHARING);
                if !shared && changes != &[("down", "")] { assert_eq!(started(&f.dir, "firewall-cmd"), before, "{changes:?}"); }
            }
        }

        #[tokio::test]
        async fn when_firewalld_cannot_be_asked_on_the_bus_firewall_cmd_is_started_as_before() {
            let mut f = Fixture::new("bus-gone", "mdns\n", "mdns\n");
            let mut bus = f.on_the_bus(Duration::from_secs(12)).await;
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            assert!(state.read().await.firewall && started(&f.dir, "firewall-cmd") == 0);

            // Answers of a shape nobody expects are not read as "nothing is open".
            std::fs::write(f.dir.join("odd"), "").unwrap();
            std::fs::write(f.dir.join("nizho-ports"), "8080/tcp").unwrap();
            f.enforcer.changed_flag().store(true, Ordering::SeqCst);
            f.enforcer.update_state(&state).await;
            assert!(!state.read().await.firewall, "the open port is seen, by firewall-cmd");
            assert!(started(&f.dir, "firewall-cmd") > 0);
            std::fs::write(f.dir.join("nizho-ports"), "").unwrap();
            f.enforcer.changed_flag().store(true, Ordering::SeqCst);
            f.enforcer.update_state(&state).await;
            assert!(state.read().await.firewall);
            std::fs::remove_file(f.dir.join("odd")).unwrap();

            // Neither is a list that has got a new name.
            std::fs::write(f.dir.join("renamed"), "").unwrap();
            for file in ["nizho-ports", "nizho-saved-ports"] {
                std::fs::write(f.dir.join(file), "8080/tcp").unwrap();
                f.enforcer.changed_flag().store(true, Ordering::SeqCst);
                f.enforcer.update_state(&state).await;
                assert!(!state.read().await.firewall, "{file}: the open port is seen, by firewall-cmd");
                std::fs::write(f.dir.join(file), "").unwrap();
            }
            std::fs::remove_file(f.dir.join("renamed")).unwrap();

            // The bus is gone: every question goes to firewall-cmd, and the verdicts are the old ones.
            bus.stop();
            let before = started(&f.dir, "firewall-cmd");
            f.enforcer.changed_flag().store(true, Ordering::SeqCst);
            f.enforcer.update_state(&state).await;
            assert!(state.read().await.firewall);
            assert_eq!(started(&f.dir, "firewall-cmd") - before, 12);
            std::fs::write(f.dir.join("nizho-runtime"), "http\n").unwrap();
            f.enforcer.changed_flag().store(true, Ordering::SeqCst);
            f.enforcer.update_state(&state).await;
            assert!(!state.read().await.firewall);
            // And neither way answers: nothing is known, which is never "in place".
            std::fs::write(f.dir.join("nizho-runtime"), "").unwrap();
            std::fs::write(f.dir.join("down"), "").unwrap();
            f.enforcer.changed_flag().store(true, Ordering::SeqCst);
            f.enforcer.update_state(&state).await;
            assert!(!state.read().await.firewall);
            assert!(!f.enforcer.last.lock().unwrap().as_ref().unwrap().found.answered);
        }

        #[tokio::test]
        async fn a_firewalld_that_takes_too_long_on_the_bus_confirms_nothing() {
            let mut f = Fixture::new("bus-late", "mdns\n", "mdns\n");
            let _bus = f.on_the_bus(Duration::from_millis(300)).await;
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            assert!(state.read().await.firewall);
            std::fs::write(f.dir.join("hang"), "").unwrap();
            f.enforcer.changed_flag().store(true, Ordering::SeqCst);
            f.enforcer.update_state(&state).await;
            assert!(!state.read().await.firewall, "no answer is not a confirmation");
            assert!(!f.enforcer.last.lock().unwrap().as_ref().unwrap().found.answered);
            assert_eq!(started(&f.dir, "firewall-cmd"), 0, "firewall-cmd would wait for the same firewalld");
            // Without an answer the next look asks again, with no signal and before the ten minutes are over.
            std::fs::remove_file(f.dir.join("hang")).unwrap();
            f.enforcer.watching_flag().store(true, Ordering::SeqCst);
            f.enforcer.update_state(&state).await;
            assert!(state.read().await.firewall);
        }

        #[tokio::test]
        async fn a_repair_reads_on_the_bus_and_changes_with_firewall_cmd() {
            let mut f = Fixture::zones("bus-repair", "ssh\n", "ssh\n", "mdns\n", "mdns\n");
            let _bus = f.on_the_bus(Duration::from_secs(12)).await;
            let dir = f.dir.clone();
            let d = Daemon::start(&mut f).await;
            assert!(d.healthy().await, "closed and confirmed");
            assert!(f.list("nizho-runtime").is_empty() && f.list("nizho-permanent").is_empty());
            let calls: Vec<String> = std::fs::read_to_string(dir.join("calls")).unwrap().lines().map(str::to_owned).collect();
            assert_eq!(calls, ["--zone=nizho --remove-service=ssh", "--permanent --zone=nizho --remove-service=ssh"], "firewall-cmd was started for the two changes only");
            assert_eq!(f.events(), ["firewall/put-back: The port for remote login was open while Remote login is off, so Nizho closed it"]);
        }

        /// Every repair asks for the default zone once; a check never does.
        fn repairs(f: &Fixture) -> usize {
            std::fs::read_to_string(f.dir.join("calls")).unwrap().lines().filter(|l| *l == "--get-default-zone").count()
        }

        #[tokio::test]
        async fn a_firewall_no_repair_can_fix_is_repaired_every_ten_minutes_and_stays_unconfirmed() {
            // Each check asks eleven things: two of them are the saved ports of the two zones.
            for (what, file, text, starts) in [("a port", "nizho-ports", "8080/tcp", 34),
                                               ("a foreign zone", "active-zones", "nizho (default)\n  interfaces: wlp2s0\ndocker\n  interfaces: docker0\n", 34)] {
                let mut f = Fixture::new("stuck", "", "");
                let good = std::fs::read_to_string(f.dir.join(file)).unwrap_or_default();
                std::fs::write(f.dir.join(file), text).unwrap();
                let d = Daemon::start(&mut f).await;
                assert!(!d.healthy().await);
                assert_eq!((repairs(&f), calls(&f)), (1, starts), "{what}: check, repair, check");
                for minute in 1..=60 {
                    d.minute().await;
                    assert!(!d.healthy().await, "{what}: needs attention the whole time");
                    assert_eq!(repairs(&f), 1 + minute / 10, "{what}, minute {minute}");
                }
                // Two checks and a repair every ten minutes; every minute it was about 60 times as many.
                assert_eq!(calls(&f) - starts, 6 * starts, "{what}: firewall-cmd starts in an hour");

                std::fs::write(f.dir.join(file), good).unwrap();
                d.signal().await;
                assert!(d.healthy().await, "{what}: good again with the first check after the cause is gone");
            }
        }

        #[tokio::test]
        async fn nizhod_repairs_a_firewall_at_start_only_when_it_is_wrong() {
            let home_default = "nizho-home (default)\n  interfaces: wlp2s0\n";
            for (what, saved, saved_home, zones, wanted) in [
                ("right", "", "", None, 0),
                ("a saved rule that is not in use yet", "ssh\n", "", None, 1),
                ("the same in the home zone", "", "kdeconnect\n", None, 1),
                ("another zone of ours is the default", "", "", Some(home_default), 1),
            ] {
                let mut f = Fixture::zones("at-start", "", saved, "", saved_home);
                if let Some(z) = zones { std::fs::write(f.dir.join("active-zones"), z).unwrap(); }
                let idle = FirewallEnforcer::with_parts("false", "", "", Arc::new(|_, _, _, _| {}));
                let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(std::mem::replace(&mut f.enforcer, idle))];
                let state: SharedState = Default::default();
                let failed = crate::reconcile::reconcile_at_start(&es, &state).await;
                assert_eq!(repairs(&f), wanted, "{what}");
                assert!(f.list("nizho-permanent").is_empty() && f.list("nizho-home-permanent").is_empty(), "{what}");
                assert_eq!(failed.is_empty(), zones.is_none(), "{what}");
                assert_eq!(state.read().await.firewall, zones.is_none(), "{what}");
                if wanted == 0 { assert_eq!(calls(&f), 11, "one check; check, repair, check were 34"); }
            }
        }

        #[tokio::test]
        async fn a_port_opened_by_hand_while_its_switch_is_off_is_closed_and_the_switch_is_named() {
            let ssh = "The port for remote login was open while Remote login is off. Nizho closed it. The switch is in Settings, under Advanced. [Advanced]";
            let phone = "The port for phone linking was open while Phone linking is off. Nizho closed it. The switch is in Settings, under Devices. [Devices/phone]";
            for (zone, ports, said) in [("nizho", "22/tcp", ssh), ("nizho-home", "22/tcp", ssh), ("nizho", "1716/udp", phone), ("nizho-home", "1714-1764/tcp", phone)] {
                let mut f = Fixture::new("by-hand", "", "");
                let d = Daemon::start(&mut f).await;
                for file in ["ports", "saved-ports"] { std::fs::write(f.dir.join(format!("{zone}-{file}")), ports).unwrap(); }
                d.signal().await;
                assert!(d.healthy().await, "{zone} {ports}");
                for file in ["ports", "saved-ports"] { assert!(f.list(&format!("{zone}-{file}")).is_empty(), "{zone} {ports} {file}"); }
                assert_eq!(f.told(), [said]);
            }
            // Told as soon as it is closed, also when a later command fails.
            let mut f = Fixture::new("by-hand-stuck", "", "");
            for file in ["nizho-ports", "nizho-saved-ports", "saved-stuck"] { std::fs::write(f.dir.join(file), "22/tcp").unwrap(); }
            let d = Daemon::start(&mut f).await;
            assert!(f.list("nizho-ports").is_empty() && f.list("nizho-saved-ports") == ["22/tcp"]);
            assert_eq!(f.told(), [ssh]);
            drop(d);
            drop(f);
            // Any other port is the person's own, also a range that only holds one of these.
            for port in ["8080/tcp", "22/udp", "1-65535/tcp", "1700-1720/tcp"] {
                let mut f = Fixture::new("by-hand-other", "", "");
                std::fs::write(f.dir.join("nizho-ports"), port).unwrap();
                let d = Daemon::start(&mut f).await;
                assert!(!d.healthy().await && f.list("nizho-ports") == [port] && f.told().is_empty(), "{port}");
            }
            // A range that holds the port of a switch that is off stays open too, and the entry says which switch.
            for (zone, port, flag, covers) in [("nizho", "20-25/tcp", "off", Some("Remote login=22/tcp")), ("nizho-home", "1-65535/tcp", "off", Some("Phone linking=1714-1764/tcp, Remote login=22/tcp")),
                ("nizho", "1700-1720/udp", "off", Some("Phone linking=1714-1764/udp")), ("nizho", "20-25/tcp", "on", Some("Remote login@22/tcp")), ("nizho-home", "20-25/tcp", "on", None), ("nizho", "8080/tcp", "off", None), ("nizho", "20-25/udp", "off", None)] {
                let mut f = Fixture::new("by-hand-wide", "", "");
                f.ssh_flag(flag);
                if flag == "on" { for file in ["nizho-home-runtime", "nizho-home-permanent"] { std::fs::write(f.dir.join(file), "ssh\n").unwrap(); } }
                std::fs::write(f.dir.join(format!("{zone}-ports")), port).unwrap();
                let d = Daemon::start(&mut f).await;
                assert_eq!(f.list(&format!("{zone}-ports")), [port]);
                assert_eq!(d.state.read().await.settings.iter().map(|e| e.more.get("covers").map(String::as_str)).collect::<Vec<_>>(), [covers], "{zone} {port} {flag}");
            }
        }

        #[tokio::test]
        async fn a_firewall_that_was_stopped_or_changed_is_put_back_and_told() {
            let mut f = Fixture::new("told", "", "");
            let d = Daemon::start(&mut f).await;
            assert!(d.healthy().await && f.told().is_empty());
            let stop = |text: &str| { std::fs::write(f.dir.join("stopped"), text).unwrap(); };
            stop("off");
            d.signal().await;
            assert!(d.healthy().await);
            let started = "The firewall was not running. Nizho started it again. [Privacy/firewall]";
            assert_eq!(f.told(), [started]);
            // The same within ten minutes is in the log and not told again.
            stop("off");
            d.signal().await;
            assert_eq!((f.told().len(), f.events().iter().filter(|e| e.contains("not running")).count()), (1, 2));
            std::fs::write(f.dir.join("default"), "public\n").unwrap();
            std::fs::write(f.dir.join("active-zones"), "public (default)\n  interfaces: wlp2s0\n").unwrap();
            d.signal().await;
            assert!(d.healthy().await);
            assert_eq!(f.told()[1..], ["The firewall's main setting, its default zone, was \u{201c}public\u{201d}. Nizho changed it back to \u{201c}nizho\u{201d}. [Privacy/firewall]"]);
            drop(d);
            drop(f);
            // It cannot be started: nothing is called done.
            let mut f = Fixture::new("told-not", "", "");
            let d = Daemon::start(&mut f).await;
            std::fs::write(f.dir.join("stopped"), "fails").unwrap();
            d.signal().await;
            assert!(!d.healthy().await && f.told().is_empty());
            drop(d);
            drop(f);
            // Started, and the next command gets no answer: that it was started is told all the same.
            let mut f = Fixture::new("told-dies", "", "");
            let d = Daemon::start(&mut f).await;
            std::fs::write(f.dir.join("stopped"), "off").unwrap();
            std::fs::write(f.dir.join("down"), "").unwrap();
            d.signal().await;
            assert!(!d.healthy().await && f.told() == [started]);
        }

        #[tokio::test]
        async fn a_restart_of_the_firewall_is_not_told_and_a_stop_seen_half_way_is() {
            // What systemd says at each look, and whether the person is told.
            for (words, told) in [("deactivating deactivating active", 0), ("deactivating inactive active", 0), ("deactivating inactive activating", 0), ("activating", 0),
                                  ("deactivating inactive inactive", 1), ("deactivating failed failed", 1), ("inactive", 1), ("failed", 1)] {
                let f = Fixture::new("half-way", "", "");
                std::fs::write(f.dir.join("words"), words.replace(' ', "\n") + "\n").unwrap();
                std::fs::write(f.dir.join("stopped"), "off").unwrap();
                f.enforcer.enforce_zone().await.ok();
                assert_eq!(f.told().len(), told, "{words}");
                assert_eq!(f.dir.join("starts").exists(), !words.ends_with(" active"), "{words}");
            }
        }

        #[tokio::test]
        async fn the_signal_our_own_repair_causes_repeats_nothing() {
            // A port nizhod cannot close, and a rule it can remove: the repair changes firewalld and does not help.
            let mut f = Fixture::zones("own-signal", "kdeconnect\n", "kdeconnect\n", "", "");
            std::fs::write(f.dir.join("nizho-ports"), "8080/tcp").unwrap();
            let d = Daemon::start(&mut f).await;
            assert!(f.list("nizho-runtime").is_empty() && f.list("nizho-permanent").is_empty());
            assert_eq!(repairs(&f), 1);
            for _ in 0..5 {
                d.signal().await;
                assert_eq!(repairs(&f), 1);
                assert!(!d.healthy().await);
            }
        }

        #[tokio::test]
        async fn a_change_from_outside_is_repaired_at_once_also_while_another_repair_waits() {
            let mut f = Fixture::new("outside", "", "");
            let d = Daemon::start(&mut f).await;
            assert!(d.healthy().await);
            std::fs::write(f.dir.join("nizho-runtime"), "ssh\n").unwrap();
            d.signal().await;
            assert!(d.healthy().await && f.list("nizho-runtime").is_empty(), "repaired in the same round");

            std::fs::write(f.dir.join("nizho-ports"), "8080/tcp").unwrap();
            d.signal().await;
            d.minute().await;
            assert_eq!(repairs(&f), 2, "the port: tried once, then waiting");
            for round in 0..3 {
                for (list, service) in [("nizho-runtime", "ssh"), ("nizho-permanent", "kdeconnect"), ("nizho-home-runtime", "ssh")] {
                    std::fs::write(f.dir.join(list), format!("{service}\n")).unwrap();
                    d.signal().await;
                    assert!(f.list(list).is_empty(), "round {round}: {service} in {list} is closed at once");
                    let before = repairs(&f);
                    d.signal().await;
                    assert_eq!(repairs(&f), before);
                }
            }
        }

        fn starts(f: &Fixture) -> usize {
            std::fs::read_to_string(f.dir.join("starts")).map_or(0, |t| t.lines().count())
        }

        #[tokio::test]
        async fn rules_that_stay_missing_are_not_told_as_loaded_again() {
            let mut f = Fixture::new("no-rules-stays", "", "");
            let d = Daemon::start(&mut f).await;
            std::fs::write(f.dir.join("no-rules"), "").unwrap();
            std::fs::write(f.dir.join("reload-dull"), "").unwrap();
            std::fs::write(f.dir.join("restart-dull"), "").unwrap();
            d.minute().await;
            assert!(!d.healthy().await);
            assert_eq!(f.told(), Vec::<String>::new());
        }

        /// After a reload or a restart a cable at home is in the zone of every other network until `check` runs.
        #[tokio::test]
        async fn home_networks_are_checked_once_after_the_rules_were_loaded_again() {
            for (dull, fails) in [(false, false), (true, false), (false, true)] {
                let mut f = Fixture::new("home-check", "", "");
                let d = Daemon::start(&mut f).await;
                let checks = f.dir.join("home-checks");
                let said = || std::fs::read_to_string(&checks).unwrap_or_default();
                d.minute().await;
                assert_eq!(said(), "", "firewalld was not touched");
                std::fs::write(f.dir.join("no-rules"), "").unwrap();
                if dull { std::fs::write(f.dir.join("reload-dull"), "").unwrap(); }
                if fails { std::fs::write(f.dir.join("home-fails"), "").unwrap(); }
                d.minute().await;
                // It runs beside the repair.
                for _ in 0..500 {
                    if !said().is_empty() { break; }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                d.minute().await;
                assert_eq!(said(), "check rules\n", "dull: {dull}, fails: {fails}");
                assert!(d.healthy().await, "a failed check is not a failed repair");
            }
        }

        /// `check` writes there, and the unit makes the rest of the system read-only for nizhod.
        #[test]
        fn the_unit_lets_the_home_network_check_write_its_files() {
            let unit = include_str!("../../nizhod.service");
            // The folder comes from system/tmpfiles/nizho-state.conf: the unit cannot make it (scripts/test-unit-folders.py).
            assert!(!unit.contains("mkdir"), "ExecStartPre runs after systemd needs the folder");
            assert!(unit.lines().filter_map(|l| l.strip_prefix("ReadWritePaths=")).any(|l| l.split_whitespace().any(|p| p == "-/var/lib/nizho")));
        }

        /// firewalld goes on saying what it once set when something else has emptied the kernel's rules.
        #[tokio::test]
        async fn rules_missing_in_the_kernel_are_seen_and_loaded_again() {
            for dull in [false, true] {
                let mut f = Fixture::new("no-rules", "", "");
                let d = Daemon::start(&mut f).await;
                assert!(d.healthy().await);
                std::fs::write(f.dir.join("no-rules"), "").unwrap();
                if dull { std::fs::write(f.dir.join("reload-dull"), "").unwrap(); }
                let state = crate::state::SharedState::default();
                d.enforcers[0].update_state(&state).await;
                assert!(!state.read().await.firewall, "firewalld's word alone is not enough");
                d.minute().await;
                assert!(d.healthy().await && !f.dir.join("no-rules").exists(), "dull: {dull}");
                assert_eq!(f.told(), ["The rules of the firewall were missing. Nizho loaded them again. [Privacy/firewall]"]);
                // Another way of making rules has no such chain.
                std::fs::write(f.dir.join("firewalld.conf"), "FirewallBackend=iptables\n").unwrap();
                std::fs::write(f.dir.join("no-rules"), "").unwrap();
                d.minute().await;
                assert!(d.healthy().await && f.dir.join("no-rules").exists());
            }
        }

        #[tokio::test]
        async fn a_stopped_firewalld_is_started_again_every_minute() {
            // It cannot be started, or it starts, lets the repair run and is gone before the check.
            for how in ["fails", "dies"] {
                let mut f = Fixture::new("stopped", "", "");
                std::fs::write(f.dir.join("stopped"), how).unwrap();
                let d = Daemon::start(&mut f).await;
                for minute in 1..=15 {
                    assert!(!d.healthy().await, "{how}: needs attention the whole time");
                    assert_eq!(starts(&f), minute, "{how}");
                    d.minute().await;
                }
                std::fs::write(f.dir.join("stopped"), "").unwrap();
                d.minute().await;
                assert!(d.healthy().await, "{how}: good with the first start that works");
            }
        }

        #[tokio::test]
        async fn an_open_port_that_waits_does_not_hold_back_the_start_of_firewalld() {
            let mut f = Fixture::new("stopped-port", "", "");
            std::fs::write(f.dir.join("nizho-ports"), "8080/tcp").unwrap();
            let d = Daemon::start(&mut f).await;
            for _ in 0..2 { d.minute().await; }
            assert_eq!((repairs(&f), starts(&f)), (1, 0), "the port waits");
            std::fs::write(f.dir.join("stopped"), "fails").unwrap();
            d.signal().await; // its name leaves the bus
            for minute in 1..=5 {
                assert_eq!(starts(&f), minute);
                assert!(!d.healthy().await);
                if minute < 5 { d.minute().await; }
            }
            std::fs::write(f.dir.join("stopped"), "").unwrap();
            for _ in 0..5 {
                d.minute().await;
                assert_eq!((repairs(&f), starts(&f)), (2, 6), "it runs again, and the port waits again");
                assert!(!d.healthy().await);
            }
            std::fs::remove_file(f.dir.join("nizho-ports")).unwrap();
            d.signal().await;
            assert!(d.healthy().await);
        }

        #[tokio::test]
        async fn a_rule_that_is_put_back_right_after_the_repair_is_removed_every_time() {
            let mut f = Fixture::zones("fight", "ssh\n", "", "", "");
            std::fs::write(f.dir.join("fighter"), "").unwrap();
            let d = Daemon::start(&mut f).await;
            for n in 2..5 {
                assert_eq!(f.list("nizho-runtime"), ["ssh"]);
                d.signal().await;
                assert_eq!(repairs(&f), n);
            }
            std::fs::remove_file(f.dir.join("fighter")).unwrap();
            d.minute().await;
            assert!(d.healthy().await && f.list("nizho-runtime").is_empty());
        }

        #[tokio::test]
        async fn a_flag_file_a_firewalld_restart_and_the_user_do_not_have_to_wait() {
            let mut f = Fixture::new("at-once", "", "");
            std::fs::write(f.dir.join("nizho-ports"), "8080/tcp").unwrap();
            let d = Daemon::start(&mut f).await;
            assert_eq!(repairs(&f), 1);
            for file in ["nizho-home-runtime", "nizho-home-permanent"] { std::fs::write(f.dir.join(file), "kdeconnect\n").unwrap(); }
            f.flag("on");
            d.minute().await;
            assert_eq!(repairs(&f), 2, "the flag file changed");
            assert_eq!(f.list("nizho-home-runtime"), ["kdeconnect"]);
            std::fs::write(f.dir.join("invocation"), "second\n").unwrap();
            d.signal().await;
            assert_eq!(repairs(&f), 3, "firewalld was started again");
            crate::reconcile::reconcile(&d.enforcers, &d.state, true).await;
            assert_eq!(repairs(&f), 4, "asked for over D-Bus");
            d.minute().await;
            d.signal().await;
            assert_eq!(repairs(&f), 4, "and then it waits again");
        }

        #[tokio::test]
        async fn a_rule_is_closed_at_once_also_while_the_setting_cannot_be_read() {
            let mut f = Fixture::new("unreadable-outside", "", "");
            std::fs::create_dir(f.dir.join("phone-link")).unwrap();
            let d = Daemon::start(&mut f).await;
            assert!(!d.healthy().await);
            std::fs::write(f.dir.join("nizho-home-runtime"), "kdeconnect\n").unwrap();
            d.signal().await;
            assert!(f.list("nizho-home-runtime").is_empty());
        }

        #[tokio::test]
        async fn a_firewalld_that_was_only_slow_is_good_again_at_the_next_round() {
            let mut f = Fixture::new("slow-start", "", "");
            std::fs::write(f.dir.join("down"), "").unwrap();
            let d = Daemon::start(&mut f).await;
            d.minute().await;
            assert!(!d.healthy().await);
            std::fs::remove_file(f.dir.join("down")).unwrap();
            d.minute().await;
            assert!(d.healthy().await, "no signal needed");
        }

        #[test]
        fn the_order_firewalld_lists_things_in_is_not_a_change() {
            assert_eq!(in_order("  services: ssh dns\n"), in_order("  services: dns ssh\n"));
            assert_ne!(in_order("a\n  interfaces: x\nb\n  interfaces: y\n"), in_order("a\n  interfaces: y\nb\n  interfaces: x\n"));
        }

        #[test]
        fn the_decision_is_pure() {
            let now = Instant::now();
            let ten = Duration::from_secs(600);
            let l = last(now, true);
            assert!(needs_full_check(None, now, false, &Some(vec![]), ten));
            assert!(!needs_full_check(Some(&l), now, false, &Some(vec![]), ten));
            assert!(needs_full_check(Some(&l), now, true, &Some(vec![]), ten));
            assert!(needs_full_check(Some(&l), now, false, &None, ten));
            assert!(needs_full_check(Some(&l), now + ten, false, &Some(vec![]), ten));
            assert!(!needs_full_check(Some(&l), now + ten - Duration::from_secs(1), false, &Some(vec![]), ten));
            assert!(needs_full_check(Some(&last(now, false)), now, false, &Some(vec![]), ten));
        }

        // ---- Phone Transfer ----

        const OPEN_NOTICE: &str = "firewall/drift: A rule left open by Phone Transfer was found, so it was removed";
        const RICH: &str = r#"rule family="ipv4" destination address="192.168.1.20" port port="42167" protocol="tcp" accept"#;

        fn write_file(path: &Path, text: &str, mode: u32) {
            std::fs::write(path, text).unwrap();
            std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
        }
        fn helper() -> String {
            let pid = u64::from(std::process::id());
            format!("{pid} {}", nizho_shell_common::send_port::started(pid).unwrap())
        }
        impl Fixture {
            /// The fake's uptime is 1000. This test stands in for the helper that runs.
            fn state_file(&self, line: &str) { write_file(&self.dir.join("send-port"), &format!("{line} {}\n", helper()), 0o644); }
            fn open_in(&self, zone: &str) { self.state_file(&format!("{zone} 192.168.1.20 42167 2800")); }
            fn saved(&self, zone: &str) { std::fs::write(self.dir.join(format!("zones/{zone}.xml")), "").unwrap(); }
            /// A saved list comes with the zone's saved file, as firewalld has it.
            fn rich(&self, which: &str, rules: &[&str]) {
                if let Some(zone) = which.strip_suffix("-permanent") { self.saved(zone); }
                let text: String = rules.iter().map(|r| format!("{r}\n")).collect();
                std::fs::write(self.dir.join(format!("{which}-rich")), text).unwrap();
            }
            fn rich_left(&self, which: &str) -> Vec<String> {
                std::fs::read_to_string(self.dir.join(format!("{which}-rich"))).unwrap_or_default().lines().map(str::to_owned).collect()
            }
            fn uptime(&self, seconds: u64) { std::fs::write(self.dir.join("uptime"), format!("{seconds}.99 1.00\n")).unwrap(); }
            fn hook(&self, name: &str, script: &str) { std::fs::write(self.dir.join(name), script).unwrap(); }
            /// Shell that writes a valid state file for zone nizho.
            fn open_script(&self) -> String {
                let d = self.dir.display();
                format!("echo 'nizho 192.168.1.20 42167 2800 {}' > '{d}/send-port'; chmod 644 '{d}/send-port'\n", helper())
            }
            async fn sweep(&self) { self.enforcer.enforce_exceptions().await.unwrap(); self.enforcer.remove_send_leftovers().await.unwrap(); }
        }

        #[tokio::test]
        async fn an_open_transfer_is_confirmed_with_and_without_its_rule() {
            for zone in ["nizho", "nizho-home"] {
                let f = Fixture::new("send-valid", "", "");
                f.open_in(zone);
                assert!(f.confirmed().await, "allowed, not required");
                f.rich(&format!("{zone}-runtime"), &[RICH]);
                assert!(f.confirmed().await, "{zone}");
                f.sweep().await;
                assert_eq!(f.rich_left(&format!("{zone}-runtime")), [RICH]);
                assert!(f.events().is_empty());
            }
            let f = Fixture::new("send-hotspot", "", "");
            f.open_in("nm-shared");
            f.rich("nm-shared-runtime", &[RICH]);
            f.sweep().await;
            assert_eq!(f.rich_left("nm-shared-runtime"), [RICH]);
            assert!(f.events().is_empty());
        }

        /// While a Quick Share code is shown the phone answers to the mDNS group.
        #[tokio::test]
        async fn the_group_for_quick_share_is_allowed_at_home_while_its_helper_runs() {
            const GROUP: &str = r#"rule family="ipv4" destination address="224.0.0.251" port port="5353" protocol="udp" accept"#;
            let f = Fixture::new("send-group", "", "");
            f.state_file("nizho-home 224.0.0.251 5353 1660");
            f.rich("nizho-home-runtime", &[GROUP]);
            assert!(f.confirmed().await);
            f.sweep().await;
            assert_eq!(f.rich_left("nizho-home-runtime"), [GROUP]);
            assert!(f.events().is_empty());

            f.rich("nizho-home-runtime", &[&GROUP.replace("udp", "tcp")]);
            assert!(!f.confirmed().await, "only UDP");
            f.rich("nizho-home-runtime", &[]);
            f.rich("nizho-runtime", &[GROUP]);
            f.rich("nizho-permanent", &[GROUP]);
            assert!(!f.confirmed().await, "only at home, and never saved");
            f.sweep().await;
            assert!(f.rich_left("nizho-runtime").is_empty() && f.rich_left("nizho-permanent").is_empty());

            f.rich("nizho-home-runtime", &[GROUP]);
            std::fs::remove_file(f.dir.join("send-port")).unwrap();
            assert!(!f.confirmed().await, "left behind");
            f.sweep().await;
            assert!(f.rich_left("nizho-home-runtime").is_empty());
            assert!(f.confirmed().await);
        }

        #[tokio::test]
        async fn any_other_rich_rule_is_unconfirmed() {
            let f = Fixture::new("send-mismatch", "", "");
            f.open_in("nizho");
            for rules in [
                vec![RICH.replace("42167", "42168")],
                vec![RICH.replace("192.168.1.20", "192.168.1.21")],
                vec![RICH.replace("tcp", "udp")],
                vec![RICH.replace("destination", r#"source address="10.0.0.1" destination"#)],
                vec![RICH.replace(" accept", " log accept")],
                vec![RICH.to_string(), RICH.to_string()],
                vec![RICH.to_string(), r#"rule family="ipv4" port port="22" protocol="tcp" accept"#.to_string()],
                vec![r#"rule family="ipv4" port port="22" protocol="tcp" accept"#.to_string(), RICH.to_string()],
            ] {
                f.rich("nizho-runtime", &rules.iter().map(String::as_str).collect::<Vec<_>>());
                assert!(!f.confirmed().await, "{rules:?}");
            }
            f.rich("nizho-runtime", &[]);
            f.rich("nizho-home-runtime", &[RICH]);
            assert!(!f.confirmed().await, "the file names the other zone");
        }

        #[tokio::test]
        async fn a_forged_state_file_counts_as_no_file() {
            let mut f = Fixture::new("send-forged", "", "");
            let path = f.dir.join("send-port");
            let h = helper();
            let good = &format!("nizho 192.168.1.20 42167 2800 {h}");
            f.rich("nizho-runtime", &[RICH]);
            f.state_file("nizho 192.168.1.20 42167 2800");
            assert!(f.confirmed().await);

            f.enforcer.send_port.owner += 1;
            assert!(!f.confirmed().await, "wrong owner");
            f.enforcer.send_port.owner -= 1;
            for mode in [0o664, 0o646] {
                write_file(&path, &format!("{good}\n"), mode);
                assert!(!f.confirmed().await, "{mode:o}");
            }
            std::fs::remove_file(&path).unwrap();
            write_file(&f.dir.join("elsewhere"), &format!("{good}\n"), 0o644);
            std::os::unix::fs::symlink(f.dir.join("elsewhere"), &path).unwrap();
            assert!(!f.confirmed().await, "symlink");
            std::fs::remove_file(&path).unwrap();
            assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
            assert_eq!(f.enforcer.send_port.read(), None, "FIFO, and no hang");
            std::fs::remove_file(&path).unwrap();
            std::fs::create_dir(&path).unwrap();
            assert!(!f.confirmed().await, "directory");
            std::fs::remove_dir(&path).unwrap();

            for text in [
                format!("{good}{}\n", " ".repeat(200)),
                format!("{good}\n{good}\n"),
                format!("{good}\n\n"),
                good.to_string(),
                "nizho 192.168.1.20 42167 2800\n".into(),
                format!("{good} x\n"),
                format!("{good} \n"),
                format!("nizho  192.168.1.20 42167 2800 {h}\n"),
                format!("nizho\t192.168.1.20 42167 2800 {h}\n"),
                format!("nizho 192.168.01.20 42167 2800 {h}\n"),
                format!("nizho 192.168.1.20 042167 2800 {h}\n"),
                format!("nizho 192.168.1.20 +42167 2800 {h}\n"),
                format!("nizho 192.168.1.20 42167 02800 {h}\n"),
                format!("nizho 192.168.1.20 22 2800 {h}\n"),
                format!("nizho 192.168.1.20 61000 2800 {h}\n"),
                format!("nizho 0.1.2.3 42167 2800 {h}\n"),
                format!("nizho 127.0.0.1 42167 2800 {h}\n"),
                format!("nizho 224.0.0.1 42167 2800 {h}\n"),
                format!("public 192.168.1.20 42167 2800 {h}\n"),
                format!("nizho 192.168.1.20 42167 2806 {h}\n"),
                format!("nizho 192.168.1.20 42167 99999999999999999999 {h}\n"),
            ] {
                write_file(&path, &text, 0o644);
                assert_eq!(f.enforcer.send_port.read(), None, "{text:?}");
            }
            f.state_file("nizho 192.168.1.20 42167 2805");
            assert!(f.confirmed().await, "END may be up to 1805 s ahead");
        }

        /// Killed, or its removal failed and it took the file away: nobody closes the port any more.
        #[tokio::test]
        async fn a_dead_helpers_port_is_a_leftover_at_the_next_look() {
            let f = Fixture::new("send-dead", "", "");
            f.enforcer.watching_flag().store(true, Ordering::SeqCst);
            let mut helper = std::process::Command::new("sleep").arg("60").spawn().unwrap();
            let pid = u64::from(helper.id());
            let since = nizho_shell_common::send_port::started(pid).unwrap();
            write_file(&f.dir.join("send-port"), &format!("nizho 192.168.1.20 42167 2800 {pid} {since}\n"), 0o644);
            f.rich("nizho-runtime", &[RICH]);
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            assert!(state.read().await.firewall);
            helper.kill().unwrap();
            helper.wait().unwrap();
            f.enforcer.update_state(&state).await;
            assert!(!state.read().await.firewall, "not called right while nobody closes it");
            f.sweep().await;
            assert!(f.rich_left("nizho-runtime").is_empty());
            assert_eq!(f.events(), [OPEN_NOTICE]);
        }

        #[tokio::test]
        async fn an_expired_opening_is_refused_then_removed_and_logged_once() {
            let f = Fixture::new("send-expired", "", "");
            f.open_in("nizho");
            f.rich("nizho-runtime", &[RICH]);
            f.enforcer.watching_flag().store(true, Ordering::SeqCst);
            let state: SharedState = Default::default();
            f.uptime(2814);
            f.enforcer.update_state(&state).await;
            assert!(state.read().await.firewall, "END+14");
            f.uptime(2815);
            f.enforcer.update_state(&state).await;
            assert!(!state.read().await.firewall, "expiry alone triggers a full check");
            f.sweep().await;
            f.sweep().await;
            assert!(f.rich_left("nizho-runtime").is_empty());
            assert_eq!(f.events(), [OPEN_NOTICE]);
            assert!(f.confirmed().await);
        }

        #[tokio::test]
        async fn leftovers_are_removed_from_every_zone_and_other_rules_stay() {
            let f = Fixture::new("send-leftover", "", "");
            let other = r#"rule family="ipv4" port port="22" protocol="tcp" accept"#;
            let privileged = RICH.replace("42167", "22");
            let kept = [other, privileged.as_str()];
            let all = ["nizho-runtime", "nizho-permanent", "nizho-home-runtime", "nizho-home-permanent",
                       "nm-shared-runtime", "nm-shared-permanent"];
            for which in all { f.rich(which, &[kept[0], RICH, kept[1]]); }
            f.sweep().await;
            for which in all { assert_eq!(f.rich_left(which), kept, "{which}"); }
            assert_eq!(f.events(), [OPEN_NOTICE], "once per sweep");
            assert!(!f.confirmed().await, "another rich rule stays unconfirmed");
        }

        #[tokio::test]
        async fn the_lists_run_at_the_same_time() {
            let f = Fixture::new("send-overlap", "", "");
            for zone in ["nizho", "nizho-home", "nm-shared"] { f.saved(zone); }
            std::fs::write(f.dir.join("slow-lists"), "").unwrap();
            f.enforcer.remove_send_leftovers().await.unwrap();
            let seen = std::fs::read_to_string(f.dir.join("overlap")).unwrap();
            let seen: Vec<&str> = seen.lines().collect();
            assert_eq!(seen[..6], ["begin"; 6], "all six started before the first one ended");
            assert_eq!(seen.len(), 12);
        }

        #[tokio::test]
        async fn a_saved_list_is_asked_for_only_when_the_zone_was_saved() {
            let f = Fixture::new("send-unsaved", "", "");
            f.enforcer.remove_send_leftovers().await.unwrap();
            let log = || std::fs::read_to_string(f.dir.join("calls")).unwrap();
            assert_eq!(log().lines().count(), 3, "{}", log());
            assert!(!log().contains("--permanent"), "{}", log());
            f.rich("nizho-home-permanent", &[RICH]);
            f.enforcer.remove_send_leftovers().await.unwrap();
            assert!(f.rich_left("nizho-home-permanent").is_empty());
            assert_eq!(log().lines().filter(|l| l.starts_with("--permanent") && l.ends_with("--list-rich-rules")).count(), 1);
            assert_eq!(f.events(), [OPEN_NOTICE]);
        }

        #[tokio::test]
        async fn a_saved_copy_is_removed_even_during_a_transfer() {
            let f = Fixture::new("send-saved", "", "");
            f.open_in("nizho");
            f.rich("nizho-runtime", &[RICH]);
            f.rich("nizho-permanent", &[RICH]);
            f.sweep().await;
            assert_eq!(f.rich_left("nizho-runtime"), [RICH]);
            assert!(f.rich_left("nizho-permanent").is_empty());
            assert_eq!(f.events(), [OPEN_NOTICE]);
        }

        #[tokio::test]
        async fn a_transfer_starting_mid_check_is_not_drift() {
            let f = Fixture::new("send-opening", "", "");
            f.hook("before-list-nizho", &format!("{}echo '{RICH}' > '{}/nizho-runtime-rich'\n", f.open_script(), f.dir.display()));
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            assert!(state.read().await.firewall);
            assert!(f.dir.join("before-list-nizho.run").exists());
            assert_eq!(calls(&f), 22, "checked once more");
        }

        #[tokio::test]
        async fn a_transfer_ending_mid_check_is_not_drift() {
            // After the listing showed the rule, and before it.
            for hook in ["after-list-nizho", "before-list-nizho"] {
                let f = Fixture::new("send-closing", "", "");
                f.open_in("nizho");
                f.rich("nizho-runtime", &[RICH]);
                let d = f.dir.display().to_string();
                f.hook(hook, &format!(": > '{d}/nizho-runtime-rich'; rm '{d}/send-port'\n"));
                let state: SharedState = Default::default();
                f.enforcer.update_state(&state).await;
                assert!(state.read().await.firewall, "{hook}");
                assert!(!f.dir.join("send-port").exists());
            }
        }

        #[tokio::test]
        async fn a_file_that_appears_just_before_removal_saves_the_rule() {
            let f = Fixture::new("send-saved-late", "", "");
            f.rich("nizho-runtime", &[RICH]);
            f.hook("on-list-rich-nizho", &f.open_script());
            f.sweep().await;
            assert_eq!(f.rich_left("nizho-runtime"), [RICH]);
            assert!(f.events().is_empty());
        }

        #[tokio::test]
        async fn a_transfer_adds_no_calls_and_opening_or_closing_checks_again() {
            let f = Fixture::new("send-calls", "", "");
            f.enforcer.watching_flag().store(true, Ordering::SeqCst);
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), 11, "the calls of a check, the same without a transfer");
            f.open_in("nizho");
            f.rich("nizho-runtime", &[RICH]);
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), 22);
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), 22, "quiet while nothing changes");
            f.rich("nizho-runtime", &[]);
            std::fs::remove_file(f.dir.join("send-port")).unwrap();
            f.enforcer.update_state(&state).await;
            assert_eq!(calls(&f), 33);
            assert!(state.read().await.firewall);
        }

        #[test]
        fn the_shipped_send_port_file_is_roots_in_run() {
            let e = FirewallEnforcer::new(&Config::default());
            assert_eq!(e.send_port.state, PathBuf::from("/run/nizho/send-port"));
            assert_eq!(e.saved_zones, PathBuf::from("/etc/firewalld/zones"));
            assert_eq!((e.send_port.owner, e.send_port.uptime), (0, PathBuf::from("/proc/uptime")));
        }

        #[tokio::test]
        async fn a_leftover_is_repaired_in_the_same_round_also_while_another_repair_waits() {
            let mut f = Fixture::new("send-round", "", "");
            std::fs::write(f.dir.join("nizho-ports"), "8080/tcp").unwrap();
            let d = Daemon::start(&mut f).await;
            assert!(!d.healthy().await);
            for (which, xml) in [("nizho-runtime", false), ("nizho-home-runtime", false), ("nizho-permanent", true), ("nm-shared-permanent", true)] {
                f.rich(which, &[RICH]);
                if xml { std::fs::write(f.dir.join(format!("zones/{}.xml", which.trim_end_matches("-permanent"))), "<destination address=\"192.168.1.20\"/>").unwrap(); }
                d.signal().await;
                assert!(f.rich_left(which).is_empty(), "{which}");
            }
            // A transfer that starts and ends is no reason to try the port again.
            let before = repairs(&f);
            f.open_in("nizho");
            f.rich("nizho-runtime", &[RICH]);
            d.signal().await;
            std::fs::remove_file(f.dir.join("send-port")).unwrap();
            f.rich("nizho-runtime", &[]);
            d.signal().await;
            assert_eq!(repairs(&f), before);
        }

        #[tokio::test]
        async fn a_saved_copy_alone_is_unconfirmed_and_found_at_start() {
            let mut f = Fixture::new("send-saved-start", "", "");
            f.rich("nizho-permanent", &[RICH]);
            std::fs::write(f.dir.join("zones/nizho.xml"), "<destination address=\"192.168.1.20\"/>").unwrap();
            assert!(!f.confirmed().await);
            let idle = FirewallEnforcer::with_parts("false", "", "", Arc::new(|_, _, _, _| {}));
            let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(std::mem::replace(&mut f.enforcer, idle))];
            let state: SharedState = Default::default();
            assert!(crate::reconcile::reconcile_at_start(&es, &state).await.is_empty());
            assert!(f.rich_left("nizho-permanent").is_empty() && state.read().await.firewall);
            assert_eq!(f.events(), [OPEN_NOTICE]);
        }

        #[tokio::test]
        async fn a_transfer_on_the_shared_network_is_confirmed_and_its_leftover_is_removed() {
            let mut f = Fixture::new("send-shared", "", "");
            std::fs::write(f.dir.join("active-zones"), "nizho (default)\n  interfaces: enp1s0\nnm-shared\n  interfaces: wlan0\n").unwrap();
            for (service, ports) in [("dhcp", "67/udp"), ("dns", "53/tcp 53/udp")] {
                std::fs::write(f.dir.join(format!("{service}-info")), SSH_INFO.replace("22/tcp", ports)).unwrap();
            }
            assert!(f.confirmed().await);
            f.open_in("nm-shared");
            f.rich("nm-shared-runtime", &[RICH]);
            assert!(f.confirmed().await, "the rule of the running transfer");
            f.rich("nm-shared-runtime", &[&RICH.replace("42167", "42168")]);
            assert!(!f.confirmed().await, "another port");
            std::fs::remove_file(f.dir.join("send-port")).unwrap();
            f.rich("nm-shared-runtime", &[RICH]);
            assert!(!f.confirmed().await, "left behind");
            let d = Daemon::start(&mut f).await;
            assert!(f.rich_left("nm-shared-runtime").is_empty() && d.healthy().await);
        }
    }
}
