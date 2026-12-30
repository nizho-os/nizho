use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::net::IpAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use nizho_shell_common::DnsStatus;
use crate::config::Config;
use crate::error::NizhodError;
use crate::state::SharedState;
use super::AsyncEnforcer;

const RESOLVED_CONF: &str = "/etc/systemd/resolved.conf.d/99-nizhod-dot.conf";
/// Left once saved exceptions have the catch-all domain. In /etc, so going back to an older
/// version and updating again does the step again; beside the file above, because the service
/// may write only a few folders. resolved reads only *.conf there.
const EXCEPTIONS_ROUTED: &str = "/etc/systemd/resolved.conf.d/.nizhod-exceptions-routed";

/// `resync` restarts the resolver at most this often. A restart drops its cache and lookups
/// fail for a moment, so a resolver that keeps disagreeing with its file is not restarted
/// again and again.
const RESTART_GAP: Duration = Duration::from_secs(600);

type EventLog = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

pub struct DnsEnforcer {
    server: String,
    tls_name: String,
    log: EventLog,
    exceptions: Mutex<ExceptionTracker>,
    pauses: Mutex<PauseTracker>,
    probe: Arc<dyn NmProbe>,
    reach: Arc<Mutex<ReachTracker>>,
    prober: Arc<dyn ReachProbe>,
    /// How long a LIMITED or PORTAL reading must hold before it is probed.
    settle: Duration,
    /// The last check found a VPN that brings its own DNS server for all names (see
    /// `vpn_dns_links`) or a network that is allowed to use its own (`own_dns_links`), so the
    /// resolver file is kept without the catch-all domain.
    vpn_mode: std::sync::atomic::AtomicBool,
    /// The VPN links last reported in the event log, and what the running resolver was seen
    /// to do with names for each (see `vpn_names_seen`).
    vpn_seen: Mutex<BTreeMap<String, VpnNames>>,
    /// The running resolver disagreed with the resolver file and was told once to read it
    /// again. Not repeated until they agree or the file is switched.
    resync_tried: std::sync::atomic::AtomicBool,
    /// When this run last restarted the resolver from `resync`.
    last_restart: Mutex<Option<Instant>>,
    /// VPN links this run turned DNS over TLS off on, to turn it on again when they stop
    /// being a VPN with its own DNS for all names.
    vpn_tls_off: Mutex<BTreeSet<String>>,
    /// What was tried on a device without effect, and when: not repeated within `RESTART_GAP`.
    vpn_first_tried: Mutex<BTreeMap<String, (Vec<String>, Instant)>>,
}

/// Remembers which NetworkManager connections are using the per-network
/// exception (connection.dns-over-tls=no), so each one is written to the event
/// log when it is first seen and when it ends, and not on every check.
///
/// Any desktop program of the user can set that connection setting without a
/// password. The exception stays a healthy state (see state.rs); these events
/// only make it visible. The memory is not kept across a daemon restart, so a
/// connection still excepted then is logged once more.
#[derive(Default)]
struct ExceptionTracker {
    active: BTreeSet<String>,
}

impl ExceptionTracker {
    /// `excepted` is `Some` only when this check could tell which connections
    /// are excepted: every connection in use, or none when DNS is encrypted
    /// everywhere. `None` means unknown (resolver or NetworkManager gave no
    /// clear answer) and changes nothing, so a failed check never logs an end.
    fn observe(&mut self, excepted: Option<BTreeSet<String>>) -> Vec<(&'static str, String)> {
        let Some(now) = excepted else { return Vec::new() };
        let mut events = Vec::new();
        for name in now.difference(&self.active) {
            events.push(("exception", format!(
                "Unencrypted DNS is allowed on the connection \"{}\": its setting connection.dns-over-tls is \"no\"",
                shown(name)
            )));
        }
        for name in self.active.difference(&now) {
            events.push(("exception-ended", format!(
                "The unencrypted DNS exception on the connection \"{}\" is no longer in use",
                shown(name)
            )));
        }
        self.active = now;
        events
    }
}

/// Remembers which connections have encrypted DNS paused for a sign-in page
/// (the running connection's connection.dns-over-tls is "no" while the saved
/// profile is not), so the start and the end are each written to the event log
/// once. It also counts consecutive checks in which the network reports full
/// internet access on the paused device itself: after two, the pause is lifted
/// by the daemon (the backstop for a tray that was closed or never saw the
/// sign-in finish). Each connection is counted on its own.
#[derive(Default)]
struct PauseTracker {
    active: BTreeSet<String>,
    full: BTreeMap<String, (u8, Instant)>,
    /// Since when each connection has been paused, as far as this run has seen.
    since: BTreeMap<String, Instant>,
    /// Where turning encrypted DNS back on failed: tried again at every check, and said once.
    failed: BTreeSet<String>,
}

/// A pause ends after this time at the latest. Without it a network that never lets the check for the
/// internet through keeps encrypted DNS off for as long as the computer is connected, also after the
/// sign-in. The words on the screen say 30 minutes (dashboard, tray).
const PAUSE_LIMIT: Duration = Duration::from_secs(30 * 60);

/// Two "full access" checks closer together than this count as one: a reconcile
/// can ask for the status twice within a moment.
const FULL_CHECK_GAP: Duration = Duration::from_secs(20);

impl PauseTracker {
    /// `paused` is `Some` only when this check could tell which connections are
    /// paused (none included). `None` changes nothing, so a failed check never
    /// logs an end.
    fn observe(&mut self, paused: Option<BTreeSet<String>>) -> Vec<(&'static str, String)> {
        let Some(now) = paused else { return Vec::new() };
        let mut events = Vec::new();
        for name in now.difference(&self.active) {
            events.push(("paused", format!(
                "Encrypted DNS is paused on the connection \"{}\" for its sign-in page: the running connection has connection.dns-over-tls \"no\"; the saved profile is unchanged",
                shown(name)
            )));
        }
        for name in self.active.difference(&now) {
            events.push(("paused-ended", format!(
                "Encrypted DNS is no longer paused on the connection \"{}\"",
                shown(name)
            )));
        }
        self.active = now;
        let active = &self.active;
        self.full.retain(|name, _| active.contains(name));
        self.since.retain(|name, _| active.contains(name));
        self.failed.retain(|name| active.contains(name));
        events
    }

    /// Whether this paused connection has been paused for too long. The first call starts its time.
    fn too_long(&mut self, conn: &str, at: Instant) -> bool {
        at.saturating_duration_since(*self.since.entry(conn.to_string()).or_insert(at)) >= PAUSE_LIMIT
    }

    /// Feed one reading for a paused connection's device: `full` is whether it
    /// has full access. True when that has held on two checks in a row.
    fn note_full(&mut self, conn: &str, full: bool, at: Instant) -> bool {
        if !full {
            self.full.remove(conn);
            return false;
        }
        let entry = self.full.entry(conn.to_string()).or_insert((0, at));
        // The first check counts at once; a later one counts only after the gap.
        if entry.0 > 0 && at.duration_since(entry.1) < FULL_CHECK_GAP {
            return false;
        }
        *entry = (entry.0 + 1, at);
        if entry.0 >= 2 {
            self.full.remove(conn);
            return true;
        }
        false
    }
}

/// NetworkManager's NMConnectivityState values.
const NM_CONNECTIVITY_NONE: u32 = 1;
const NM_CONNECTIVITY_PORTAL: u32 = 2;
const NM_CONNECTIVITY_LIMITED: u32 = 3;

/// One probe episode per activation at most this often: a network that flips
/// between LIMITED and FULL cannot make the daemon query every few minutes.
const REACH_COOLDOWN: Duration = Duration::from_secs(600);

/// A reading of NetworkManager's connectivity: the global value, the primary
/// connection's device values (Ip4, Ip6) when there is one, the D-Bus path of
/// the primary active connection (a new one for every connection made), and
/// whether NetworkManager's own connectivity check is running at all.
#[derive(Debug, Clone, PartialEq)]
struct NmReading {
    global: u32,
    primary: Option<(u32, u32)>,
    activation: Option<String>,
    checks_on: bool,
}

/// What a reading means for the reachability check.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Conn {
    /// Not known (NetworkManager gave no clear answer): changes nothing.
    Unknown,
    /// No connection at all.
    Down,
    /// LIMITED or PORTAL, or, with NetworkManager's connectivity check switched
    /// off (it then never reports LIMITED), a connection of unknown quality.
    Limited,
    /// Internet access confirmed, on the global value or on the primary device
    /// over IPv4 or IPv6.
    Full,
}

fn classify_connectivity(r: Option<&NmReading>) -> Conn {
    let Some(r) = r else { return Conn::Unknown };
    let device_full = r.primary.is_some_and(|(a, b)| a == NM_CONNECTIVITY_FULL || b == NM_CONNECTIVITY_FULL);
    if r.global == NM_CONNECTIVITY_FULL || device_full { return Conn::Full; }
    match r.global {
        NM_CONNECTIVITY_NONE => Conn::Down,
        NM_CONNECTIVITY_PORTAL | NM_CONNECTIVITY_LIMITED => Conn::Limited,
        _ if !r.checks_on && r.activation.is_some() => Conn::Limited,
        _ => Conn::Unknown,
    }
}

/// What a failed reachability check found.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Reach {
    /// The network is up but lookups to the encrypted DNS server fail.
    ServerUnreachable,
    /// The server can't be connected to either: no internet here, a sign-in
    /// page first, or a network that blocks it.
    Offline,
}

impl From<Reach> for DnsStatus {
    fn from(r: Reach) -> Self {
        match r {
            Reach::ServerUnreachable => DnsStatus::ServerUnreachable,
            Reach::Offline => DnsStatus::Offline,
        }
    }
}

/// Decides when to check that encrypted DNS still works. One check per
/// "episode": from the moment connectivity becomes LIMITED or PORTAL until it
/// is FULL or NONE again, the connection changes, or encrypted DNS is not what
/// is being reported. LIMITED turning into PORTAL is the same episode. Nothing
/// is probed in between, and a new episode on the same connection waits for the
/// cooldown, so a flapping network costs at most one lookup per ten minutes.
///
/// Every start and every end bumps `epoch`; a check carries the epoch it began
/// in and its answer is dropped when the epoch moved on.
#[derive(Default)]
struct ReachTracker {
    /// A wait for the reading to settle is running (set by `observe`).
    pending: bool,
    pending_at: Option<Instant>,
    /// The check of the current episode has been allowed.
    episode: bool,
    epoch: u64,
    result: Option<Reach>,
    /// The primary active connection everything above belongs to.
    activation: Option<String>,
    /// When the last check started on this connection.
    last_probe: Option<Instant>,
}

impl ReachTracker {
    fn clear(&mut self) {
        if self.pending || self.episode || self.result.is_some() { self.epoch += 1; }
        self.pending = false;
        self.episode = false;
        self.result = None;
    }

    /// Encrypted DNS is not what is being reported (paused for a sign-in page,
    /// allowed unencrypted, not set up): nothing to check, nothing to keep.
    fn deactivate(&mut self) {
        // After a failed check, the first limited reading once the pause or
        // exception is lifted probes at once instead of waiting out the cooldown.
        if self.result.is_some() {
            self.last_probe = None;
        }
        self.clear();
    }

    /// True when connectivity has just entered LIMITED or PORTAL and the caller
    /// should wait for it to settle (see `settled`). False while that wait is
    /// already running, once the episode's check was allowed, and during the
    /// cooldown. Another primary connection starts everything over.
    fn observe(&mut self, conn: Conn, activation: Option<&str>, now: Instant) -> bool {
        if self.activation.as_deref() != activation {
            self.clear();
            self.last_probe = None;
            self.activation = activation.map(String::from);
        }
        match conn {
            Conn::Unknown => false,
            Conn::Down | Conn::Full => { self.clear(); false }
            Conn::Limited => {
                if self.pending || self.episode { return false; }
                if self.last_probe.is_some_and(|t| now.saturating_duration_since(t) < REACH_COOLDOWN) {
                    return false;
                }
                self.pending = true;
                self.pending_at = Some(now);
                true
            }
        }
    }

    /// The reading after the settle wait. True when the one check of this
    /// episode should run now; false when it was cancelled or is out of date.
    fn settled(&mut self, epoch: u64, conn: Conn, activation: Option<&str>) -> bool {
        if epoch != self.epoch || !self.pending { return false; }
        if self.activation.as_deref() != activation {
            self.pending = false;
            return false;
        }
        match conn {
            Conn::Limited => {
                self.pending = false;
                self.episode = true;
                self.last_probe = self.pending_at;
                true
            }
            Conn::Unknown => { self.pending = false; false }
            Conn::Down | Conn::Full => { self.clear(); false }
        }
    }

    fn epoch(&self) -> u64 { self.epoch }

    /// Stores a check's outcome unless the episode ended while it ran.
    fn record(&mut self, epoch: u64, result: Option<Reach>) -> bool {
        if epoch != self.epoch || !self.episode { return false; }
        self.result = result;
        true
    }

    fn result(&self) -> Option<Reach> { self.result }
}

/// The two checks of an episode. A trait so tests can count them.
#[async_trait::async_trait]
trait ReachProbe: Send + Sync {
    /// One A lookup through the system resolver, no cache. True when it answers.
    async fn lookup(&self, host: &str) -> bool;
    /// A TCP connect to the DoT server's port 443. Nothing is sent.
    async fn connect(&self, ip: IpAddr) -> bool;
}

struct SystemReach;

#[async_trait::async_trait]
impl ReachProbe for SystemReach {
    async fn lookup(&self, host: &str) -> bool {
        tracing::info!("encrypted DNS reachability check: one lookup of {host}");
        crate::command::run_within(
            "resolvectl",
            &["query", "--cache=no", "--legend=no", "-t", "A", host],
            Duration::from_secs(6),
        ).await.is_ok()
    }

    async fn connect(&self, ip: IpAddr) -> bool {
        tracing::info!("encrypted DNS reachability check: one connection to {ip} port 443");
        matches!(
            tokio::time::timeout(Duration::from_secs(3), tokio::net::TcpStream::connect((ip, 443))).await,
            Ok(Ok(_))
        )
    }
}

/// The host of NetworkManager's ConnectivityCheckUri, only when it is a name a
/// lookup can test (not an address, and plain enough to hand to resolvectl).
fn check_host(uri: &str) -> Option<String> {
    let rest = uri.trim().split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let hostport = authority.rsplit('@').next()?;
    let host = if hostport.starts_with('[') { return None } else { hostport.split(':').next()? };
    let ok = !host.is_empty()
        && host.len() <= 253
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && !host.starts_with(['-', '.'])
        && host.parse::<IpAddr>().is_err()
        && host.chars().any(|c| c.is_ascii_alphabetic());
    ok.then(|| host.to_ascii_lowercase())
}

/// The check of one episode: wait for the reading to settle, then one lookup,
/// and only if that fails one TCP connect. None: nothing was checked. Some(None):
/// the lookup worked. Some(Some(r)): what the failure means. The caller stores
/// the outcome.
async fn reach_episode(
    tracker: &Mutex<ReachTracker>,
    epoch: u64,
    nm: &dyn NmProbe,
    prober: &dyn ReachProbe,
    server: &str,
    settle: Duration,
) -> Option<Option<Reach>> {
    tokio::time::sleep(settle).await;
    let reading = nm.connectivity().await;
    let conn = classify_connectivity(reading.as_ref());
    let activation = reading.and_then(|r| r.activation);
    let go = tracker.lock().unwrap_or_else(|p| p.into_inner()).settled(epoch, conn, activation.as_deref());
    if !go { return None; }
    let host = nm.check_uri().await.as_deref().and_then(check_host)?;
    if prober.lookup(&host).await { return Some(None); }
    // Not an address: a connect would need a lookup, which is what failed.
    let ip = server.trim().parse::<IpAddr>().ok()?;
    Some(Some(if prober.connect(ip).await { Reach::ServerUnreachable } else { Reach::Offline }))
}

/// NetworkManager's NMConnectivityState FULL.
const NM_CONNECTIVITY_FULL: u32 = 4;

/// What nizhod asks NetworkManager over D-Bus. A trait so tests can answer
/// without a bus.
#[async_trait::async_trait]
trait NmProbe: Send + Sync {
    /// The running connection's connection.dns-over-tls (Device.GetAppliedConnection):
    /// Some(-1) default, Some(0) no, None when it is unset or cannot be read.
    async fn applied_dns_over_tls(&self, iface: &str) -> Option<i32>;
    /// The device's own (Ip4Connectivity, Ip6Connectivity). Not the Manager's
    /// overall value: a working ethernet link must not lift the pause on Wi-Fi
    /// that is still waiting for its sign-in.
    async fn device_connectivity(&self, iface: &str) -> Option<(u32, u32)>;
    /// The Manager's Connectivity and the primary connection's device values.
    async fn connectivity(&self) -> Option<NmReading>;
    /// The Manager's ConnectivityCheckUri.
    async fn check_uri(&self) -> Option<String>;
}

struct DbusProbe;

const NM_DEST: &str = "org.freedesktop.NetworkManager";

#[async_trait::async_trait]
impl NmProbe for DbusProbe {
    async fn applied_dns_over_tls(&self, iface: &str) -> Option<i32> {
        tokio::time::timeout(Duration::from_secs(5), async {
            let conn = zbus::Connection::system().await.ok()?;
            let mgr = zbus::Proxy::new(&conn, NM_DEST, "/org/freedesktop/NetworkManager", NM_DEST).await.ok()?;
            let path: zbus::zvariant::OwnedObjectPath = mgr.call("GetDeviceByIpIface", &(iface,)).await.ok()?;
            let dev = zbus::Proxy::new(&conn, NM_DEST, path.as_str(), "org.freedesktop.NetworkManager.Device").await.ok()?;
            let (settings, _version): (
                std::collections::HashMap<String, std::collections::HashMap<String, zbus::zvariant::OwnedValue>>,
                u64,
            ) = dev.call("GetAppliedConnection", &(0u32,)).await.ok()?;
            let value = settings.get("connection")?.get("dns-over-tls")?.try_clone().ok()?;
            i32::try_from(value).ok()
        }).await.ok().flatten()
    }

    async fn device_connectivity(&self, iface: &str) -> Option<(u32, u32)> {
        tokio::time::timeout(Duration::from_secs(5), async {
            let conn = zbus::Connection::system().await.ok()?;
            let mgr = zbus::Proxy::new(&conn, NM_DEST, "/org/freedesktop/NetworkManager", NM_DEST).await.ok()?;
            let path: zbus::zvariant::OwnedObjectPath = mgr.call("GetDeviceByIpIface", &(iface,)).await.ok()?;
            let dev = zbus::Proxy::new(&conn, NM_DEST, path.as_str(), "org.freedesktop.NetworkManager.Device").await.ok()?;
            let ip4 = dev.get_property::<u32>("Ip4Connectivity").await.ok()?;
            let ip6 = dev.get_property::<u32>("Ip6Connectivity").await.ok()?;
            Some((ip4, ip6))
        }).await.ok().flatten()
    }

    async fn connectivity(&self) -> Option<NmReading> {
        tokio::time::timeout(Duration::from_secs(2), async {
            let conn = zbus::Connection::system().await.ok()?;
            let mgr = zbus::Proxy::new(&conn, NM_DEST, "/org/freedesktop/NetworkManager", NM_DEST).await.ok()?;
            let global = mgr.get_property::<u32>("Connectivity").await.ok()?;
            // NetworkManager's own check can be unavailable or switched off; it
            // then never reports LIMITED. An unreadable property counts as on.
            let available = mgr.get_property::<bool>("ConnectivityCheckAvailable").await.unwrap_or(true);
            let enabled = mgr.get_property::<bool>("ConnectivityCheckEnabled").await.unwrap_or(true);
            let active: zbus::zvariant::OwnedObjectPath = mgr.get_property("PrimaryConnection").await.ok()?;
            let activation = (active.as_str() != "/").then(|| active.as_str().to_string());
            let primary = async {
                let activation = activation.as_deref()?;
                let ac = zbus::Proxy::new(&conn, NM_DEST, activation, "org.freedesktop.NetworkManager.Connection.Active").await.ok()?;
                let devices: Vec<zbus::zvariant::OwnedObjectPath> = ac.get_property("Devices").await.ok()?;
                let dev = zbus::Proxy::new(&conn, NM_DEST, devices.first()?.as_str(), "org.freedesktop.NetworkManager.Device").await.ok()?;
                Some((dev.get_property::<u32>("Ip4Connectivity").await.ok()?, dev.get_property::<u32>("Ip6Connectivity").await.ok()?))
            }.await;
            Some(NmReading { global, primary, activation, checks_on: available && enabled })
        }).await.ok().flatten()
    }

    async fn check_uri(&self) -> Option<String> {
        tokio::time::timeout(Duration::from_secs(5), async {
            let conn = zbus::Connection::system().await.ok()?;
            let mgr = zbus::Proxy::new(&conn, NM_DEST, "/org/freedesktop/NetworkManager", NM_DEST).await.ok()?;
            mgr.get_property::<String>("ConnectivityCheckUri").await.ok()
        }).await.ok().flatten()
    }
}

/// A connection name as written to the event log. The name is chosen outside
/// nizhod, so control characters are replaced and the length is bounded.
fn shown(name: &str) -> String {
    let mut out: String = name.chars().take(64).map(|c| if c.is_control() { '?' } else { c }).collect();
    if name.chars().count() > 64 { out.push_str("..."); }
    out
}

impl DnsEnforcer {
    pub fn new(cfg: &Config) -> Self {
        Self::with_log(cfg, Arc::new(crate::log::log_event))
    }

    fn with_log(cfg: &Config, log: EventLog) -> Self {
        Self::with_log_and_probe(cfg, log, Arc::new(DbusProbe))
    }

    fn with_log_and_probe(cfg: &Config, log: EventLog, probe: Arc<dyn NmProbe>) -> Self {
        Self::with_probes(cfg, log, probe, Arc::new(SystemReach), Duration::from_secs(5))
    }

    fn with_probes(cfg: &Config, log: EventLog, probe: Arc<dyn NmProbe>, prober: Arc<dyn ReachProbe>, settle: Duration) -> Self {
        Self {
            server: cfg.dns.server.clone(),
            tls_name: cfg.dns.tls_name.clone(),
            log,
            exceptions: Mutex::new(ExceptionTracker::default()),
            pauses: Mutex::new(PauseTracker::default()),
            probe,
            reach: Arc::new(Mutex::new(ReachTracker::default())),
            prober,
            settle,
            vpn_mode: std::sync::atomic::AtomicBool::new(false),
            vpn_seen: Mutex::new(BTreeMap::new()),
            resync_tried: std::sync::atomic::AtomicBool::new(false),
            last_restart: Mutex::new(None),
            vpn_tls_off: Mutex::new(BTreeSet::new()),
            vpn_first_tried: Mutex::default(),
        }
    }

    /// Reports whether encrypted DNS is reachable on this network. Only while
    /// the status is Encrypted, and only when connectivity has just become
    /// LIMITED or PORTAL (or, with NetworkManager's own check off, on a new
    /// connection): then one check runs in the background (it waits `settle`
    /// first, so a brief LIMITED never probes), and the answer is written to the
    /// state when it arrives, because a reconcile has 15 seconds per control.
    /// Returns the stored answer for this episode, if any.
    async fn reach_check(&self, state: &SharedState, encrypted: bool, now: Instant)
        -> (Option<Reach>, Option<tokio::task::JoinHandle<()>>)
    {
        let (start, epoch, result) = if encrypted {
            let reading = self.probe.connectivity().await;
            let conn = classify_connectivity(reading.as_ref());
            // No reading at all (NetworkManager did not answer): change nothing.
            let Some(reading) = reading else {
                return (self.reach.lock().unwrap_or_else(|p| p.into_inner()).result(), None);
            };
            let mut t = self.reach.lock().unwrap_or_else(|p| p.into_inner());
            let start = t.observe(conn, reading.activation.as_deref(), now);
            (start, t.epoch(), t.result())
        } else {
            let mut t = self.reach.lock().unwrap_or_else(|p| p.into_inner());
            t.deactivate();
            (false, t.epoch(), None)
        };
        if !start { return (result, None); }
        let (tracker, nm, prober, server, settle, state) = (
            self.reach.clone(), self.probe.clone(), self.prober.clone(),
            self.server.clone(), self.settle, state.clone(),
        );
        let handle = tokio::spawn(async move {
            let Some(outcome) = reach_episode(&tracker, epoch, nm.as_ref(), prober.as_ref(), &server, settle).await
                else { return };
            // The state first, then the tracker: the answer is stored and shown
            // only if the episode it belongs to is still the current one.
            let mut st = state.write().await;
            let stored = tracker.lock().unwrap_or_else(|p| p.into_inner()).record(epoch, outcome);
            if let (true, Some(found)) = (stored, outcome) {
                if st.dns_status.is_encrypted() {
                    st.dns_status = found.into();
                    st.privacy_score = crate::score::compute(&st);
                }
            }
        });
        (result, Some(handle))
    }

    /// Logs exceptions that started or ended since the last check.
    fn note_exceptions(&self, excepted: Option<BTreeSet<String>>) {
        let events = self.exceptions.lock().unwrap_or_else(|p| p.into_inner()).observe(excepted);
        for (ev, msg) in events {
            (self.log)("dns", ev, &msg);
        }
    }

    /// Logs pauses that started or ended since the last check.
    fn note_pauses(&self, paused: Option<BTreeSet<String>>) {
        let events = self.pauses.lock().unwrap_or_else(|p| p.into_inner()).observe(paused);
        for (ev, msg) in events {
            (self.log)("dns", ev, &msg);
        }
    }

    /// While a pause is active: after two checks in a row in which the paused
    /// device itself has full internet access (IPv4 or IPv6), turn encrypted DNS
    /// back on for that connection.
    ///
    /// After `PAUSE_LIMIT` this happens without that report, because the network decides whether it comes.
    /// It happens at once when a VPN brings its own DNS server for all names: the network's server would
    /// get every name beside the VPN's.
    async fn lift_pause_when_online(&self, nmcli: &str, paused: &BTreeMap<String, String>) {
        self.lift_pause_at(nmcli, paused, Instant::now()).await;
    }

    async fn lift_pause_at(&self, nmcli: &str, paused: &BTreeMap<String, String>, at: Instant) {
        let vpn = !self.vpn_seen.lock().unwrap_or_else(|p| p.into_inner()).is_empty();
        for (conn, dev) in paused {
            let full = self.probe.device_connectivity(dev).await
                .is_some_and(|(ip4, ip6)| ip4 == NM_CONNECTIVITY_FULL || ip6 == NM_CONNECTIVITY_FULL);
            let (online, over) = {
                let mut t = self.pauses.lock().unwrap_or_else(|p| p.into_inner());
                (t.note_full(conn, full, at), t.too_long(conn, at))
            };
            let why = match (online, vpn, over) {
                (true, ..) => "The network reports full internet access",
                (_, true, _) => "A VPN with its own DNS server is on",
                (.., true) => "The pause for the sign-in page has lasted 30 minutes",
                _ => continue,
            };
            let done = crate::command::run(nmcli, &["device", "reapply", dev]).await.is_ok();
            let said = {
                let mut t = self.pauses.lock().unwrap_or_else(|p| p.into_inner());
                if done { t.failed.remove(conn); false } else { !t.failed.insert(conn.clone()) }
            };
            if said { continue; }
            let msg = if done {
                format!("{why}, so encrypted DNS was turned back on for the connection \"{}\"", shown(conn))
            } else {
                format!("{why}, but turning encrypted DNS back on for the connection \"{}\" failed", shown(conn))
            };
            (self.log)("dns", "paused-restored", &msg);
        }
    }

    /// The resolver file. `vpn_dns` has no catch-all domain: systemd-resolved asks every
    /// scope that carries "~.", so with it here a VPN's own DNS server and this one would both
    /// be asked for every name. Without it only the VPN's server is, for as long as the VPN's
    /// link carries "~.". The same form serves a network the user allowed to use its own DNS
    /// server (`own_dns_links`).
    ///
    /// The VPN form says "Domains=" with nothing after it and does not just leave the line
    /// out. A reload of systemd-resolved (seen in 259) keeps the global domains it already has:
    /// manager_dispatch_reload_signal() in resolved-manager.c drops the DNS servers but not
    /// the domains, and config_parse_search_domains() in resolved-conf.c only adds to them,
    /// except for an empty value, which clears the list. So a line that is merely gone leaves
    /// "~." in the running resolver, and the empty value removes it. Being the last file read
    /// (99-), this also clears global domains from other files in resolved.conf.d while the
    /// VPN form is in place.
    fn conf_content(&self, vpn_dns: bool) -> String {
        format!(
            "[Resolve]\nDNS={}#{}\nDNSOverTLS=yes\n{}FallbackDNS=\nDNSSEC=allow-downgrade\n",
            self.server, self.tls_name, if vpn_dns { "Domains=\n" } else { "Domains=~.\n" }
        )
    }

    /// Makes the running resolver read its file again and returns its status after that.
    /// `want_vpn` says which form the file has. First a reload, which keeps the resolver up.
    /// Only when the status read afterwards still shows the global "~." in the other state is
    /// the resolver restarted, and that at most once per `RESTART_GAP`. Err when the reload
    /// could not be run. When the status cannot be read afterwards the old text comes back,
    /// which then confirms nothing.
    async fn resync(&self, tools: &Tools<'_>, want_vpn: bool, text: String) -> Result<String, NizhodError> {
        crate::command::run(tools.systemctl, &["reload-or-restart", "systemd-resolved"]).await?;
        let Some(mut now) = resolver_status(tools).await else { return Ok(text) };
        if global_catch_all(&now) == Some(want_vpn) && self.restart_allowed(Instant::now()) {
            tracing::warn!("the resolver kept its old global domains after a reload; restarting it once");
            if crate::command::run(tools.systemctl, &["restart", "systemd-resolved"]).await.is_ok() {
                if let Some(after) = resolver_status(tools).await { now = after; }
            }
        }
        Ok(now)
    }

    /// True, and the time is noted, when `resync` has not restarted the resolver within
    /// `RESTART_GAP`.
    fn restart_allowed(&self, at: Instant) -> bool {
        let mut last = self.last_restart.lock().unwrap_or_else(|p| p.into_inner());
        if last.is_some_and(|t| at.saturating_duration_since(t) < RESTART_GAP) { return false; }
        *last = Some(at);
        true
    }

    /// While a VPN brings its own DNS server for all names, the server of a network where unencrypted
    /// DNS is allowed is not asked beside it: the running connection loses its "~." and is asked over
    /// TLS again, so only for the network's own names, if any. Afterwards it gets back what is saved.
    /// The saved connection is not changed, so nothing is left when the network connects again, and a
    /// nizhod that starts in between finds what to do. Returns the resolver's status, read again when
    /// anything was changed.
    async fn vpn_dns_first(&self, tools: &Tools<'_>, text: String) -> String {
        let vpn = !vpn_dns_links(&text, tools.sys).is_empty();
        let link = |text: &str, dev: &str| scopes(text).into_iter().find(|s| s.name.as_deref() == Some(dev));
        let is_asked = |s: &Scope| s.routes_all && !s.strict;
        let mut text = text;
        for dev in scopes(&text).into_iter().filter_map(|s| s.name) {
            // A network that drops for a moment is left alone until it is back.
            let Some(now) = link(&text, &dev).filter(|s| s.has_dns && s.uses_dns != Some(false)) else { continue };
            if is_asked(&now) != vpn {
                self.vpn_first_tried.lock().unwrap_or_else(|p| p.into_inner()).remove(&dev);
                continue;
            }
            if is_tunnel(tools.sys, &dev) || !allows_own_dns(tools.nmcli, &dev).await { continue; }
            let args = if vpn { vec!["device", "modify", &dev, "connection.dns-over-tls", "yes", "-ipv4.dns-search", "~.", "-ipv6.dns-search", "~."] }
                else { vec!["device", "reapply", &dev] };
            {
                let mut tried = self.vpn_first_tried.lock().unwrap_or_else(|p| p.into_inner());
                let what: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                if tried.get(&dev).is_some_and(|(a, at)| *a == what && at.elapsed() < RESTART_GAP) { continue; }
                tried.insert(dev.clone(), (what, Instant::now()));
            }
            if crate::command::run(tools.nmcli, &args).await.is_err() {
                tracing::warn!("could not change which DNS server is asked on {}; it will be tried again", dev);
                continue;
            }
            // NetworkManager tells the resolver a moment later. When that takes longer, the next
            // check sees it.
            for attempt in 0..10 {
                if attempt > 0 { tokio::time::sleep(Duration::from_millis(200)).await; }
                if attempt == 5 { tell_resolver_again(tools.nmcli).await; }
                if let Some(after) = resolver_status(tools).await { text = after; }
                let after = link(&text, &dev);
                if after.as_ref().is_some_and(|s| is_asked(s) != vpn) {
                    if vpn { tracing::info!("the DNS server of {} is not asked while a VPN brings its own", dev); }
                    else { tracing::info!("the DNS setting in use on {} was not the saved one, as after a VPN or a change by another program; it was set back", dev); }
                }
                if after.is_none_or(|s| is_asked(&s) != vpn) {
                    self.vpn_first_tried.lock().unwrap_or_else(|p| p.into_inner()).remove(&dev);
                    break;
                }
            }
        }
        text
    }

    /// Follows a VPN that brings its own DNS server for all names. `text` is the resolver's
    /// status. When the resolver file is ours but written for the other case, it is rewritten
    /// and the resolver reads it again (`resync`). The same is done once when the file is
    /// right but the running resolver's global "~." is not what the file says, as after a
    /// nizhod that stopped between the two steps. A network that is allowed to use its own DNS
    /// server (`own_dns_links`) gets the same file; its link is not touched and not returned. While the VPN case holds, the VPN's link is
    /// told not to use DNS over TLS unless its saved connection asks for it. Returns the VPN
    /// link names and the resolver's status, read again when anything was changed. The names
    /// say which form the file has, not what the running resolver does: the caller reads that
    /// from the status.
    async fn follow_vpn(&self, tools: &Tools<'_>, text: String) -> (BTreeSet<String>, String) {
        use std::sync::atomic::Ordering::SeqCst;
        let links = vpn_dns_links(&text, tools.sys);
        let want = !links.is_empty() || !own_dns_links(tools.nmcli, &text, tools.sys).await.is_empty();
        let current = std::fs::read_to_string(tools.conf).ok();
        let mut text = text;
        let mut changed = false;
        if conf_needs_switch(current.as_deref(), &self.conf_content(false), &self.conf_content(true), want) {
            let switched = match std::fs::write(tools.conf, self.conf_content(want)) {
                Ok(()) => self.resync(tools, want, text.clone()).await.ok(),
                Err(_) => None,
            };
            let Some(after) = switched else {
                tracing::warn!("could not switch the resolver file for a VPN's or a network's own DNS; it will be tried again");
                // Put the old file back so the file and the running resolver agree.
                if let Some(old) = &current { let _ = std::fs::write(tools.conf, old); }
                return (BTreeSet::new(), text);
            };
            text = after;
            // Still not as the file says: this was the one try until the next switch.
            self.resync_tried.store(global_catch_all(&text) == Some(want), SeqCst);
        } else if current.as_deref() == Some(self.conf_content(want).as_str()) {
            match global_catch_all(&text) {
                // The VPN form with the global "~." still there, or the usual form without it.
                Some(has) if has == want => {
                    if !self.resync_tried.swap(true, SeqCst) {
                        if let Ok(after) = self.resync(tools, want, text.clone()).await { text = after; }
                    }
                }
                Some(_) => self.resync_tried.store(false, SeqCst),
                None => (),
            }
        }
        let in_vpn_form = want && std::fs::read_to_string(tools.conf).is_ok_and(|c| c == self.conf_content(true));
        self.vpn_mode.store(want, std::sync::atomic::Ordering::SeqCst);
        if in_vpn_form {
            for link in links.iter().filter(|l| l.strict) {
                // Only a clear "the saved connection does not ask for it" turns it off. When
                // NetworkManager cannot be asked, the link is left alone until the next check.
                if vpn_profile_sets_tls(tools.nmcli, &link.name).await != Some(false) { continue; }
                if crate::command::run(tools.resolvectl, &["dnsovertls", &link.name, "no"]).await.is_ok() {
                    self.vpn_tls_off.lock().unwrap_or_else(|p| p.into_inner()).insert(link.name.clone());
                    changed = true;
                }
            }
        }
        let names: BTreeSet<String> = if in_vpn_form { links.into_iter().map(|l| l.name).collect() } else { BTreeSet::new() };
        // A tunnel that stays up but no longer brings DNS for all names gets back what it had:
        // DNS over TLS as everywhere else. A link that is gone needs nothing.
        let undo: Vec<String> = {
            let mut off = self.vpn_tls_off.lock().unwrap_or_else(|p| p.into_inner());
            let undo = off.difference(&names).cloned().collect();
            off.retain(|n| names.contains(n));
            undo
        };
        let present = scopes(&text);
        for name in undo.iter().filter(|n| present.iter().any(|s| s.name.as_ref() == Some(n))) {
            if crate::command::run(tools.resolvectl, &["dnsovertls", name, "yes"]).await.is_ok() {
                changed = true;
            }
        }
        let text = if changed { resolver_status(tools).await.unwrap_or(text) } else { text };
        (names, text)
    }

    /// One check, from the resolver's status text: follows a VPN, reads the status and logs a
    /// VPN's DNS coming into use or going. Returns the reading and whether one of our two
    /// resolver files is in place.
    async fn check(&self, tools: &Tools<'_>, stub: bool, text: String) -> (Reading, bool) {
        let text = self.vpn_dns_first(tools, text).await;
        let (vpn, text) = self.follow_vpn(tools, text).await;
        let text = drop_announced(tools, text).await;
        let conf = std::fs::read_to_string(tools.conf).unwrap_or_default();
        let (normal, vpn_form) = (conf == self.conf_content(false), conf == self.conf_content(true));
        // A VPN device left behind without a link says nothing about where names go. Only
        // such a device is taken out: a network that drops for a moment is back a second later.
        let text = without_unused_vpn_devices(&text, tools.sys);
        let r = read_status(tools.nmcli, self.probe.as_ref(), &text, normal, vpn_form, stub, &vpn).await;
        // `vpn` has names only while the resolver file is in the VPN form. What is written to
        // the event log comes from the running resolver's status, not from the file: an allowed
        // network or a pause for a sign-in page changes the status above, not where the VPN's
        // names go, but a resolver that still has its own "~." does.
        self.note_vpn(Some(&vpn_names_seen(&text, &vpn, stub)));
        (r, normal || vpn_form)
    }

    /// Logs a VPN's DNS coming into use and going out of use, once each. Each link comes with
    /// what the running resolver was seen to do. When it could not be confirmed that names go
    /// to the VPN's server and not to ours, the event says so; when another network's server
    /// is asked beside the VPN's, it says that; and a new event follows when this changes.
    fn note_vpn(&self, in_use: Option<&BTreeMap<String, VpnNames>>) {
        let Some(now) = in_use else { return };
        let mut seen = self.vpn_seen.lock().unwrap_or_else(|p| p.into_inner());
        for (name, state) in now.iter().filter(|(n, c)| seen.get(*n) != Some(*c)) {
            let (ev, rest) = match state {
                VpnNames::Unconfirmed => ("vpn-dns-unconfirmed", format!(
                    "but it could not be confirmed that names are looked up there and not at {}", self.tls_name)),
                VpnNames::Taken => ("vpn-dns", format!(
                    "so names are looked up there and not at {}", self.tls_name)),
                VpnNames::Shared => ("vpn-dns", format!(
                    "so names are looked up there and not at {}. Another connection's DNS server, usually that of the network you are on, is asked as well.", self.tls_name)),
            };
            (self.log)("dns", ev, &format!(
                "The VPN on \"{}\" brings its own DNS server for all names, {rest}", shown(name)
            ));
        }
        for name in seen.keys().filter(|n| !now.contains_key(*n)) {
            (self.log)("dns", "vpn-dns-ended", &format!(
                "The DNS server of the VPN on \"{}\" is no longer in use",
                shown(name)
            ));
        }
        *seen = now.clone();
    }
}

/// The resolver's status text, or None when it could not be read.
async fn resolver_status(tools: &Tools<'_>) -> Option<String> {
    let out = crate::command::run(tools.resolvectl, &["--no-pager", "status"]).await.ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether the running resolver's Global scope carries "~.". None when the status has no
/// Global scope, so nothing is known.
fn global_catch_all(resolvectl: &str) -> Option<bool> {
    scopes(resolvectl).iter().any(|s| s.name.is_none()).then(|| global_routes_all(resolvectl))
}

/// What the running resolver was seen to do with names while a VPN brings its own DNS.
#[derive(Debug, Clone, Copy, PartialEq)]
enum VpnNames {
    /// Not seen to go to the VPN's server only and not to ours.
    Unconfirmed,
    /// To the VPN's server, not to ours.
    Taken,
    /// To the VPN's server, not to ours, and also to the server of another link that has "~.":
    /// a network the user allowed unencrypted DNS on gets that domain (`route_user_exceptions`).
    /// It can also be a VPN of a kind `is_tunnel` does not know, so the text names no culprit.
    Shared,
}

/// The VPN links the running resolver sends names to and not to our server: the Global
/// scope is there without "~.", and the link has DNS servers, "~." and DNS among its current
/// scopes. `vpn_dns_in_use` is the stricter check behind the status.
fn vpn_links_taking_names(resolvectl: &str, vpn: &BTreeSet<String>) -> BTreeSet<String> {
    if global_catch_all(resolvectl) != Some(false) { return BTreeSet::new(); }
    scopes(resolvectl).into_iter()
        .filter(Scope::asks_all)
        .filter_map(|s| s.name)
        .filter(|n| vpn.contains(n))
        .collect()
}

/// For every VPN link, what the event log may say. `stub`: /etc/resolv.conf points programs
/// at the local resolver; without that nothing is known about where names go. Another link
/// counts as asked as well when it has DNS servers and "~.", also when the resolver shows it
/// as unused at this moment (the caller has taken unused VPN devices out of the text).
fn vpn_names_seen(resolvectl: &str, vpn: &BTreeSet<String>, stub: bool) -> BTreeMap<String, VpnNames> {
    let taking = if stub { vpn_links_taking_names(resolvectl, vpn) } else { BTreeSet::new() };
    let shared = scopes(resolvectl).iter().any(|s| s.has_dns && s.routes_all
        && s.name.as_ref().is_some_and(|n| !vpn.contains(n)));
    vpn.iter().map(|n| (n.clone(), match (taking.contains(n), shared) {
        (false, _) => VpnNames::Unconfirmed,
        (true, false) => VpnNames::Taken,
        (true, true) => VpnNames::Shared,
    })).collect()
}

/// The programs and paths a check uses. A struct so tests can point them elsewhere.
struct Tools<'a> {
    nmcli: &'a str,
    resolvectl: &'a str,
    systemctl: &'a str,
    conf: &'a Path,
    sys: &'a Path,
}

fn system_tools() -> Tools<'static> {
    Tools {
        nmcli: "nmcli",
        resolvectl: "resolvectl",
        systemctl: "systemctl",
        conf: Path::new(RESOLVED_CONF),
        sys: Path::new("/sys/class/net"),
    }
}

/// True when the resolver file is ours (one of the two forms) and written for the other case.
/// A missing or foreign file is not switched here: `enforce` writes it.
fn conf_needs_switch(current: Option<&str>, normal: &str, vpn: &str, want_vpn: bool) -> bool {
    match current {
        Some(c) if c == normal => want_vpn,
        Some(c) if c == vpn => !want_vpn,
        _ => false,
    }
}

/// A link that takes over name lookups: see `vpn_dns_links`.
#[derive(Debug, PartialEq)]
struct VpnLink { name: String, strict: bool }

/// The links that are a VPN bringing its own DNS for all names: a tunnel device (see
/// `is_tunnel`) whose resolver scope has DNS servers and the "~." domain. The device kind is
/// what keeps a Wi-Fi network, a cable or a phone hotspot out: whatever domain such a network
/// announces, its link is not a tunnel. A VPN without DNS servers, or with only its own
/// domains, is not listed and changes nothing. Nor is a device the resolver lists with servers
/// and "~." but does not use (see `Scope::asks_all`): one that stayed behind without a link.
fn vpn_dns_links(resolvectl: &str, sys: &Path) -> Vec<VpnLink> {
    scopes(resolvectl).into_iter().filter_map(|s| {
        let asks_all = s.asks_all();
        let name = s.name?;
        (asks_all && is_tunnel(sys, &name)).then_some(VpnLink { name, strict: s.strict })
    }).collect()
}

/// Whether the kernel says this network device is a tunnel: WireGuard, or a TUN/TAP device
/// (OpenVPN, OpenConnect, Tailscale and most VPN programs). Read from /sys/class/net, which a
/// network cannot change. Wi-Fi, cable, USB and Bluetooth tethering and mobile broadband are
/// none of these. IPsec without a device of its own and PPP-based VPNs are not recognised.
fn is_tunnel(sys: &Path, ifname: &str) -> bool {
    if ifname.is_empty() || ifname.contains('/') || ifname.starts_with('.') { return false; }
    let dev = sys.join(ifname);
    let wireguard = std::fs::read_to_string(dev.join("uevent"))
        .is_ok_and(|u| u.lines().any(|l| l.trim() == "DEVTYPE=wireguard"));
    wireguard || dev.join("tun_flags").exists()
}

/// Whether the saved connection on this VPN device asks for DNS over TLS itself
/// (connection.dns-over-tls "yes" or "opportunistic"). None when NetworkManager could not
/// be asked or gave no value. The connection is looked up by its UUID: `nmcli -g` writes a
/// ":" in a name as "\:", so a name read there does not find "Work: Berlin" again. A device
/// without a saved connection (a tunnel NetworkManager did not start) asks for nothing.
async fn vpn_profile_sets_tls(nmcli: &str, dev: &str) -> Option<bool> {
    let uuid = connection_uuid(nmcli, dev).await?;
    if uuid.is_empty() { return Some(false); }
    let out = crate::command::run(nmcli, &["-g", "connection.dns-over-tls", "connection", "show", "uuid", &uuid]).await.ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if v.is_empty() { return None; }
    Some(matches!(v.as_str(), "yes" | "opportunistic" | "1" | "2") || v.starts_with("1 ") || v.starts_with("2 "))
}

/// The UUID of the connection on a device, "" when it has none. None when NetworkManager could
/// not be asked.
async fn connection_uuid(nmcli: &str, dev: &str) -> Option<String> {
    let out = crate::command::run(nmcli, &["-g", "GENERAL.CON-UUID", "device", "show", dev]).await.ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// What `allows_own_dns` reads of a saved connection. nmcli prints one value per line.
const PROFILE_FIELDS: &str = "connection.dns-over-tls,ipv4.dns-search,ipv6.dns-search";

/// Whether the saved connection on this device allows unencrypted DNS and asks for every name
/// to go to that network's server ("~." among its search domains, which Settings and
/// `route_user_exceptions` save together with the "no"). The saved one: a pause for a sign-in
/// page changes only the running connection, and a domain that is only on the running link can
/// come from the network. False when NetworkManager gives no clear answer.
async fn allows_own_dns(nmcli: &str, dev: &str) -> bool {
    let Some(uuid) = connection_uuid(nmcli, dev).await.filter(|u| !u.is_empty()) else { return false };
    let Ok(out) = crate::command::run(nmcli, &["-g", PROFILE_FIELDS, "connection", "show", "uuid", &uuid]).await else { return false };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    lines.next().is_some_and(is_user_exception) && lines.any(|l| l.split([',', ' ']).any(|d| d == "~."))
}

/// The networks whose own DNS server is to be the only one asked: Wi-Fi, cable and the like
/// (never a tunnel, see `vpn_dns_links`) with DNS servers and "~." on the link, no DNS over TLS
/// there, and a saved connection that says so (`allows_own_dns`). A network cannot get here by
/// what it announces. None at all while another network is in use that was not allowed: that
/// network's names must not end up only at a server chosen for a different one. A link shown as
/// unused at this moment still counts as allowed: it can be back before the next check, and
/// until then the resolver sends it nothing and asks the usual server.
async fn own_dns_links(nmcli: &str, resolvectl: &str, sys: &Path) -> BTreeSet<String> {
    let mut own = BTreeSet::new();
    for s in scopes(resolvectl) {
        let Some(name) = s.name else { continue };
        if !s.has_dns || is_tunnel(sys, &name) { continue; }
        if s.routes_all && !s.strict && allows_own_dns(nmcli, &name).await {
            own.insert(name);
        } else if s.uses_dns != Some(false) {
            return BTreeSet::new();
        }
    }
    own
}

/// Endings that are used inside homes and offices and that no public name has: RFC 6762, appendix G, and
/// home.arpa (RFC 8375). `domain` can have the "~" of a routing-only domain in front.
fn private_domain(domain: &str) -> bool {
    let d = domain.trim_start_matches('~').trim_end_matches('.').to_ascii_lowercase();
    d == "home.arpa" || d.ends_with(".home.arpa")
        || matches!(d.rsplit('.').next(), Some("intranet" | "internal" | "private" | "corp" | "home" | "lan"))
}

/// The UUID of the connection whose IP interface this is. A mobile modem and a PPPoE line are devices of another
/// name (`cdc-wdm0`, the cable), so asking for the link's own name does not find them. None for every other link,
/// also for the device of a PPP VPN: that has no connection of its own.
async fn uuid_by_ip_interface(nmcli: &str, link: &str) -> Option<String> {
    let out = crate::command::run(nmcli, &["-t", "-f", "GENERAL.IP-IFACE,GENERAL.CON-UUID", "device", "show"]).await.ok()?;
    let mut here = false;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(name) = line.strip_prefix("GENERAL.IP-IFACE:") { here = name == link; }
        if let Some(uuid) = line.strip_prefix("GENERAL.CON-UUID:").filter(|u| here && !u.is_empty()) { return Some(uuid.to_string()); }
    }
    None
}

/// Whether the domains on this connection's link are a VPN's own and not a network's. "generic" and "ip-tunnel" are
/// what NetworkManager calls a tunnel that another program made, such as an IPsec device. Every other kind is a
/// network, mobile broadband and PPPoE too.
async fn has_vpn_domains(nmcli: &str, uuid: &str) -> bool {
    let out = crate::command::run(nmcli, &["-g", "connection.type", "connection", "show", "uuid", uuid]).await;
    out.is_ok_and(|o| matches!(String::from_utf8_lossy(&o.stdout).trim(), "vpn" | "generic" | "ip-tunnel"))
}

/// Takes the domains a network announced (DHCP, router advertisement) off its link, except private ones. The
/// resolver asks the network's own server for every name under such a domain, and a network may announce any,
/// also `com`: it then gets all of those names, also beside a VPN, when its server has a certificate for its
/// address, and otherwise none of them is found. systemd-networkd takes no domains from a network either
/// unless told to (UseDomains= in systemd.network(5)). Domains saved in the connection stay. So do all of them
/// where encrypted DNS is off: that network's server is asked there anyway. NetworkManager brings the domains
/// back when a DNS setting changes; the dispatcher (70-nizho-recheck) then has nizhod look again.
async fn drop_announced(tools: &Tools<'_>, text: String) -> String {
    let mut changed = false;
    for link in scopes(&text) {
        let Some(dev) = link.name.as_deref().filter(|n| !is_tunnel(tools.sys, n)) else { continue };
        if !link.has_dns || !link.strict || link.domains.iter().all(|d| private_domain(d)) { continue; }
        let uuid = match connection_uuid(tools.nmcli, dev).await.filter(|u| !u.is_empty()) {
            Some(uuid) => uuid,
            None => match uuid_by_ip_interface(tools.nmcli, dev).await { Some(uuid) => uuid, None => continue },
        };
        if has_vpn_domains(tools.nmcli, &uuid).await { continue; }
        let Ok(out) = crate::command::run(tools.nmcli, &["-g", PROFILE_FIELDS, "connection", "show", "uuid", &uuid]).await else { continue };
        let plain = |d: &str| d.trim_end_matches('.').to_lowercase();
        let saved: BTreeSet<String> = String::from_utf8_lossy(&out.stdout).lines().skip(1)
            .flat_map(|l| l.split([',', ' '])).filter(|d| !d.is_empty()).map(plain).collect();
        let keep: Vec<&str> = link.domains.iter().map(String::as_str)
            .filter(|d| !d.starts_with('-') && (private_domain(d) || saved.contains(&plain(d)))).collect();
        if keep.len() == link.domains.len() { continue; }
        let mut args = vec!["domain", dev];
        if keep.is_empty() { args.push(""); }
        args.extend(keep);
        match crate::command::run(tools.resolvectl, &args).await {
            Ok(_) => changed = true,
            Err(_) => tracing::warn!("the domains {dev} announces could not be taken off; it will be tried again"),
        }
    }
    if changed { resolver_status(tools).await.unwrap_or(text) } else { text }
}

/// Whether only the VPN's DNS server is asked: the global scope is set up and strict but has
/// no catch-all domain, at least one VPN link has it, and every other scope with DNS servers
/// is strict and has no catch-all domain of its own, so no network's own server answers
/// beside the VPN's.
fn vpn_dns_in_use(resolvectl: &str, vpn: &BTreeSet<String>) -> bool {
    let scopes = scopes(resolvectl);
    !vpn.is_empty()
        && !global_routes_all(resolvectl)
        && scopes.iter().any(|s| s.name.is_none() && s.has_dns && s.strict)
        && vpn.iter().all(|v| scopes.iter().any(|s| s.name.as_deref() == Some(v) && s.asks_all()))
        && scopes.iter().filter(|s| s.has_dns)
            .all(|s| s.name.as_ref().is_some_and(|n| vpn.contains(n)) || (s.strict && !s.routes_all))
}

/// The resolver's status without the sections of VPN devices (see `is_tunnel`) that it lists
/// with "Current Scopes:" and no DNS among them: a tunnel that is down or has no carrier. The
/// resolver sends nothing there, and nizhod may have turned DNS over TLS off on it while it
/// was a VPN, so it must not count against a good status. Every other link stays, used or
/// not: a Wi-Fi network shown as unused at this moment can be in use again before the next
/// check, and what is reported has to hold until then.
fn without_unused_vpn_devices(resolvectl: &str, sys: &Path) -> String {
    let unused: BTreeSet<String> = scopes(resolvectl).into_iter()
        .filter(|s| s.uses_dns == Some(false))
        .filter_map(|s| s.name)
        .filter(|n| is_tunnel(sys, n))
        .collect();
    if unused.is_empty() { return resolvectl.to_string(); }
    let mut skip = false;
    resolvectl.split_inclusive('\n').filter(|line| {
        if is_header(line) { skip = link_of(line).is_some_and(|n| unused.contains(n)); }
        !skip
    }).collect()
}

/// What one check found.
struct Reading {
    status: DnsStatus,
    excepted: Option<BTreeSet<String>>,
    paused: BTreeMap<String, String>,
}

/// Turns the resolver's status into nizhod's DNS status. `normal` and `vpn_form` say which of
/// the two resolver files is in place; `vpn` are the VPN links from `follow_vpn`.
async fn read_status(nmcli: &str, probe: &dyn NmProbe, text: &str, normal: bool, vpn_form: bool, stub: bool, vpn: &BTreeSet<String>) -> Reading {
    let mut r = Reading { status: DnsStatus::Degraded, excepted: None, paused: BTreeMap::new() };
    if normal && stub && strict_tls_scopes(text) && global_routes_all(text) {
        r.excepted = Some(BTreeSet::new());
        r.status = DnsStatus::Encrypted;
    } else if vpn_form && stub && vpn_dns_in_use(text, vpn) {
        // Names go to the VPN's server. Never reported as encrypted: nizhod does not check
        // that server or how the VPN carries the lookups.
        r.excepted = Some(BTreeSet::new());
        r.status = DnsStatus::VpnDns;
    } else if !((normal || vpn_form) && stub) {
        r.status = DnsStatus::Degraded;
    } else if let Some(links) = classify_plaintext_links(nmcli, probe, text, vpn).await {
        r.excepted = Some(links.excepted);
        if links.paused.is_empty() {
            // The user chose "allow unencrypted DNS on this network only"
            // (NetworkManager connection.dns-over-tls=no). Report it as
            // such, never as encrypted.
            r.status = DnsStatus::ForcedPlaintext;
        } else {
            // Encrypted DNS is switched off on the running connection only,
            // for a sign-in page. Never reported as encrypted.
            r.paused = links.paused;
            r.status = DnsStatus::PausedForSignIn;
        }
    }
    r
}

#[async_trait::async_trait]
impl AsyncEnforcer for DnsEnforcer {
    fn name(&self) -> &'static str { "dns" }

    async fn enforce(&self) -> Result<(), NizhodError> {
        let expected = self.conf_content(self.vpn_mode.load(std::sync::atomic::Ordering::SeqCst));
        let changed = std::fs::read_to_string(RESOLVED_CONF).map(|s| s != expected).unwrap_or(true);
        std::fs::create_dir_all("/etc/systemd/resolved.conf.d")?;
        if changed { std::fs::write(RESOLVED_CONF, expected)?; }
        let running = crate::command::run("systemctl", &["is-active", "--quiet", "systemd-resolved"]).await.is_ok();
        if changed || !running {
            crate::command::run("systemctl", &["restart", "systemd-resolved"]).await?;
        }
        // Conflicting per-link settings stay unconfirmed. Repeated retries must not
        // restart a healthy resolver. A VPN's own DNS is handled in `follow_vpn`.
        Ok(())
    }

    async fn update_state(&self, state: &SharedState) {
        let stub = std::fs::read_to_string("/etc/resolv.conf")
            .map(|s| uses_stub_only(&s)).unwrap_or(false);
        // `excepted` stays None unless this check can tell which connections
        // use the exception.
        let mut excepted = None;
        let mut paused: Option<BTreeSet<String>> = None;
        let mut paused_links = BTreeMap::new();
        let mut configured = false;
        let status = match crate::command::run("resolvectl", &["--no-pager", "status"]).await {
            Ok(out) => {
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                let (r, ours) = self.check(&system_tools(), stub, text).await;
                configured = ours;
                excepted = r.excepted;
                if r.status == DnsStatus::PausedForSignIn {
                    paused = Some(r.paused.keys().cloned().collect());
                    paused_links = r.paused;
                }
                r.status
            }
            Err(_) => DnsStatus::Error,
        };
        if excepted.is_some() && paused.is_none() {
            paused = Some(BTreeSet::new());
        }
        self.note_exceptions(excepted);
        self.note_pauses(paused);
        if status == DnsStatus::PausedForSignIn {
            self.lift_pause_when_online("nmcli", &paused_links).await;
        }
        let _ = self.reach_check(state, status.is_encrypted(), Instant::now()).await;
        // The state first, then the tracker (the same order as the background
        // check), so a result stored meanwhile is not overwritten by an older one.
        let mut st = state.write().await;
        let found = self.reach.lock().unwrap_or_else(|p| p.into_inner()).result();
        st.dns_status = match (status, found) {
            (DnsStatus::Encrypted, Some(r)) => r.into(),
            (other, _) => other,
        };
        drop(st);
        // After an update: networks the user already allowed to use their own DNS get the
        // catch-all domain too, as the dashboard now gives them. Tried at every check until it
        // works, because NetworkManager may not answer yet early in the boot.
        if configured {
            route_user_exceptions_once("nmcli", Path::new(EXCEPTIONS_ROUTED)).await;
        }
    }
}

fn uses_stub_only(contents: &str) -> bool {
    let servers: Vec<_> = contents.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some("nameserver")).then(|| words.next().unwrap_or(""))
    }).collect();
    !servers.is_empty() && servers.iter().all(|s| *s == "127.0.0.53")
}

/// Plaintext links found on a check, by NetworkManager connection name.
#[derive(Debug, PartialEq)]
struct PlaintextLinks {
    /// Connections whose saved profile has connection.dns-over-tls "no".
    excepted: BTreeSet<String>,
    /// Connections whose running setting is "no" while the saved profile is
    /// not (a pause for a sign-in page), with the interface name.
    paused: BTreeMap<String, String>,
}

/// The name of the connection on a device, only to show it: never to look the connection up. The device's own
/// name when there is none to see (a network can be called by spaces only). `nmcli -g` writes ":" as "\:" and a
/// backslash as "\\".
async fn connection_name(nmcli: &str, dev: &str) -> String {
    let out = crate::command::run(nmcli, &["-g", "GENERAL.CONNECTION", "device", "show", dev]).await;
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let mut name = String::new();
    let mut chars = text.trim_end_matches('\n').chars();
    while let Some(c) = chars.next() {
        if c == '\\' { name.extend(chars.next()); } else { name.push(c); }
    }
    if name.trim().is_empty() { dev.to_string() } else { name }
}

/// The connection names, when the global scope is strict and every non-strict
/// link is either a connection the user exempted (saved connection.dns-over-tls
/// "no") or one paused for a sign-in page (running setting "no"). None in every
/// other case.
async fn classify_plaintext_links(nmcli: &str, probe: &dyn NmProbe, resolvectl: &str, vpn: &BTreeSet<String>) -> Option<PlaintextLinks> {
    let scopes = scopes(resolvectl);
    let global_ok = scopes.iter().any(|s| s.name.is_none() && s.has_dns && s.strict);
    // A VPN's own link (see `follow_vpn`) is neither an exception nor a pause.
    let plain: Vec<_> = scopes.iter()
        .filter(|s| s.has_dns && !s.strict && !s.name.as_ref().is_some_and(|n| vpn.contains(n)))
        .collect();
    if !global_ok || plain.is_empty() { return None; }
    let mut links = PlaintextLinks { excepted: BTreeSet::new(), paused: BTreeMap::new() };
    for scope in plain {
        let dev = scope.name.as_deref()?;
        // By its number: the network picks its own name, two can have the same, and nmcli takes a name like "uuid" for a word of its own.
        let uuid = connection_uuid(nmcli, dev).await.filter(|u| !u.is_empty())?;
        let conn = connection_name(nmcli, dev).await;
        let out = crate::command::run(nmcli, &["-g", "connection.dns-over-tls", "connection", "show", "uuid", &uuid]).await.ok()?;
        if is_user_exception(&String::from_utf8_lossy(&out.stdout)) {
            links.excepted.insert(conn);
        } else if probe.applied_dns_over_tls(dev).await == Some(0) {
            links.paused.insert(conn, dev.to_string());
        } else {
            return None;
        }
    }
    Some(links)
}

/// The connection names, when the global scope is strict and every non-strict
/// link belongs to a NetworkManager connection the user exempted. None in every
/// other case, including a pause for a sign-in page.
#[cfg(test)]
async fn user_exception_connections(nmcli: &str, resolvectl: &str) -> Option<BTreeSet<String>> {
    struct NoProbe;
    #[async_trait::async_trait]
    impl NmProbe for NoProbe {
        async fn applied_dns_over_tls(&self, _: &str) -> Option<i32> { None }
        async fn device_connectivity(&self, _: &str) -> Option<(u32, u32)> { None }
        async fn connectivity(&self) -> Option<NmReading> { None }
        async fn check_uri(&self) -> Option<String> { None }
    }
    let links = classify_plaintext_links(nmcli, &NoProbe, resolvectl, &BTreeSet::new()).await?;
    links.paused.is_empty().then_some(links.excepted)
}

/// Has NetworkManager give the resolver its DNS settings again. By itself it does so only when a
/// connection's settings differ from those it gave last. After a change made past it, as with
/// `resolvectl`, they do not, and neither "device modify" nor "device reapply" brings them back
/// (seen with NetworkManager 1.56.1). No connection is interrupted.
async fn tell_resolver_again(nmcli: &str) {
    if crate::command::run(nmcli, &["general", "reload", "dns-rc"]).await.is_err() {
        tracing::warn!("NetworkManager could not be asked to give the resolver its DNS settings again");
    }
}

/// Runs `route_user_exceptions` until it has succeeded once, then leaves `marker` so it
/// never runs again: after that the dashboard sets the domain together with the exception,
/// and a domain the user removes by hand stays removed.
async fn route_user_exceptions_once(nmcli: &str, marker: &Path) {
    if marker.exists() { return; }
    // Bounded, so a slow NetworkManager can't use up the time of the check it runs in.
    // An interrupted run starts again at the next check; changing a connection twice is harmless.
    if let Ok(true) = tokio::time::timeout(Duration::from_secs(5), route_user_exceptions(nmcli)).await {
        let _ = std::fs::create_dir_all(marker.parent().unwrap_or(Path::new("/")));
        if let Err(e) = std::fs::write(marker, "") {
            tracing::warn!("could not write {}: {e}", marker.display());
        }
    }
}

/// Gives every saved connection to a network (Wi-Fi, cable, mobile, not a VPN) with the per-network exception
/// (connection.dns-over-tls "no") the "~." routing domain, so its own DNS server is still
/// asked now that the global scope carries "~.". VPNs are left alone: "~." would send every
/// name to the VPN's server. A connection in use is re-applied so it takes effect now.
/// True when every such connection was saved.
async fn route_user_exceptions(nmcli: &str) -> bool {
    let Ok(out) = crate::command::run(nmcli, &["-g", "UUID,TYPE,DEVICE", "connection", "show"]).await else { return false };
    let list = String::from_utf8_lossy(&out.stdout).into_owned();
    // UUID and the device it is active on ("" when it is not).
    let networks: BTreeMap<&str, &str> = list.lines().filter_map(|l| {
        let mut f = l.trim().splitn(3, ':');
        let (uuid, kind, dev) = (f.next()?, f.next()?, f.next().unwrap_or(""));
        matches!(kind, "802-11-wireless" | "802-3-ethernet" | "gsm" | "cdma" | "bluetooth" | "vlan" | "bond" | "bridge" | "team")
            .then_some((uuid, dev))
    }).collect();
    if networks.is_empty() { return true; }
    let mut args = vec!["-g", "connection.uuid,connection.dns-over-tls,ipv4.method,ipv6.method,ipv4.dns-search,ipv6.dns-search", "connection", "show"];
    args.extend(networks.keys());
    let Ok(out) = crate::command::run(nmcli, &args).await else { return false };
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut done = true;
    for (i, uuid) in lines.iter().enumerate() {
        // Each connection prints its UUID, then the other values, one per line.
        let (Some(dev), Some([tls, ipv4, ipv6])) = (networks.get(uuid), lines.get(i + 1..i + 4)) else { continue };
        if !is_user_exception(tls) { continue; }
        let mut args = vec!["connection", "modify", "uuid", *uuid];
        let search = |n: usize| lines.get(i + n).copied().unwrap_or("");
        for family in catch_all_settings(ipv4, ipv6) {
            // Already there (a run that was cut short, or set by the user): nothing to change or re-apply.
            let now = search(if family == "+ipv4.dns-search" { 4 } else { 5 });
            if !now.split([',', ' ']).any(|d| d == "~.") { args.extend([family, "~."]); }
        }
        if args.len() == 4 { continue; }
        if crate::command::run(nmcli, &args).await.is_err() {
            done = false;
            // This is tried again at every check, so say it once only.
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!("could not add the DNS routing domain to a saved connection; it will be tried again"));
        } else if !dev.is_empty() && crate::command::run(nmcli, &["device", "reapply", *dev]).await.is_err() {
            // Saved, so it applies when the connection next starts.
            tracing::warn!("could not re-apply a changed connection on {dev}");
        }
    }
    done
}

/// The nmcli settings that add a search domain, for the address families whose method
/// allows one. NetworkManager refuses the whole change when, say, IPv6 is disabled.
fn catch_all_settings(ipv4_method: &str, ipv6_method: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    if matches!(ipv4_method, "auto" | "manual") { out.push("+ipv4.dns-search"); }
    if matches!(ipv6_method, "auto" | "dhcp" | "manual") { out.push("+ipv6.dns-search"); }
    out
}

/// nmcli prints the setting as "no", "0" or "0 (no)" depending on version.
fn is_user_exception(value: &str) -> bool {
    let v = value.trim();
    v == "no" || v == "0" || v.starts_with("0 ")
}

/// `routes_all`: the scope carries the "~." domain, so every name is sent to it.
/// `uses_dns`: what a link's "Current Scopes:" line says, Some(true) when DNS is among them
/// and None without that line. The resolver keeps the servers and domains of a device that
/// is down or has no carrier and shows "Current Scopes: none" for it: nothing is sent there.
/// `domains`: the words after "DNS Domain:".
struct Scope { name: Option<String>, strict: bool, has_dns: bool, routes_all: bool, uses_dns: Option<bool>, domains: Vec<String> }

impl Scope {
    /// A link the running resolver sends every name to: DNS servers, "~.", and DNS among
    /// its current scopes. A link without that line is not counted.
    fn asks_all(&self) -> bool { self.has_dns && self.routes_all && self.uses_dns == Some(true) }
}

/// Whether a line of `resolvectl status` starts a section: "Global", "Link 3 (wlp2s0)" or "Delegate x", at the very beginning
/// of the line. The words of a long list go on in lines of their own behind spaces, and a network or a VPN
/// chooses them: a domain can be called "Global".
fn is_header(line: &str) -> bool { line.trim_end() == "Global" || line.starts_with("Link ") || line.starts_with("Delegate ") }

/// The device of a section "Link 3 (wlp2s0)".
fn link_of(header: &str) -> Option<&str> {
    let l = header.strip_prefix("Link ")?;
    l.get(l.find('(')? + 1..l.rfind(')')?)
}

/// Whether a line only goes on with the value above it. The names in front stand to the right in a column of 19 characters
/// (status_ifindex() in resolvectl.c, systemd 259), so at most 9 spaces come before one ("Protocols"), and what goes on stands behind that column.
fn goes_on(line: &str) -> bool { line.len() - line.trim_start().len() >= 16 }

/// resolvectl status scopes: Global (name None) and "Link N (ifname)".
fn scopes(text: &str) -> Vec<Scope> {
    let mut out = Vec::new();
    let mut cur: Option<Scope> = None;
    // A long domain list wraps onto lines that have no "Name:" in front.
    let mut in_domains = false;
    for line in text.lines() {
        let more = goes_on(line);
        if is_header(line) {
            in_domains = false;
            if let Some(s) = cur.take() { out.push(s); }
            let name = link_of(line).map(String::from);
            // A section that is neither is left out, and never taken for Global.
            if name.is_none() && line.trim_end() != "Global" { continue; }
            cur = Some(Scope { name, strict: false, has_dns: false, routes_all: false, uses_dns: None, domains: Vec::new() });
        } else if let Some(s) = cur.as_mut() {
            let line = line.trim();
            let named = |name: &str| line.strip_prefix(name).filter(|_| !more);
            if let Some(p) = named("Protocols:") {
                s.strict = p.split_whitespace().any(|v| v == "+DNSOverTLS");
            }
            if let Some(v) = named("DNS Servers:") {
                s.has_dns = !v.trim().is_empty();
            }
            if let Some(v) = named("Current Scopes:") {
                s.uses_dns = Some(v.split_whitespace().any(|w| w == "DNS"));
            }
            let domains = named("DNS Domain:");
            in_domains = domains.is_some() || (in_domains && (more || !line.contains(':')));
            if in_domains {
                s.domains.extend(domains.unwrap_or(line).split_whitespace().map(String::from));
                s.routes_all = s.domains.iter().any(|d| d == "~.");
            }
        }
    }
    if let Some(s) = cur { out.push(s); }
    out
}

/// Whether the Global scope carries the "~." routing domain, so names that no
/// network or VPN claims for itself go to the encrypted server. Without it
/// systemd-resolved also asks each network's own DNS server and uses the first
/// answer (seen on a real Wi-Fi network), so that server can see them.
fn global_routes_all(text: &str) -> bool {
    scopes(text).iter().any(|s| s.name.is_none() && s.routes_all)
}

// Check every scope that has DNS servers, including VPN/split-DNS links.
// A recognized strict TLS token is required; opportunistic TLS is insufficient.
// This observes resolver policy, not arbitrary application traffic or uptime.
fn strict_tls_scopes(text: &str) -> bool {
    let with_dns: Vec<Scope> = scopes(text).into_iter().filter(|s| s.has_dns).collect();
    !with_dns.is_empty() && with_dns.iter().all(|s| s.strict)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_resolver_bypass_and_empty_configuration() {
        assert!(uses_stub_only("# local resolver\nnameserver 127.0.0.53\n"));
        assert!(!uses_stub_only("nameserver 127.0.0.53\nnameserver 8.8.8.8"));
        assert!(!uses_stub_only("# nameserver 127.0.0.53"));
    }
    #[test]
    fn plaintext_split_dns_cannot_hide_behind_encrypted_global_dns() {
        let global = "Global\n Protocols: -LLMNR +DNSOverTLS\n DNS Servers: 9.9.9.9#dns.quad9.net\n";
        assert!(strict_tls_scopes(global));
        assert!(!strict_tls_scopes(&format!("{global}Link 2 (vpn)\n Protocols: -DNSOverTLS\n DNS Servers: 10.0.0.1")));
        assert!(!strict_tls_scopes(&global.replace("+DNSOverTLS", "DNSOverTLS=opportunistic")));
        assert!(!strict_tls_scopes(""));
        assert!(!strict_tls_scopes("Global\n Protocols: +DNSOverTLS"));
    }

    #[test]
    fn only_a_global_catch_all_domain_keeps_names_off_the_network_server() {
        let routed = "Global\n Protocols: +DNSOverTLS\n DNS Servers: 9.9.9.9#dns.quad9.net\n DNS Domain: ~.\n\
                      Link 3 (wlo1)\n Protocols: +DefaultRoute +DNSOverTLS\n DNS Servers: 192.0.2.53\n DNS Domain: campus.example\n";
        assert!(global_routes_all(routed));
        // Without the catch-all, so the network's server answered.
        assert!(!global_routes_all(&routed.replace(" DNS Domain: ~.\n", "")));
        // A catch-all on a network link is not the global one.
        assert!(!global_routes_all("Global\n DNS Servers: 9.9.9.9\nLink 3 (wlo1)\n DNS Domain: ~.\n"));
        assert!(global_routes_all("Global\n DNS Domain: example.org ~.\n"));
        assert!(!global_routes_all(""));
    }
    #[test]
    fn finds_the_plaintext_link_by_interface_name() {
        let t = "Global\n Protocols: +DNSOverTLS\n DNS Servers: 9.9.9.9#dns.quad9.net\n\
                 Link 3 (wlp2s0)\n Protocols: +DefaultRoute -DNSOverTLS\n DNS Servers: 192.168.1.1\n";
        let s = scopes(t);
        assert_eq!(s.len(), 2);
        assert!(s[0].name.is_none() && s[0].strict && s[0].has_dns);
        assert_eq!(s[1].name.as_deref(), Some("wlp2s0"));
        assert!(!s[1].strict && s[1].has_dns);
    }
    fn set(names: &[&str]) -> Option<BTreeSet<String>> {
        Some(names.iter().map(|n| n.to_string()).collect())
    }

    #[test]
    fn an_exception_is_logged_when_first_seen_and_when_it_ends_and_not_in_between() {
        let mut t = ExceptionTracker::default();
        assert!(t.observe(set(&[])).is_empty(), "encrypted everywhere: nothing to say");
        assert_eq!(t.observe(set(&["Cafe"])), [("exception",
            "Unencrypted DNS is allowed on the connection \"Cafe\": its setting connection.dns-over-tls is \"no\"".to_string())]);
        // Checks repeat every 60 seconds, and twice within one reconcile.
        for _ in 0..5 { assert!(t.observe(set(&["Cafe"])).is_empty()); }
        // An unclear check (resolver error, another plaintext link) says nothing
        // and does not count as an end.
        assert!(t.observe(None).is_empty());
        assert!(t.observe(set(&["Cafe"])).is_empty());
        assert_eq!(t.observe(set(&[])), [("exception-ended",
            "The unencrypted DNS exception on the connection \"Cafe\" is no longer in use".to_string())]);
        assert!(t.observe(set(&[])).is_empty());
        // Seen again later: a new first sighting.
        assert_eq!(t.observe(set(&["Cafe"])).len(), 1);
    }

    #[test]
    fn each_connection_is_tracked_by_name() {
        let mut t = ExceptionTracker::default();
        assert_eq!(t.observe(set(&["Cafe", "Hotel"])).len(), 2);
        let events = t.observe(set(&["Hotel", "Train"]));
        assert_eq!(events.len(), 2);
        assert!(events.iter().any(|(ev, msg)| *ev == "exception" && msg.contains("\"Train\"")));
        assert!(events.iter().any(|(ev, msg)| *ev == "exception-ended" && msg.contains("\"Cafe\"")));
        assert!(!events.iter().any(|(_, msg)| msg.contains("Hotel")));
    }

    #[test]
    fn a_connection_name_cannot_add_lines_or_unbounded_text_to_an_event() {
        assert_eq!(shown("Cafe\nfake\u{7}"), "Cafe?fake?");
        let long = shown(&"x".repeat(500));
        assert_eq!(long.chars().count(), 67);
        assert!(long.ends_with("..."));
        assert_eq!(shown("Caf\u{e9} \"Free\""), "Caf\u{e9} \"Free\"");
    }

    #[test]
    fn the_enforcer_writes_each_change_to_the_event_log_once() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let e = DnsEnforcer::with_log(&Config::default(), Arc::new(move |cat, ev, msg| {
            sink.lock().unwrap().push(format!("{cat}|{ev}|{msg}"));
        }));
        e.note_exceptions(set(&["Cafe"]));
        e.note_exceptions(set(&["Cafe"]));
        e.note_exceptions(None);
        e.note_exceptions(set(&[]));
        e.note_exceptions(set(&[]));
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 2, "{events:?}");
        assert!(events[0].starts_with("dns|exception|Unencrypted DNS is allowed on the connection \"Cafe\""));
        assert!(events[1].starts_with("dns|exception-ended|"));
    }

    const GLOBAL: &str = "Global\n Protocols: +DNSOverTLS\n DNS Servers: 9.9.9.9#dns.quad9.net\n";
    const WIFI: &str = "Link 3 (wlp2s0)\n Protocols: +DefaultRoute -DNSOverTLS\n DNS Servers: 192.168.1.1\n";
    const WIRED: &str = "Link 2 (enp1s0)\n Protocols: +DefaultRoute -DNSOverTLS\n DNS Servers: 10.0.0.1\n";

    /// A stand-in for nmcli: answers the two queries nizhod makes from a fixed
    /// table of device, connection name and connection.dns-over-tls value.
    struct FakeNmcli(std::path::PathBuf);
    impl FakeNmcli {
        /// A connection with "no" also has "~." among its search domains, as the choice in Settings saves it.
        fn new(table: &[(&str, &str, &str)]) -> Self { Self::with_search(table, "~.") }
        /// `search` is what the saved profiles with "no" have as search domains.
        fn with_search(table: &[(&str, &str, &str)], search: &str) -> Self { Self::acting(table, search, None) }
        /// `acts`: a folder in which "device modify" and "device reapply" write what they were called with
        /// to nm-calls and put the file links-modify or links-reapply in place of links, as the resolver
        /// sees it afterwards. "general reload" does the same with links-reload.
        fn acting(table: &[(&str, &str, &str)], search: &str, acts: Option<&Path>) -> Self {
            use std::os::unix::fs::PermissionsExt;
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "nizhod-fake-nmcli-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            ));
            // Called as: -g GENERAL.CONNECTION device show DEV
            //        or: -g GENERAL.CON-UUID device show DEV
            //        or: -g connection.dns-over-tls connection show uuid UUID
            //        or: -g PROFILE_FIELDS connection show uuid UUID (one value per line)
            // As the real one, -g writes a ":" in a name as "\:" and a "\" as "\\".
            let mut script = String::from("#!/bin/sh\n");
            if let Some(dir) = acts.map(Path::display) {
                script.push_str(&format!("case \"$1\" in device|general) true ;; *) false ;; esac && {{ echo \"$*\" >> '{dir}/nm-calls'; [ -e '{dir}/nm-fails' ] && exit 1; [ -e '{dir}/links-'$2 ] && cp '{dir}/links-'$2 '{dir}/links'; exit 0; }}\n"));
            }
            script.push_str("case \"$2|$5|$6\" in\n");
            let mut others = String::new();
            for (dev, conn, value) in table {
                let conn = conn.replace('\\', "\\\\").replace(':', "\\:").replace('\'', "'\\''");
                script.push_str(&format!("'GENERAL.CONNECTION|{dev}|') printf '%s\\n' '{conn}' ;;\n"));
                // A device without a connection has no name and no number.
                let uuid = if conn.is_empty() { String::new() } else { format!("uuid-{dev}") };
                script.push_str(&format!("'GENERAL.CON-UUID|{dev}|') echo '{uuid}' ;;\n"));
                script.push_str(&format!("'connection.dns-over-tls|uuid|uuid-{dev}') echo '{value}' ;;\n"));
                let search = if is_user_exception(value) { search } else { "" };
                script.push_str(&format!("'connection.type|uuid|uuid-{dev}') echo '{}' ;;\n", match *dev {
                    "ppp0" => "pppoe", "wwan0" => "gsm", "vpn0" => "vpn", "ipsec0" => "generic", "gre0" => "ip-tunnel", _ => "802-3-ethernet" }));
                // NetworkManager knows these two by the name of the cable and of the modem.
                if matches!(*dev, "ppp0" | "wwan0") {
                    script = script.replace(&format!("'GENERAL.CON-UUID|{dev}|') echo 'uuid-{dev}' ;;\n"), "");
                    others.push_str(&format!("GENERAL.IP-IFACE:{dev}\nGENERAL.CON-UUID:uuid-{dev}\n\n"));
                }
                script.push_str(&format!("'{PROFILE_FIELDS}|uuid|uuid-{dev}') printf '%s\\n' '{value}' '{search}' '' ;;\n"));
            }
            script.push_str(&format!("'-f|show|') printf 'GENERAL.IP-IFACE:lo\\nGENERAL.CON-UUID:u-lo\\n\\nGENERAL.IP-IFACE:\\nGENERAL.CON-UUID:\\n\\n{}' ;;\n", others.replace('\n', "\\n")));
            script.push_str("*) exit 10 ;;\nesac\n");
            // Written by a child process. A file this process had open for
            // writing could still be open in a child another test forks at the
            // same moment, and running it would then fail as "text file busy".
            let mut writer = std::process::Command::new("sh")
                .args(["-c", "umask 077 && cat > \"$1\"", "sh"])
                .arg(&path)
                .stdin(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            std::io::Write::write_all(&mut writer.stdin.take().unwrap(), script.as_bytes()).unwrap();
            assert!(writer.wait().unwrap().success());
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            Self(path)
        }
        fn path(&self) -> &str { self.0.to_str().unwrap() }
    }
    impl Drop for FakeNmcli {
        fn drop(&mut self) {
            if let Err(e) = std::fs::remove_file(&self.0) {
                eprintln!("could not remove {}: {e}", self.0.display());
            }
        }
    }

    #[tokio::test]
    async fn exception_connections_are_named_only_when_every_plaintext_link_is_excepted() {
        let both = format!("{GLOBAL}{WIFI}{WIRED}");
        let nm = FakeNmcli::new(&[("wlp2s0", "Cafe Free WiFi", "0 (no)"), ("enp1s0", "Office", "no")]);
        assert_eq!(user_exception_connections(nm.path(), &format!("{GLOBAL}{WIFI}")).await, set(&["Cafe Free WiFi"]));
        assert_eq!(user_exception_connections(nm.path(), &both).await, set(&["Cafe Free WiFi", "Office"]));

        // One link without the exception: not a user exception at all.
        let nm = FakeNmcli::new(&[("wlp2s0", "Cafe Free WiFi", "0 (no)"), ("enp1s0", "Office", "-1 (default)")]);
        assert_eq!(user_exception_connections(nm.path(), &both).await, None);
        // NetworkManager does not know the link, or has no connection on it.
        assert_eq!(user_exception_connections(nm.path(), &format!("{GLOBAL}Link 9 (tun0)\n Protocols: -DNSOverTLS\n DNS Servers: 10.8.0.1\n")).await, None);
        let nm = FakeNmcli::new(&[("wlp2s0", "", "no")]);
        assert_eq!(user_exception_connections(nm.path(), &format!("{GLOBAL}{WIFI}")).await, None);
        // No plaintext link, a plaintext global scope, or no nmcli: never an exception.
        assert_eq!(user_exception_connections(nm.path(), GLOBAL).await, None);
        assert_eq!(user_exception_connections(nm.path(), &format!("{}{WIFI}", GLOBAL.replace("+DNSOverTLS", "-DNSOverTLS"))).await, None);
        assert_eq!(user_exception_connections("/nonexistent/nmcli", &format!("{GLOBAL}{WIFI}")).await, None);
    }

    #[test]
    fn only_an_explicit_no_counts_as_a_user_exception() {
        for v in ["no", "0", "0 (no)", " no\n"] { assert!(is_user_exception(v), "{v}"); }
        for v in ["", "-1", "-1 (default)", "1 (opportunistic)", "2 (yes)", "yes", "default"] {
            assert!(!is_user_exception(v), "{v}");
        }
    }

    // ---- pause for a sign-in page ----

    struct FakeProbe { applied: Vec<(&'static str, i32)>, device: Mutex<Vec<(&'static str, (u32, u32))>> }

    #[async_trait::async_trait]
    impl NmProbe for FakeProbe {
        async fn applied_dns_over_tls(&self, iface: &str) -> Option<i32> {
            self.applied.iter().find(|(d, _)| *d == iface).map(|(_, v)| *v)
        }
        async fn device_connectivity(&self, iface: &str) -> Option<(u32, u32)> {
            self.device.lock().unwrap().iter().find(|(d, _)| *d == iface).map(|(_, v)| *v)
        }
        async fn connectivity(&self) -> Option<NmReading> { None }
        async fn check_uri(&self) -> Option<String> { None }
    }

    #[tokio::test]
    async fn a_running_no_over_a_saved_default_is_a_pause_and_a_saved_no_is_an_exception() {
        let text = format!("{GLOBAL}{WIFI}");
        let nm = FakeNmcli::new(&[("wlp2s0", "Cafe Free WiFi", "-1 (default)")]);
        let paused = FakeProbe { applied: vec![("wlp2s0", 0)], device: Mutex::new(vec![]) };
        let links = classify_plaintext_links(nm.path(), &paused, &text, &BTreeSet::new()).await.unwrap();
        assert!(links.excepted.is_empty());
        assert_eq!(links.paused.get("Cafe Free WiFi").map(String::as_str), Some("wlp2s0"));
        // The old single-purpose view never sees a pause as an exception.
        assert_eq!(user_exception_connections(nm.path(), &text).await, None);

        // Running setting still default, or unreadable: neither (Degraded).
        for applied in [vec![("wlp2s0", -1)], vec![]] {
            let probe = FakeProbe { applied, device: Mutex::new(vec![]) };
            assert_eq!(classify_plaintext_links(nm.path(), &probe, &text, &BTreeSet::new()).await, None);
        }
        // A saved "no" is an exception whatever the running setting says.
        let nm = FakeNmcli::new(&[("wlp2s0", "Cafe Free WiFi", "no")]);
        let probe = FakeProbe { applied: vec![("wlp2s0", 0)], device: Mutex::new(vec![]) };
        let links = classify_plaintext_links(nm.path(), &probe, &text, &BTreeSet::new()).await.unwrap();
        assert!(links.paused.is_empty() && links.excepted.contains("Cafe Free WiFi"));
        // One paused link and one plaintext link that is neither: not a pause.
        let nm = FakeNmcli::new(&[("wlp2s0", "Cafe Free WiFi", "-1"), ("enp1s0", "Office", "-1")]);
        let probe = FakeProbe { applied: vec![("wlp2s0", 0), ("enp1s0", -1)], device: Mutex::new(vec![]) };
        assert_eq!(classify_plaintext_links(nm.path(), &probe, &format!("{GLOBAL}{WIFI}{WIRED}"), &BTreeSet::new()).await, None);
    }

    fn names(n: &[&str]) -> Option<BTreeSet<String>> { set(n) }

    #[test]
    fn a_pause_is_logged_when_it_starts_and_when_it_ends_and_not_in_between() {
        let mut t = PauseTracker::default();
        assert!(t.observe(names(&[])).is_empty());
        let started = t.observe(names(&["Cafe"]));
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].0, "paused");
        assert!(started[0].1.contains("\"Cafe\""));
        for _ in 0..5 { assert!(t.observe(names(&["Cafe"])).is_empty()); }
        assert!(t.observe(None).is_empty(), "an unclear check is not an end");
        let ended = t.observe(names(&[]));
        assert_eq!(ended, [("paused-ended", "Encrypted DNS is no longer paused on the connection \"Cafe\"".to_string())]);
        assert!(t.observe(names(&[])).is_empty());
    }

    #[test]
    fn two_full_access_checks_in_a_row_lift_the_pause() {
        let t0 = Instant::now();
        let step = Duration::from_secs(60);
        let mut t = PauseTracker::default();
        // Not full: never.
        for i in 0..4 { assert!(!t.note_full("Cafe", false, t0 + i * step)); }
        // Full once, then not full: the count starts over.
        assert!(!t.note_full("Cafe", true, t0));
        assert!(!t.note_full("Cafe", false, t0 + step));
        assert!(!t.note_full("Cafe", true, t0 + 2 * step));
        assert!(t.note_full("Cafe", true, t0 + 3 * step), "second full check in a row");
        // After lifting, it takes two more.
        assert!(!t.note_full("Cafe", true, t0 + 4 * step));
        assert!(t.note_full("Cafe", true, t0 + 5 * step));
    }

    #[test]
    fn two_readings_within_one_reconcile_count_once() {
        let t0 = Instant::now();
        let mut t = PauseTracker::default();
        assert!(!t.note_full("Cafe", true, t0));
        assert!(!t.note_full("Cafe", true, t0 + Duration::from_secs(1)));
        assert!(t.note_full("Cafe", true, t0 + Duration::from_secs(60)));
    }

    #[test]
    fn each_paused_connection_is_counted_on_its_own() {
        let t0 = Instant::now();
        let mut t = PauseTracker::default();
        assert!(!t.note_full("Cafe", true, t0));
        assert!(!t.note_full("Hotel", true, t0 + Duration::from_secs(60)), "Hotel's first check");
        assert!(t.note_full("Cafe", true, t0 + Duration::from_secs(60)));
    }

    /// A stand-in nmcli that records its calls, lists six saved connections and, like the
    /// real one, refuses a search domain for a family whose method does not allow it.
    fn fake_nmcli(dir: &Path, answers: bool) -> (String, std::path::PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        let (record, script) = (dir.join("calls"), dir.join("nmcli"));
        let body = format!("#!/bin/sh\necho \"$@\" >> '{}'\n{}case \"$*\" in\n\
            '-g UUID,TYPE,DEVICE connection show') printf '%s\\n' u-cafe:802-11-wireless:wlan0 u-home:802-11-wireless: \
              u-no6:802-3-ethernet: u-done:802-3-ethernet:eth0 u-lo:loopback:lo u-vpn:wireguard:wg0 ;;\n\
            '-g connection.uuid,'*) printf '%s\\n' u-cafe '0 (no)' auto auto '' '' '' u-home '-1 (default)' auto auto '' '' '' \
              u-done no auto auto 'example.org,~.' '~.' '' u-no6 no auto disabled '' '' ;;\n\
            *'uuid u-no6'*ipv6.dns-search*) exit 1 ;;\n\
            esac\n", record.display(), if answers { "" } else { "exit 8\n" });
        // Written by a child process, so no other test can hold it open for writing when it runs.
        let mut w = std::process::Command::new("sh")
            .args(["-c", "umask 077 && cat > \"$1\"", "sh"]).arg(&script)
            .stdin(std::process::Stdio::piped()).spawn().unwrap();
        std::io::Write::write_all(&mut w.stdin.take().unwrap(), body.as_bytes()).unwrap();
        assert!(w.wait().unwrap().success());
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        (script.to_str().unwrap().to_string(), record)
    }

    #[tokio::test]
    async fn connections_already_allowed_their_own_dns_get_the_catch_all_domain() {
        let dir = std::env::temp_dir().join(format!("nizhod-route-{}", std::process::id()));
        let (nmcli, record) = fake_nmcli(&dir, true);
        assert!(route_user_exceptions(&nmcli).await);
        let calls = std::fs::read_to_string(&record).unwrap();
        let has = |c: &str| calls.lines().any(|l| l == c);
        assert!(has("connection modify uuid u-cafe +ipv4.dns-search ~. +ipv6.dns-search ~."), "{calls}");
        assert!(has("device reapply wlan0"), "the connection in use changes now: {calls}");
        assert!(has("connection modify uuid u-no6 +ipv4.dns-search ~."), "IPv6 off: only IPv4: {calls}");
        for untouched in ["u-home", "u-done", "u-vpn", "u-lo"] {
            assert!(!calls.contains(&format!("modify uuid {untouched}")), "{untouched}: {calls}");
        }
        assert_eq!(calls.matches("reapply").count(), 1, "{calls}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn the_exceptions_step_is_retried_until_it_works_and_then_never_runs_again() {
        let dir = std::env::temp_dir().join(format!("nizhod-once-{}", std::process::id()));
        let marker = dir.join("etc/routed");
        let (nmcli, _) = fake_nmcli(&dir, false);
        route_user_exceptions_once(&nmcli, &marker).await;
        assert!(!marker.exists(), "NetworkManager did not answer, so it is tried again");
        let (nmcli, record) = fake_nmcli(&dir, true);
        route_user_exceptions_once(&nmcli, &marker).await;
        assert!(marker.exists());
        let calls = std::fs::read_to_string(&record).unwrap();
        route_user_exceptions_once(&nmcli, &marker).await;
        assert_eq!(std::fs::read_to_string(&record).unwrap(), calls, "done once");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // ---- a VPN that brings its own DNS ----

    const GLOBAL_ALL: &str = "Global\n Protocols: +DNSOverTLS\n DNS Servers: 9.9.9.9#dns.quad9.net\n DNS Domain: ~.\n";
    const WIFI_STRICT: &str = "Link 3 (wlp2s0)\n Protocols: +DefaultRoute +DNSOverTLS\n DNS Servers: 192.168.1.1\n";
    const VPN_PLAIN: &str = "Link 7 (wg9)\n Current Scopes: DNS\n Protocols: +DefaultRoute -DNSOverTLS\n DNS Servers: 10.99.0.1\n DNS Domain: ~.\n";
    /// The same device after its link went: the resolver still lists the server and "~.".
    const VPN_UNUSED: &str = "Link 7 (wg9)\n Current Scopes: none\n Protocols: -DefaultRoute +DNSOverTLS\n DNS Servers: 10.99.0.1\n DNS Domain: ~.\n";

    /// A stand-in /sys/class/net: wg9 is WireGuard, tun0 a TUN device, wlp2s0 Wi-Fi, usb0 a
    /// phone's USB tethering, enp1s0 a cable.
    fn fake_sys(tag: &str) -> std::path::PathBuf {
        let sys = std::env::temp_dir().join(format!("nizhod-sys-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sys);
        for (dev, uevent) in [("wg9", "DEVTYPE=wireguard\nINTERFACE=wg9\n"), ("tun0", "INTERFACE=tun0\n"),
            ("wlp2s0", "DEVTYPE=wlan\nINTERFACE=wlp2s0\n"), ("usb0", "DEVTYPE=gadget\nINTERFACE=usb0\n"), ("enp1s0", "INTERFACE=enp1s0\n")] {
            std::fs::create_dir_all(sys.join(dev)).unwrap();
            std::fs::write(sys.join(dev).join("uevent"), uevent).unwrap();
        }
        std::fs::write(sys.join("tun0/tun_flags"), "0x1001\n").unwrap();
        sys
    }

    fn vpn_names(text: &str, sys: &Path) -> Vec<String> {
        vpn_dns_links(text, sys).into_iter().map(|l| l.name).collect()
    }

    #[test]
    fn the_resolver_file_drops_the_catch_all_domain_only_for_a_vpn() {
        let e = DnsEnforcer::with_log(&Config::default(), Arc::new(|_, _, _| {}));
        let (normal, vpn) = (e.conf_content(false), e.conf_content(true));
        assert!(normal.contains("\nDomains=~.\n"));
        // An empty value, which a reload takes as "clear the list"; a missing line it does not.
        assert!(vpn.contains("\nDomains=\n") && !vpn.contains("~."));
        assert_eq!(normal.replace("Domains=~.\n", "Domains=\n"), vpn, "nothing else differs");
        // Ours and written for the other case: switched. Missing or someone else's: left to enforce.
        assert!(conf_needs_switch(Some(&normal), &normal, &vpn, true));
        assert!(conf_needs_switch(Some(&vpn), &normal, &vpn, false));
        assert!(!conf_needs_switch(Some(&normal), &normal, &vpn, false));
        assert!(!conf_needs_switch(Some(&vpn), &normal, &vpn, true));
        assert!(!conf_needs_switch(None, &normal, &vpn, true));
        assert!(!conf_needs_switch(Some("[Resolve]\nDNS=192.0.2.1\n"), &normal, &vpn, true));
    }

    #[test]
    fn only_a_tunnel_device_with_dns_servers_and_the_catch_all_domain_is_a_vpn() {
        let sys = fake_sys("links");
        assert_eq!(vpn_names(&format!("{GLOBAL_ALL}{WIFI_STRICT}{VPN_PLAIN}"), &sys), ["wg9"]);
        assert_eq!(vpn_names(&format!("{GLOBAL_ALL}{}", VPN_PLAIN.replace("wg9", "tun0")), &sys), ["tun0"]);
        // A VPN without DNS servers, or one that only claims its own domains: nothing changes.
        assert!(vpn_names(&format!("{GLOBAL_ALL}Link 7 (wg9)\n Protocols: +DefaultRoute +DNSOverTLS\n DNS Domain: ~.\n"), &sys).is_empty());
        assert!(vpn_names(&format!("{GLOBAL_ALL}{}", VPN_PLAIN.replace("~.", "corp.example")), &sys).is_empty());
        assert!(vpn_names(&format!("{GLOBAL_ALL}{}", VPN_PLAIN.replace(" DNS Domain: ~.\n", "")), &sys).is_empty());
        // A Wi-Fi network, a phone's USB tethering or a cable with the same domain is not a VPN.
        for dev in ["wlp2s0", "usb0", "enp1s0"] {
            assert!(vpn_names(&format!("{GLOBAL_ALL}{}", VPN_PLAIN.replace("wg9", dev)), &sys).is_empty(), "{dev}");
        }
        // A device the kernel does not list, or a name that is not a plain device name.
        for dev in ["ghost0", "../wg9", "wg9/..", ""] {
            assert!(!is_tunnel(&sys, dev), "{dev}");
        }
        // The catch-all domain on a wrapped line of a long list is still seen.
        let wrapped = format!("{GLOBAL_ALL}Link 7 (wg9)\n Current Scopes: DNS\n DNS Servers: 10.99.0.1\n DNS Domain: corp.example other.example\n             ~.\n Default Route: yes\n");
        assert_eq!(vpn_names(&wrapped, &sys), ["wg9"]);
        // A device that is still listed with its server and "~." but is not used any more, and
        // a status that does not say whether it is used: neither is a VPN taking names.
        assert!(vpn_names(&format!("{GLOBAL_ALL}{VPN_UNUSED}"), &sys).is_empty());
        assert!(vpn_names(&format!("{GLOBAL_ALL}{}", VPN_PLAIN.replace(" Current Scopes: DNS\n", "")), &sys).is_empty());
        assert_eq!(vpn_names(&format!("{GLOBAL_ALL}{}", VPN_PLAIN.replace("Scopes: DNS", "Scopes: LLMNR/IPv4 DNS mDNS/IPv6")), &sys), ["wg9"]);
        assert!(vpn_names(&format!("{GLOBAL_ALL}{}", VPN_PLAIN.replace("Scopes: DNS", "Scopes: mDNS/IPv4")), &sys).is_empty());
        std::fs::remove_dir_all(&sys).unwrap();
    }

    struct NoNm;
    #[async_trait::async_trait]
    impl NmProbe for NoNm {
        async fn applied_dns_over_tls(&self, _: &str) -> Option<i32> { None }
        async fn device_connectivity(&self, _: &str) -> Option<(u32, u32)> { None }
        async fn connectivity(&self) -> Option<NmReading> { None }
        async fn check_uri(&self) -> Option<String> { None }
    }

    #[tokio::test]
    async fn the_status_names_the_vpn_dns_only_when_nothing_else_answers() {
        let vpn: BTreeSet<String> = ["wg9".to_string()].into();
        let none = BTreeSet::new();
        let nm = FakeNmcli::new(&[("wlp2s0", "Cafe", "-1 (default)")]);
        let status = |text: String, normal: bool, vpn_form: bool, links: BTreeSet<String>| {
            let nmcli = nm.path().to_string();
            async move { read_status(&nmcli, &NoNm, &text, normal, vpn_form, true, &links).await.status }
        };
        // The VPN case: no catch-all on the global scope, the VPN's link has it.
        let in_use = format!("{GLOBAL}{WIFI_STRICT}{VPN_PLAIN}");
        assert_eq!(status(in_use.clone(), false, true, vpn.clone()).await, DnsStatus::VpnDns);
        // A VPN whose own server speaks DNS over TLS is still the VPN's DNS, not Quad9.
        assert_eq!(status(in_use.replace("-DNSOverTLS", "+DNSOverTLS"), false, true, vpn.clone()).await, DnsStatus::VpnDns);
        // No VPN: the usual answer.
        assert_eq!(status(format!("{GLOBAL_ALL}{WIFI_STRICT}"), true, false, none.clone()).await, DnsStatus::Encrypted);
        // The VPN is gone but the file was not switched back: not confirmed, so enforce runs.
        assert_eq!(status(format!("{GLOBAL}{WIFI_STRICT}"), false, true, none.clone()).await, DnsStatus::Degraded);
        // The global scope still has the catch-all, so Quad9 is asked too: never "VPN's DNS".
        assert_ne!(status(format!("{GLOBAL_ALL}{WIFI_STRICT}{VPN_PLAIN}"), false, true, vpn.clone()).await, DnsStatus::VpnDns);
        // A network's own plain server beside the VPN's: not confirmed.
        assert_eq!(status(format!("{GLOBAL}{WIFI}{VPN_PLAIN}"), false, true, vpn.clone()).await, DnsStatus::Degraded);
        // A plain link that only looks like the VPN's (not a tunnel, so not in the list).
        assert_eq!(status(format!("{GLOBAL}{}", VPN_PLAIN.replace("wg9", "wlp2s0")), false, true, none).await, DnsStatus::Degraded);
        // The same with a network the user allowed: reported as that exception.
        let nm2 = FakeNmcli::new(&[("wlp2s0", "Cafe", "0 (no)")]);
        let r = read_status(nm2.path(), &NoNm, &format!("{GLOBAL}{WIFI}{VPN_PLAIN}"), false, true, true, &vpn).await;
        assert_eq!(r.status, DnsStatus::ForcedPlaintext);
        assert_eq!(r.excepted, set(&["Cafe"]));
        // The VPN's device is listed but not used: names do not go there.
        assert_ne!(status(format!("{GLOBAL}{WIFI_STRICT}{VPN_UNUSED}"), false, true, vpn.clone()).await, DnsStatus::VpnDns);
        // Never reported as encrypted, and never without the stub resolver.
        assert!(!DnsStatus::VpnDns.is_encrypted());
        assert_eq!(read_status(nm.path(), &NoNm, &in_use, false, true, false, &vpn).await.status, DnsStatus::Degraded);
    }

    /// Stand-ins for resolvectl and systemctl in `dir`: both record their calls; resolvectl
    /// prints `dir/status` for "status".
    fn fake_tools(dir: &Path) -> (String, String, std::path::PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let record = dir.join("calls");
        let mut paths = Vec::new();
        for name in ["resolvectl", "systemctl"] {
            let script = dir.join(name);
            let body = format!("#!/bin/sh\necho \"{name} $*\" >> '{}'\ncase \"$*\" in *status) cat '{}' ;; esac\n",
                record.display(), dir.join("status").display());
            let mut w = std::process::Command::new("sh")
                .args(["-c", "umask 077 && cat > \"$1\"", "sh"]).arg(&script)
                .stdin(std::process::Stdio::piped()).spawn().unwrap();
            std::io::Write::write_all(&mut w.stdin.take().unwrap(), body.as_bytes()).unwrap();
            assert!(w.wait().unwrap().success());
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
            paths.push(script.to_str().unwrap().to_string());
        }
        (paths.remove(0), paths.remove(0), record)
    }

    #[tokio::test]
    async fn a_vpn_with_its_own_dns_switches_the_resolver_file_and_back() {
        let dir = std::env::temp_dir().join(format!("nizhod-vpn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sys = fake_sys("follow");
        let (resolvectl, systemctl, record) = fake_tools(&dir);
        let conf = dir.join("99-nizhod-dot.conf");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)")]);
        let tools = Tools { nmcli: nm.path(), resolvectl: &resolvectl, systemctl: &systemctl, conf: &conf, sys: &sys };
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let e = DnsEnforcer::with_log(&Config::default(), Arc::new(move |_, ev, msg| sink.lock().unwrap().push(format!("{ev}|{msg}"))));
        let calls = || std::fs::read_to_string(&record).unwrap_or_default();
        std::fs::write(&conf, e.conf_content(false)).unwrap();

        // No VPN, a VPN without DNS, and a Wi-Fi network announcing the catch-all domain: nothing happens.
        for text in [format!("{GLOBAL_ALL}{WIFI_STRICT}"),
            format!("{GLOBAL_ALL}Link 7 (wg9)\n Protocols: +DefaultRoute +DNSOverTLS\n"),
            format!("{GLOBAL_ALL}{}", VPN_PLAIN.replace("wg9", "wlp2s0"))] {
            let (names, _) = e.follow_vpn(&tools, text).await;
            assert!(names.is_empty());
        }
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), e.conf_content(false));
        assert_eq!(calls(), "", "no reload, nothing set");

        // The VPN comes up with its own server and the catch-all domain; its link still uses TLS.
        std::fs::write(dir.join("status"), format!("{GLOBAL}{WIFI_STRICT}{VPN_PLAIN}")).unwrap();
        let up = format!("{GLOBAL_ALL}{WIFI_STRICT}{}", VPN_PLAIN.replace("-DNSOverTLS", "+DNSOverTLS"));
        let (names, text) = e.follow_vpn(&tools, up.clone()).await;
        assert_eq!(names.iter().collect::<Vec<_>>(), ["wg9"]);
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), e.conf_content(true));
        assert_eq!(calls(), "systemctl reload-or-restart systemd-resolved\nresolvectl --no-pager status\nresolvectl dnsovertls wg9 no\nresolvectl --no-pager status\n");
        assert!(e.vpn_mode.load(std::sync::atomic::Ordering::SeqCst), "enforce keeps this form");
        assert_eq!(read_status(nm.path(), &NoNm, &text, false, true, true, &names).await.status, DnsStatus::VpnDns);
        let seen = vpn_names_seen(&text, &names, true);
        assert_eq!(seen.get("wg9"), Some(&VpnNames::Taken));
        e.note_vpn(Some(&seen));
        e.note_vpn(Some(&seen));

        // The next check finds it already done: nothing is run again.
        let before = calls();
        let (names, _) = e.follow_vpn(&tools, format!("{GLOBAL}{WIFI_STRICT}{VPN_PLAIN}")).await;
        assert_eq!(names.len(), 1);
        assert_eq!(calls(), before);

        // The VPN is gone: the catch-all domain is back at once.
        std::fs::write(dir.join("status"), format!("{GLOBAL_ALL}{WIFI_STRICT}")).unwrap();
        let (names, text) = e.follow_vpn(&tools, format!("{GLOBAL}{WIFI_STRICT}")).await;
        assert!(names.is_empty());
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), e.conf_content(false));
        assert!(calls().ends_with("systemctl reload-or-restart systemd-resolved\nresolvectl --no-pager status\n"));
        assert!(!e.vpn_mode.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(read_status(nm.path(), &NoNm, &text, true, false, true, &names).await.status, DnsStatus::Encrypted);
        e.note_vpn(Some(&BTreeMap::new()));
        e.note_vpn(None);
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(events[0], "vpn-dns|The VPN on \"wg9\" brings its own DNS server for all names, so names are looked up there and not at dns.quad9.net");
        assert_eq!(events[1], "vpn-dns-ended|The DNS server of the VPN on \"wg9\" is no longer in use");
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&sys).unwrap();
    }

    #[tokio::test]
    async fn a_vpn_that_asks_for_dns_over_tls_keeps_it_and_a_foreign_file_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("nizhod-vpn-tls-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sys = fake_sys("tls");
        let (resolvectl, systemctl, record) = fake_tools(&dir);
        let conf = dir.join("99-nizhod-dot.conf");
        let e = DnsEnforcer::with_log(&Config::default(), Arc::new(|_, _, _| {}));
        let up = format!("{GLOBAL_ALL}{WIFI_STRICT}{}", VPN_PLAIN.replace("-DNSOverTLS", "+DNSOverTLS"));
        std::fs::write(dir.join("status"), &up).unwrap();

        // Someone else's file: not rewritten here, and the VPN's link is not touched.
        std::fs::write(&conf, "[Resolve]\nDNS=192.0.2.1\n").unwrap();
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "2 (yes)")]);
        let tools = Tools { nmcli: nm.path(), resolvectl: &resolvectl, systemctl: &systemctl, conf: &conf, sys: &sys };
        let (names, _) = e.follow_vpn(&tools, up.clone()).await;
        assert!(names.is_empty());
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), "[Resolve]\nDNS=192.0.2.1\n");
        assert!(!record.exists());

        // Our file: switched, but the saved connection asks for TLS, so the link keeps it.
        std::fs::write(&conf, e.conf_content(false)).unwrap();
        let (names, _) = e.follow_vpn(&tools, up.clone()).await;
        assert_eq!(names.len(), 1);
        let calls = std::fs::read_to_string(&record).unwrap();
        assert!(!calls.contains("dnsovertls"), "{calls}");

        // The reload fails: the old file is put back and nothing is claimed.
        std::fs::write(&conf, e.conf_content(false)).unwrap();
        let tools = Tools { systemctl: "/nonexistent/systemctl", ..tools };
        let (names, _) = e.follow_vpn(&tools, up).await;
        assert!(names.is_empty());
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), e.conf_content(false));
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&sys).unwrap();
    }

    /// A folder with stand-in tools, a fake /sys and an enforcer that records its events.
    struct VpnBench { dir: std::path::PathBuf, sys: std::path::PathBuf, resolvectl: String, systemctl: String,
        record: std::path::PathBuf, conf: std::path::PathBuf, e: DnsEnforcer, events: Arc<Mutex<Vec<String>>> }
    impl VpnBench {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("nizhod-vpn-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let sys = fake_sys(tag);
            let (resolvectl, systemctl, record) = fake_tools(&dir);
            let events = Arc::new(Mutex::new(Vec::new()));
            let sink = events.clone();
            let e = DnsEnforcer::with_log_and_probe(&Config::default(),
                Arc::new(move |_, ev, _| sink.lock().unwrap().push(ev.to_string())), Arc::new(NoNm));
            let conf = dir.join("99-nizhod-dot.conf");
            Self { dir, sys, resolvectl, systemctl, record, conf, e, events }
        }
        fn tools<'a>(&'a self, nmcli: &'a str) -> Tools<'a> {
            Tools { nmcli, resolvectl: &self.resolvectl, systemctl: &self.systemctl, conf: &self.conf, sys: &self.sys }
        }
        fn calls(&self) -> String { std::fs::read_to_string(&self.record).unwrap_or_default() }
        fn events(&self) -> Vec<String> { self.events.lock().unwrap().clone() }
    }
    impl Drop for VpnBench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
            let _ = std::fs::remove_dir_all(&self.sys);
        }
    }

    #[tokio::test]
    async fn the_vpn_dns_is_not_logged_as_ended_while_it_is_still_asked() {
        let b = VpnBench::new("log");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)"), ("wlp2s0", "Cafe", "0 (no)")]);
        std::fs::write(&b.conf, b.e.conf_content(true)).unwrap();
        let (r, ours) = b.e.check(&b.tools(nm.path()), true, format!("{GLOBAL}{WIFI_STRICT}{VPN_PLAIN}")).await;
        assert_eq!((r.status, ours), (DnsStatus::VpnDns, true));
        assert_eq!(b.events(), ["vpn-dns"]);
        // The laptop joins a network where unencrypted DNS is allowed. The status says so, and
        // the VPN's server is still asked: nothing ended.
        let (r, _) = b.e.check(&b.tools(nm.path()), true, format!("{GLOBAL}{WIFI}{VPN_PLAIN}")).await;
        assert_eq!(r.status, DnsStatus::ForcedPlaintext);
        assert_eq!(std::fs::read_to_string(&b.conf).unwrap(), b.e.conf_content(true));
        assert_eq!(b.events(), ["vpn-dns"]);
        // The same with a pause for a sign-in page.
        struct Paused;
        #[async_trait::async_trait]
        impl NmProbe for Paused {
            async fn applied_dns_over_tls(&self, _: &str) -> Option<i32> { Some(0) }
            async fn device_connectivity(&self, _: &str) -> Option<(u32, u32)> { None }
            async fn connectivity(&self) -> Option<NmReading> { None }
            async fn check_uri(&self) -> Option<String> { None }
        }
        let nm_default = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)"), ("wlp2s0", "Hotel", "-1 (default)")]);
        let r = read_status(nm_default.path(), &Paused, &format!("{GLOBAL}{WIFI}{VPN_PLAIN}"), false, true, true, &["wg9".to_string()].into()).await;
        assert_eq!(r.status, DnsStatus::PausedForSignIn);
        // And a VPN that starts while on the allowed network is recorded.
        let c = VpnBench::new("log2");
        std::fs::write(&c.conf, c.e.conf_content(false)).unwrap();
        std::fs::write(c.dir.join("status"), format!("{GLOBAL}{WIFI}{VPN_PLAIN}")).unwrap();
        let (r, _) = c.e.check(&c.tools(nm.path()), true, format!("{GLOBAL_ALL}{WIFI}{VPN_PLAIN}")).await;
        assert_eq!(r.status, DnsStatus::ForcedPlaintext);
        assert_eq!(c.events(), ["vpn-dns"]);
        // When the VPN really goes, that is recorded once.
        std::fs::write(c.dir.join("status"), format!("{GLOBAL_ALL}{WIFI}")).unwrap();
        c.e.check(&c.tools(nm.path()), true, format!("{GLOBAL}{WIFI}")).await;
        assert_eq!(c.events(), ["vpn-dns", "vpn-dns-ended"]);
    }

    #[tokio::test]
    async fn dns_over_tls_on_the_vpn_link_is_only_turned_off_on_a_clear_answer() {
        let up = format!("{GLOBAL_ALL}{WIFI_STRICT}{}", VPN_PLAIN.replace("-DNSOverTLS", "+DNSOverTLS"));
        // A saved connection with a ":" in its name that asks for DNS over TLS keeps it.
        let b = VpnBench::new("colon");
        std::fs::write(&b.conf, b.e.conf_content(false)).unwrap();
        std::fs::write(b.dir.join("status"), &up).unwrap();
        let nm = FakeNmcli::new(&[("wg9", "Work: Berlin", "2 (yes)")]);
        let (names, _) = b.e.follow_vpn(&b.tools(nm.path()), up.clone()).await;
        assert_eq!(names.len(), 1);
        assert!(!b.calls().contains("dnsovertls"), "{}", b.calls());
        // NetworkManager cannot be asked: the link is left alone.
        let c = VpnBench::new("nonm");
        std::fs::write(&c.conf, c.e.conf_content(false)).unwrap();
        std::fs::write(c.dir.join("status"), &up).unwrap();
        let (names, _) = c.e.follow_vpn(&c.tools("/nonexistent/nmcli"), up.clone()).await;
        assert_eq!(names.len(), 1);
        assert!(!c.calls().contains("dnsovertls"), "{}", c.calls());
        // A tunnel NetworkManager knows but did not start has no saved connection: turned off.
        assert_eq!(vpn_profile_sets_tls(nm.path(), "wg9").await, Some(true));
        assert_eq!(vpn_profile_sets_tls("/nonexistent/nmcli", "wg9").await, None);
        assert_eq!(vpn_profile_sets_tls("true", "wg9").await, Some(false));
    }

    #[tokio::test]
    async fn another_link_with_the_catch_all_domain_is_never_called_the_vpn_dns() {
        let vpn: BTreeSet<String> = ["wg9".to_string()].into();
        let nm = FakeNmcli::new(&[("wlp2s0", "Cafe", "-1 (default)")]);
        // The Wi-Fi link is strict but claims every name too: its server is asked beside the VPN's.
        let both = format!("{GLOBAL}{WIFI_STRICT} DNS Domain: ~.\n{VPN_PLAIN}");
        assert!(!vpn_dns_in_use(&both, &vpn));
        assert_eq!(read_status(nm.path(), &NoNm, &both, false, true, true, &vpn).await.status, DnsStatus::Degraded);
        // Its own domain only: still the VPN's DNS for everything else.
        let own = format!("{GLOBAL}{WIFI_STRICT} DNS Domain: lan\n{VPN_PLAIN}");
        assert_eq!(read_status(nm.path(), &NoNm, &own, false, true, true, &vpn).await.status, DnsStatus::VpnDns);
    }

    #[tokio::test]
    async fn a_tunnel_that_stops_bringing_dns_for_all_names_gets_dns_over_tls_back() {
        let b = VpnBench::new("undo");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)")]);
        std::fs::write(&b.conf, b.e.conf_content(false)).unwrap();
        std::fs::write(b.dir.join("status"), format!("{GLOBAL}{WIFI_STRICT}{VPN_PLAIN}")).unwrap();
        let up = format!("{GLOBAL_ALL}{WIFI_STRICT}{}", VPN_PLAIN.replace("-DNSOverTLS", "+DNSOverTLS"));
        b.e.follow_vpn(&b.tools(nm.path()), up).await;
        assert!(b.calls().contains("resolvectl dnsovertls wg9 no\n"));
        // The tunnel stays up with only its own domain.
        let split = VPN_PLAIN.replace("~.", "corp.example");
        std::fs::write(b.dir.join("status"), format!("{GLOBAL_ALL}{WIFI_STRICT}{split}")).unwrap();
        let (names, _) = b.e.follow_vpn(&b.tools(nm.path()), format!("{GLOBAL}{WIFI_STRICT}{split}")).await;
        assert!(names.is_empty());
        assert_eq!(std::fs::read_to_string(&b.conf).unwrap(), b.e.conf_content(false));
        assert!(b.calls().contains("resolvectl dnsovertls wg9 yes\n"), "{}", b.calls());
        // Once, and never for a link nizhod did not change.
        let before = b.calls();
        b.e.follow_vpn(&b.tools(nm.path()), format!("{GLOBAL_ALL}{WIFI_STRICT}{split}")).await;
        assert_eq!(b.calls(), before);
    }

    // ---- the running resolver, not only its file ----

    /// A stand-in systemd-resolved that keeps its global domains in a flag file and treats its
    /// file as 259 does (resolved-manager.c manager_dispatch_reload_signal, resolved-conf.c
    /// config_parse_search_domains): on a reload "Domains=~." adds the domain, an empty
    /// "Domains=" clears the list and a missing line changes nothing; a restart reads the file
    /// from nothing. `resolvectl status` prints the Global scope from the flag, then `links`.
    /// The files `reload-keeps` and `restart-keeps` make it ignore that step.
    struct ResolvedBench { dir: std::path::PathBuf, sys: std::path::PathBuf, resolvectl: String, systemctl: String,
        conf: std::path::PathBuf, e: DnsEnforcer, events: Arc<Mutex<Vec<String>>> }
    impl ResolvedBench {
        fn new(tag: &str) -> Self {
            use std::os::unix::fs::PermissionsExt;
            let dir = std::env::temp_dir().join(format!("nizhod-resolved-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let sys = fake_sys(&format!("resolved-{tag}"));
            let conf = dir.join("99-nizhod-dot.conf");
            let d = dir.display();
            let systemctl = format!("#!/bin/sh\necho \"systemctl $*\" >> '{d}/calls'\n\
                all() {{ grep -qx 'Domains=~\\.' '{d}/99-nizhod-dot.conf'; }}\n\
                case \"$1\" in\n\
                reload-or-restart) [ -e '{d}/reload-keeps' ] && exit 0\n\
                  if all; then : > '{d}/global-all'; elif grep -qx 'Domains=' '{d}/99-nizhod-dot.conf'; then rm -f '{d}/global-all'; fi ;;\n\
                restart) [ -e '{d}/restart-keeps' ] && exit 0\n\
                  if all; then : > '{d}/global-all'; else rm -f '{d}/global-all'; fi ;;\n\
                esac\n");
            let resolvectl = format!("#!/bin/sh\necho \"resolvectl $*\" >> '{d}/calls'\n\
                case \"$*\" in *status)\n\
                  printf 'Global\\n Protocols: +DNSOverTLS\\n DNS Servers: 9.9.9.9#dns.quad9.net\\n'\n\
                  [ -e '{d}/global-all' ] && printf ' DNS Domain: ~.\\n'\n\
                  cat '{d}/links' ;;\n\
                esac\nexit 0\n");
            let mut paths = Vec::new();
            for (name, body) in [("resolvectl", resolvectl), ("systemctl", systemctl)] {
                let script = dir.join(name);
                let mut w = std::process::Command::new("sh")
                    .args(["-c", "umask 077 && cat > \"$1\"", "sh"]).arg(&script)
                    .stdin(std::process::Stdio::piped()).spawn().unwrap();
                std::io::Write::write_all(&mut w.stdin.take().unwrap(), body.as_bytes()).unwrap();
                assert!(w.wait().unwrap().success());
                std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
                paths.push(script.to_str().unwrap().to_string());
            }
            let events = Arc::new(Mutex::new(Vec::new()));
            let sink = events.clone();
            let e = DnsEnforcer::with_log_and_probe(&Config::default(),
                Arc::new(move |_, ev, msg| sink.lock().unwrap().push(format!("{ev}|{msg}"))), Arc::new(NoNm));
            // As after a start without a VPN: the usual file, read by the resolver.
            std::fs::write(&conf, e.conf_content(false)).unwrap();
            std::fs::write(dir.join("global-all"), "").unwrap();
            std::fs::write(dir.join("links"), WIFI_STRICT).unwrap();
            Self { dir, sys, resolvectl: paths.remove(0), systemctl: paths.remove(0), conf, e, events }
        }
        fn links(&self, text: &str) { std::fs::write(self.dir.join("links"), text).unwrap(); }
        fn flag(&self, name: &str, on: bool) {
            if on { std::fs::write(self.dir.join(name), "").unwrap(); } else { let _ = std::fs::remove_file(self.dir.join(name)); }
        }
        /// What the running stand-in answers now, without a line in `calls`.
        fn running_all(&self) -> bool { self.dir.join("global-all").exists() }
        /// One check as `update_state` makes it: the status is read, then checked.
        async fn check(&self, nmcli: &str) -> DnsStatus {
            let tools = Tools { nmcli, resolvectl: &self.resolvectl, systemctl: &self.systemctl, conf: &self.conf, sys: &self.sys };
            let out = crate::command::run(&self.resolvectl, &["--no-pager", "status"]).await.unwrap();
            self.e.check(&tools, true, String::from_utf8_lossy(&out.stdout).into_owned()).await.0.status
        }
        fn systemctl_calls(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.join("calls")).unwrap_or_default().lines()
                .filter_map(|l| l.strip_prefix("systemctl ")).map(String::from).collect()
        }
        fn calls(&self) -> String { std::fs::read_to_string(self.dir.join("calls")).unwrap_or_default() }
        fn events(&self) -> Vec<String> {
            self.events.lock().unwrap().iter().map(|e| e.split('|').next().unwrap().to_string()).collect()
        }
        fn messages(&self) -> Vec<String> { self.events.lock().unwrap().clone() }
    }
    impl Drop for ResolvedBench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
            let _ = std::fs::remove_dir_all(&self.sys);
        }
    }

    fn healthy(status: DnsStatus) -> bool {
        crate::state::NizhodState { dns_status: status, ..Default::default() }.control_healthy("dns")
    }

    const RELOAD: &str = "reload-or-restart systemd-resolved";
    const RESTART: &str = "restart systemd-resolved";
    const TUN_PLAIN: &str = "Link 8 (tun0)\n Current Scopes: DNS LLMNR/IPv4\n Protocols: +DefaultRoute -DNSOverTLS\n DNS Servers: 10.8.0.1\n DNS Domain: ~.\n";

    #[tokio::test]
    async fn a_vpn_start_takes_the_catch_all_domain_out_of_the_running_resolver() {
        let b = ResolvedBench::new("up");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)")]);
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert_eq!(b.calls(), "resolvectl --no-pager status\n");

        // The VPN starts. Audit row C4a: the file changed, the running resolver kept "~.",
        // names still went to Quad9, the log said "looked up there" and a drift was recorded.
        b.links(&format!("{WIFI_STRICT}{VPN_PLAIN}"));
        let status = b.check(nm.path()).await;
        assert!(!b.running_all(), "the running resolver still sends every name to its own server");
        assert_eq!(status, DnsStatus::VpnDns);
        assert!(healthy(status), "a VPN start that worked is no drift and no alert");
        assert_eq!(std::fs::read_to_string(&b.conf).unwrap(), b.e.conf_content(true));
        assert_eq!(b.messages(), ["vpn-dns|The VPN on \"wg9\" brings its own DNS server for all names, so names are looked up there and not at dns.quad9.net"]);
        assert_eq!(b.systemctl_calls(), [RELOAD], "one reload, no restart");

        // Later checks leave the resolver alone.
        for _ in 0..3 { assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns); }
        assert_eq!(b.systemctl_calls(), [RELOAD]);
        assert_eq!(b.events(), ["vpn-dns"]);

        // The VPN ends: the domain is back in the running resolver.
        b.links(WIFI_STRICT);
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert!(b.running_all());
        assert_eq!(b.systemctl_calls(), [RELOAD, RELOAD]);
        assert_eq!(b.events(), ["vpn-dns", "vpn-dns-ended"]);
        for _ in 0..3 { assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted); }
        assert_eq!(b.systemctl_calls(), [RELOAD, RELOAD]);
    }

    // ---- a network that is allowed to use its own DNS server ----

    /// Cable, allowed unencrypted DNS: its own server and "~.".
    const OWN: &str = "Link 2 (enp1s0)\n Current Scopes: DNS\n Protocols: +DefaultRoute -DNSOverTLS\n DNS Servers: 10.0.2.53\n DNS Domain: ~.\n";
    /// Another network in use that nobody allowed.
    const OTHER: &str = "Link 3 (wlp2s0)\n Current Scopes: DNS\n Protocols: +DefaultRoute +DNSOverTLS\n DNS Servers: 192.168.1.1\n";

    #[tokio::test]
    async fn an_allowed_network_is_the_only_one_asked() {
        let b = ResolvedBench::new("own");
        let nm = FakeNmcli::new(&[("enp1s0", "Home", "0 (no)"), ("wlp2s0", "Cafe", "-1 (default)")]);
        b.links(OWN);
        // With "~." on the global scope too, both servers were asked and the first answer won.
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        assert!(!b.running_all(), "the usual server is still asked beside the network's own");
        assert_eq!(std::fs::read_to_string(&b.conf).unwrap(), b.e.conf_content(true));
        assert_eq!(b.systemctl_calls(), [RELOAD]);
        assert!(b.events().is_empty(), "this is no VPN: {:?}", b.events());
        assert!(!b.calls().contains("dnsovertls"), "the link keeps what its connection says");
        for _ in 0..3 { assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext); }
        assert_eq!(b.systemctl_calls(), [RELOAD], "nothing is done at every check");
        // A Wi-Fi that drops for a moment changes nothing: the resolver sends nothing there meanwhile.
        b.links(&OWN.replace("Scopes: DNS", "Scopes: none"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        assert_eq!(b.systemctl_calls(), [RELOAD]);
        // On to a network nobody allowed: names go to the usual server again, encrypted.
        b.links(OTHER);
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert!(b.running_all());
        assert_eq!(std::fs::read_to_string(&b.conf).unwrap(), b.e.conf_content(false));
        // The same when the connection just ends.
        b.links(OWN);
        b.check(nm.path()).await;
        assert!(!b.running_all());
        b.links("");
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert!(b.running_all());
        assert_eq!(b.systemctl_calls(), [RELOAD; 4], "one per change, none of them a restart");
    }

    #[tokio::test]
    async fn a_network_becomes_the_only_one_asked_only_where_it_was_allowed() {
        // What the test says about the running resolver after one check.
        async fn both_asked(tag: &str, nm: &FakeNmcli, links: &str) -> bool {
            let b = ResolvedBench::new(tag);
            b.links(links);
            b.check(nm.path()).await;
            assert_eq!(b.systemctl_calls().is_empty(), b.running_all(), "{tag}");
            b.running_all()
        }
        let allowed = FakeNmcli::new(&[("enp1s0", "Home", "0 (no)"), ("wlp2s0", "Cafe", "-1 (default)")]);
        assert!(!both_asked("ok", &allowed, OWN).await, "the bench sees the allowed case");
        // The running link is in the clear and has "~.", but the saved profile is not "no": a pause
        // for a sign-in page, or anything else nobody saved. The pause stays as it was.
        let hotel = FakeNmcli::new(&[("enp1s0", "Hotel", "-1 (default)")]);
        assert!(both_asked("pause", &hotel, OWN).await);
        // A network that announces "~." by itself, with DNS over TLS as everywhere.
        assert!(both_asked("announce", &hotel, &OWN.replace("-DNSOverTLS", "+DNSOverTLS")).await);
        // Allowed, but no "~.": this link is not asked for every name.
        assert!(both_asked("nodomain", &allowed, &OWN.replace(" DNS Domain: ~.\n", "")).await);
        // Allowed without "~." in the saved profile: the domain came from the network, not from the user.
        let bare = FakeNmcli::with_search(&[("enp1s0", "Home", "0 (no)")], "home.lan");
        assert!(both_asked("announced", &bare, OWN).await);
        // Allowed in the profile, but the running link still asks its server over TLS.
        assert!(both_asked("notyet", &allowed, &OWN.replace("-DNSOverTLS", "+DNSOverTLS")).await);
        // A second network in use that was not allowed: that one does not lose the encrypted server.
        assert!(both_asked("second", &allowed, &format!("{OWN}{OTHER}")).await);
        assert!(!both_asked("idle", &allowed, &format!("{OWN}{}", OTHER.replace("Scopes: DNS", "Scopes: none"))).await);
        // Both allowed: both their servers are asked, the usual one is not.
        let two = FakeNmcli::new(&[("enp1s0", "Home", "no"), ("wlp2s0", "Home Wi-Fi", "no")]);
        let wifi = OTHER.replace("+DNSOverTLS", "-DNSOverTLS") + " DNS Domain: ~.\n";
        assert!(!both_asked("two", &two, &format!("{OWN}{wifi}")).await);
        // NetworkManager does not answer: nobody can tell that it was allowed.
        let b = ResolvedBench::new("nonm");
        b.links(OWN);
        b.check("/nonexistent/nmcli").await;
        assert!(b.running_all() && b.systemctl_calls().is_empty());
    }

    /// The allowed cable while its server is not to be asked.
    const OWN_QUIET: &str = "Link 2 (enp1s0)\n Current Scopes: DNS\n Protocols: +DefaultRoute +DNSOverTLS\n DNS Servers: 10.0.2.53\n";
    const OWN_AND_VPN: &[(&str, &str, &str)] = &[("enp1s0", "Home", "0 (no)"), ("wg9", "Work VPN", "-1 (default)")];

    impl ResolvedBench {
        /// What the resolver shows for the links after nmcli changed the running connection.
        fn after(&self, modify: &str, reapply: &str) {
            std::fs::write(self.dir.join("links-modify"), modify).unwrap();
            std::fs::write(self.dir.join("links-reapply"), reapply).unwrap();
        }
        fn nm_calls(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.join("nm-calls")).unwrap_or_default().lines().map(String::from).collect()
        }
        /// A nizhod that starts now and knows nothing.
        fn restart(&mut self) {
            let log = self.events.clone();
            self.e = DnsEnforcer::with_log_and_probe(&Config::default(), Arc::new(move |_, ev, msg| log.lock().unwrap().push(format!("{ev}|{msg}"))), Arc::new(NoNm));
        }
    }

    #[tokio::test]
    async fn a_vpn_with_its_own_dns_is_the_only_one_asked_on_an_allowed_network() {
        let mut b = ResolvedBench::new("ownvpn");
        let nm = FakeNmcli::acting(OWN_AND_VPN, "~.", Some(&b.dir));
        b.links(OWN);
        b.after(&format!("{OWN_QUIET}{VPN_PLAIN}"), OWN);
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        // The VPN starts: the network's own server is not asked beside it.
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        for _ in 0..3 {
            assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        }
        assert_eq!(b.nm_calls(), ["device modify enp1s0 connection.dns-over-tls yes -ipv4.dns-search ~. -ipv6.dns-search ~."]);
        // nizhod starts again in the middle, the VPN ends: the network's own server comes back.
        b.restart();
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        b.links(OWN_QUIET);
        for _ in 0..3 { assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext); }
        assert_eq!(b.nm_calls()[1..], ["device reapply enp1s0"]);
        assert!(!b.running_all(), "Quad9 is not asked beside the server that was allowed");
        assert_eq!(b.systemctl_calls(), [RELOAD], "the same form of the file all the time");
        assert_eq!(b.events(), ["vpn-dns", "vpn-dns", "vpn-dns-ended"]);
        assert!(b.messages().iter().all(|m| !m.contains("asked as well")), "{:?}", b.messages());
        // NetworkManager leaves only the VPN's server.
        b.links(VPN_PLAIN);
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        // The network is no longer allowed, seen by a nizhod that starts then.
        let strict = FakeNmcli::acting(&[("enp1s0", "Home", "-1 (default)")], "~.", Some(&b.dir));
        b.links(OWN_QUIET);
        b.restart();
        assert_eq!(b.check(strict.path()).await, DnsStatus::Encrypted);
        assert!(b.running_all());
        assert_eq!(b.nm_calls().len(), 2, "nothing to take back there");
    }

    thread_local! { static JOURNAL: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) }; }

    /// Keeps what this test's thread would write to the journal. One subscriber for the whole process:
    /// with one for each thread, tracing can leave a line out while other tests run.
    fn keep_journal() {
        struct Here;
        impl std::io::Write for Here {
            fn write(&mut self, line: &[u8]) -> std::io::Result<usize> { JOURNAL.with_borrow_mut(|j| j.extend(line)); Ok(line.len()) }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        let _ = tracing_subscriber::fmt().with_ansi(false).with_writer(|| Here).try_init();
        JOURNAL.with_borrow_mut(|j| j.clear());
    }

    #[tokio::test]
    async fn a_change_by_resolvectl_on_an_allowed_network_is_taken_back() {
        let b = ResolvedBench::new("byhand");
        let nm = FakeNmcli::acting(OWN_AND_VPN, "~.", Some(&b.dir));
        b.links(OWN);
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        keep_journal();
        // resolvectl domain enp1s0 "": NetworkManager's own settings are as before, so it has nothing to
        // tell the resolver until it is asked to.
        b.links(OWN_QUIET);
        b.after(OWN_QUIET, OWN_QUIET);
        std::fs::write(b.dir.join("links-reload"), OWN).unwrap();
        for _ in 0..3 { assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext); }
        assert_eq!(b.nm_calls(), ["device reapply enp1s0", "general reload dns-rc"]);
        let journal = JOURNAL.with_borrow(|j| String::from_utf8_lossy(j).into_owned());
        assert_eq!(journal.matches("the DNS setting in use on enp1s0 was not the saved one").count(), 1, "{journal}");
        assert!(!b.running_all());
    }

    #[tokio::test]
    async fn a_vpn_for_its_own_domain_leaves_an_allowed_network_alone() {
        let b = ResolvedBench::new("splitvpn");
        let nm = FakeNmcli::acting(OWN_AND_VPN, "~.", Some(&b.dir));
        b.links(&format!("{OWN}{}", VPN_PLAIN.replace("~.", "work.example").replace("-DNSOverTLS", "+DNSOverTLS")));
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        assert!(b.nm_calls().is_empty(), "{:?}", b.nm_calls());
    }

    #[tokio::test]
    async fn a_network_still_asked_beside_a_vpn_is_said_and_not_tried_at_every_check() {
        let b = ResolvedBench::new("besidevpn");
        std::fs::write(b.dir.join("nm-fails"), "").unwrap();
        let nm = FakeNmcli::acting(OWN_AND_VPN, "~.", Some(&b.dir));
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        for _ in 0..3 {
            assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext, "never the VPN's DNS alone");
        }
        assert_eq!(b.nm_calls().len(), 1);
        assert!(b.messages()[0].ends_with("usually that of the network you are on, is asked as well."));
    }

    #[tokio::test]
    async fn several_vpns_a_name_with_a_colon_and_a_vpn_that_goes_down_badly() {
        let b = ResolvedBench::new("many");
        let nm = FakeNmcli::new(&[("wg9", "Work: Berlin", "-1 (default)"), ("tun0", "Home", "-1 (default)")]);
        // The first VPN still has DNS over TLS on its link; its saved connection, with a ":"
        // in the name, does not ask for it.
        let wg_strict = VPN_PLAIN.replace("-DNSOverTLS", "+DNSOverTLS");
        b.links(&format!("{WIFI_STRICT}{wg_strict}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert!(b.calls().contains("resolvectl dnsovertls wg9 no\n"), "{}", b.calls());
        // A second VPN beside it: nothing to switch, and each is recorded once.
        b.links(&format!("{WIFI_STRICT}{VPN_PLAIN}{TUN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert_eq!(b.events(), ["vpn-dns", "vpn-dns"]);
        assert!(b.messages()[1].starts_with("vpn-dns|The VPN on \"tun0\" "), "{:?}", b.messages());
        // The first one ends; the other still takes every name.
        b.links(&format!("{WIFI_STRICT}{TUN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert!(!b.running_all());
        assert_eq!(b.events(), ["vpn-dns", "vpn-dns", "vpn-dns-ended"]);
        assert_eq!(b.systemctl_calls(), [RELOAD]);
        // The second goes down badly: its device stays, without DNS servers.
        b.links(&format!("{WIFI_STRICT}Link 8 (tun0)\n Current Scopes: none\n Protocols: +DefaultRoute -DNSOverTLS\n DNS Domain: ~.\n"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert!(b.running_all(), "names go to the usual server again");
        assert_eq!(b.events(), ["vpn-dns", "vpn-dns", "vpn-dns-ended", "vpn-dns-ended"]);
        assert_eq!(b.systemctl_calls(), [RELOAD, RELOAD]);
        // Up again and then gone without a trace.
        b.links(&format!("{WIFI_STRICT}{TUN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        b.links(WIFI_STRICT);
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert!(b.running_all());
        assert_eq!(b.systemctl_calls(), [RELOAD, RELOAD, RELOAD, RELOAD], "one per change, none of them a restart");
    }

    #[tokio::test]
    async fn a_vpn_device_that_stays_without_a_link_ends_the_vpn_setting() {
        let b = ResolvedBench::new("unused");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)")]);
        b.links(&format!("{WIFI_STRICT}{VPN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        // The device stays, down or without a carrier (a TUN device whose program ended): the
        // resolver still lists its server and "~." and sends nothing there.
        b.links(&format!("{WIFI_STRICT}{VPN_UNUSED}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert!(b.running_all(), "names go to the usual server again");
        assert_eq!(std::fs::read_to_string(&b.conf).unwrap(), b.e.conf_content(false));
        assert_eq!(b.events(), ["vpn-dns", "vpn-dns-ended"]);
        assert_eq!(b.systemctl_calls(), [RELOAD, RELOAD]);
        // The link comes back: the VPN setting again.
        b.links(&format!("{WIFI_STRICT}{VPN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert_eq!(b.events(), ["vpn-dns", "vpn-dns-ended", "vpn-dns"]);
    }

    #[tokio::test]
    async fn a_vpn_device_left_behind_unused_does_not_spoil_a_good_status() {
        // nizhod turned DNS over TLS off on the device while it was a VPN; now it is down.
        let left = VPN_UNUSED.replace("+DNSOverTLS", "-DNSOverTLS");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)"), ("tun0", "Home", "-1 (default)")]);
        // A second VPN works beside it: still the VPN's DNS.
        let b = ResolvedBench::new("left");
        b.links(&format!("{WIFI_STRICT}{left}{TUN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert_eq!(b.events(), ["vpn-dns"]);
        // nizhod was restarted and no longer knows that it changed the device: the usual
        // setting is confirmed although the device still shows no DNS over TLS.
        let c = ResolvedBench::new("left2");
        c.links(&format!("{WIFI_STRICT}{left}"));
        assert_eq!(c.check(nm.path()).await, DnsStatus::Encrypted);
        assert!(c.systemctl_calls().is_empty() && c.events().is_empty());
        // Only a VPN device the resolver shows as unused is taken out of the text. One in
        // use, one whose status does not say, and any other kind of device stay in.
        let text = format!("{GLOBAL_ALL}{WIFI_STRICT}{left}Link 9 (enp1s0)\n Current Scopes: none\n DNS Servers: 10.0.0.1\n");
        assert_eq!(without_unused_vpn_devices(&text, &c.sys), text.replace(&left, ""));
        for stays in [left.replace("Scopes: none", "Scopes: DNS"), left.replace(" Current Scopes: none\n", ""), left.replace("wg9", "wlp2s0")] {
            let text = format!("{GLOBAL_ALL}{WIFI_STRICT}{stays}");
            assert_eq!(without_unused_vpn_devices(&text, &c.sys), text);
            assert!(!strict_tls_scopes(&text));
        }
        c.links(&format!("{WIFI}{left}"));
        assert_eq!(c.check(nm.path()).await, DnsStatus::Degraded, "a plain network still counts");
    }

    #[tokio::test]
    async fn a_network_link_shown_as_unused_still_counts() {
        // A Wi-Fi network that drops for a moment (or shows only LLMNR) while nizhod checks is
        // back a second later. Only a VPN device is left out while the resolver does not use it.
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)"), ("wlp2s0", "Cafe", "0 (no)")]);
        for now in ["none", "LLMNR/IPv4 mDNS/IPv6"] {
            let wifi = format!("{WIFI} Current Scopes: {now}\n DNS Domain: ~.\n");
            // Allowed unencrypted DNS: still reported as that, never as encrypted.
            let b = VpnBench::new("drop");
            std::fs::write(&b.conf, b.e.conf_content(false)).unwrap();
            let (r, _) = b.e.check(&b.tools(nm.path()), true, format!("{GLOBAL_ALL}{wifi}")).await;
            assert_eq!(r.status, DnsStatus::ForcedPlaintext, "{now}");
            assert_eq!(r.excepted, set(&["Cafe"]));
            // Beside a VPN: never "the VPN's DNS".
            std::fs::write(&b.conf, b.e.conf_content(true)).unwrap();
            let (r, _) = b.e.check(&b.tools(nm.path()), true, format!("{GLOBAL}{wifi}{VPN_PLAIN}")).await;
            assert_eq!(r.status, DnsStatus::ForcedPlaintext, "{now}");
            // A pause for a sign-in page stays a pause.
            struct Paused;
            #[async_trait::async_trait]
            impl NmProbe for Paused {
                async fn applied_dns_over_tls(&self, _: &str) -> Option<i32> { Some(0) }
                async fn device_connectivity(&self, _: &str) -> Option<(u32, u32)> { None }
                async fn connectivity(&self) -> Option<NmReading> { None }
                async fn check_uri(&self) -> Option<String> { None }
            }
            let hotel = FakeNmcli::new(&[("wlp2s0", "Hotel", "-1 (default)")]);
            let text = format!("{GLOBAL_ALL}{WIFI} Current Scopes: {now}\n");
            assert_eq!(read_status(hotel.path(), &Paused, &text, true, false, true, &BTreeSet::new()).await.status, DnsStatus::PausedForSignIn, "{now}");
            // A plain network nobody allowed is not confirmed, in either file form.
            let b = VpnBench::new("drop2");
            let plain = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)"), ("wlp2s0", "Cafe", "-1 (default)")]);
            std::fs::write(&b.conf, b.e.conf_content(false)).unwrap();
            let (r, _) = b.e.check(&b.tools(plain.path()), true, format!("{GLOBAL_ALL}{WIFI} Current Scopes: {now}\n")).await;
            assert_eq!(r.status, DnsStatus::Degraded, "{now}");
            std::fs::write(&b.conf, b.e.conf_content(true)).unwrap();
            let (r, _) = b.e.check(&b.tools(plain.path()), true, format!("{GLOBAL}{WIFI} Current Scopes: {now}\n{VPN_PLAIN}")).await;
            assert_eq!(r.status, DnsStatus::Degraded, "{now}");
        }
    }

    #[tokio::test]
    async fn a_resolver_left_out_of_step_with_its_file_is_told_once_to_read_it_again() {
        // nizhod stopped after writing the VPN form and before the resolver read it.
        let b = ResolvedBench::new("step");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)")]);
        std::fs::write(&b.conf, b.e.conf_content(true)).unwrap();
        b.links(&format!("{WIFI_STRICT}{VPN_PLAIN}"));
        assert!(b.running_all());
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert!(!b.running_all());
        assert_eq!(b.systemctl_calls(), [RELOAD]);
        assert_eq!(b.events(), ["vpn-dns"]);
        // The other way round: the usual file, a resolver without the domain, no VPN.
        let c = ResolvedBench::new("step2");
        c.flag("global-all", false);
        assert_eq!(c.check(nm.path()).await, DnsStatus::Encrypted);
        assert!(c.running_all());
        assert_eq!(c.systemctl_calls(), [RELOAD]);
        assert!(c.events().is_empty());
    }

    #[tokio::test]
    async fn a_reload_that_keeps_the_domain_is_followed_by_one_restart() {
        let b = ResolvedBench::new("restart");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)")]);
        b.flag("reload-keeps", true);
        b.links(&format!("{WIFI_STRICT}{VPN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert_eq!(b.systemctl_calls(), [RELOAD, RESTART]);
        assert_eq!(b.events(), ["vpn-dns"]);
        for _ in 0..3 { assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns); }
        assert_eq!(b.systemctl_calls(), [RELOAD, RESTART]);
        // The VPN ends within the ten minutes and the reload does nothing again: no second
        // restart, the status is not a good one, and later checks do not try again.
        b.links(WIFI_STRICT);
        let status = b.check(nm.path()).await;
        assert_eq!(status, DnsStatus::Degraded);
        assert!(!healthy(status));
        assert_eq!(b.systemctl_calls(), [RELOAD, RESTART, RELOAD]);
        for _ in 0..3 { b.check(nm.path()).await; }
        assert_eq!(b.systemctl_calls(), [RELOAD, RESTART, RELOAD], "no reload or restart at every check");
        assert_eq!(b.events(), ["vpn-dns", "vpn-dns-ended"]);
        // The gap itself.
        let e = DnsEnforcer::with_log(&Config::default(), Arc::new(|_, _, _| {}));
        let t0 = Instant::now();
        assert!(e.restart_allowed(t0));
        assert!(!e.restart_allowed(t0 + Duration::from_secs(599)));
        assert!(e.restart_allowed(t0 + RESTART_GAP));
        assert!(!e.restart_allowed(t0 + RESTART_GAP + Duration::from_secs(1)));
    }

    #[tokio::test]
    async fn when_the_running_resolver_cannot_be_confirmed_the_log_says_so_and_nothing_loops() {
        let b = ResolvedBench::new("stuck");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)")]);
        b.flag("reload-keeps", true);
        b.flag("restart-keeps", true);
        b.links(&format!("{WIFI_STRICT}{VPN_PLAIN}"));
        let status = b.check(nm.path()).await;
        assert!(b.running_all());
        assert_eq!(status, DnsStatus::Degraded, "never the VPN's DNS while our server is still asked");
        assert!(!healthy(status));
        assert_eq!(b.messages(), ["vpn-dns-unconfirmed|The VPN on \"wg9\" brings its own DNS server for all names, but it could not be confirmed that names are looked up there and not at dns.quad9.net"]);
        assert_eq!(b.systemctl_calls(), [RELOAD, RESTART]);
        for _ in 0..5 { assert_eq!(b.check(nm.path()).await, DnsStatus::Degraded); }
        assert_eq!(b.systemctl_calls(), [RELOAD, RESTART], "tried once, not at every check");
        assert_eq!(b.events(), ["vpn-dns-unconfirmed"]);
        // Someone restarts the resolver by hand and it reads the file: now it is confirmed.
        b.flag("global-all", false);
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert_eq!(b.events(), ["vpn-dns-unconfirmed", "vpn-dns"]);
        assert_eq!(b.systemctl_calls(), [RELOAD, RESTART]);
        b.flag("reload-keeps", false);
        b.links(WIFI_STRICT);
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert_eq!(b.events(), ["vpn-dns-unconfirmed", "vpn-dns", "vpn-dns-ended"]);
    }

    #[test]
    fn the_log_reads_where_names_go_from_the_running_resolver() {
        let vpn: BTreeSet<String> = ["tun0".to_string(), "wg9".to_string()].into();
        let both = format!("{WIFI_STRICT}{VPN_PLAIN}{TUN_PLAIN}");
        assert_eq!(vpn_links_taking_names(&format!("{GLOBAL}{both}"), &vpn), vpn);
        // The global scope still has "~.": our server is asked too, for every VPN.
        assert!(vpn_links_taking_names(&format!("{GLOBAL_ALL}{both}"), &vpn).is_empty());
        // One VPN's link lost its servers or its domain: only the other is named.
        let one: BTreeSet<String> = ["wg9".to_string()].into();
        assert_eq!(vpn_links_taking_names(&format!("{GLOBAL}{VPN_PLAIN}Link 8 (tun0)\n DNS Domain: ~.\n"), &vpn), one);
        // A device that is listed but not used takes no names.
        assert!(vpn_links_taking_names(&format!("{GLOBAL}{VPN_UNUSED}"), &one).is_empty());
        assert_eq!(vpn_names_seen(&format!("{GLOBAL}{VPN_UNUSED}"), &one, true).get("wg9"), Some(&VpnNames::Unconfirmed));
        assert_eq!(vpn_names_seen(&format!("{GLOBAL}{VPN_PLAIN}"), &one, false).get("wg9"), Some(&VpnNames::Unconfirmed));
        assert_eq!(vpn_links_taking_names(&format!("{GLOBAL}{VPN_PLAIN}{}", TUN_PLAIN.replace("~.", "corp.example")), &vpn), one);
        // A link that is not one of the VPN's, and a status without a Global scope.
        assert!(vpn_links_taking_names(&format!("{GLOBAL}{}", VPN_PLAIN.replace("wg9", "wlp2s0")), &vpn).is_empty());
        assert!(vpn_links_taking_names(VPN_PLAIN, &vpn).is_empty());
        assert_eq!(global_catch_all(VPN_PLAIN), None);
        assert_eq!(global_catch_all(""), None);
        assert_eq!(global_catch_all(GLOBAL), Some(false));
        assert_eq!(global_catch_all(GLOBAL_ALL), Some(true));
    }

    #[tokio::test]
    async fn on_a_network_allowed_unencrypted_dns_the_log_says_that_it_is_asked_as_well() {
        let b = ResolvedBench::new("shared");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)"), ("wlp2s0", "Cafe", "0 (no)")]);
        // The allowed network has "~." too: nizhod gives it that domain itself.
        let cafe = format!("{WIFI} DNS Domain: ~.\n");
        b.links(&format!("{cafe}{VPN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext, "never the VPN's DNS alone");
        assert!(!b.running_all());
        assert_eq!(b.messages(), ["vpn-dns|The VPN on \"wg9\" brings its own DNS server for all names, so names are looked up there and not at dns.quad9.net. Another connection's DNS server, usually that of the network you are on, is asked as well."]);
        b.check(nm.path()).await;
        assert_eq!(b.events(), ["vpn-dns"], "once");
        // On to a network without that: a new event, without the addition.
        b.links(&format!("{WIFI_STRICT}{VPN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert_eq!(b.messages()[1], "vpn-dns|The VPN on \"wg9\" brings its own DNS server for all names, so names are looked up there and not at dns.quad9.net");
        // Back on the allowed network, then the VPN ends.
        b.links(&format!("{cafe}{VPN_PLAIN}"));
        b.check(nm.path()).await;
        assert!(b.messages()[2].ends_with("usually that of the network you are on, is asked as well."));
        b.links(&cafe);
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        assert_eq!(b.events(), ["vpn-dns", "vpn-dns", "vpn-dns", "vpn-dns-ended"]);
        // A network link with "~." that is shown as unused right now still counts: it can be
        // back before the next check. A VPN device left behind unused does not.
        let vpn: BTreeSet<String> = ["wg9".to_string()].into();
        let unused = format!("{GLOBAL}{WIFI} Current Scopes: none\n DNS Domain: ~.\n{VPN_PLAIN}");
        assert_eq!(vpn_names_seen(&unused, &vpn, true).get("wg9"), Some(&VpnNames::Shared));
        let c = ResolvedBench::new("shared2");
        c.links(&format!("{WIFI_STRICT}{VPN_PLAIN}{}", TUN_PLAIN.replace("Scopes: DNS LLMNR/IPv4", "Scopes: none")));
        assert_eq!(c.check(nm.path()).await, DnsStatus::VpnDns);
        assert_eq!(c.messages(), ["vpn-dns|The VPN on \"wg9\" brings its own DNS server for all names, so names are looked up there and not at dns.quad9.net"]);
        // Another VPN that is known as one is not "another connection".
        let two: BTreeSet<String> = ["tun0".to_string(), "wg9".to_string()].into();
        assert!(vpn_names_seen(&format!("{GLOBAL}{VPN_PLAIN}{TUN_PLAIN}"), &two, true).values().all(|v| *v == VpnNames::Taken));
    }

    #[tokio::test]
    async fn without_the_local_resolver_in_resolv_conf_nothing_is_said_about_where_names_go() {
        let b = VpnBench::new("nostub");
        let nm = FakeNmcli::new(&[("wg9", "Work VPN", "-1 (default)")]);
        std::fs::write(&b.conf, b.e.conf_content(true)).unwrap();
        let (r, _) = b.e.check(&b.tools(nm.path()), false, format!("{GLOBAL}{WIFI_STRICT}{VPN_PLAIN}")).await;
        assert_eq!(r.status, DnsStatus::Degraded);
        assert_eq!(b.events(), ["vpn-dns-unconfirmed"]);
    }

    #[test]
    fn the_service_may_write_the_files_kept_here() {
        let unit = include_str!("../../nizhod.service");
        let writable: Vec<&str> = unit.lines().filter_map(|l| l.strip_prefix("ReadWritePaths=")).flat_map(str::split_whitespace).collect();
        for file in [RESOLVED_CONF, EXCEPTIONS_ROUTED] {
            let folder = Path::new(file).parent().unwrap().to_str().unwrap();
            assert!(writable.contains(&folder), "{folder} is not in the unit's ReadWritePaths");
        }
    }

    #[test]
    fn a_search_domain_is_only_added_where_networkmanager_takes_one() {
        assert_eq!(catch_all_settings("auto", "auto"), ["+ipv4.dns-search", "+ipv6.dns-search"]);
        for off in ["disabled", "ignore", "link-local", "shared", ""] {
            assert_eq!(catch_all_settings("manual", off), ["+ipv4.dns-search"], "{off}");
            assert_eq!(catch_all_settings(off, "dhcp"), ["+ipv6.dns-search"], "{off}");
        }
    }

    #[tokio::test]
    async fn the_backstop_reapplies_the_paused_interface_and_logs_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nizhod-backstop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let record = dir.join("calls");
        let script = dir.join("nmcli");
        let mut w = std::process::Command::new("sh")
            .args(["-c", "umask 077 && cat > \"$1\"", "sh"]).arg(&script)
            .stdin(std::process::Stdio::piped()).spawn().unwrap();
        std::io::Write::write_all(&mut w.stdin.take().unwrap(),
            format!("#!/bin/sh\necho \"$@\" >> '{}'\n", record.display()).as_bytes()).unwrap();
        assert!(w.wait().unwrap().success());
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();

        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        // Ethernet has full access; the paused Wi-Fi is still at its sign-in page.
        let probe = Arc::new(FakeProbe { applied: vec![], device: Mutex::new(vec![("enp1s0", (4, 4)), ("wlp2s0", (2, 0))]) });
        let device = probe.clone();
        let e = DnsEnforcer::with_log_and_probe(&Config::default(), Arc::new(move |c, ev, m| {
            sink.lock().unwrap().push(format!("{c}|{ev}|{m}"));
        }), probe);
        let paused: BTreeMap<String, String> = [("Cafe".to_string(), "wlp2s0".to_string())].into();
        for _ in 0..3 {
            e.pauses.lock().unwrap().full.clear();
            e.lift_pause_when_online(script.to_str().unwrap(), &paused).await;
        }
        assert!(!record.exists(), "another link being FULL never restores the paused one");
        // Now the paused device itself is FULL on IPv6 only: still counts.
        *device.device.lock().unwrap() = vec![("wlp2s0", (2, 4))];
        e.lift_pause_when_online(script.to_str().unwrap(), &paused).await;
        assert!(!record.exists(), "one FULL check is not enough");
        // The gap between counted checks is 20 s; backdate the first one.
        e.pauses.lock().unwrap().full.get_mut("Cafe").unwrap().1 = Instant::now() - Duration::from_secs(60);
        e.lift_pause_when_online(script.to_str().unwrap(), &paused).await;
        assert_eq!(std::fs::read_to_string(&record).unwrap().trim(), "device reapply wlp2s0");
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1, "{events:?}");
        assert!(events[0].starts_with("dns|paused-restored|") && events[0].contains("\"Cafe\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- a pause ends in any case ----

    /// Names a network can give itself. The name is only shown, everything is looked up by the connection's number.
    const NAMES: [&str; 11] = ["Cafe: Free", "a:b:c:", r"back\slash", r"odd\:mix\\", "two  spaces ", "it's \"open\" $(x) `y`", "\u{b95}\u{bbe}\u{baa}\u{bbf} \u{1f4f6}",
        "uuid", "-e", "*", "--"];

    #[tokio::test]
    async fn a_pause_and_an_exception_are_seen_whatever_the_network_is_called() {
        let paused = FakeProbe { applied: vec![("wlp2s0", 0)], device: Mutex::new(vec![]) };
        let text = format!("{GLOBAL}{WIFI}");
        for name in NAMES {
            let nm = FakeNmcli::new(&[("wlp2s0", name, "-1 (default)")]);
            let r = read_status(nm.path(), &paused, &text, true, false, true, &BTreeSet::new()).await;
            assert_eq!((r.status, r.paused), (DnsStatus::PausedForSignIn, [(name.to_string(), "wlp2s0".to_string())].into()), "{name}");
            let nm = FakeNmcli::new(&[("wlp2s0", name, "0 (no)")]);
            let r = read_status(nm.path(), &NoNm, &text, true, false, true, &BTreeSet::new()).await;
            assert_eq!((r.status, r.excepted), (DnsStatus::ForcedPlaintext, Some([name.to_string()].into())), "{name}");
        }
        // Spaces only: the device's name is shown instead.
        for name in ["   ", "\t"] {
            let nm = FakeNmcli::new(&[("wlp2s0", name, "-1 (default)")]);
            let r = read_status(nm.path(), &paused, &text, true, false, true, &BTreeSet::new()).await;
            assert_eq!((r.status, r.paused), (DnsStatus::PausedForSignIn, [("wlp2s0".to_string(), "wlp2s0".to_string())].into()), "{name:?}");
        }
    }

    /// From what the resolver shows to the end of the pause, on a network with ":" in its name.
    #[tokio::test]
    async fn thirty_minutes_end_the_pause_on_a_network_with_a_colon_in_its_name() {
        let (dir, nmcli, e, events) = at_a_sign_in_page("colon");
        let paused = FakeProbe { applied: vec![("wlp2s0", 0)], device: Mutex::new(vec![]) };
        let nm = FakeNmcli::new(&[("wlp2s0", "Cafe: Free", "-1 (default)")]);
        let r = read_status(nm.path(), &paused, &format!("{GLOBAL}{WIFI}"), true, false, true, &BTreeSet::new()).await;
        let start = Instant::now();
        for at in [start, start + PAUSE_LIMIT] { e.lift_pause_at(nmcli.to_str().unwrap(), &r.paused, at).await; }
        assert!(std::fs::read_to_string(dir.join("calls")).unwrap().ends_with("device reapply wlp2s0\n"));
        assert!(events.lock().unwrap()[0].ends_with("for the connection \"Cafe: Free\""));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An nmcli that writes down its calls, and an enforcer at a sign-in page that never lets the check through.
    fn at_a_sign_in_page(tag: &str) -> (std::path::PathBuf, std::path::PathBuf, DnsEnforcer, Arc<Mutex<Vec<String>>>) {
        let dir = std::env::temp_dir().join(format!("nizhod-pause-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (tool, _, calls) = fake_tools(&dir);
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let probe = Arc::new(FakeProbe { applied: vec![], device: Mutex::new(vec![("wlp2s0", (2, 1))]) });
        let e = DnsEnforcer::with_log_and_probe(&Config::default(), Arc::new(move |_, ev, m| sink.lock().unwrap().push(format!("{ev}|{m}"))), probe);
        assert_eq!(calls, dir.join("calls"));
        (dir, tool.into(), e, events)
    }

    #[tokio::test]
    async fn a_pause_ends_after_thirty_minutes() {
        let (dir, nmcli, e, events) = at_a_sign_in_page("long");
        let nmcli = nmcli.to_str().unwrap();
        let calls = || std::fs::read_to_string(dir.join("calls")).unwrap_or_default().lines().count();
        let paused: BTreeMap<String, String> = [("Cafe".to_string(), "wlp2s0".to_string())].into();
        let start = Instant::now();
        for minute in 0..30 { e.lift_pause_at(nmcli, &paused, start + Duration::from_secs(60 * minute)).await; }
        assert_eq!(calls(), 0);
        e.lift_pause_at(nmcli, &paused, start + PAUSE_LIMIT).await;
        assert!(std::fs::read_to_string(dir.join("calls")).unwrap().ends_with("device reapply wlp2s0\n"));
        assert_eq!(*events.lock().unwrap(), ["paused-restored|The pause for the sign-in page has lasted 30 minutes, so encrypted DNS was turned back on for the connection \"Cafe\""]);
        // A new pause on the same network later has its own thirty minutes.
        e.pauses.lock().unwrap().observe(Some(BTreeSet::new()));
        e.lift_pause_at(nmcli, &paused, start + PAUSE_LIMIT + Duration::from_secs(60)).await;
        assert_eq!(calls(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_pause_that_cannot_be_ended_is_tried_at_every_check_and_said_once() {
        let (dir, nmcli, e, events) = at_a_sign_in_page("stuck");
        let paused: BTreeMap<String, String> = [("Cafe".to_string(), "wlp2s0".to_string())].into();
        let start = Instant::now();
        for minute in [0, 30, 31, 32] { e.lift_pause_at("false", &paused, start + Duration::from_secs(60 * minute)).await; }
        let failed = "paused-restored|The pause for the sign-in page has lasted 30 minutes, but turning encrypted DNS back on for the connection \"Cafe\" failed";
        assert_eq!(*events.lock().unwrap(), [failed]);
        e.lift_pause_at(nmcli.to_str().unwrap(), &paused, start + Duration::from_secs(60 * 33)).await;
        assert!(events.lock().unwrap()[1].contains("so encrypted DNS was turned back on"));
        // The next pause can say it again.
        e.pauses.lock().unwrap().observe(Some(BTreeSet::new()));
        for minute in [40, 70, 71] { e.lift_pause_at("false", &paused, start + Duration::from_secs(60 * minute)).await; }
        assert_eq!(events.lock().unwrap()[2..], [failed]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_vpn_with_its_own_dns_ends_a_pause() {
        let (dir, nmcli, e, events) = at_a_sign_in_page("vpn");
        let paused: BTreeMap<String, String> = [("Hotel".to_string(), "wlp2s0".to_string())].into();
        e.vpn_seen.lock().unwrap().insert("wg9".into(), VpnNames::Shared);
        e.lift_pause_when_online(nmcli.to_str().unwrap(), &paused).await;
        assert!(std::fs::read_to_string(dir.join("calls")).unwrap().ends_with("device reapply wlp2s0\n"));
        assert_eq!(*events.lock().unwrap(), ["paused-restored|A VPN with its own DNS server is on, so encrypted DNS was turned back on for the connection \"Hotel\""]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // ---- domains a network announces ----

    /// A Wi-Fi network whose DHCP answer names domains, on lines that wrap.
    const ANNOUNCES: &str = "Link 3 (wlp2s0)\n Current Scopes: DNS\n Protocols: +DefaultRoute +DNSOverTLS\n DNS Servers: 192.168.1.1\n DNS Domain: mine.example com\n             lan ~co.uk\n Default Route: yes\n";

    fn domain_calls(b: &VpnBench) -> Vec<String> {
        b.calls().lines().filter(|l| l.starts_with("resolvectl domain")).map(String::from).collect()
    }

    /// What `resolvectl status` (systemd 259) prints for a link with this list of domains, each on a line of its own.
    fn printed(link: &str, tls: &str, domains: &[&str]) -> String {
        format!("{link}\n    Current Scopes: DNS\n         Protocols: +DefaultRoute -LLMNR -mDNS {tls}DNSOverTLS\n                    DNSSEC=allow-downgrade/supported\nCurrent DNS Server: 192.168.1.1\n       DNS Servers: 192.168.1.1\n        DNS Domain: {}\n     Default Route: yes\n\n",
            domains.join("\n                    "))
    }
    /// Names a network or a VPN can announce to look like other parts of the status.
    const TRICKS: [&str; 7] = ["Global", "Link", "Link 3 (wlp2s0)", "Protocols: -DNSOverTLS", "DNS Servers:", "DNS Domain: lan", "Current Scopes: none"];

    #[test]
    fn a_domain_called_like_a_part_of_the_status_starts_none() {
        for trick in TRICKS {
            let long = "a.lan";
            let text = format!("Global\n         Protocols: -LLMNR -mDNS +DNSOverTLS\n  resolv.conf mode: stub\nCurrent DNS Server: 9.9.9.9#dns.quad9.net\n       DNS Servers: 9.9.9.9#dns.quad9.net\n        DNS Domain: ~.\n\n{}{}",
                printed("Link 2 (enp1s0)", "+", &[long, trick, "com", "~."]), printed("Link 7 (wg9)", "-", &["b.lan", trick]));
            let s = scopes(&text);
            assert_eq!(s.iter().map(|s| s.name.as_deref()).collect::<Vec<_>>(), [None, Some("enp1s0"), Some("wg9")], "{trick}");
            assert!(s[1].domains.iter().any(|d| d == "com") && s[1].routes_all && s[1].strict && s[1].has_dns && s[1].uses_dns == Some(true), "{trick}");
            assert!(!s[2].routes_all && !s[2].strict && s[2].uses_dns == Some(true), "{trick}");
            assert!(global_routes_all(&text) && !strict_tls_scopes(&text), "{trick}");
            assert!(!global_routes_all(&text.replacen("~.", "", 1)), "a link's is not Global's, {trick}");
        }
        // A section of a kind that is not known is never taken for Global.
        assert_eq!(scopes("Delegate x\n DNS Servers: 10.0.0.1\nLink 9\n DNS Domain: ~.\n").len(), 0);
    }

    /// Without this a network keeps "com": its server is asked for all these names.
    #[tokio::test]
    async fn a_network_cannot_hide_a_public_domain_behind_one_called_global() {
        for trick in TRICKS {
            let b = VpnBench::new("hidden");
            let nm = FakeNmcli::new(&[("wlp2s0", "Cafe", "-1 (default)")]);
            std::fs::write(&b.conf, b.e.conf_content(false)).unwrap();
            std::fs::write(b.dir.join("status"), format!("{GLOBAL_ALL}{WIFI_STRICT}")).unwrap();
            let text = format!("{GLOBAL_ALL}{}", printed("Link 3 (wlp2s0)", "+", &["office.lan", trick, "a.lan", "com"]));
            b.e.check(&b.tools(nm.path()), true, text).await;
            let kept = domain_calls(&b).concat();
            assert!(kept.starts_with("resolvectl domain wlp2s0") && !kept.contains("com"), "{trick}: {kept:?}");
        }
    }

    /// Without this its server is asked for every .com name while the status says that the usual one is.
    #[tokio::test]
    async fn the_public_domains_a_network_announces_are_taken_off() {
        let b = VpnBench::new("announced");
        let nm = FakeNmcli::new(&[("wlp2s0", "Cafe", "-1 (default)")]);
        std::fs::write(&b.conf, b.e.conf_content(false)).unwrap();
        std::fs::write(b.dir.join("status"), format!("{GLOBAL_ALL}{WIFI_STRICT}")).unwrap();
        let text = format!("{GLOBAL_ALL}{ANNOUNCES}");
        let (r, _) = b.e.check(&b.tools(nm.path()), true, text.clone()).await;
        assert_eq!(r.status, DnsStatus::Encrypted);
        assert_eq!(domain_calls(&b), ["resolvectl domain wlp2s0 lan"], "a private name stays with the network");
        // They stay away: nothing more to do. NetworkManager gives no answer: left for the next check.
        b.e.check(&b.tools(nm.path()), true, format!("{GLOBAL_ALL}{WIFI_STRICT} DNS Domain: lan\n")).await;
        b.e.check(&b.tools("/nonexistent/nmcli"), true, text).await;
        assert_eq!(domain_calls(&b).len(), 1);
    }

    /// Also beside a VPN that answers for all names. What the person saved stays, a VPN's own are its own.
    #[tokio::test]
    async fn announced_domains_do_not_go_past_a_vpn() {
        let b = VpnBench::new("announcedvpn");
        let nm = FakeNmcli::with_search(&[("wlp2s0", "Cafe", "0 (no)"), ("wg9", "Work VPN", "-1 (default)")], "mine.example");
        std::fs::write(&b.conf, b.e.conf_content(true)).unwrap();
        let vpn = VPN_PLAIN.replace("~.", "~. office.example");
        std::fs::write(b.dir.join("status"), format!("{GLOBAL}{WIFI_STRICT}{vpn}")).unwrap();
        let (r, _) = b.e.check(&b.tools(nm.path()), true, format!("{GLOBAL}{ANNOUNCES}{vpn}")).await;
        assert_eq!(r.status, DnsStatus::VpnDns);
        assert_eq!(domain_calls(&b), ["resolvectl domain wlp2s0 mine.example lan"]);
    }

    /// Every kind of network loses them, also one that NetworkManager knows by another name than the link's. A
    /// VPN's domains stay: "vpn0" and the two tunnels by their type, "ppp1" because no connection is on it.
    #[tokio::test]
    async fn only_the_domains_of_a_vpn_stay() {
        for (dev, taken) in [("wlp2s0", true), ("usb0", true), ("ppp0", true), ("wwan0", true), ("vpn0", false), ("ipsec0", false), ("gre0", false), ("ppp1", false)] {
            let b = VpnBench::new(&format!("announced{dev}"));
            let nm = FakeNmcli::new(&[(dev, if dev == "ppp1" { "" } else { "Some" }, "-1 (default)")]);
            std::fs::write(&b.conf, b.e.conf_content(false)).unwrap();
            b.e.check(&b.tools(nm.path()), true, format!("{GLOBAL_ALL}{}", ANNOUNCES.replace("wlp2s0", dev))).await;
            assert_eq!(domain_calls(&b), if taken { vec![format!("resolvectl domain {dev} lan")] } else { vec![] }, "{dev}");
        }
    }

    /// Where the network's own server is asked in the clear there is nothing to take off.
    #[tokio::test]
    async fn an_allowed_network_keeps_its_domains() {
        let b = VpnBench::new("announcedown");
        let nm = FakeNmcli::new(&[("wlp2s0", "Home", "0 (no)")]);
        std::fs::write(&b.conf, b.e.conf_content(false)).unwrap();
        b.e.check(&b.tools(nm.path()), true, format!("{GLOBAL_ALL}{}", ANNOUNCES.replace("+DNSOverTLS", "-DNSOverTLS"))).await;
        assert!(domain_calls(&b).is_empty());
    }

    #[test]
    fn only_endings_no_public_name_has_are_private() {
        for d in ["lan", "home", "corp", "ad.corp", "Office.Internal.", "~lan", "home.arpa", "x.home.arpa", "intranet", "private"] { assert!(private_domain(d), "{d}"); }
        for d in ["com", "co.uk", "fritz.box", "box", "arpa", "in-addr.arpa", "lan.com", "xlan", "", "~.", ".", "company.example", "home.arpa.net"] { assert!(!private_domain(d), "{d}"); }
    }

    // ---- is encrypted DNS reachable on this network ----

    fn rd(global: u32, primary: Option<(u32, u32)>, act: &str) -> Option<NmReading> {
        Some(NmReading { global, primary, activation: Some(act.to_string()), checks_on: true })
    }
    const A1: &str = "/org/freedesktop/NetworkManager/ActiveConnection/1";
    const A2: &str = "/org/freedesktop/NetworkManager/ActiveConnection/2";
    fn lim() -> Option<NmReading> { rd(3, Some((3, 3)), A1) }
    fn por() -> Option<NmReading> { rd(2, Some((2, 0)), A1) }
    fn full() -> Option<NmReading> { rd(4, Some((4, 4)), A1) }
    fn none() -> Option<NmReading> { Some(NmReading { global: 1, primary: None, activation: None, checks_on: true }) }
    fn unchecked(act: &str) -> Option<NmReading> {
        Some(NmReading { global: 0, primary: Some((0, 0)), activation: Some(act.to_string()), checks_on: false })
    }
    fn at(minutes: u64) -> Instant {
        static BASE: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        *BASE.get_or_init(Instant::now) + Duration::from_secs(60 * minutes)
    }
    fn class(r: Option<NmReading>) -> Conn { classify_connectivity(r.as_ref()) }

    #[test]
    fn connectivity_readings_become_one_answer() {
        assert_eq!(class(lim()), Conn::Limited);
        assert_eq!(class(por()), Conn::Limited);
        assert_eq!(class(full()), Conn::Full);
        assert_eq!(class(none()), Conn::Down);
        assert_eq!(class(None), Conn::Unknown);
        assert_eq!(class(rd(0, None, A1)), Conn::Unknown, "checks on, nothing known yet");
        // FULL on the primary device over IPv6 alone is internet access.
        assert_eq!(class(rd(3, Some((3, 4)), A1)), Conn::Full);
        assert_eq!(class(rd(3, Some((2, 0)), A1)), Conn::Limited);
        // NetworkManager's own check is off: it never says LIMITED, so a
        // connection counts as one to look at. No connection, nothing to look at.
        assert_eq!(class(unchecked(A1)), Conn::Limited);
        assert_eq!(class(Some(NmReading { global: 0, primary: None, activation: None, checks_on: false })), Conn::Unknown);
        assert_eq!(class(Some(NmReading { global: 1, primary: None, activation: None, checks_on: false })), Conn::Down);
    }

    #[test]
    fn the_tracker_starts_one_check_per_episode() {
        let mut t = ReachTracker::default();
        assert!(t.observe(Conn::Limited, Some(A1), at(0)));
        // The wait is running: a second reconcile does not start another.
        assert!(!t.observe(Conn::Limited, Some(A1), at(0)));
        assert!(t.settled(t.epoch(), Conn::Limited, Some(A1)));
        // Every later reading in the same episode starts nothing, LIMITED or PORTAL.
        for m in 1..100 { assert!(!t.observe(Conn::Limited, Some(A1), at(m))); }
        assert!(!t.settled(t.epoch(), Conn::Limited, Some(A1)), "a second check is never allowed");
        // An unknown reading changes nothing.
        assert!(!t.observe(Conn::Unknown, Some(A1), at(100)));
        assert!(!t.observe(Conn::Limited, Some(A1), at(101)));
    }

    #[test]
    fn full_within_the_wait_cancels_the_check() {
        for end in [Conn::Full, Conn::Down, Conn::Unknown] {
            let mut t = ReachTracker::default();
            assert!(t.observe(Conn::Limited, Some(A1), at(0)));
            assert!(!t.settled(t.epoch(), end, Some(A1)), "{end:?}");
            assert_eq!(t.result(), None);
        }
        // Cancelled: LIMITED again is a new episode and may check at once, since
        // no check ran and the cooldown was not used.
        let mut t = ReachTracker::default();
        assert!(t.observe(Conn::Limited, Some(A1), at(0)));
        assert!(!t.settled(t.epoch(), Conn::Full, Some(A1)));
        assert!(t.observe(Conn::Limited, Some(A1), at(1)));
        assert!(t.settled(t.epoch(), Conn::Limited, Some(A1)));
    }

    #[test]
    fn full_or_none_clears_the_answer_without_a_check() {
        for end in [Conn::Full, Conn::Down] {
            let mut t = ReachTracker::default();
            assert!(t.observe(Conn::Limited, Some(A1), at(0)) && t.settled(t.epoch(), Conn::Limited, Some(A1)));
            let epoch = t.epoch();
            assert!(t.record(epoch, Some(Reach::ServerUnreachable)));
            assert_eq!(t.result(), Some(Reach::ServerUnreachable));
            assert!(!t.observe(end, Some(A1), at(1)));
            assert_eq!(t.result(), None);
            assert!(!t.record(epoch, Some(Reach::Offline)), "a late answer from the old episode is dropped");
            assert_eq!(t.result(), None);
        }
    }

    #[test]
    fn a_pause_ends_the_episode_and_a_late_check_cannot_bring_it_back() {
        let mut t = ReachTracker::default();
        assert!(t.observe(Conn::Limited, Some(A1), at(0)));
        let old = t.epoch();
        // Paused for a sign-in page while the wait is running.
        t.deactivate();
        assert!(!t.settled(old, Conn::Limited, Some(A1)), "the wait belonged to the old episode");
        // The pause is lifted, still LIMITED: a new wait starts, with a new epoch.
        assert!(t.observe(Conn::Limited, Some(A1), at(1)));
        assert_ne!(t.epoch(), old);
        assert!(!t.settled(old, Conn::Limited, Some(A1)), "the old wait cannot settle the new one");
        assert!(t.settled(t.epoch(), Conn::Limited, Some(A1)));
        // The same after the check was allowed: a stale answer is refused.
        let epoch = t.epoch();
        t.deactivate();
        assert!(!t.record(epoch, Some(Reach::ServerUnreachable)));
        assert_eq!(t.result(), None);
        // And an answer is not kept over a pause.
        assert!(t.observe(Conn::Limited, Some(A1), at(20)) && t.settled(t.epoch(), Conn::Limited, Some(A1)));
        assert!(t.record(t.epoch(), Some(Reach::Offline)));
        t.deactivate();
        assert_eq!(t.result(), None);
    }

    #[test]
    fn another_connection_starts_over() {
        let mut t = ReachTracker::default();
        assert!(t.observe(Conn::Limited, Some(A1), at(0)) && t.settled(t.epoch(), Conn::Limited, Some(A1)));
        assert!(t.record(t.epoch(), Some(Reach::ServerUnreachable)));
        // Same moment, another network: the old answer is gone, the cooldown is
        // not carried over, and the new connection gets its own check.
        assert!(t.observe(Conn::Limited, Some(A2), at(1)));
        assert_eq!(t.result(), None);
        assert!(t.settled(t.epoch(), Conn::Limited, Some(A2)));
        // A wait that finishes after the connection changed is dropped.
        let mut t = ReachTracker::default();
        assert!(t.observe(Conn::Limited, Some(A1), at(0)));
        assert!(!t.settled(t.epoch(), Conn::Limited, Some(A2)));
        assert!(t.observe(Conn::Limited, Some(A1), at(1)), "and a new wait may start");
    }

    #[test]
    fn a_new_episode_on_the_same_connection_waits_ten_minutes() {
        let mut t = ReachTracker::default();
        assert!(t.observe(Conn::Limited, Some(A1), at(0)) && t.settled(t.epoch(), Conn::Limited, Some(A1)));
        assert!(!t.observe(Conn::Full, Some(A1), at(5)));
        assert!(!t.observe(Conn::Limited, Some(A1), at(6)), "inside the cooldown");
        assert!(!t.observe(Conn::Limited, Some(A1), at(9)));
        assert!(t.observe(Conn::Limited, Some(A1), at(10)), "ten minutes after the last check");
    }

    #[test]
    fn with_the_connectivity_check_off_each_connection_is_checked_once() {
        let mut t = ReachTracker::default();
        let c = class(unchecked(A1));
        assert!(t.observe(c, Some(A1), at(0)) && t.settled(t.epoch(), c, Some(A1)));
        for m in 1..60 { assert!(!t.observe(c, Some(A1), at(m))); }
        let c = class(unchecked(A2));
        assert!(t.observe(c, Some(A2), at(60)), "a new connection is a new check");
    }

    struct FakeNm { readings: Mutex<std::collections::VecDeque<Option<NmReading>>>, uri: Option<String> }
    impl FakeNm {
        fn new(readings: &[Option<NmReading>], uri: Option<&str>) -> Arc<Self> {
            Arc::new(Self { readings: Mutex::new(readings.iter().cloned().collect()), uri: uri.map(String::from) })
        }
        fn set(&self, r: Option<NmReading>) { *self.readings.lock().unwrap() = [r].into(); }
    }
    #[async_trait::async_trait]
    impl NmProbe for FakeNm {
        async fn applied_dns_over_tls(&self, _: &str) -> Option<i32> { None }
        async fn device_connectivity(&self, _: &str) -> Option<(u32, u32)> { None }
        async fn connectivity(&self) -> Option<NmReading> {
            let mut q = self.readings.lock().unwrap();
            if q.len() > 1 { q.pop_front().unwrap() } else { q.front().cloned().flatten() }
        }
        async fn check_uri(&self) -> Option<String> { self.uri.clone() }
    }

    #[derive(Default)]
    struct CountingReach { lookup_ok: bool, connect_ok: bool, lookups: std::sync::atomic::AtomicUsize,
                           connects: std::sync::atomic::AtomicUsize, hosts: Mutex<Vec<String>>, ips: Mutex<Vec<IpAddr>>,
                           gate: Option<tokio::sync::Semaphore> }
    impl CountingReach {
        fn new(lookup_ok: bool, connect_ok: bool) -> Arc<Self> { Arc::new(Self { lookup_ok, connect_ok, ..Default::default() }) }
        fn gated(lookup_ok: bool, connect_ok: bool) -> Arc<Self> {
            Arc::new(Self { lookup_ok, connect_ok, gate: Some(tokio::sync::Semaphore::new(0)), ..Default::default() })
        }
        fn counts(&self) -> (usize, usize) {
            use std::sync::atomic::Ordering::SeqCst;
            (self.lookups.load(SeqCst), self.connects.load(SeqCst))
        }
    }
    #[async_trait::async_trait]
    impl ReachProbe for CountingReach {
        async fn lookup(&self, host: &str) -> bool {
            self.lookups.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.hosts.lock().unwrap().push(host.to_string());
            if let Some(g) = &self.gate { g.acquire().await.unwrap().forget(); }
            self.lookup_ok
        }
        async fn connect(&self, ip: IpAddr) -> bool {
            self.connects.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.ips.lock().unwrap().push(ip);
            self.connect_ok
        }
    }

    const URI: &str = "http://fedoraproject.org/static/hotspot.txt";

    fn enforcer(nm: &Arc<FakeNm>, reach: &Arc<CountingReach>) -> DnsEnforcer {
        DnsEnforcer::with_probes(&Config::default(), Arc::new(|_, _, _| {}), nm.clone(), reach.clone(), Duration::ZERO)
    }

    async fn poll(e: &DnsEnforcer, state: &SharedState, encrypted: bool, now: Instant) -> Option<Reach> {
        let (found, task) = e.reach_check(state, encrypted, now).await;
        if let Some(t) = task { t.await.unwrap(); }
        found
    }

    fn shared(status: DnsStatus) -> SharedState {
        let s = SharedState::default();
        s.try_write().unwrap().dns_status = status;
        s
    }

    #[tokio::test]
    async fn the_three_outcomes_of_an_episode() {
        // Lookup works: nothing changes, and no connect is tried.
        let (nm, reach) = (FakeNm::new(&[lim()], Some(URI)), CountingReach::new(true, false));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        assert_eq!(poll(&e, &st, true, at(0)).await, None);
        assert_eq!(reach.counts(), (1, 0));
        assert_eq!(st.read().await.dns_status, DnsStatus::Encrypted);
        assert_eq!(reach.hosts.lock().unwrap()[0], "fedoraproject.org", "the host comes from NetworkManager's URI");

        // Lookup fails, the server accepts a connection: the server is blocked.
        let (nm, reach) = (FakeNm::new(&[lim()], Some(URI)), CountingReach::new(false, true));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        poll(&e, &st, true, at(0)).await;
        assert_eq!(reach.counts(), (1, 1));
        assert_eq!(reach.ips.lock().unwrap()[0], "9.9.9.9".parse::<IpAddr>().unwrap());
        assert_eq!(st.read().await.dns_status, DnsStatus::ServerUnreachable);
        // The next reconcile reports the same answer without checking again.
        assert_eq!(poll(&e, &st, true, at(1)).await, Some(Reach::ServerUnreachable));
        assert_eq!(reach.counts(), (1, 1));

        // Lookup fails and so does the connect: Offline.
        let (nm, reach) = (FakeNm::new(&[por()], Some(URI)), CountingReach::new(false, false));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        poll(&e, &st, true, at(0)).await;
        assert_eq!(reach.counts(), (1, 1));
        assert_eq!(st.read().await.dns_status, DnsStatus::Offline);
    }

    #[tokio::test]
    async fn a_check_that_finishes_after_a_pause_is_dropped() {
        let (nm, reach) = (FakeNm::new(&[lim()], Some(URI)), CountingReach::gated(false, true));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        let (_, task) = e.reach_check(&st, true, at(0)).await;
        // Let the check reach its lookup, then pause DNS for a sign-in page.
        while reach.counts().0 == 0 { tokio::task::yield_now().await; }
        let (_, none) = e.reach_check(&st, false, at(0)).await;
        assert!(none.is_none());
        reach.gate.as_ref().unwrap().add_permits(1);
        task.unwrap().await.unwrap();
        // The status the pause left is untouched, and nothing is kept.
        assert_eq!(st.read().await.dns_status, DnsStatus::Encrypted);
        assert_eq!(e.reach.lock().unwrap().result(), None);
        // The pause ends while still LIMITED: no stale answer, and no new query
        // inside the cooldown.
        assert_eq!(poll(&e, &st, true, at(1)).await, None);
        assert_eq!(reach.counts().0, 1);
        assert_eq!(st.read().await.dns_status, DnsStatus::Encrypted);
        // After the cooldown a fresh check runs and answers.
        reach.gate.as_ref().unwrap().add_permits(1);
        poll(&e, &st, true, at(10)).await;
        assert_eq!(reach.counts().0, 2);
        assert_eq!(st.read().await.dns_status, DnsStatus::ServerUnreachable);
    }

    #[tokio::test]
    async fn two_reconciles_at_once_start_one_wait() {
        let (nm, reach) = (FakeNm::new(&[lim()], Some(URI)), CountingReach::new(false, false));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        let (_, first) = e.reach_check(&st, true, at(0)).await;
        let (_, second) = e.reach_check(&st, true, at(0)).await;
        assert!(first.is_some() && second.is_none());
        first.unwrap().await.unwrap();
        assert_eq!(reach.counts(), (1, 1));
    }

    #[tokio::test]
    async fn full_arriving_during_the_wait_means_no_query_at_all() {
        let (nm, reach) = (FakeNm::new(&[lim(), full()], Some(URI)), CountingReach::new(false, false));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        poll(&e, &st, true, at(0)).await;
        assert_eq!(reach.counts(), (0, 0));
    }

    #[tokio::test]
    async fn paused_forced_and_down_networks_are_never_probed() {
        for (readings, encrypted) in [(lim(), false), (por(), false), (none(), true), (full(), true)] {
            let (nm, reach) = (FakeNm::new(std::slice::from_ref(&readings), Some(URI)), CountingReach::new(false, false));
            let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
            for m in 0..3 { poll(&e, &st, encrypted, at(m)).await; }
            assert_eq!(reach.counts(), (0, 0), "{readings:?} encrypted={encrypted}");
        }
        // A reading that could not be taken changes nothing.
        let (nm, reach) = (FakeNm::new(&[None], Some(URI)), CountingReach::new(false, false));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        poll(&e, &st, true, at(0)).await;
        assert_eq!(reach.counts(), (0, 0));
    }

    #[tokio::test]
    async fn no_check_address_or_unusable_server_means_no_query_and_no_answer() {
        for uri in [None, Some(""), Some("http://203.0.113.9/hotspot"), Some("http://[::1]/x")] {
            let (nm, reach) = (FakeNm::new(&[lim()], uri), CountingReach::new(false, false));
            let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
            assert_eq!(poll(&e, &st, true, at(0)).await, None);
            assert_eq!(poll(&e, &st, true, at(1)).await, None);
            assert_eq!(reach.counts(), (0, 0), "{uri:?}");
        }
        // A server that is a name, not an address: a connect would need DNS.
        let (nm, reach) = (FakeNm::new(&[lim()], Some(URI)), CountingReach::new(false, true));
        let mut cfg = Config::default();
        cfg.dns.server = "dns.example".into();
        let e = DnsEnforcer::with_probes(&cfg, Arc::new(|_, _, _| {}), nm, reach.clone(), Duration::ZERO);
        let st = shared(DnsStatus::Encrypted);
        assert_eq!(poll(&e, &st, true, at(0)).await, None);
        assert_eq!(reach.counts(), (1, 0));
    }

    #[tokio::test]
    async fn the_connectivity_check_being_off_still_gives_one_check_per_connection() {
        let (nm, reach) = (FakeNm::new(&[unchecked(A1)], Some(URI)), CountingReach::new(false, true));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        for m in 0..30 { poll(&e, &st, true, at(m)).await; }
        assert_eq!(reach.counts(), (1, 1));
        assert_eq!(st.read().await.dns_status, DnsStatus::ServerUnreachable);
        nm.set(unchecked(A2));
        poll(&e, &st, true, at(30)).await;
        assert_eq!(reach.counts(), (2, 2), "another connection, another check");
    }

    #[tokio::test]
    async fn a_connection_that_stays_limited_costs_one_dns_query_per_hour() {
        let (nm, reach) = (FakeNm::new(&[lim()], Some(URI)), CountingReach::new(false, true));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        for m in 0..60 {
            nm.set(if m % 2 == 0 { lim() } else { por() });
            let found = poll(&e, &st, true, at(m)).await;
            if m > 0 { assert_eq!(found, Some(Reach::ServerUnreachable), "minute {m}"); }
            poll(&e, &st, true, at(m)).await; // a second update_state in the same reconcile
        }
        assert_eq!(reach.counts(), (1, 1));
    }

    #[tokio::test]
    async fn a_network_flipping_every_five_minutes_stays_inside_the_hourly_cap() {
        let (nm, reach) = (FakeNm::new(&[lim()], Some(URI)), CountingReach::new(false, true));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        for m in 0..60 {
            nm.set(if (m / 5) % 2 == 0 { lim() } else { full() });
            poll(&e, &st, true, at(m)).await;
        }
        let (lookups, connects) = reach.counts();
        assert!(lookups <= 6 && connects <= 6, "{lookups} lookups, {connects} connects");
        assert_eq!(lookups, 6, "one every ten minutes");
        // The same network flipping every minute is held to the same cap.
        let (nm, reach) = (FakeNm::new(&[lim()], Some(URI)), CountingReach::new(false, true));
        let (e, st) = (enforcer(&nm, &reach), shared(DnsStatus::Encrypted));
        for m in 0..60 {
            nm.set(if m % 2 == 0 { lim() } else { full() });
            poll(&e, &st, true, at(m)).await;
        }
        assert!(reach.counts().0 <= 6, "{:?}", reach.counts());
    }

    #[test]
    fn the_check_host_is_read_from_the_uri_and_only_a_plain_name_is_used() {
        assert_eq!(check_host(URI).as_deref(), Some("fedoraproject.org"));
        assert_eq!(check_host("https://Example.COM:8443/a?b#c").as_deref(), Some("example.com"));
        assert_eq!(check_host("http://user@host.example/x").as_deref(), Some("host.example"));
        for bad in ["", "fedoraproject.org", "http:///x", "http://203.0.113.9/x", "http://[2001:db8::1]/x",
                    "http://-oops.example/", "http://a b.example/", "http://.example/", "http://exa_mple.org/"] {
            assert_eq!(check_host(bad), None, "{bad}");
        }
    }

    /// Without the "~." routing domain the resolver also asks the network's own server, for every name.
    #[test]
    fn every_name_goes_to_the_encrypted_server_and_not_to_the_networks_own() {
        let text = DnsEnforcer::new(&Config::default()).conf_content(false);
        for line in ["DNS=9.9.9.9#dns.quad9.net", "DNSOverTLS=yes", "Domains=~.", "FallbackDNS="] {
            assert_eq!(text.lines().filter(|l| *l == line).count(), 1, "{line} in:\n{text}");
        }
    }
}
