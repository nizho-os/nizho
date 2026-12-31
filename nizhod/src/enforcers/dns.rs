use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::net::IpAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use nizho_shell_common::{dns_pause::since_boot, DnsStatus};
use crate::config::Config;
use crate::error::NizhodError;
use crate::record::{Back, Entry, Is};
use crate::state::SharedState;
use super::{endings, AsyncEnforcer};

pub(super) const RESOLVED_CONF: &str = "/etc/systemd/resolved.conf.d/99-nizhod-dot.conf";
/// Left once saved exceptions have the catch-all domain. In /etc, so going back to an older
/// version and updating again does the step again; beside the file above, because the service
/// may write only a few folders. resolved reads only *.conf there.
const EXCEPTIONS_ROUTED: &str = "/etc/systemd/resolved.conf.d/.nizhod-exceptions-routed";

/// `resync` restarts the resolver at most this often. A restart drops its cache and lookups
/// fail for a moment, so a resolver that keeps disagreeing with its file is not restarted
/// again and again.
const RESTART_GAP: Duration = Duration::from_secs(600);

/// A network whose announced domains come back a third time within this time is told off in
/// NetworkManager as well (`drop_announced`).
const ANNOUNCED_AGAIN: Duration = Duration::from_secs(60);

type EventLog = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

/// Nizho's server and its IPv6 address, the same service under the same name (docs.quad9.net/services).
const USUAL: (&str, &str, &str) = ("9.9.9.9", "dns.quad9.net", "2620:fe::fe");

pub struct DnsEnforcer {
    server: String,
    tls_name: String,
    /// The way to the internet is IPv6 only, so the resolver file has the IPv6 address too (`follow_ipv6`).
    only_ipv6: std::sync::atomic::AtomicBool,
    /// How long IPv4 may take to come after IPv6 before a network counts as IPv6 only.
    ipv4_wait: Duration,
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
    /// What was found about DNS over TLS at the server of a VPN for its own names (`follow_own_names`), by device.
    own_tls: Mutex<BTreeMap<String, OwnTls>>,
    /// What the event log says about each of these VPNs, by device.
    own_seen: Mutex<BTreeMap<String, (bool, String)>>,
    /// Networks this run set to ask only the server typed into them (`use_chosen_servers`), by
    /// device: the connection's UUID and what was set.
    typed_set: Mutex<BTreeMap<String, (String, Typed)>>,
    /// What was tried on a device without effect, and when: not repeated within `RESTART_GAP`.
    typed_tried: Mutex<BTreeMap<String, (Vec<String>, Instant)>>,
    /// The status the last check ended with.
    last_status: Mutex<Option<DnsStatus>>,
    /// When a network's announced domains were taken off its link (`drop_announced`), by device.
    dropped: Mutex<BTreeMap<String, Vec<Instant>>>,
    own_test: Arc<Mutex<OwnServerTest>>,
    /// What an earlier check of this run saw in use on a network the person made a choice for, by device: what
    /// it should be, and the state of NetworkManager's running connection then (`applied_version`).
    seen: Mutex<BTreeMap<String, (String, u64)>>,
    /// An earlier check of this run saw one of our two resolver files in place.
    file_seen: std::sync::atomic::AtomicBool,
    back: Back,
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
    // Times here are on the clock of `since_boot`: sleep counts, and nizhod may start again meanwhile.
    full: BTreeMap<String, (u8, Duration)>,
    /// Since when each connection has been paused.
    since: BTreeMap<String, Duration>,
    /// Where the above is kept, so that a nizhod that starts again goes on counting. None: only in memory.
    file: Option<std::path::PathBuf>,
    recalled: bool,
    /// Where turning encrypted DNS back on failed: tried again at every check, and said once.
    failed: BTreeSet<String>,
}

/// A pause ends after this time at the latest. Without it a network that never lets the check for the
/// internet through would keep encrypted DNS off for as long as the computer is connected, also after the
/// sign-in. The words on the screen say 30 minutes (`Row::Paused`, `portal_offer`).
const PAUSE_LIMIT: Duration = Duration::from_secs(30 * 60);
/// The longest time between two checks (config.rs). A pause that would pass its limit before the next one ends now.
const NEXT_CHECK: Duration = Duration::from_secs(60);
/// Gone after a restart of the computer, like the pauses in it.
const PAUSES: &str = "/run/nizhod/pauses.toml";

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
        events
    }

    /// Forgets the counts of connections that are no longer paused, and notes the start of new pauses.
    fn keep(&mut self, paused: &BTreeMap<String, String>, at: Duration) {
        self.recall(at);
        let before = self.since.clone();
        self.full.retain(|name, _| paused.contains_key(name));
        self.since.retain(|name, _| paused.contains_key(name));
        self.failed.retain(|name| paused.contains_key(name));
        for name in paused.keys() { self.since.entry(name.clone()).or_insert(at); }
        if self.since != before { self.note(); }
    }

    /// Reads, once, when the pauses began that an earlier run of nizhod saw.
    fn recall(&mut self, at: Duration) {
        if std::mem::replace(&mut self.recalled, true) { return; }
        let Some(text) = self.file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) else { return };
        let Ok(began) = toml::from_str::<BTreeMap<String, u64>>(&text) else { return };
        self.since.extend(began.into_iter().map(|(name, then)| (name, Some(Duration::from_secs(then)).filter(|t| *t <= at).unwrap_or(at))));
    }

    fn note(&self) {
        let Some(file) = &self.file else { return };
        let began: BTreeMap<&String, u64> = self.since.iter().map(|(name, t)| (name, t.as_secs())).collect();
        let written = toml::to_string(&began).map_err(std::io::Error::other).and_then(|text| super::write_whole(file, &text));
        if let Err(e) = written { tracing::warn!("the start of a pause could not be kept: {e}"); }
    }

    fn too_long(&self, conn: &str, at: Duration) -> bool {
        self.since.get(conn).is_some_and(|t| at.saturating_sub(*t) + NEXT_CHECK >= PAUSE_LIMIT)
    }

    /// Feed one reading for a paused connection's device: `full` is whether it
    /// has full access. True when that has held on two checks in a row.
    fn note_full(&mut self, conn: &str, full: bool, at: Duration) -> bool {
        if !full {
            self.full.remove(conn);
            return false;
        }
        let entry = self.full.entry(conn.to_string()).or_insert((0, at));
        // The first check counts at once; a later one counts only after the gap.
        if entry.0 > 0 && at.saturating_sub(entry.1) < FULL_CHECK_GAP {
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
pub(super) struct NmReading {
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
    /// One lookup of `OWN_TEST_NAME`, no cache. True when a server answered, also with "there is
    /// no such name".
    async fn answers(&self) -> bool;
    /// Whether one of these DNS servers takes connections for DNS over TLS (port 853). Nothing is sent.
    async fn tls_port(&self, servers: &[IpAddr]) -> bool;
    /// Whether the DNS server of this link, which is asked over TLS only, answers. It is asked for the VPN's own domain.
    async fn answers_over_tls(&self, dev: &str, domain: &str) -> bool;
}

struct SystemReach;

/// Whether one of these takes a connection. All are tried at once, within one limit: a VPN can name any number that never answer.
async fn any_connects(addresses: Vec<std::net::SocketAddr>, limit: Duration) -> bool {
    use futures_util::StreamExt;
    let mut tries: futures_util::stream::FuturesUnordered<_> = addresses.into_iter().map(tokio::net::TcpStream::connect).collect();
    let one = async { while let Some(r) = tries.next().await { if r.is_ok() { return true; } } false };
    tokio::time::timeout(limit, one).await.unwrap_or(false)
}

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

    // Runs at every check, so it writes no line of its own to the journal.
    async fn answers(&self) -> bool {
        let args = ["query", "--cache=no", "--synthesize=no", "--legend=no", "-t", "A", OWN_TEST_NAME];
        crate::command::run_any_exit("resolvectl", &args, OWN_TEST_LIMIT).await
            .is_ok_and(|out| out.status.success() || no_such_name(&String::from_utf8_lossy(&out.stderr)))
    }

    async fn tls_port(&self, servers: &[IpAddr]) -> bool {
        any_connects(servers.iter().map(|ip| (*ip, 853).into()).collect(), Duration::from_secs(2)).await
    }

    async fn answers_over_tls(&self, dev: &str, domain: &str) -> bool {
        let link = format!("--interface={dev}");
        let args = ["query", &link, "--cache=no", "--synthesize=no", "--legend=no", "-t", "SOA", "--", domain];
        crate::command::run_any_exit("resolvectl", &args, Duration::from_secs(3)).await.is_ok_and(|out| {
            let error = String::from_utf8_lossy(&out.stderr);
            // SERVFAIL and the like are an answer too: it came over TLS.
            out.status.success() || no_such_name(&error) || error.contains("returned error")
        })
    }
}

/// Whether resolvectl's error text says that the server answered, only without an address.
fn no_such_name(error: &str) -> bool {
    error.contains("' not found") || error.contains("does not have any RR of the requested type")
}

/// What is looked up to see whether a network's own DNS server answers. A name set aside for
/// examples (RFC 2606), always the same and never one the person looked up.
const OWN_TEST_NAME: &str = "example.org";
/// Long enough for the resolver to repeat a question that was lost once.
const OWN_TEST_LIMIT: Duration = Duration::from_secs(8);
/// The full check runs every 10 to 60 seconds, but a network that comes up asks for more. Not
/// more test lookups than this.
const OWN_TEST_GAP: Duration = Duration::from_secs(9);

/// Whether the network's own DNS server answers, while it is the only one asked. There is no
/// second server that would hide its silence, so somebody has to say it.
#[derive(Default)]
struct OwnServerTest {
    /// The servers being tested, as in the entries' "own". None while others are asked too.
    servers: Option<String>,
    /// Counts the changes of `servers`: an answer from before a change is not used.
    epoch: u64,
    running: bool,
    last: Option<Instant>,
    answered: Option<bool>,
    failures: u32,
}

impl OwnServerTest {
    /// True when a test lookup is to be started now.
    fn observe(&mut self, servers: Option<String>, now: Instant) -> bool {
        if servers != self.servers {
            (self.servers, self.answered, self.failures) = (servers, None, 0);
            self.epoch += 1;
        }
        let due = self.last.is_none_or(|t| now.saturating_duration_since(t) >= OWN_TEST_GAP);
        if self.servers.is_none() || self.running || !due { return false; }
        (self.running, self.last) = (true, Some(now));
        true
    }

    fn record(&mut self, epoch: u64, answered: bool) {
        self.running = false;
        if epoch != self.epoch { return; }
        self.failures = if answered { 0 } else { self.failures + 1 };
        // A network that has just come up may not carry anything yet. So a server that has not
        // answered once is reported after the second failure, any other after the first.
        if answered || self.answered.is_some() || self.failures > 1 { self.answered = Some(answered); }
    }

    /// Writes the result into the entries it is about.
    fn mark(&self, entries: &mut [Entry]) {
        for e in entries.iter_mut().filter(|e| e.id == "dns") {
            let about = self.servers.is_some() && only_own_servers(std::slice::from_ref(e)) == self.servers;
            let test = match self.answered.filter(|_| about) { Some(true) => "answered", Some(false) => "failed", None => "" };
            e.more.insert("test", test.into());
        }
    }
}

/// The networks' own servers, when no other server is asked.
fn only_own_servers(entries: &[Entry]) -> Option<String> {
    let more = &entries.first()?.more;
    let is = |key: &str, value: &str| more.get(key).is_some_and(|v| v == value);
    (is("usual", "no") && is("other", "no")).then(|| more["own"].clone()).filter(|own| !own.is_empty())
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
pub(super) trait NmProbe: Send + Sync {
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
    /// For each of these devices the number NetworkManager gives its running connection. It is another one after
    /// every change NetworkManager makes to it, whoever asked for it, and after each connecting. So a value that
    /// changes while the number stays was changed past NetworkManager, which takes an administrator.
    async fn applied_versions(&self, ifaces: &[&str]) -> BTreeMap<String, u64> { let _ = ifaces; BTreeMap::new() }
}

pub(super) struct DbusProbe;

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

    async fn applied_versions(&self, ifaces: &[&str]) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        if ifaces.is_empty() { return out; }
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            let conn = zbus::Connection::system().await.ok()?;
            let mgr = zbus::Proxy::new(&conn, NM_DEST, "/org/freedesktop/NetworkManager", NM_DEST).await.ok()?;
            for iface in ifaces {
                let Ok(path) = mgr.call::<_, _, zbus::zvariant::OwnedObjectPath>("GetDeviceByIpIface", &(iface,)).await else { continue };
                let Ok(dev) = zbus::Proxy::new(&conn, NM_DEST, path.as_str(), "org.freedesktop.NetworkManager.Device").await else { continue };
                type Applied = (std::collections::HashMap<String, std::collections::HashMap<String, zbus::zvariant::OwnedValue>>, u64);
                if let Ok((_, version)) = dev.call::<_, _, Applied>("GetAppliedConnection", &(0u32,)).await { out.insert(iface.to_string(), version); }
            }
            Some(())
        }).await;
        out
    }
}

/// A connection name as written to the event log. The name is chosen outside
/// nizhod, so control characters are replaced, marks that turn the words after them
/// around are left out, and the length is bounded.
pub(super) fn shown(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
    let name = nizho_shell_common::plain_text(&name);
    let mut out: String = name.chars().take(64).collect();
    if name.chars().count() > 64 { out.push_str("..."); }
    out
}

impl DnsEnforcer {
    pub fn new(cfg: &Config) -> Self {
        let new = Self::with_log(cfg, Arc::new(crate::log::log_event));
        new.pauses.lock().unwrap_or_else(|p| p.into_inner()).file = Some(PAUSES.into());
        new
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
            only_ipv6: std::sync::atomic::AtomicBool::new(false),
            ipv4_wait: Duration::from_secs(3),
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
            own_tls: Mutex::default(),
            own_seen: Mutex::default(),
            typed_set: Mutex::new(BTreeMap::new()),
            typed_tried: Mutex::new(BTreeMap::new()),
            last_status: Mutex::new(None),
            dropped: Mutex::default(),
            own_test: Arc::default(),
            seen: Mutex::default(),
            file_seen: std::sync::atomic::AtomicBool::new(false),
            back: Back::new(),
        }
    }

    /// While a network's own DNS server is the only one asked: starts one test lookup in the
    /// background, because a server that is gone can take longer than a check may. The answer
    /// goes into the state when it arrives.
    fn test_own_server(&self, state: &SharedState, entries: &[Entry], now: Instant) -> Option<tokio::task::JoinHandle<()>> {
        let (tracker, prober, state) = (self.own_test.clone(), self.prober.clone(), state.clone());
        let mut t = tracker.lock().unwrap_or_else(|p| p.into_inner());
        if !t.observe(only_own_servers(entries), now) { return None; }
        let epoch = t.epoch;
        drop(t);
        Some(tokio::spawn(async move {
            let answered = prober.answers().await;
            // The state first, then the tracker, as in `reach_check`.
            let mut st = state.write().await;
            let mut t = tracker.lock().unwrap_or_else(|p| p.into_inner());
            t.record(epoch, answered);
            t.mark(&mut st.settings);
        }))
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
            self.address(), self.settle, state.clone(),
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
    /// After `PAUSE_LIMIT` this happens without that report: the network decides whether it comes.
    async fn lift_pause_when_online(&self, nmcli: &str, paused: &BTreeMap<String, String>) {
        self.lift_pause_at(nmcli, paused, since_boot()).await;
    }

    async fn lift_pause_at(&self, nmcli: &str, paused: &BTreeMap<String, String>, at: Duration) {
        self.pauses.lock().unwrap_or_else(|p| p.into_inner()).keep(paused, at);
        for (conn, dev) in paused {
            let full = self.probe.device_connectivity(dev).await
                .is_some_and(|(ip4, ip6)| ip4 == NM_CONNECTIVITY_FULL || ip6 == NM_CONNECTIVITY_FULL);
            let (online, over) = {
                let mut t = self.pauses.lock().unwrap_or_else(|p| p.into_inner());
                (t.note_full(conn, full, at), t.too_long(conn, at))
            };
            if !online && !over { continue; }
            let why = if online { "The network reports full internet access" } else { "The pause for the sign-in page has lasted 30 minutes" };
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

    /// Told after the resolver file was written again. `before` is what it said, None without one. Another
    /// one of our forms is Nizho's own doing, and so is a file that was not seen right before: an
    /// update can bring a new one.
    fn file_put_back(&self, before: Option<&str>) {
        if before.and_then(|b| self.form(b)).is_some() || !self.file_seen.load(std::sync::atomic::Ordering::SeqCst) { return; }
        self.back.say("dns", &["dns file".into()], "The file with the computer's DNS setting was changed, so Nizho set it back", |_|
            ("The file with this computer's DNS setting was changed outside Settings. Nizho set it back. To use a DNS server of your own on a network so that it stays, use that network's settings: Wi-Fi in Settings, More network settings.".into(), "Wi-Fi"));
    }

    /// The resolver file. `vpn_dns` has no catch-all domain: systemd-resolved asks every
    /// scope that carries "~.", so with it here a VPN's own DNS server and this one would both
    /// be asked for every name. Without it only the VPN's server is, for as long as the VPN's
    /// link carries "~.". The same form serves a network the user allowed to use its own DNS
    /// server (`own_dns_links`). LLMNR is off in both forms: it asks a one-word name of the whole local
    /// network in plain text, beside encrypted DNS, and answers for this computer's name. MulticastDNS does
    /// the same on 5353; Fedora builds systemd with it off, others with it on, so the file says it too.
    /// avahi, which only browses, still finds printers and `.local` names.
    ///
    /// The VPN form says "Domains=" with nothing after it and does not just leave the line
    /// out. A reload of systemd-resolved (seen in 259) keeps the global domains it already has:
    /// manager_dispatch_reload_signal() in resolved-manager.c drops the DNS servers but not
    /// the domains, and config_parse_search_domains() in resolved-conf.c only adds to them,
    /// except for an empty value, which clears the list. So a line that is merely gone leaves
    /// "~." in the running resolver, and the empty value removes it. Being the last file read
    /// (99-), this also clears global domains from other files in resolved.conf.d while the
    /// VPN form is in place.
    ///
    /// Where the way to the internet is IPv6 only, the server's IPv6 address stands after the other (`follow_ipv6`).
    pub(super) fn conf_content(&self, vpn_dns: bool) -> String {
        self.written(vpn_dns, self.only_ipv6.load(std::sync::atomic::Ordering::SeqCst))
    }

    fn written(&self, vpn_dns: bool, only_ipv6: bool) -> String {
        let six = self.ipv6_address().filter(|_| only_ipv6).map(|ip| format!(" {ip}#{}", self.tls_name)).unwrap_or_default();
        format!(
            "[Resolve]\nDNS={}#{}{six}\nDNSOverTLS=yes\n{}FallbackDNS=\nDNSSEC=allow-downgrade\nLLMNR=no\nMulticastDNS=no\n",
            self.server, self.tls_name, if vpn_dns { "Domains=\n" } else { "Domains=~.\n" }
        )
    }

    /// Which of our forms this is: (for a VPN's or a network's own DNS, with the IPv6 address). None when it is not ours.
    fn form(&self, conf: &str) -> Option<(bool, bool)> {
        [(false, false), (true, false), (false, true), (true, true)].into_iter().find(|(vpn, six)| conf == self.written(*vpn, *six))
    }

    /// The IPv6 address of Nizho's own server. None for a server somebody wrote into nizhod.toml: that stays the only one.
    fn ipv6_address(&self) -> Option<&'static str> {
        ((self.server.as_str(), self.tls_name.as_str()) == (USUAL.0, USUAL.1)).then_some(USUAL.2)
    }

    /// The address that can be connected to on this network.
    fn address(&self) -> String {
        self.ipv6_address().filter(|_| self.only_ipv6.load(std::sync::atomic::Ordering::SeqCst)).unwrap_or(&self.server).into()
    }

    /// Whether the server's IPv6 address belongs into the resolver file: only while the computer has a way out over IPv6
    /// and none over IPv4. `follow_vpn` then writes it.
    ///
    /// It is not there all the time. The resolver takes the next server after any broken connection, and stays with it
    /// (dns_transaction_retry() in resolved-dns-transaction.c, systemd 259). Without a way out that costs nothing, as connecting fails at once.
    /// But many networks give IPv6 addresses and lead nowhere, and there it waits up to 10 seconds
    /// before it goes back.
    ///
    /// A network often has IPv6 a moment before IPv4, so IPv4 gets `ipv4_wait` to come. Without any way out nothing changes.
    async fn follow_ipv6(&self, tools: &Tools<'_>) {
        use std::sync::atomic::Ordering::SeqCst;
        if self.ipv6_address().is_none() { return; }
        let begun = Instant::now();
        loop {
            match ways_out(tools.routes) {
                (false, true) if !self.only_ipv6.load(SeqCst) && begun.elapsed() < self.ipv4_wait => tokio::time::sleep(Duration::from_millis(250)).await,
                (false, false) => return,
                (four, _) => return self.only_ipv6.store(!four, SeqCst),
            }
        }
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
    async fn follow_vpn(&self, tools: &Tools<'_>, text: String, networks: &[Network]) -> (BTreeSet<String>, String) {
        use std::sync::atomic::Ordering::SeqCst;
        let links = vpn_dns_links(&text, tools.sys);
        let want = !links.is_empty() || !own_dns_links(&text, tools.sys, networks, deciding(tools, &text, networks).as_deref()).is_empty();
        let current = std::fs::read_to_string(tools.conf).ok();
        let mut text = text;
        let mut changed = false;
        // Ours and written for another case. A missing or foreign file is not switched here: `enforce` writes it.
        if current.as_deref().is_some_and(|c| self.form(c).is_some() && c != self.conf_content(want)) {
            let switched = match super::write_whole(tools.conf, &self.conf_content(want)) {
                Ok(()) => self.resync(tools, want, text.clone()).await.ok(),
                Err(_) => None,
            };
            let Some(after) = switched else {
                tracing::warn!("could not switch the resolver file for a VPN's or a network's own DNS; it will be tried again");
                // Put the old file back so the file and the running resolver agree.
                if let Some(old) = &current { let _ = super::write_whole(tools.conf, old); }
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

    /// Sets the running connections to ask the server the person wants asked. The saved ones are not
    /// changed, so nothing of this is left when a network connects again. Returns the resolver's
    /// status, read again when anything was changed.
    ///
    /// Where a DNS server is typed into a network's settings and its automatic DNS is off, that server
    /// is asked for every name, and only that one. While a VPN brings its own DNS for all names, only
    /// the VPN's server is: the typed one is taken out, and the server of a network where unencrypted
    /// DNS is allowed too. Both come back when the VPN ends, also after a restart of nizhod between.
    /// With two networks in use it is the same for the one that does not carry the traffic (`deciding`).
    async fn use_chosen_servers(&self, tools: &Tools<'_>, text: String, networks: &[Network]) -> String {
        fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(|p| p.into_inner()) }
        let vpn = !vpn_dns_links(&text, tools.sys).is_empty();
        let decides = deciding(tools, &text, networks);
        let mut text = text;
        let link = |text: &str, dev: &str| scopes(text).into_iter().find(|s| s.name.as_deref() == Some(dev));
        for n in networks {
            let Some(now) = link(&text, &n.dev) else { continue };
            // A network that drops for a moment is left alone until it is back.
            if now.uses_dns == Some(false) { continue; }
            let reapply = || ["device", "reapply", &n.dev].map(String::from).to_vec();
            let is_plain = |s: &Scope| s.routes_all && !s.strict;
            // Its server is not asked while a VPN's is, or that of the network that carries the traffic.
            let yields = vpn || decides.as_ref() != Some(&n.dev);
            let want = n.alone.as_ref().filter(|_| !yields);
            // Also what an earlier run of nizhod set, when the saved connection still says so.
            let set = lock(&self.typed_set).get(&n.dev)
                .filter(|(uuid, _)| *uuid == n.uuid).map(|(_, t)| t.clone()).or_else(|| n.alone.clone());
            // Paused for a sign-in page. A VPN that brings its own DNS for all names ends it: the network's
            // server would get every name beside the VPN's, in the clear.
            let paused = vpn && !n.allowed && n.alone.is_none() && now.has_dns && !now.strict
                && self.probe.applied_dns_over_tls(&n.dev).await == Some(0);
            // What to run, and what the resolver then shows.
            type Shown<'a> = Box<dyn Fn(&Scope) -> bool + Send + 'a>;
            let step: Option<(Vec<String>, Shown)> = match (want, &set) {
                (Some(t), _) => (!t.is_on(&now)).then(|| (t.args(&n.dev), Box::new(|s: &Scope| t.is_on(s)) as Shown)),
                (None, _) if yields && n.allowed && n.all_names && now.routes_all => {
                    let args = ["device", "modify", &n.dev, "connection.dns-over-tls", "yes", "-ipv4.dns-search", "~.", "-ipv6.dns-search", "~."];
                    Some((args.map(String::from).to_vec(), Box::new(|s: &Scope| !s.routes_all)))
                }
                (None, None) if paused => Some((reapply(), Box::new(|s: &Scope| s.strict))),
                (None, Some(t)) if t.is_on(&now) => Some((reapply(), Box::new(|s: &Scope| !t.is_on(s)))),
                // Allowed here, nothing typed.
                (None, None) if n.allowed && n.all_names && !yields && now.has_dns && !is_plain(&now) => Some((reapply(), Box::new(is_plain))),
                _ => None,
            };
            // What the person chose here is in use, or was at the last check and is not now.
            let saved = n.alone.as_ref().map(|t| format!("{:?}", t.args(""))).or_else(|| (n.allowed && n.all_names).then(|| "allowed".into()));
            // Told again once the person saved another choice. A VPN that starts is none.
            let key = format!("dns {} {}", n.uuid, saved.as_deref().unwrap_or_default());
            self.back.forget(|v| v.starts_with(&format!("dns {} ", n.uuid)) && v != key);
            let chosen = saved.filter(|_| !yields && now.has_dns);
            let version = if chosen.is_some() { self.probe.applied_versions(&[&n.dev]).await.remove(&n.dev) } else { None };
            let by_hand = step.is_some() && chosen.is_some() && lock(&self.seen).get(&n.dev).is_some_and(|(what, v)| Some(what) == chosen.as_ref() && Some(*v) == version);
            if by_hand {
                // The resolver starting again, or NetworkManager telling it something, passes in a moment.
                tokio::time::sleep(Duration::from_millis(500)).await;
                let Some(after) = resolver_status(tools).await else { continue };
                if link(&after, &n.dev).as_ref() != Some(&now) { continue; }
            }
            let mut in_effect = true;
            if !by_hand {
                match (chosen, version) {
                    (Some(what), Some(v)) if step.is_none() => { lock(&self.seen).insert(n.dev.clone(), (what, v)); }
                    _ => { lock(&self.seen).remove(&n.dev); }
                }
            }
            if let Some((args, shown)) = step {
                {
                    let mut tried = lock(&self.typed_tried);
                    if tried.get(&n.dev).is_some_and(|(a, at)| *a == args && at.elapsed() < RESTART_GAP) { continue; }
                    tried.insert(n.dev.clone(), (args.clone(), Instant::now()));
                }
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                if crate::command::run(tools.nmcli, &args).await.is_err() {
                    tracing::warn!("could not change which DNS server is asked on {}; it will be tried again", n.dev);
                    continue;
                }
                // NetworkManager tells the resolver a moment later. When that takes longer, the next
                // check sees it.
                for attempt in 0..10 {
                    if attempt > 0 { tokio::time::sleep(Duration::from_millis(200)).await; }
                    if attempt == 5 { tell_resolver_again(tools.nmcli).await; }
                    if let Some(after) = resolver_status(tools).await { text = after; }
                    in_effect = link(&text, &n.dev).is_none_or(|s| shown(&s));
                    if in_effect { break; }
                }
            }
            if paused && in_effect {
                (self.log)("dns", "paused-restored", &format!(
                    "A VPN with its own DNS server is on, so the pause of encrypted DNS on the connection \"{}\" was ended", n.name));
            }
            if by_hand && in_effect {
                let msg = format!("The DNS setting in use on \u{201c}{}\u{201d} was changed, so Nizho set it back", n.name);
                self.back.say("dns", &[key], &msg, |_| {
                    let start = format!("The DNS setting in use on \u{201c}{}\u{201d} was changed outside Settings. Nizho set it back", n.name);
                    match want {
                        Some(t) => (format!("{start}, so names are looked up at {} again. To change it so that it stays, use that network's settings: Wi-Fi in Settings, More network settings.", t.addrs.iter().map(IpAddr::to_string).collect::<Vec<_>>().join(" and ")), "Wi-Fi"),
                        None => (format!("{start}. Unencrypted DNS is allowed on this network. Settings, Privacy can change that."), "Privacy/dns"),
                    }
                });
            }
            if in_effect {
                lock(&self.typed_tried).remove(&n.dev);
                match want {
                    Some(t) => lock(&self.typed_set).insert(n.dev.clone(), (n.uuid.clone(), t.clone())),
                    None => lock(&self.typed_set).remove(&n.dev),
                };
            }
        }
        text
    }

    /// A VPN that answers only for its own names, such as those of a company. The resolver file has DNS over TLS on for
    /// every link, and hardly any such server speaks it, so none of these names would be found. It is turned off on that
    /// link, and only there: names under the VPN's own domains are then asked inside the VPN without it, every
    /// other name still goes where it went before. All of this has to hold at each check, or it is on again:
    ///
    /// - the device is a tunnel (`is_tunnel`) and the resolver uses it. A network cannot be one, whatever it announces;
    /// - none of its domains is a public ending (`endings`), and "~." is not among them: that is `follow_vpn`;
    /// - the kernel sends what goes to each of its servers out by this device (`through`). The resolver binds these lookups
    ///   to the device as well (dns_scope_socket() in resolved-dns-scope.c, systemd 259), except when the server is an
    ///   address of this computer;
    /// - its server does not answer over TLS, and the saved connection does not ask for that.
    ///
    /// It is off, not "opportunistic": that takes any certificate, so nobody could say afterwards whether a lookup was
    /// encrypted, and where port 853 is dropped the first lookup waits for it, again after each change.
    ///
    /// When the device goes, its domains go with it: the resolver asks the usual server for these names then, over TLS.
    /// NetworkManager turns TLS on again whenever it gives the resolver settings for the link, so a new server or a new
    /// domain is not asked in the clear before this has looked at it.
    ///
    /// `all`: the VPNs from `follow_vpn`. Returns these VPNs, except those whose server speaks TLS, and the resolver's status.
    async fn follow_own_names(&self, tools: &Tools<'_>, text: String, all: &BTreeSet<String>) -> (Vec<OwnNames>, String) {
        fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(|p| p.into_inner()) }
        let begun = Instant::now();
        let (mut out, mut changed, mut here) = (Vec::new(), false, BTreeSet::new());
        let mut list = None;
        for s in scopes(&text) {
            let Some(dev) = s.name.as_deref().filter(|d| s.has_dns && !s.routes_all && !all.contains(*d) && is_tunnel(tools.sys, d)) else { continue };
            // As it is until NetworkManager answers, and where the saved connection asks for TLS.
            let Some(saved) = vpn_profile_tls(tools.nmcli, dev).await else { continue };
            if profile_sets_tls(&saved) { continue; }
            // "no" there is the person's own, and is not taken back.
            let chosen = is_user_exception(&saved);
            let set = |value: &'static str| async move { crate::command::run(tools.resolvectl, &["dnsovertls", dev, value]).await.is_ok() };
            let domains: Vec<String> = s.domains.iter().map(|d| plain_domain(&with_letters(d.trim_start_matches('~')))).collect();
            if s.uses_dns != Some(true) || domains.is_empty() || s.servers.is_empty() {
                if !s.strict && !chosen { changed |= set("yes").await; }
                continue;
            }
            here.insert(dev.to_string());
            let list = list.get_or_insert_with(|| endings::list(tools.endings)).as_deref();
            let mut how = domains.iter().find(|d| !private_domain(d) && endings::is_public(list, d)).map(|d| Own::Public(d.clone()));
            for server in s.servers.iter().filter(|_| how.is_none()) {
                if !through(tools.ip, *server, dev).await { how = Some(Own::Outside(*server)); break; }
            }
            if how.is_some() {
                if !s.strict && !chosen { changed |= set("yes").await; }
                // Off in the saved connection: it is asked in the clear, as the person set it, and the status says so.
                if s.strict || !chosen { out.push(OwnNames::new(dev, domains, how.unwrap_or(Own::Plain))); }
                continue;
            }
            // Without a link that has "~.", for example for a moment while networks change, the resolver asks every link
            // that is a default route for all names.
            if s.default_route {
                if crate::command::run(tools.resolvectl, &["default-route", dev, "no"]).await.is_err() {
                    if !s.strict && !chosen { changed |= set("yes").await; }
                    continue;
                }
                changed = true;
            }
            // Trying the server takes seconds. Whether the link still has the domains and servers that were looked at above.
            let as_before = || async {
                resolver_status(tools).await.is_some_and(|t| scopes(&t).iter().any(|n| n.name == s.name && n.domains == s.domains && n.servers == s.servers))
            };
            let key = format!("{:?}", s.servers);
            let known = lock(&self.own_tls).get(dev).filter(|t| t.key == key).cloned();
            let fresh = known.as_ref().is_some_and(|t| t.at.elapsed() < RESTART_GAP);
            let known = known.map(|t| t.found);
            let time = begun.elapsed() < Duration::from_secs(4);
            let note = |found: Tls| { lock(&self.own_tls).insert(dev.into(), OwnTls { key: key.clone(), found, at: Instant::now() }); };
            if s.strict {
                let found = match known.filter(|_| fresh).or(chosen.then_some(Tls::NoPort)) {
                    Some(found) => found,
                    None if !time => continue,
                    None if !self.prober.tls_port(&s.servers).await => Tls::NoPort,
                    None if self.prober.answers_over_tls(dev, &domains[0]).await => Tls::Answers,
                    None => Tls::Fails,
                };
                if !fresh { note(found); }
                if found == Tls::Answers { continue; }
                if !as_before().await || !set("no").await { continue; }
                changed = true;
            } else if !chosen && known != Some(Tls::Fails) && !fresh && time {
                // Off, also by an earlier run of nizhod: the server may have been away when it was tried, or speak TLS now.
                let answers = self.prober.tls_port(&s.servers).await && set("yes").await && {
                    let answers = self.prober.answers_over_tls(dev, &domains[0]).await;
                    note(if answers { Tls::Answers } else { Tls::Fails });
                    changed = true;
                    // When it cannot be turned off again, or the link has other domains by now, it stays on.
                    answers || !as_before().await || !set("no").await
                };
                if answers { continue; }
                if lock(&self.own_tls).get(dev).is_none_or(|t| t.key != key || t.found == Tls::NoPort) { note(Tls::NoPort); }
            }
            out.push(OwnNames::new(dev, domains, Own::Plain));
        }
        lock(&self.own_tls).retain(|dev, _| here.contains(dev));
        let text = if changed { resolver_status(tools).await.unwrap_or(text) } else { text };
        (out, text)
    }

    /// Writes to the event log which names a VPN is asked for without DNS encryption, or why not, once each, and when it ends.
    fn note_own_names(&self, own: &[OwnNames]) {
        let now: BTreeMap<String, (bool, String)> = own.iter().map(|o| (o.dev.clone(), (o.how == Own::Plain, o.event()))).collect();
        let mut seen = self.own_seen.lock().unwrap_or_else(|p| p.into_inner());
        for o in own.iter().filter(|o| seen.get(&o.dev) != now.get(&o.dev)) {
            (self.log)("dns", if o.how == Own::Plain { "vpn-own-names" } else { "vpn-own-names-refused" }, &now[&o.dev].1);
        }
        for (dev, _) in seen.iter().filter(|(d, was)| was.0 && !now.contains_key(*d)) {
            (self.log)("dns", "vpn-own-names-ended", &format!("The VPN on \"{}\" is no longer asked for names of its own without DNS encryption", shown(dev)));
        }
        *seen = now;
    }

    /// Takes the domains a network announced (DHCP, router advertisement) off its link, except private ones. The resolver
    /// asks the network's own server for every name under such a domain, and a network may announce any,
    /// also `com`: without this it gets all of those names, also beside a VPN, as long as its server has a
    /// certificate for its address, and otherwise none of them is found. systemd-networkd takes no domains
    /// from a network either unless told to (UseDomains= in systemd.network(5)); NetworkManager has no such
    /// setting for all networks. Domains saved in the connection stay. So do the announced ones where the
    /// person lets this network's server answer, or pauses encrypted DNS: that server is asked for everything there.
    /// A private one goes too while it is a VPN's: with both, the resolver asks both servers for the names of a company.
    ///
    /// It is done in the resolver, because the same change through NetworkManager takes the IPv6
    /// addresses away for some seconds (seen with 1.58). NetworkManager brings the domains back when any DNS
    /// setting changes; the dispatcher (70-nizho-recheck) then has nizhod look again. A network that
    /// announces others again and again is set to be ignored in NetworkManager, until it connects again.
    async fn drop_announced(&self, tools: &Tools<'_>, text: String, networks: &[Network]) -> String {
        let mut changed = false;
        let of_vpns: Vec<String> = scopes(&text).iter().filter(|s| s.has_dns && s.uses_dns == Some(true) && s.name.as_ref().is_some_and(|d| is_tunnel(tools.sys, d)))
            .flat_map(|s| s.domains.iter()).map(|d| plain_domain(d.trim_start_matches('~'))).filter(|d| !d.is_empty()).collect();
        let stays = |d: &str| {
            let d = plain_domain(d.trim_start_matches('~'));
            private_domain(&d) && !of_vpns.iter().any(|v| d == *v || d.strip_suffix(v.as_str()).is_some_and(|rest| rest.ends_with('.')))
        };
        for link in scopes(&text) {
            let Some(dev) = link.name.as_deref().filter(|d| !is_tunnel(tools.sys, d)) else { continue };
            let n = networks.iter().find(|n| n.dev == dev);
            if !link.has_dns || !link.strict || n.and_then(|n| n.alone.as_ref()).is_some_and(|t| t.is_on(&link)) { continue; }
            if link.domains.iter().all(|d| stays(d)) { continue; }
            let (uuid, search) = match n {
                Some(n) => (n.uuid.clone(), n.search.clone()),
                None => {
                    let Some(uuid) = uuid_by_ip_interface(tools.nmcli, dev).await else { continue };
                    let Ok(out) = crate::command::run(tools.nmcli, &["-g", "ipv4.dns-search,ipv6.dns-search", "connection", "show", "uuid", &uuid]).await else { continue };
                    let search = String::from_utf8_lossy(&out.stdout).split([',', ';', ' ', '\n']).filter(|d| !d.is_empty()).map(plain_domain).collect();
                    (uuid, search)
                }
            };
            let (keep, announced): (Vec<&str>, Vec<&str>) = link.domains.iter().map(String::as_str)
                .partition(|d| stays(d) || (search.contains(&plain_domain(d)) && !d.starts_with('-')));
            if announced.is_empty() || has_vpn_domains(tools.nmcli, &uuid).await { continue; }
            let often = {
                let mut dropped = self.dropped.lock().unwrap_or_else(|p| p.into_inner());
                let times = dropped.entry(dev.to_string()).or_default();
                times.retain(|t| t.elapsed() < ANNOUNCED_AGAIN);
                times.push(Instant::now());
                times.len() > 2
            };
            if let Some(n) = n.filter(|_| often) {
                let args = n.ignore_announced(&link.servers);
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                if crate::command::run(tools.nmcli, &args).await.is_err() {
                    tracing::warn!("NetworkManager could not be told to ignore the domains {dev} announces");
                }
            }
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

    /// One check, from the resolver's status text: follows a VPN, reads the status and logs a
    /// VPN's DNS coming into use or going. Returns the reading and whether one of our two
    /// resolver files is in place.
    async fn check(&self, tools: &Tools<'_>, stub: bool, text: String) -> (Reading, bool) {
        self.follow_ipv6(tools).await;
        let networks = saved_networks(tools.nmcli, &text, tools.sys).await;
        let text = self.use_chosen_servers(tools, text, &networks).await;
        let (vpn, text) = self.follow_vpn(tools, text, &networks).await;
        let (own, text) = self.follow_own_names(tools, text, &vpn).await;
        self.note_own_names(&own);
        let text = self.drop_announced(tools, text, &networks).await;
        let conf = std::fs::read_to_string(tools.conf).unwrap_or_default();
        let (normal, vpn_form) = self.form(&conf).map_or((false, false), |(vpn, _)| (!vpn, vpn));
        if normal || vpn_form { self.file_seen.store(true, std::sync::atomic::Ordering::SeqCst); }
        // A VPN device left behind without a link says nothing about where names go. Only
        // such a device is taken out: a network that drops for a moment is back a second later.
        let text = without_unused_vpn_devices(&text, tools.sys);
        let typed = typed_links(&text, &networks);
        // The status is about every other name. What a VPN is asked for its own is said beside it (`OwnNames`).
        let plain: BTreeSet<String> = own.iter().filter(|o| o.how == Own::Plain).map(|o| o.dev.clone()).collect();
        let general = without_links(&text, &plain);
        let mut r = if typed.is_empty() {
            read_status(tools.nmcli, self.probe.as_ref(), &general, normal, vpn_form, stub, &vpn).await
        } else {
            read_status_with_typed(tools.nmcli, self.probe.as_ref(), &general, (normal || vpn_form) && stub, &vpn, &typed).await
        };
        // Where nizhod turned encryption off for a server typed in there, a "no" of the running
        // connection is no pause. The resolver then shows another server that could not be taken back.
        let ours = |dev: &String| networks.iter().any(|n| n.dev == *dev && n.alone.as_ref().is_some_and(|t| t.tls == "no"));
        if !r.paused.is_empty() {
            r.paused.retain(|_, dev| !ours(dev));
            if r.paused.is_empty() { r.status = DnsStatus::Degraded; }
        }
        // `vpn` has names only while the resolver file is in the VPN form. What is written to
        // the event log comes from the running resolver's status, not from the file: an allowed
        // network or a pause for a sign-in page changes the status above, not where the VPN's
        // names go, but a resolver that still has its own "~." does.
        self.note_vpn(Some(&vpn_names_seen(&text, &vpn, stub)));
        // Without the stub in resolv.conf programs ask somebody else, so nothing is known.
        r.entries = if stub { entries(&self.tls_name, &text, &networks) } else { Vec::new() };
        for e in r.entries.iter_mut().filter(|e| r.paused.values().any(|dev| *dev == e.more["dev"])) {
            e.more.insert("here", "paused".into());
        }
        if r.paused.is_empty() && vpn_dns_links(&text, tools.sys).is_empty() { say_who_decides(&mut r.entries, deciding(tools, &text, &networks).as_deref()); }
        // Asked beside a VPN that brings DNS for all names: not what the person wants.
        if !vpn_dns_links(&text, tools.sys).is_empty() {
            let asked: Vec<String> = scopes(&text).into_iter().filter(|s| !s.strict && s.asks_all()).filter_map(|s| s.name).collect();
            for e in r.entries.iter_mut().filter(|e| e.more["here"] == "allowed" && asked.contains(&e.more["dev"])) {
                e.more.insert("beside_vpn", "yes".into());
                e.state = Is::Attention;
            }
        }
        if stub { r.entries.extend(own.iter().map(|o| o.entry(&self.tls_name))); }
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
    /// The folder of the kernel's two route tables.
    routes: &'a Path,
    ip: &'a str,
    /// The list of public endings.
    endings: &'a Path,
}

fn system_tools() -> Tools<'static> {
    Tools {
        nmcli: "nmcli",
        resolvectl: "resolvectl",
        systemctl: "systemctl",
        conf: Path::new(RESOLVED_CONF),
        sys: Path::new("/sys/class/net"),
        routes: Path::new("/proc/net"),
        ip: "ip",
        endings: Path::new(endings::LIST),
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
/// (OpenVPN, OpenConnect, Tailscale and most VPN programs), or the kernel's own OpenVPN device, which
/// OpenVPN 2.7 uses where it can and which has no tun_flags. Read from /sys/class/net, which a
/// network cannot change. Wi-Fi, cable, USB and Bluetooth tethering and mobile broadband are
/// none of these. IPsec without a device of its own and PPP-based VPNs are not recognised.
fn is_tunnel(sys: &Path, ifname: &str) -> bool {
    if ifname.is_empty() || ifname.contains('/') || ifname.starts_with('.') { return false; }
    let dev = sys.join(ifname);
    let of_kernel = std::fs::read_to_string(dev.join("uevent"))
        .is_ok_and(|u| u.lines().any(|l| matches!(l.trim(), "DEVTYPE=wireguard" | "DEVTYPE=ovpn")));
    of_kernel || dev.join("tun_flags").exists()
}

/// Whether the saved connection on this VPN device asks for DNS over TLS itself
/// (connection.dns-over-tls "yes" or "opportunistic"). None when NetworkManager could not
/// be asked or gave no value. The connection is looked up by its UUID: `nmcli -g` writes a
/// ":" in a name as "\:", so a name read there does not find "Work: Berlin" again. A device
/// without a saved connection (a tunnel NetworkManager did not start) asks for nothing.
async fn vpn_profile_sets_tls(nmcli: &str, dev: &str) -> Option<bool> {
    Some(profile_sets_tls(&vpn_profile_tls(nmcli, dev).await?))
}

fn profile_sets_tls(v: &str) -> bool {
    matches!(v, "yes" | "opportunistic" | "1" | "2") || v.starts_with("1 ") || v.starts_with("2 ")
}

/// connection.dns-over-tls of the saved connection on a VPN device, as nmcli prints it, "default" without one. None when
/// NetworkManager did not say.
async fn vpn_profile_tls(nmcli: &str, dev: &str) -> Option<String> {
    let uuid = connection_uuid(nmcli, dev).await?;
    if uuid.is_empty() { return Some("default".into()); }
    let ask = |args: &'static [&'static str], last: String| async move {
        let args: Vec<&str> = args.iter().copied().chain([last.as_str()]).collect();
        crate::command::run(nmcli, &args).await.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let tls = ask(&["-g", "connection.dns-over-tls", "connection", "show", "uuid"], uuid).await.filter(|v| !v.is_empty())?;
    if profile_sets_tls(&tls) || is_user_exception(&tls) { return Some(tls); }
    // A VPN of a plugin (OpenVPN, OpenConnect) is saved apart from its device: NetworkManager makes a second connection
    // for the tunnel, without the setting, and gives the link what the saved one says. Both have the same addresses.
    let active = ask(&["-g", "UUID,TYPE", "connection", "show"], "--active".into()).await?;
    let saved: Vec<String> = active.lines().filter_map(|l| l.strip_suffix(":vpn")).map(String::from).collect();
    if saved.is_empty() { return Some(tls); }
    let of_device = ask(&["-g", "IP4.ADDRESS,IP6.ADDRESS", "device", "show"], dev.into()).await?;
    let addresses = |lines: &str| -> BTreeSet<String> { lines.split(['|', '\n']).map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect() };
    let here = addresses(&of_device);
    for uuid in saved {
        let Some(vpn) = ask(&["-g", "connection.dns-over-tls,IP4.ADDRESS,IP6.ADDRESS", "connection", "show", "uuid"], uuid).await else { continue };
        let Some((its_tls, its)) = vpn.split_once('\n') else { continue };
        if !addresses(its).is_disjoint(&here) { return Some(its_tls.trim().into()); }
    }
    Some(tls)
}

/// What becomes of a VPN that answers for its own names, whose server does not speak TLS (`follow_own_names`).
#[derive(Debug, Clone, PartialEq)]
enum Own {
    /// Asked for its own names inside the VPN, without DNS encryption.
    Plain,
    /// Asked over TLS only, because it claims this public ending.
    Public(String),
    /// Asked over TLS only, because this server of it is not reached through the VPN.
    Outside(IpAddr),
}

struct OwnNames { dev: String, domains: Vec<String>, how: Own }

impl OwnNames {
    fn new(dev: &str, mut domains: Vec<String>, how: Own) -> OwnNames {
        let mut seen = BTreeSet::new();
        domains.retain(|d| seen.insert(d.clone()));
        OwnNames { dev: dev.into(), domains, how }
    }

    /// "a.example", "a.example and b.example" or "a.example, b.example and 98 more". A VPN may name any number.
    fn listed(&self) -> String {
        let d: Vec<String> = self.domains.iter().take(2).map(|d| shown(d)).collect();
        match self.domains.len() {
            0..=2 => d.join(" and "),
            n => format!("{} and {} more", d.join(", "), n - 2),
        }
    }

    /// All of them, for Settings: a claim must not be hidden behind the others.
    fn all(&self) -> String {
        let mut d: Vec<String> = self.domains.iter().map(|d| shown(d)).collect();
        match d.pop() {
            Some(last) if !d.is_empty() => format!("{} and {last}", d.join(", ")),
            last => last.unwrap_or_default(),
        }
    }

    fn event(&self) -> String {
        let dev = shown(&self.dev);
        match &self.how {
            Own::Plain => format!("Names of {} are looked up inside the VPN on \"{dev}\", without DNS encryption", self.listed()),
            Own::Public(d) => format!("The VPN on \"{dev}\" wants the names of {}, a public ending, so its DNS server is not asked without DNS encryption", shown(d)),
            Own::Outside(ip) => format!("The DNS server {ip} of the VPN on \"{dev}\" is not reached through the VPN, so it is not asked without DNS encryption"),
        }
    }

    fn entry(&self, usual: &str) -> Entry {
        let (how, what) = match &self.how {
            Own::Plain => ("plain", String::new()),
            Own::Public(d) => ("public", shown(d)),
            Own::Outside(ip) => ("outside", ip.to_string()),
        };
        Entry {
            id: "dns-vpn", scope: String::new(), label: String::new(), default: usual.into(), in_use: String::new(), chosen: false, state: Is::Right,
            more: [("dev", self.dev.clone()), ("domains", self.listed()), ("all", self.all()), ("how", how.into()), ("what", what)].into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tls {
    /// The server answers over TLS.
    Answers,
    /// Port 853 is closed, or did not answer when it was tried.
    NoPort,
    /// It is open, but the resolver got no answer there, for example because the certificate is not for that address.
    Fails,
}

/// `key`: the servers it was tried with.
#[derive(Clone)]
struct OwnTls { key: String, found: Tls, at: Instant }

/// Whether what this computer sends to `server` goes out by `dev`, as the kernel answers it now with all its rules, so
/// also with WireGuard's own route table. An address of this computer does not ("local ... dev lo"), nor one without a way.
/// What WireGuard has no peer for (AllowedIPs) it drops; nothing goes out beside it.
async fn through(ip: &str, server: IpAddr, dev: &str) -> bool {
    let address = server.to_string();
    let mut args = vec!["-o", "route", "get", &address];
    // One such address is on every link. The resolver uses the link's own.
    if matches!(server, IpAddr::V6(a) if a.segments()[0] & 0xffc0 == 0xfe80) { args.extend(["oif", dev]); }
    let Ok(out) = crate::command::run(ip, &args).await else { return false };
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let words: Vec<&str> = text.split_whitespace().collect();
    words.first().is_some_and(|w| w.parse() == Ok(server)) && words.windows(2).find(|w| w[0] == "dev").is_some_and(|w| w[1] == dev)
}

/// The UUID of the connection on a device, "" when it has none. None when NetworkManager could
/// not be asked.
pub(super) async fn connection_uuid(nmcli: &str, dev: &str) -> Option<String> {
    let out = crate::command::run(nmcli, &["-g", "GENERAL.CON-UUID", "device", "show", dev]).await.ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// What `saved_networks` reads of a saved connection. nmcli prints one value per line. The name
/// is last: it often is the Wi-Fi network's own name, and one with a line break in it must not
/// be read as the values after it.
const PROFILE_FIELDS: &str = "connection.dns-over-tls,ipv4.dns-search,ipv6.dns-search,ipv4.dns,ipv6.dns,\
ipv4.ignore-auto-dns,ipv6.ignore-auto-dns,ipv4.method,ipv6.method,connection.id";

/// A network whose DNS servers the resolver has, with what its saved connection says. The
/// saved one: a pause for a sign-in page changes only the running connection.
struct Network {
    dev: String,
    uuid: String,
    name: String,
    /// Unencrypted DNS is allowed there (connection.dns-over-tls "no").
    allowed: bool,
    /// "~." is among its search domains, so every name is to go to that network's server.
    /// Settings and `route_user_exceptions` save it together with the "no". A "~." that is only
    /// on the running link can come from the network.
    all_names: bool,
    /// The servers somebody typed into the connection.
    typed: Vec<IpAddr>,
    /// The certificate names typed with them.
    names: BTreeMap<IpAddr, String>,
    /// Those servers, when they are to be the only ones asked there: typed in, and the servers the
    /// network announces are switched off, or the address is set by hand as well. What a network
    /// announces is never among them.
    alone: Option<Typed>,
    /// The search domains saved in the connection, as `plain_domain` writes them.
    search: BTreeSet<String>,
    /// The saved servers and the method, for IPv4 and IPv6, as nmcli prints them.
    saved: [(String, String); 2],
}

/// Endings that are used inside homes and offices and that no public name has: RFC 6762, appendix G, and
/// home.arpa (RFC 8375). `domain` can have the "~" of a routing-only domain in front.
fn private_domain(domain: &str) -> bool {
    let d = plain_domain(domain.trim_start_matches('~'));
    d == "home.arpa" || d.ends_with(".home.arpa")
        || matches!(d.rsplit('.').next(), Some("intranet" | "internal" | "private" | "corp" | "home" | "lan"))
}

/// A search domain in one form, to compare what is saved with what the resolver shows.
fn plain_domain(d: &str) -> String {
    d.trim_end_matches('.').to_lowercase()
}

/// resolvectl writes the bytes of letters outside ASCII as "\\224\\174", three digits each.
fn with_letters(domain: &str) -> String {
    let (mut out, mut rest) = (Vec::new(), domain.as_bytes());
    while let Some(b) = rest.first() {
        let number = rest.get(1..4).filter(|_| *b == b'\\').and_then(|n| std::str::from_utf8(n).ok()?.parse::<u8>().ok());
        out.push(number.unwrap_or(*b));
        rest = &rest[if number.is_some() { 4 } else { 1 }..];
    }
    String::from_utf8(out).unwrap_or(domain.into())
}

impl Network {
    /// The nmcli call that has the running connection take no DNS settings from the network any more, and
    /// keep the servers it has now (`servers`). The saved connection is not changed.
    fn ignore_announced(&self, servers: &[IpAddr]) -> Vec<String> {
        let mut args: Vec<String> = ["device", "modify", &self.dev].map(String::from).into();
        for (i, ip) in ["ipv4", "ipv6"].iter().enumerate() {
            let (saved, method) = &self.saved[i];
            if !matches!(method.as_str(), "auto" | "dhcp") { continue; }
            let known: Vec<&str> = saved.split([',', ';', ' ']).filter(|w| !w.is_empty()).collect();
            let more = servers.iter().filter(|s| s.is_ipv6() == (i == 1) && !known.iter().any(|w| server_address(w) == Some(**s)));
            let list: Vec<String> = known.iter().map(|w| w.to_string()).chain(more.map(IpAddr::to_string)).collect();
            args.extend([format!("{ip}.ignore-auto-dns"), "yes".into(), format!("{ip}.dns"), list.join(",")]);
        }
        args
    }
}

/// How a network's running connection is set so that only the servers typed into it are asked.
#[derive(Debug, Clone, PartialEq)]
struct Typed {
    /// As nmcli takes them, for IPv4 and IPv6. None for a kind the connection does not use.
    servers: [Option<String>; 2],
    addrs: BTreeSet<IpAddr>,
    /// The value for connection.dns-over-tls.
    tls: &'static str,
}

impl Typed {
    /// `servers`, `ignored` (the announced ones are switched off) and `methods` for IPv4 and IPv6,
    /// `tls` as nmcli prints them.
    fn read(tls: &str, servers: [&str; 2], ignored: [&str; 2], methods: [&str; 2]) -> Option<Typed> {
        let used = [matches!(methods[0], "auto" | "manual"), matches!(methods[1], "auto" | "dhcp" | "manual")];
        let list = |i: usize| -> Vec<&str> {
            servers[i].split([',', ';', ' ']).filter(|w| used[i] && server_address(w).is_some()).collect()
        };
        let mut lists = [list(0), list(1)];
        if !(0..2).any(|i| !lists[i].is_empty() && (methods[i] == "manual" || ignored[i] == "yes")) { return None; }
        let named = |s: &&str| !s.starts_with("dns+udp://") && (s.starts_with("dns+tls://") || s.split_once('#').is_some_and(|(_, n)| !n.is_empty()));
        // The connection's own setting counts. Without one, a server typed with its certificate's name
        // is asked over TLS and any other is not. One without a name beside one with a name is left
        // out: asking it would take the encryption from the other, because a link has one setting.
        let tls = match tls.split_whitespace().next().unwrap_or_default() {
            "0" | "no" => "no",
            "1" | "opportunistic" => "opportunistic",
            "2" | "yes" => "yes",
            _ if lists.iter().flatten().any(named) => {
                for l in &mut lists { l.retain(named); }
                "yes"
            }
            _ => "no",
        };
        let addrs = lists.iter().flatten().filter_map(|s| server_address(s)).collect();
        Some(Typed { servers: [0, 1].map(|i| used[i].then(|| lists[i].join(","))), addrs, tls })
    }

    /// The nmcli call that sets the running connection, not the saved one.
    fn args(&self, dev: &str) -> Vec<String> {
        let mut args: Vec<String> = ["device", "modify", dev, "connection.dns-over-tls", self.tls].map(String::from).into();
        for (ip, servers) in ["ipv4", "ipv6"].iter().zip(&self.servers) {
            let Some(servers) = servers else { continue };
            args.extend([format!("{ip}.dns"), servers.clone(), format!("{ip}.ignore-auto-dns"), "yes".into(), format!("+{ip}.dns-search"), "~.".into()]);
        }
        args
    }

    /// Whether the running resolver has the link so.
    fn is_on(&self, link: &Scope) -> bool {
        link.has_dns && link.routes_all && link.strict == (self.tls == "yes") && link.servers.iter().copied().collect::<BTreeSet<_>>() == self.addrs
    }
}

/// The devices of the networks on which only the typed servers are asked.
fn typed_links(resolvectl: &str, networks: &[Network]) -> BTreeSet<String> {
    scopes(resolvectl).iter()
        .filter_map(|s| networks.iter().find(|n| s.name.as_ref() == Some(&n.dev) && n.alone.as_ref().is_some_and(|t| t.is_on(s))))
        .map(|n| n.dev.clone()).collect()
}

/// The networks (Wi-Fi, cable and the like, never a tunnel, see `vpn_dns_links`) the resolver
/// has DNS servers for. One without a saved connection, or that NetworkManager gives no clear
/// answer for, is missing. A NetworkManager that hangs is not asked again and again: the whole
/// check has 15 seconds.
/// The network whose own choice decides which DNS server is asked: the only one in use, or the one that
/// carries the traffic. None when that cannot be told, and then the usual server is asked.
fn deciding(tools: &Tools<'_>, resolvectl: &str, networks: &[Network]) -> Option<String> {
    let devs: Vec<&str> = networks.iter().map(|n| n.dev.as_str()).collect();
    // Beside one that has dropped, the only one left decides, also without a way out.
    let up = || {
        let scopes = scopes(resolvectl);
        let up: Vec<&str> = devs.iter().copied().filter(|d| scopes.iter().any(|s| s.name.as_deref() == Some(d) && s.uses_dns != Some(false))).collect();
        (up.len() == 1).then(|| up[0].to_string())
    };
    carries_traffic(tools.routes, &devs).or_else(up)
}

/// Whether there is a default route for IPv4 and one for IPv6. A route of `lo` is the kernel's "no way there".
fn ways_out(proc_net: &Path) -> (bool, bool) {
    let any = |file: &str, is: fn(&[&str]) -> bool| std::fs::read_to_string(proc_net.join(file)).unwrap_or_default().lines()
        .any(|l| is(&l.split_whitespace().collect::<Vec<_>>()));
    (any("route", |f| f.len() >= 8 && f[1] == "00000000" && f[7] == "00000000" && f[0] != "lo"),
     any("ipv6_route", |f| f.len() == 10 && f[0].bytes().all(|b| b == b'0') && f[1] == "00" && f[9] != "lo"))
}

/// The device among `devs` with the kernel's preferred way out: the default route with the lowest
/// metric, of IPv4, or of IPv6 where none of them has one. A VPN's route is not among them.
fn carries_traffic(proc_net: &Path, devs: &[&str]) -> Option<String> {
    if let [one] = devs { return Some(one.to_string()); }
    let lines = |file: &str| -> Vec<Vec<String>> {
        std::fs::read_to_string(proc_net.join(file)).unwrap_or_default().lines()
            .map(|l| l.split_whitespace().map(String::from).collect()).collect()
    };
    let ours = |dev: &str| devs.contains(&dev);
    // Interface, destination, gateway, flags, ref, use, metric, mask
    let four = lines("route").into_iter().filter(|f| f.len() >= 8 && f[1] == "00000000" && f[7] == "00000000" && ours(&f[0]))
        .filter_map(|f| Some((f[6].parse::<u32>().ok()?, f[0].clone()))).min();
    // Destination, prefix, source, prefix, next hop, metric, ref, use, flags, interface
    let zero = "0".repeat(32);
    let six = || lines("ipv6_route").into_iter().filter(|f| f.len() == 10 && f[0] == zero && f[1] == "00" && ours(&f[9]))
        .filter_map(|f| Some((u32::from_str_radix(&f[5], 16).ok()?, f[9].clone()))).min();
    four.or_else(six).map(|(_, dev)| dev)
}

async fn saved_networks(nmcli: &str, resolvectl: &str, sys: &Path) -> Vec<Network> {
    let mut out = Vec::new();
    let begun = Instant::now();
    for dev in scopes(resolvectl).into_iter().filter(|s| s.has_dns).filter_map(|s| s.name) {
        if is_tunnel(sys, &dev) { continue; }
        if begun.elapsed() >= Duration::from_secs(5) { break; }
        let Some(uuid) = connection_uuid(nmcli, &dev).await.filter(|u| !u.is_empty()) else { continue };
        let Ok(answer) = crate::command::run(nmcli, &["-g", PROFILE_FIELDS, "connection", "show", "uuid", &uuid]).await else { continue };
        let text = String::from_utf8_lossy(&answer.stdout);
        let lines: Vec<String> = text.lines().map(unescaped).collect();
        let [tls, search4, search6, dns4, dns6, ignored4, ignored6, method4, method6, name, ..] = lines.as_slice() else { continue };
        let words = |a: &str, b: &str| format!("{a},{b}").split([',', ';', ' ']).map(String::from).collect::<Vec<_>>();
        out.push(Network {
            name: shown(name), allowed: is_user_exception(tls),
            all_names: words(search4, search6).iter().any(|d| d == "~."),
            typed: words(dns4, dns6).iter().filter_map(|w| server_address(w)).collect(),
            names: words(dns4, dns6).iter().filter_map(|w| Some((server_address(w)?, shown(w.split_once('#')?.1)))).filter(|(_, n)| !n.is_empty()).collect(),
            alone: Typed::read(tls, [dns4, dns6], [ignored4, ignored6], [method4, method6]),
            search: words(search4, search6).iter().filter(|d| !d.is_empty()).map(|d| plain_domain(d)).collect(),
            saved: [(dns4.clone(), method4.clone()), (dns6.clone(), method6.clone())],
            dev, uuid,
        });
    }
    out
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

/// The name of the connection on a device, only to show it. The device's own name when there is none to see:
/// a network can be called by spaces only, and a pause on it has to end as on any other.
async fn connection_name(nmcli: &str, dev: &str) -> String {
    let out = crate::command::run(nmcli, &["-g", "GENERAL.CONNECTION", "device", "show", dev]).await;
    let name = out.map(|o| unescaped(String::from_utf8_lossy(&o.stdout).trim_end_matches('\n'))).unwrap_or_default();
    if name.trim().is_empty() { dev.to_string() } else { name }
}

/// `nmcli -g` writes ":" as "\:" and a backslash as "\\".
pub(super) fn unescaped(field: &str) -> String {
    let mut chars = field.chars();
    let mut out = String::with_capacity(field.len());
    while let Some(c) = chars.next() {
        out.extend(if c == '\\' { chars.next() } else { Some(c) });
    }
    out
}

/// The address of a DNS server as resolvectl or NetworkManager writes it: with a certificate
/// name ("9.9.9.9#dns.quad9.net"), a port ("[fd00::1]:5353"), a scheme ("dns+tls://...") or a
/// zone ("fe80::1%2").
fn server_address(text: &str) -> Option<IpAddr> {
    let text = text.split_once("://").map_or(text, |(_, rest)| rest);
    let text = text.split(['#', '%']).next()?;
    let text = match text.strip_prefix('[') { Some(t) => t.split(']').next()?, None => text };
    text.parse().ok().or_else(|| text.rsplit_once(':')?.0.parse().ok())
}

/// The networks whose own DNS server is to be the only one asked: DNS servers and "~." on the
/// link, no DNS over TLS there, and a saved connection that says so (see `Network`). A network
/// cannot get here by what it announces. None at all while another network is in use that was
/// not allowed: that network's names must not end up only at a server chosen for a different
/// one. A link shown as unused at this moment still counts as allowed: it can be back before
/// the next check, and until then the resolver sends it nothing and asks the usual server.
///
/// With several networks in use, the one that carries the traffic (`decides`) is to be the only one with a
/// server that is asked for every name. The others may then be there without being asked.
fn own_dns_links(resolvectl: &str, sys: &Path, networks: &[Network], decides: Option<&str>) -> BTreeSet<String> {
    let mut own = BTreeSet::new();
    for s in scopes(resolvectl) {
        let Some(name) = s.name.clone() else { continue };
        if !s.has_dns || is_tunnel(sys, &name) { continue; }
        let allowed = networks.iter().any(|n| n.dev == name
            && ((n.allowed && n.all_names && s.routes_all && !s.strict) || n.alone.as_ref().is_some_and(|t| t.is_on(&s))));
        if allowed {
            own.insert(name);
        } else if s.uses_dns != Some(false) && (s.routes_all || decides.is_none_or(|d| d == name) || !networks.iter().any(|n| n.dev == name)) {
            return BTreeSet::new();
        }
    }
    own
}

/// One entry for each network: which servers the running resolver asks for every name, and
/// whether a server that was typed in for this network is among them. `usual` is the name of the
/// server Nizho sets.
fn entries(usual: &str, resolvectl: &str, networks: &[Network]) -> Vec<Entry> {
    let scopes = scopes(resolvectl);
    let usual_asked = global_routes_all(resolvectl);
    let list = |servers: &[IpAddr]| {
        let mut out: Vec<String> = Vec::new();
        // The same server on two networks is one server, and so are two addresses of one name.
        for s in servers.iter().map(|s| networks.iter().find_map(|n| n.names.get(s).cloned()).unwrap_or_else(|| s.to_string())) {
            if !out.contains(&s) { out.push(s); }
        }
        out.join(", ")
    };
    let yes = |b: bool| if b { "yes" } else { "no" }.to_string();
    // The networks' own servers, and whether anything else, such as a VPN, takes every name too.
    let (mut own, mut other) = (Vec::new(), false);
    // A connection beside them that has DNS servers, such as a VPN for its own domain, answers
    // for its own names. Then nobody may say that no other server is asked.
    let mut beside = false;
    // By device: the network's own servers that are asked, and whether over TLS.
    let mut here: BTreeMap<&str, (String, bool)> = BTreeMap::new();
    for s in scopes.iter().filter(|s| s.name.is_some() && s.has_dns && s.uses_dns != Some(false)) {
        let allowed = networks.iter().any(|n| Some(&n.dev) == s.name.as_ref()
            && ((!s.strict && n.allowed) || n.alone.as_ref().is_some_and(|t| t.is_on(s))));
        if allowed && s.asks_all() {
            own.extend(s.servers.iter().copied());
            here.insert(s.name.as_deref().unwrap_or_default(), (list(&s.servers), s.strict));
        } else {
            beside = true;
            other |= s.asks_all();
        }
    }
    let alone = !own.is_empty() && !usual_asked && !beside;
    let asked: Vec<IpAddr> = scopes.iter().filter(|s| s.asks_all()).flat_map(|s| s.servers.iter().copied()).collect();
    let in_use: Vec<String> = usual_asked.then(|| usual.to_string()).into_iter().chain(Some(list(&asked)).filter(|l| !l.is_empty())).collect();
    networks.iter().map(|n| {
        let unused: Vec<IpAddr> = n.typed.iter().filter(|t| !asked.contains(t)).copied().collect();
        let used = unused.is_empty();
        let chosen = n.allowed || !n.typed.is_empty();
        let mine = here.get(n.dev.as_str());
        Entry {
            id: "dns", scope: n.uuid.clone(), label: n.name.clone(), default: usual.to_string(), in_use: in_use.join(", "), chosen,
            // While a VPN takes the names, a typed server is not asked and nothing is wrong.
            state: if !chosen { Is::Right } else if used || other { Is::Changed } else { Is::Attention },
            more: [
                ("typed", list(&n.typed)), ("typed_used", if n.typed.is_empty() { String::new() } else { yes(used) }),
                ("typed_unused", list(&unused)), ("own", list(&own)), ("usual", yes(usual_asked)), ("other", yes(other)), ("alone", yes(alone)),
                ("dev", n.dev.clone()), ("here", if n.alone.is_some() { "typed" } else if n.allowed { "allowed" } else { "" }.to_string()),
                // This network's own part of `own`, and whether it is asked over TLS.
                ("here_own", mine.map(|m| m.0.clone()).unwrap_or_default()), ("encrypted", mine.map(|m| yes(m.1)).unwrap_or_default()),
                // The typed ones as nmcli takes them, and whether over TLS, for the question after going back a version.
                ("again", n.alone.as_ref().map(|t| {
                    let servers = t.servers.each_ref().map(|s| s.as_deref().unwrap_or_default());
                    format!("{} {} {}", servers[0], servers[1], if t.tls == "yes" { "tls" } else { "plain" })
                }).unwrap_or_default()),
                // Typed in, but the network's announced servers were not switched off.
                ("automatic", yes(!n.typed.is_empty() && n.alone.is_none())),
            ].into(),
        }
    }).collect()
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
    without_links(resolvectl, &unused)
}

/// The resolver's status without the sections of these links.
fn without_links(resolvectl: &str, links: &BTreeSet<String>) -> String {
    if links.is_empty() { return resolvectl.to_string(); }
    let mut skip = false;
    resolvectl.split_inclusive('\n').filter(|line| {
        if is_header(line) { skip = link_of(line).is_some_and(|n| links.contains(n)); }
        !skip
    }).collect()
}

/// What one check found.
struct Reading {
    status: DnsStatus,
    excepted: Option<BTreeSet<String>>,
    paused: BTreeMap<String, String>,
    /// Which server is asked on each network, for people (record.rs).
    entries: Vec<Entry>,
}

/// Turns the resolver's status into nizhod's DNS status. `normal` and `vpn_form` say which of
/// the two resolver files is in place; `vpn` are the VPN links from `follow_vpn`.
/// Adds to the entries which network decides, and whether more than one server is asked for every name
/// although one is to be. Only where a person chose something: Nizho's own server on all is right.
fn say_who_decides(entries: &mut [Entry], decides: Option<&str>) {
    let several = entries.len() > 1;
    let chosen = entries.iter().any(|e| !e.more["here"].is_empty());
    let own: Vec<String> = entries.iter().filter(|e| !e.more["here_own"].is_empty()).map(|e| e.more["dev"].clone()).collect();
    let usual = entries.iter().any(|e| e.more["usual"] == "yes");
    let beside = chosen && !own.is_empty() && (usual || own.iter().any(|d| Some(d.as_str()) != decides));
    for e in entries {
        let here = !e.more["here"].is_empty();
        if several && chosen {
            let word = match decides { None => "unknown", Some(d) if d == e.more["dev"] => "yes", Some(_) => "no" };
            e.more.insert("decides", word.into());
            if here && word == "no" { e.state = Is::Changed; }
            if here && word == "unknown" { e.state = Is::Attention; }
        }
        if here && beside {
            e.more.insert("beside_network", "yes".into());
            e.state = Is::Attention;
        }
    }
}

async fn read_status(nmcli: &str, probe: &dyn NmProbe, text: &str, normal: bool, vpn_form: bool, stub: bool, vpn: &BTreeSet<String>) -> Reading {
    let mut r = Reading { status: DnsStatus::Degraded, excepted: None, paused: BTreeMap::new(), entries: Vec::new() };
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

/// The same while only the servers typed into a network are asked on the links `typed`. `ours`: one
/// of our resolver files is in place and programs ask the resolver. Encrypted only when every
/// server that is asked is asked over TLS. Otherwise the same status as where unencrypted DNS is
/// allowed: chosen for this network, and nothing to repair.
async fn read_status_with_typed(nmcli: &str, probe: &dyn NmProbe, text: &str, ours: bool, vpn: &BTreeSet<String>, typed: &BTreeSet<String>) -> Reading {
    let mut r = Reading { status: DnsStatus::Degraded, excepted: None, paused: BTreeMap::new(), entries: Vec::new() };
    let known: BTreeSet<String> = vpn.union(typed).cloned().collect();
    let scopes = scopes(text);
    if !ours || !scopes.iter().any(|s| s.name.is_none() && s.has_dns && s.strict) { return r; }
    let others = scopes.iter().any(|s| s.has_dns && !s.strict && s.name.as_ref().is_some_and(|n| !known.contains(n)));
    if others {
        // Beside a network where unencrypted DNS is allowed or paused.
        let Some(links) = classify_plaintext_links(nmcli, probe, text, &known).await else { return r };
        r.status = if links.paused.is_empty() { DnsStatus::ForcedPlaintext } else { DnsStatus::PausedForSignIn };
        (r.excepted, r.paused) = (Some(links.excepted), links.paused);
        return r;
    }
    r.excepted = Some(BTreeSet::new());
    r.status = if strict_tls_scopes(text) { DnsStatus::Encrypted } else { DnsStatus::ForcedPlaintext };
    r
}

#[async_trait::async_trait]
impl AsyncEnforcer for DnsEnforcer {
    fn name(&self) -> &'static str { "dns" }

    async fn enforce(&self) -> Result<(), NizhodError> {
        let before = std::fs::read_to_string(RESOLVED_CONF).ok();
        // With the IPv6 address, from an earlier run: the resolver is not restarted for it, the check decides.
        if before.as_deref().and_then(|b| self.form(b)).is_some_and(|(_, six)| six) { self.only_ipv6.store(true, std::sync::atomic::Ordering::SeqCst); }
        let expected = self.conf_content(self.vpn_mode.load(std::sync::atomic::Ordering::SeqCst));
        let changed = before.as_ref() != Some(&expected);
        std::fs::create_dir_all("/etc/systemd/resolved.conf.d")?;
        if changed { super::write_whole(Path::new(RESOLVED_CONF), &expected)?; }
        let running = crate::command::run("systemctl", &["is-active", "--quiet", "systemd-resolved"]).await.is_ok();
        if changed || !running {
            crate::command::run("systemctl", &["restart", "systemd-resolved"]).await?;
        }
        if changed { self.file_put_back(before.as_deref()); }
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
        let mut entries = Vec::new();
        let status = match crate::command::run("resolvectl", &["--no-pager", "status"]).await {
            Ok(out) => {
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                let (r, ours) = self.check(&system_tools(), stub, text).await;
                configured = ours;
                excepted = r.excepted;
                entries = r.entries;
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
        // Asked of NetworkManager itself, not taken from the status: a pause has to end also
        // while the status is something else (a second link in the clear, a broken resolver).
        let running = running_pauses("nmcli", self.probe.as_ref()).await;
        let known = running.is_some();
        paused_links.extend(running.unwrap_or_default());
        // Not a pause: the running connection is set to the server typed in there.
        paused_links.retain(|_, dev| !self.typed_set.lock().unwrap_or_else(|p| p.into_inner()).contains_key(dev));
        if known || !paused_links.is_empty() { self.lift_pause_when_online("nmcli", &paused_links).await; }
        // Whether Quad9 can be reached matters only while it is asked.
        let usual = status.is_encrypted() && only_own_servers(&entries).is_none();
        let _ = self.reach_check(state, usual, Instant::now()).await;
        let _ = self.test_own_server(state, &entries, Instant::now());
        // The state first, then the tracker (the same order as the background
        // check), so a result stored meanwhile is not overwritten by an older one.
        let mut st = state.write().await;
        let found = self.reach.lock().unwrap_or_else(|p| p.into_inner()).result();
        st.dns_status = match (status, found) {
            (DnsStatus::Encrypted, Some(r)) => r.into(),
            (other, _) => other,
        };
        st.settings.retain(|e| !matches!(e.id, "dns" | "dns-vpn"));
        st.settings.extend(entries);
        self.own_test.lock().unwrap_or_else(|p| p.into_inner()).mark(&mut st.settings);
        *self.last_status.lock().unwrap_or_else(|p| p.into_inner()) = Some(st.dns_status.clone());
        drop(st);
        // After an update: networks the user already allowed to use their own DNS get the
        // catch-all domain too, as the dashboard now gives them. Tried at every check until it
        // works, because NetworkManager may not answer yet early in the boot.
        if configured {
            route_user_exceptions_once("nmcli", Path::new(EXCEPTIONS_ROUTED)).await;
        }
    }

    fn finding(&self) -> Option<String> {
        self.finding_with(&std::fs::read_to_string(RESOLVED_CONF).unwrap_or_default())
    }

    /// Every good status needs our file in place and an answer from the running resolver.
    fn check_covers_repair(&self) -> bool { true }
}

impl DnsEnforcer {
    /// The status, when the resolver answered and `conf` is one of our files.
    fn finding_with(&self, conf: &str) -> Option<String> {
        let status = self.last_status.lock().unwrap_or_else(|p| p.into_inner()).clone()?;
        (self.form(conf).is_some() && status != DnsStatus::Error).then(|| format!("{status:?}"))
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

/// Every network connection in use whose running setting is "no" while its saved profile is
/// not: a pause, whoever made it and whenever nizhod started. A VPN's own link is left to
/// `follow_vpn`, and a saved "no" is the user's exception and stays. None when NetworkManager gave no
/// answer: a pause that goes on is then not taken for one that ended and starts to count again.
async fn running_pauses(nmcli: &str, probe: &dyn NmProbe) -> Option<BTreeMap<String, String>> {
    let mut paused = BTreeMap::new();
    let out = crate::command::run(nmcli, &["-g", "UUID,TYPE,DEVICE", "connection", "show", "--active"]).await.ok()?;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut f = line.trim().splitn(3, ':');
        let (Some(uuid), Some(kind), Some(dev)) = (f.next(), f.next(), f.next()) else { continue };
        if !NETWORK_TYPES.contains(&kind) || dev.is_empty() || probe.applied_dns_over_tls(dev).await != Some(0) { continue; }
        let out = crate::command::run(nmcli, &["-g", "connection.dns-over-tls", "connection", "show", "uuid", uuid]).await.ok()?;
        if is_user_exception(&String::from_utf8_lossy(&out.stdout)) { continue; }
        paused.insert(connection_name(nmcli, dev).await, dev.to_string());
    }
    Some(paused)
}

/// Connection types that are a network of their own, not a tunnel over one.
const NETWORK_TYPES: [&str; 9] = ["802-11-wireless", "802-3-ethernet", "gsm", "cdma", "bluetooth", "vlan", "bond", "bridge", "team"];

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
        let conn = connection_name(nmcli, dev).await;
        // By its number: two networks can have one name, and nmcli takes a name like "uuid" for a word of its own.
        let uuid = connection_uuid(nmcli, dev).await.filter(|u| !u.is_empty())?;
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
        NETWORK_TYPES.contains(&kind).then_some((uuid, dev))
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
/// `default_route`: names that no scope claims are sent to it.
/// `servers`: the addresses after "DNS Servers:". `domains`: the words after "DNS Domain:".
#[derive(PartialEq)]
struct Scope { name: Option<String>, strict: bool, default_route: bool, has_dns: bool, routes_all: bool, uses_dns: Option<bool>, servers: Vec<IpAddr>, domains: Vec<String> }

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
    // So does a long list of servers.
    let mut in_servers = false;
    for line in text.lines() {
        let more = goes_on(line);
        if is_header(line) {
            (in_domains, in_servers) = (false, false);
            if let Some(s) = cur.take() { out.push(s); }
            let name = link_of(line).map(String::from);
            // A section that is neither is left out, and never taken for Global.
            if name.is_none() && line.trim_end() != "Global" { continue; }
            cur = Some(Scope { name, strict: false, default_route: false, has_dns: false, routes_all: false, uses_dns: None, servers: Vec::new(), domains: Vec::new() });
        } else if let Some(s) = cur.as_mut() {
            let line = line.trim();
            let named = |name: &str| line.strip_prefix(name).filter(|_| !more);
            if let Some(p) = named("Protocols:") {
                s.strict = p.split_whitespace().any(|v| v == "+DNSOverTLS");
                s.default_route = p.split_whitespace().any(|v| v == "+DefaultRoute");
            }
            if let Some(v) = named("DNS Servers:") {
                s.has_dns = !v.trim().is_empty();
            }
            let servers = named("DNS Servers:");
            let found: Vec<_> = servers.unwrap_or(line).split_whitespace().map(server_address).collect();
            in_servers = servers.is_some() || (in_servers && (more || found.iter().all(Option::is_some)));
            if in_servers { s.servers.extend(found.into_iter().flatten()); }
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
    fn a_resolver_that_does_not_answer_holds_no_repair_back() {
        let e = DnsEnforcer::new(&Config::default());
        let (ours, theirs) = (e.conf_content(false), "[Resolve]\n");
        for (status, conf, held) in [
            (DnsStatus::Degraded, ours.as_str(), true),
            (DnsStatus::Error, ours.as_str(), false),
            (DnsStatus::Degraded, theirs, false),
        ] {
            *e.last_status.lock().unwrap() = Some(status.clone());
            assert_eq!(e.finding_with(conf).is_some(), held, "{status:?} {conf}");
        }
    }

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
        // The notices and the pages quote these words: a mark in a name must not turn what comes after it around.
        assert_eq!(shown("Cafe\u{202e}\u{2067} x\u{200f}"), "Cafe x");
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
        fn with_search(table: &[(&str, &str, &str)], search: &str) -> Self { Self::with_servers(table, search, "") }
        /// `typed` are the DNS servers in every saved profile, as nmcli prints IPv4 and IPv6 ones.
        fn with_servers(table: &[(&str, &str, &str)], search: &str, typed: &str) -> Self { Self::acting(table, search, typed, None) }
        /// `acts`: a folder in which "device modify" and "device reapply" write what they were called with
        /// to nm-calls and put the file links-modify or links-reapply in place of links, as the resolver
        /// sees it afterwards. "general reload" does the same with links-reload.
        fn acting(table: &[(&str, &str, &str)], search: &str, typed: &str, acts: Option<&Path>) -> Self {
            Self::full(table, search, typed, ["no", "no"], ["auto", "auto"], acts)
        }
        /// `ignored`: automatic DNS is off, for IPv4 and IPv6.
        fn full(table: &[(&str, &str, &str)], search: &str, typed: &str, ignored: [&str; 2], methods: [&str; 2], acts: Option<&Path>) -> Self {
            use std::os::unix::fs::PermissionsExt;
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "nizhod-fake-nmcli-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            ));
            // Called as: -g GENERAL.CONNECTION device show DEV
            //        or: -g GENERAL.CON-UUID device show DEV
            //        or: -g connection.dns-over-tls connection show uuid UUID
            //        or: -g PROFILE_FIELDS connection show uuid UUID (one value per line)
            // As the real one, -g writes a ":" in a name as "\:".
            let mut script = String::from("#!/bin/sh\n");
            if let Some(dir) = acts.map(Path::display) {
                script.push_str(&format!("case \"$1\" in device|general) true ;; *) false ;; esac && {{ echo \"$*\" >> '{dir}/nm-calls'; [ -e '{dir}/nm-fails' ] && exit 1; [ -e '{dir}/links-'$2 ] && cp '{dir}/links-'$2 '{dir}/links'; exit 0; }}\n"));
            }
            script.push_str("case \"$2|$5|$6\" in\n");
            let mut others = String::new();
            for (dev, conn, value) in table {
                let shown = conn.replace('\\', "\\\\").replace(':', "\\:").replace('\'', "'\\''");
                script.push_str(&format!("'GENERAL.CONNECTION|{dev}|') printf '%s\\n' '{shown}' ;;\n"));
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
                script.push_str(&format!("'ipv4.dns-search,ipv6.dns-search|uuid|uuid-{dev}') printf '%s\\n' '{search}' '' ;;\n"));
                let (typed4, typed6) = typed.split_once(' ').unwrap_or((typed, ""));
                script.push_str(&format!("'{PROFILE_FIELDS}|uuid|uuid-{dev}') printf '%s\\n' '{value}' '{search}' '' '{typed4}' '{typed6}' {} '{}' ;;\n",
                    if PROFILE_FIELDS.contains("method") { format!("{} {} {} {}", ignored[0], ignored[1], methods[0], methods[1]) } else { String::new() }, shown));
            }
            script.push_str(&format!("'-f|show|') printf 'GENERAL.IP-IFACE:lo\\nGENERAL.CON-UUID:u-lo\\n\\nGENERAL.IP-IFACE:\\nGENERAL.CON-UUID:\\n\\n{}' ;;\n", others.replace('\n', "\\n")));
            script.push_str("'UUID,TYPE|--active|') cat \"$0.active\" 2>/dev/null; true ;;\n");
            script.push_str("'IP4.ADDRESS,IP6.ADDRESS|tun0|') printf '10.20.0.2/24 | 10.20.0.3/24\\nfe80\\\\:\\\\:1/64\\n' ;;\n");
            script.push_str("'connection.dns-over-tls,IP4.ADDRESS,IP6.ADDRESS|uuid|office') cat \"$0.office\" ;;\n");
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

    #[tokio::test]
    async fn a_network_is_looked_up_by_its_number_not_by_its_name() {
        // Two saved networks with one name, as two access points can have: only the first may use its own DNS.
        // Asked by name, nmcli answers for both or for the first.
        let nm = FakeNmcli::new(&[("wlp2s0", "Home", "no"), ("enp1s0", "Home", "-1 (default)")]);
        assert_eq!(user_exception_connections(nm.path(), &format!("{GLOBAL}{WIRED}")).await, None);
        assert_eq!(user_exception_connections(nm.path(), &format!("{GLOBAL}{WIFI}")).await, set(&["Home"]));
        // The real nmcli takes these for words of its own: "connection show uuid" is not a network's name.
        let nm = FakeNmcli::new(&[("wlp2s0", "uuid", "no")]);
        std::fs::write(&nm.0, std::fs::read_to_string(&nm.0).unwrap().replace("'connection.dns-over-tls|uuid|')", "'never')")).unwrap();
        assert_eq!(user_exception_connections(nm.path(), &format!("{GLOBAL}{WIFI}")).await, set(&["uuid"]));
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
        let t0 = Duration::from_secs(5);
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
        let t0 = Duration::from_secs(5);
        let mut t = PauseTracker::default();
        assert!(!t.note_full("Cafe", true, t0));
        assert!(!t.note_full("Cafe", true, t0 + Duration::from_secs(1)));
        assert!(t.note_full("Cafe", true, t0 + Duration::from_secs(60)));
    }

    #[test]
    fn each_paused_connection_is_counted_on_its_own() {
        let t0 = Duration::from_secs(5);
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
        for (dev, uevent) in [("wg9", "DEVTYPE=wireguard\nINTERFACE=wg9\n"), ("tun0", "INTERFACE=tun0\n"), ("ovpn0", "DEVTYPE=ovpn\nINTERFACE=ovpn0\n"),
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
        for form in [&normal, &vpn] {
            assert!(form.starts_with("[Resolve]\n") && form.contains("\nLLMNR=no\nMulticastDNS=no\n"), "both announce nothing in both forms: {form}");
        }
        // Ours, and which: what is not is left to enforce.
        assert_eq!((e.form(&normal), e.form(&vpn)), (Some((false, false)), Some((true, false))));
        assert_eq!((e.form("[Resolve]\nDNS=192.0.2.1\n"), e.form("")), (None, None));
    }

    impl ResolvedBench {
        /// Default routes as in /proc/net, and the kernel's own entry that says there is none.
        fn ways(&self, four: bool, six: bool) {
            let zero = "0".repeat(32);
            std::fs::write(self.dir.join("route"), format!("Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\nwlp2s0\t0032A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0\n{}",
                if four { "wlp2s0\t00000000\t0132A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n" } else { "" })).unwrap();
            std::fs::write(self.dir.join("ipv6_route"), format!("{}{zero} 00 {zero} 00 {zero} ffffffff 00000001 00000000 00200200       lo\n",
                if six { format!("{zero} 00 {zero} 00 fe800000000000000000000000000001 00000258 00000001 00000000 00000003   wlp2s0\n") } else { String::new() })).unwrap();
        }
        fn file(&self) -> String { std::fs::read_to_string(&self.conf).unwrap() }
    }
    const BOTH: &str = "\nDNS=9.9.9.9#dns.quad9.net 2620:fe::fe#dns.quad9.net\n";
    const FOUR: &str = "\nDNS=9.9.9.9#dns.quad9.net\n";

    /// Seen on 30 December 2026: on a network with IPv6 only, the resolver had only an IPv4 address to ask.
    #[tokio::test]
    async fn on_a_network_with_ipv6_only_the_server_has_its_ipv6_address_too() {
        let mut b = ResolvedBench::new("six");
        b.e.ipv4_wait = Duration::ZERO;
        let nm = vpn_and_wifi("-1 (default)");
        assert!(include_str!("../../99-nizhod-dot.conf").contains(FOUR), "the shipped file");
        for (four, six, file, address, reloads) in [
            (true, true, FOUR, "9.9.9.9", 0), (true, false, FOUR, "9.9.9.9", 0),
            (false, true, BOTH, "2620:fe::fe", 1), (false, true, BOTH, "2620:fe::fe", 0),
            // The network is gone for a moment: nothing is written for that.
            (false, false, BOTH, "2620:fe::fe", 0),
            // Another network, where IPv6 can lead nowhere.
            (true, true, FOUR, "9.9.9.9", 1), (false, false, FOUR, "9.9.9.9", 0),
        ] {
            b.ways(four, six);
            let _ = std::fs::remove_file(b.dir.join("calls"));
            assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted, "{four} {six}");
            assert!(b.file().contains(file), "{four} {six}: {}", b.file());
            assert_eq!(b.systemctl_calls(), vec!["reload-or-restart systemd-resolved"; reloads], "{four} {six}");
            assert_eq!(b.e.address(), address, "what the test connection goes to");
            assert!(b.e.finding_with(&b.file()).is_none_or(|f| f == "Encrypted"));
        }
    }

    #[tokio::test]
    async fn the_ipv6_address_stays_with_a_vpn_and_never_joins_another_server() {
        let mut b = ResolvedBench::office("sixvpn", "");
        b.e.ipv4_wait = Duration::ZERO;
        b.ways(false, true);
        let nm = vpn_and_wifi("-1 (default)");
        b.links(&format!("{WIFI_STRICT}{VPN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert!(b.file().contains(BOTH) && b.file().contains("\nDomains=\n"));
        b.links(WIFI_STRICT);
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert!(b.file().contains(BOTH) && b.file().contains("\nDomains=~.\n"));
        // A file of ours from an earlier run or in another form is Nizho's own doing.
        assert_eq!([(false, true), (true, true)].map(|(v, s)| b.e.form(&b.e.written(v, s))), [Some((false, true)), Some((true, true))]);
        // A server written into nizhod.toml is the only one, also Quad9's others.
        for (server, name) in [("192.0.2.1", "dns.example.net"), ("9.9.9.11", "dns11.quad9.net"), ("2620:fe::fe", "dns.quad9.net")] {
            let mut cfg = Config::default();
            (cfg.dns.server, cfg.dns.tls_name) = (server.into(), name.into());
            let e = DnsEnforcer::with_log(&cfg, Arc::new(|_, _, _| {}));
            e.only_ipv6.store(true, std::sync::atomic::Ordering::SeqCst);
            assert!(e.conf_content(false).contains(&format!("\nDNS={server}#{name}\n")));
            assert_eq!(e.address(), server);
        }
    }

    #[tokio::test]
    async fn ipv4_that_comes_a_moment_after_ipv6_is_waited_for() {
        let mut b = ResolvedBench::new("sixfirst");
        b.e.ipv4_wait = Duration::from_secs(20);
        b.ways(false, true);
        let nm = vpn_and_wifi("-1 (default)");
        let later = async { tokio::time::sleep(Duration::from_millis(600)).await; b.ways(true, true); };
        let (status, ()) = tokio::join!(b.check(nm.path()), later);
        assert!(status == DnsStatus::Encrypted && b.file().contains(FOUR) && b.systemctl_calls().is_empty());
    }

    #[test]
    fn only_a_tunnel_device_with_dns_servers_and_the_catch_all_domain_is_a_vpn() {
        let sys = fake_sys("links");
        assert_eq!(vpn_names(&format!("{GLOBAL_ALL}{WIFI_STRICT}{VPN_PLAIN}"), &sys), ["wg9"]);
        for dev in ["tun0", "ovpn0"] { assert_eq!(vpn_names(&format!("{GLOBAL_ALL}{}", VPN_PLAIN.replace("wg9", dev)), &sys), [dev]); }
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
        let tools = Tools { nmcli: nm.path(), resolvectl: &resolvectl, systemctl: &systemctl, conf: &conf, sys: &sys, routes: Path::new("/nonexistent"), ip: "/nonexistent/ip", endings: Path::new("/nonexistent") };
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let e = DnsEnforcer::with_log(&Config::default(), Arc::new(move |_, ev, msg| sink.lock().unwrap().push(format!("{ev}|{msg}"))));
        let calls = || std::fs::read_to_string(&record).unwrap_or_default();
        std::fs::write(&conf, e.conf_content(false)).unwrap();

        // No VPN, a VPN without DNS, and a Wi-Fi network announcing the catch-all domain: nothing happens.
        for text in [format!("{GLOBAL_ALL}{WIFI_STRICT}"),
            format!("{GLOBAL_ALL}Link 7 (wg9)\n Protocols: +DefaultRoute +DNSOverTLS\n"),
            format!("{GLOBAL_ALL}{}", VPN_PLAIN.replace("wg9", "wlp2s0"))] {
            let (names, _) = e.follow_vpn(&tools, text, &[]).await;
            assert!(names.is_empty());
        }
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), e.conf_content(false));
        assert_eq!(calls(), "", "no reload, nothing set");

        // The VPN comes up with its own server and the catch-all domain; its link still uses TLS.
        std::fs::write(dir.join("status"), format!("{GLOBAL}{WIFI_STRICT}{VPN_PLAIN}")).unwrap();
        let up = format!("{GLOBAL_ALL}{WIFI_STRICT}{}", VPN_PLAIN.replace("-DNSOverTLS", "+DNSOverTLS"));
        let (names, text) = e.follow_vpn(&tools, up.clone(), &[]).await;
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
        let (names, _) = e.follow_vpn(&tools, format!("{GLOBAL}{WIFI_STRICT}{VPN_PLAIN}"), &[]).await;
        assert_eq!(names.len(), 1);
        assert_eq!(calls(), before);

        // The VPN is gone: the catch-all domain is back at once.
        std::fs::write(dir.join("status"), format!("{GLOBAL_ALL}{WIFI_STRICT}")).unwrap();
        let (names, text) = e.follow_vpn(&tools, format!("{GLOBAL}{WIFI_STRICT}"), &[]).await;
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
        let tools = Tools { nmcli: nm.path(), resolvectl: &resolvectl, systemctl: &systemctl, conf: &conf, sys: &sys, routes: Path::new("/nonexistent"), ip: "/nonexistent/ip", endings: Path::new("/nonexistent") };
        let (names, _) = e.follow_vpn(&tools, up.clone(), &[]).await;
        assert!(names.is_empty());
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), "[Resolve]\nDNS=192.0.2.1\n");
        assert!(!record.exists());

        // Our file: switched, but the saved connection asks for TLS, so the link keeps it.
        std::fs::write(&conf, e.conf_content(false)).unwrap();
        let (names, _) = e.follow_vpn(&tools, up.clone(), &[]).await;
        assert_eq!(names.len(), 1);
        let calls = std::fs::read_to_string(&record).unwrap();
        assert!(!calls.contains("dnsovertls"), "{calls}");

        // The reload fails: the old file is put back and nothing is claimed.
        std::fs::write(&conf, e.conf_content(false)).unwrap();
        let tools = Tools { systemctl: "/nonexistent/systemctl", ..tools };
        let (names, _) = e.follow_vpn(&tools, up, &[]).await;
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
            Tools { nmcli, resolvectl: &self.resolvectl, systemctl: &self.systemctl, conf: &self.conf, sys: &self.sys, routes: &self.dir, ip: "/nonexistent/ip", endings: Path::new("/nonexistent") }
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
        let (names, _) = b.e.follow_vpn(&b.tools(nm.path()), up.clone(), &[]).await;
        assert_eq!(names.len(), 1);
        assert!(!b.calls().contains("dnsovertls"), "{}", b.calls());
        // NetworkManager cannot be asked: the link is left alone.
        let c = VpnBench::new("nonm");
        std::fs::write(&c.conf, c.e.conf_content(false)).unwrap();
        std::fs::write(c.dir.join("status"), &up).unwrap();
        let (names, _) = c.e.follow_vpn(&c.tools("/nonexistent/nmcli"), up.clone(), &[]).await;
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
        b.e.follow_vpn(&b.tools(nm.path()), up, &[]).await;
        assert!(b.calls().contains("resolvectl dnsovertls wg9 no\n"));
        // The tunnel stays up with only its own domain.
        let split = VPN_PLAIN.replace("~.", "corp.example");
        std::fs::write(b.dir.join("status"), format!("{GLOBAL_ALL}{WIFI_STRICT}{split}")).unwrap();
        let (names, _) = b.e.follow_vpn(&b.tools(nm.path()), format!("{GLOBAL}{WIFI_STRICT}{split}"), &[]).await;
        assert!(names.is_empty());
        assert_eq!(std::fs::read_to_string(&b.conf).unwrap(), b.e.conf_content(false));
        assert!(b.calls().contains("resolvectl dnsovertls wg9 yes\n"), "{}", b.calls());
        // Once, and never for a link nizhod did not change.
        let before = b.calls();
        b.e.follow_vpn(&b.tools(nm.path()), format!("{GLOBAL_ALL}{WIFI_STRICT}{split}"), &[]).await;
        assert_eq!(b.calls(), before);
    }

    // ---- the running resolver, not only its file ----

    /// A stand-in systemd-resolved that keeps its global domains in a flag file and treats its
    /// file as 259 does (resolved-manager.c manager_dispatch_reload_signal, resolved-conf.c
    /// config_parse_search_domains): on a reload "Domains=~." adds the domain, an empty
    /// "Domains=" clears the list and a missing line changes nothing; a restart reads the file
    /// from nothing. `resolvectl status` prints the Global scope from the flag, then `links`.
    /// The files `reload-keeps` and `restart-keeps` make it ignore that step.
    /// With the file `obeys`, "dnsovertls" and "default-route" change `links`.
    struct ResolvedBench { dir: std::path::PathBuf, sys: std::path::PathBuf, resolvectl: String, systemctl: String, ip: String,
        endings: std::path::PathBuf, door: Arc<Door>,
        conf: std::path::PathBuf, e: DnsEnforcer, events: Arc<Mutex<Vec<String>>> }
    /// The DNS server of a VPN, as nizhod tries it: whether port 853 is open, and whether it answers over TLS.
    #[derive(Default)]
    struct Door { port: std::sync::atomic::AtomicBool, answers: std::sync::atomic::AtomicBool, tried: Mutex<Vec<String>>,
        /// Written while the server is tried: what the resolver says after that.
        meanwhile: Mutex<Option<(std::path::PathBuf, String)>> }
    impl Door {
        fn set(&self, port: bool, answers: bool) {
            self.port.store(port, std::sync::atomic::Ordering::SeqCst);
            self.answers.store(answers, std::sync::atomic::Ordering::SeqCst);
        }
        fn tried(&self) -> Vec<String> { std::mem::take(&mut self.tried.lock().unwrap()) }
    }
    #[async_trait::async_trait]
    impl ReachProbe for Door {
        async fn lookup(&self, _: &str) -> bool { false }
        async fn connect(&self, _: IpAddr) -> bool { false }
        async fn answers(&self) -> bool { false }
        async fn tls_port(&self, servers: &[IpAddr]) -> bool {
            self.tried.lock().unwrap().push(servers.iter().fold("port".to_string(), |t, ip| format!("{t} {ip}")));
            if let Some((file, text)) = self.meanwhile.lock().unwrap().take() { std::fs::write(file, text).unwrap(); }
            self.port.load(std::sync::atomic::Ordering::SeqCst)
        }
        async fn answers_over_tls(&self, dev: &str, domain: &str) -> bool {
            self.tried.lock().unwrap().push(format!("ask {dev} {domain}"));
            self.answers.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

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
                dnsovertls*|default-route*) [ -e '{d}/fails' ] || [ -e \"{d}/fails-$1\" ] && exit 1\n\
                  [ -e '{d}/obeys' ] && awk -v d=\"($2)\" -v w=\"$1\" -v s=\"$3\" '/^Link/ {{ on = index($0, d) }} on && /Protocols/ {{\n\
                    k = w == \"dnsovertls\" ? \"DNSOverTLS\" : \"DefaultRoute\"; sub(\"[+-]\" k, (s == \"no\" ? \"-\" : \"+\") k) }} 1' '{d}/links' > '{d}/links.new' && mv '{d}/links.new' '{d}/links' ;;\n\
                esac\nexit 0\n");
            // "ip -o route get ADDRESS": the file route-ADDRESS, or no way there.
            let ip = format!("#!/bin/sh\ncat '{d}/route-'$4\n");
            let mut paths = Vec::new();
            for (name, body) in [("resolvectl", resolvectl), ("systemctl", systemctl), ("ip", ip)] {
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
            let door = Arc::new(Door::default());
            let e = DnsEnforcer::with_probes(&Config::default(),
                Arc::new(move |_, ev, msg| sink.lock().unwrap().push(format!("{ev}|{msg}"))), Arc::new(NoNm), door.clone(), Duration::from_secs(5));
            let endings = dir.join("endings");
            std::fs::write(&endings, endings::tests::SHORT).unwrap();
            // As after a start without a VPN: the usual file, read by the resolver.
            std::fs::write(&conf, e.conf_content(false)).unwrap();
            std::fs::write(dir.join("global-all"), "").unwrap();
            std::fs::write(dir.join("links"), WIFI_STRICT).unwrap();
            Self { dir, sys, resolvectl: paths.remove(0), systemctl: paths.remove(0), ip: paths.remove(0), endings, door, conf, e, events }
        }
        fn links(&self, text: &str) { std::fs::write(self.dir.join("links"), text).unwrap(); }
        fn flag(&self, name: &str, on: bool) {
            if on { std::fs::write(self.dir.join(name), "").unwrap(); } else { let _ = std::fs::remove_file(self.dir.join(name)); }
        }
        /// What the running stand-in answers now, without a line in `calls`.
        fn running_all(&self) -> bool { self.dir.join("global-all").exists() }
        /// One check as `update_state` makes it: the status is read, then checked.
        async fn check(&self, nmcli: &str) -> DnsStatus { self.read(nmcli).await.status }
        async fn read(&self, nmcli: &str) -> Reading {
            let tools = Tools { nmcli, resolvectl: &self.resolvectl, systemctl: &self.systemctl, conf: &self.conf, sys: &self.sys, routes: &self.dir, ip: &self.ip, endings: &self.endings };
            let out = crate::command::run(&self.resolvectl, &["--no-pager", "status"]).await.unwrap();
            self.e.check(&tools, true, String::from_utf8_lossy(&out.stdout).into_owned()).await.0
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

    /// The entries of one check: (network, typed, used, own servers asked, usual asked, other asked, in use, chosen).
    fn told(r: &Reading) -> Vec<[String; 8]> {
        r.entries.iter().map(|e| {
            let m = e.map();
            assert_eq!((m["id"].as_str(), m["default"].as_str()), ("dns", "dns.quad9.net"));
            let mut out = ["", "typed", "typed_used", "own", "usual", "other", "in_use", "chosen"].map(|k| m.get(k).cloned().unwrap_or_default());
            out[0] = e.label.clone();
            out
        }).collect()
    }

    #[tokio::test]
    async fn a_typed_server_that_is_not_asked_is_reported_as_not_used() {
        // Typed in the network's settings, automatic DNS off. Names still go to the usual server only.
        let nm = FakeNmcli::with_servers(&[("enp1s0", "Home: cable", "-1 (default)")], "", "10.0.2.53");
        let b = ResolvedBench::new("typed");
        b.links(&OTHER.replace("wlp2s0", "enp1s0").replace("192.168.1.1", "10.0.2.53"));
        let r = b.read(nm.path()).await;
        assert_eq!(r.status, DnsStatus::Encrypted, "encrypted, and still not what the person typed");
        assert_eq!(told(&r), [["Home: cable", "10.0.2.53", "no", "", "yes", "no", "dns.quad9.net", "yes"].map(String::from)]);
        assert_eq!((r.entries[0].state, r.entries[0].scope.as_str()), (Is::Attention, "uuid-enp1s0"));

        // Allowed there, so it is the only one asked. A name with ":" is found again.
        let nm = FakeNmcli::with_servers(&[("enp1s0", "Home: cable", "0 (no)")], "~.", "10.0.2.53");
        b.links(OWN);
        let r = b.read(nm.path()).await;
        assert_eq!(r.status, DnsStatus::ForcedPlaintext);
        assert_eq!(r.excepted, set(&["Home: cable"]));
        assert_eq!(told(&r), [["Home: cable", "10.0.2.53", "yes", "10.0.2.53", "no", "no", "10.0.2.53", "yes"].map(String::from)]);
        assert_eq!(r.entries[0].state, Is::Changed);
        // The address was changed in the settings and the running connection still has the old one.
        let nm = FakeNmcli::with_servers(&[("enp1s0", "Home", "0 (no)")], "~.", "10.0.2.54,10.0.2.53 fd00\\:\\:1");
        let r = b.read(nm.path()).await;
        assert_eq!(told(&r), [["Home", "10.0.2.54, 10.0.2.53, fd00::1", "no", "10.0.2.53", "no", "no", "10.0.2.53", "yes"].map(String::from)]);

        // The resolver could not be switched: both are asked, and that is what is said.
        let c = ResolvedBench::new("typed2");
        c.flag("reload-keeps", true);
        c.flag("restart-keeps", true);
        c.links(OWN);
        assert_eq!(told(&c.read(nm.path()).await)[0][3..7], ["10.0.2.53", "yes", "no", "dns.quad9.net, 10.0.2.53"].map(String::from));

        // A VPN takes the names as well. Nothing typed, nothing chosen: the usual entry.
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        assert_eq!(told(&b.read(nm.path()).await)[0][3..7], ["10.0.2.53", "no", "yes", "10.0.2.53, 10.99.0.1"].map(String::from));
        let nm = FakeNmcli::new(&[("wlp2s0", "Cafe", "-1 (default)")]);
        b.links(OTHER);
        let r = b.read(nm.path()).await;
        assert_eq!(told(&r), [["Cafe", "", "", "", "yes", "no", "dns.quad9.net", "no"].map(String::from)]);
        assert_eq!((r.entries[0].state, r.entries[0].map()["origin"].as_str()), (Is::Right, "nizho"));
        // No network, or a status that says nothing about where programs ask: no entry.
        b.links("");
        assert!(b.read(nm.path()).await.entries.is_empty());
    }

    #[tokio::test]
    async fn no_other_server_is_asked_is_only_known_without_a_connection_of_its_own_domains() {
        let nm = FakeNmcli::new(&[("enp1s0", "Home", "0 (no)"), ("wg9", "Work", "-1 (default)")]);
        let b = ResolvedBench::new("alone");
        let get = |r: &Reading, key: &str| r.entries[0].map().get(key).cloned().unwrap_or_else(|| "missing".into());
        b.links(OWN);
        assert_eq!(get(&b.read(nm.path()).await, "alone"), "yes");
        // A VPN for its own domain only: it is asked for those names, so the network's server is not alone.
        let split = VPN_PLAIN.replace("DNS Domain: ~.", "DNS Domain: work.example");
        for vpn in [split.clone(), split.replace("-DNSOverTLS", "+DNSOverTLS"), split.replace(" Current Scopes: DNS\n", ""),
                    split.replace(" DNS Domain: work.example\n", "")] {
            b.links(&format!("{OWN}{vpn}"));
            let r = b.read(nm.path()).await;
            assert_eq!((get(&r, "alone"), get(&r, "usual"), get(&r, "other")), ("no".into(), "no".into(), "no".into()), "{vpn}");
        }
        // One that is not used, or has no server, answers nothing.
        for vpn in [split.replace("Scopes: DNS", "Scopes: none"), split.replace(" DNS Servers: 10.99.0.1\n", "")] {
            b.links(&format!("{OWN}{vpn}"));
            assert_eq!(get(&b.read(nm.path()).await, "alone"), "yes", "{vpn}");
        }
        // The usual server asked as well, or alone, is never "no other server".
        b.links(&format!("{OWN}{OTHER}"));
        assert_eq!(get(&b.read(nm.path()).await, "alone"), "no");
    }

    #[tokio::test]
    async fn everybody_can_read_the_device_but_not_which_network_it_is() {
        let nm = FakeNmcli::with_servers(&[("enp1s0", "Home", "0 (no)"), ("wlp2s0", "Cafe", "-1 (default)")], "~.", "");
        let b = ResolvedBench::new("public");
        b.links(&format!("{OWN}{OTHER}"));
        let r = b.read(nm.path()).await;
        assert_eq!((r.entries[0].label.as_str(), r.entries[0].scope.as_str()), ("Home", "uuid-enp1s0"));
        let seen: Vec<_> = r.entries.iter().map(|e| e.map()).collect();
        assert!(!format!("{seen:?}").contains("Home") && !format!("{seen:?}").contains("uuid"), "{seen:?}");
        let at = |i: usize, key: &str| seen[i].get(key).map(String::as_str).unwrap_or("missing");
        // The two networks are told apart, and which one the permission is for.
        assert_eq!((at(0, "dev"), at(0, "here"), at(1, "dev"), at(1, "here")), ("enp1s0", "allowed", "wlp2s0", ""));
        // A pause for a sign-in page is about the network it was made on.
        let hotel = FakeNmcli::new(&[("enp1s0", "Hotel", "-1 (default)")]);
        let mut b = b;
        b.e = DnsEnforcer::with_log_and_probe(&Config::default(), Arc::new(|_, _, _| {}), Arc::new(FakeProbe { applied: vec![("enp1s0", 0)], device: Mutex::new(vec![]) }));
        b.links(OWN);
        let r = b.read(hotel.path()).await;
        assert_eq!((r.status, r.entries[0].map().get("here").cloned()), (DnsStatus::PausedForSignIn, Some("paused".into())));
    }

    #[tokio::test]
    async fn of_several_typed_servers_only_the_ones_not_asked_are_called_unused() {
        let nm = FakeNmcli::with_servers(&[("enp1s0", "Home", "0 (no)")], "~.", "10.0.2.54,10.0.2.53,10.0.2.55");
        let b = ResolvedBench::new("several");
        b.links(OWN);
        let m = b.read(nm.path()).await.entries[0].map();
        let get = |key: &str| m.get(key).map(String::as_str).unwrap_or("missing");
        assert_eq!((get("typed_used"), get("typed_unused"), get("own")), ("no", "10.0.2.54, 10.0.2.55", "10.0.2.53"));
        // The same server on two networks is one server.
        let two = FakeNmcli::new(&[("enp1s0", "Home", "no"), ("wlp2s0", "Home Wi-Fi", "no")]);
        b.links(&format!("{OWN}{}", OWN.replace("Link 2 (enp1s0)", "Link 3 (wlp2s0)")));
        assert_eq!(b.read(two.path()).await.entries[0].map()["own"], "10.0.2.53");
    }

    #[tokio::test]
    async fn of_two_networks_the_one_that_carries_the_traffic_decides() {
        let mut b = ResolvedBench::new("decides");
        let nm = FakeNmcli::acting(&[("enp1s0", "Home", "0 (no)"), ("wlp2s0", "Cafe", "-1 (default)")], "~.", "", Some(&b.dir));
        let get = |r: &Reading, i: usize, k: &str| r.entries[i].map().get(k).cloned().unwrap_or_default();
        b.links(&format!("{OWN}{OTHER}"));
        b.after(&format!("{OWN_QUIET}{OTHER}"), &format!("{OWN}{OTHER}"));
        // The allowed one: only its server is asked, also for names used over the other.
        b.routes(&["enp1s0", "wlp2s0"]);
        for _ in 0..2 {
            let r = b.read(nm.path()).await;
            assert_eq!((r.status.clone(), b.running_all(), get(&r, 0, "decides"), get(&r, 1, "decides")), (DnsStatus::ForcedPlaintext, false, "yes".into(), "no".into()));
            assert_eq!((get(&r, 0, "beside_network"), r.entries[0].state), (String::new(), Is::Changed));
        }
        assert!(b.nm_calls().is_empty(), "{:?}", b.nm_calls());
        // The other one: only the usual server, encrypted.
        b.routes(&["wlp2s0", "enp1s0"]);
        for _ in 0..2 {
            let r = b.read(nm.path()).await;
            assert_eq!((r.status.clone(), b.running_all(), get(&r, 0, "decides"), get(&r, 0, "own")), (DnsStatus::Encrypted, true, "no".into(), String::new()));
        }
        assert_eq!(b.nm_calls(), ["device modify enp1s0 connection.dns-over-tls yes -ipv4.dns-search ~. -ipv6.dns-search ~."]);
        // nizhod starts again, and the allowed one carries the traffic again.
        b.restart();
        b.routes(&["enp1s0", "wlp2s0"]);
        assert_eq!((b.check(nm.path()).await, b.running_all()), (DnsStatus::ForcedPlaintext, false));
        assert_eq!(b.nm_calls()[1..], ["device reapply enp1s0"]);
        // The other one is paused for its sign-in page: the usual server is asked beside it, as always.
        b.links(&format!("{OWN}{}", OTHER.replace("+DNSOverTLS", "-DNSOverTLS") + " DNS Domain: ~.\n"));
        b.check(nm.path()).await;
        assert!(b.running_all());
    }

    #[tokio::test]
    async fn when_only_one_server_cannot_be_made_sure_it_is_said() {
        let two: &[(&str, &str, &str)] = &[("enp1s0", "Home", "0 (no)"), ("wlp2s0", "Cafe", "-1 (default)")];
        let get = |r: &Reading, k: &str| r.entries[0].map().get(k).cloned().unwrap_or_default();
        // The change is refused: both are asked. Never called encrypted.
        let b = ResolvedBench::new("notsure");
        let nm = FakeNmcli::acting(two, "~.", "", Some(&b.dir));
        b.flag("nm-fails", true);
        b.links(&format!("{OWN}{OTHER}"));
        b.routes(&["wlp2s0", "enp1s0"]);
        for _ in 0..3 {
            let r = b.read(nm.path()).await;
            assert_eq!((r.status.clone(), get(&r, "beside_network"), r.entries[0].state), (DnsStatus::ForcedPlaintext, "yes".into(), Is::Attention));
        }
        assert_eq!(b.nm_calls().len(), 1, "not at every check");
        // Neither carries the traffic: the usual server, and it is said.
        let b = ResolvedBench::new("noroute");
        let nm = FakeNmcli::acting(two, "~.", "", Some(&b.dir));
        b.links(&format!("{OWN}{OTHER}"));
        b.after(&format!("{OWN_QUIET}{OTHER}"), "");
        let r = b.read(nm.path()).await;
        assert_eq!((r.status.clone(), get(&r, "decides"), r.entries[0].state), (DnsStatus::Encrypted, "unknown".into(), Is::Attention));
        // A link beside it that NetworkManager does not know.
        let b = ResolvedBench::new("stranger");
        let nm = FakeNmcli::acting(&two[..1], "~.", "", Some(&b.dir));
        b.routes(&["enp1s0"]);
        b.links(&format!("{OWN}{OTHER}"));
        let r = b.read(nm.path()).await;
        assert_eq!((b.running_all(), get(&r, "beside_network")), (true, "yes".into()));
    }

    #[test]
    fn the_network_that_carries_the_traffic_is_read_from_the_routes() {
        let dir = std::env::temp_dir().join(format!("nizhod-routes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let head = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n";
        let zero = "0".repeat(32);
        let six = |dev: &str, metric: &str| format!("{zero} 00 {zero} 00 fe800000000000000000000000000001 {metric} 00000001 00000000 00000003 {dev:>8}\n");
        let by = |four: &str, v6: &str, devs: &[&str]| {
            std::fs::write(dir.join("route"), format!("{head}{four}")).unwrap();
            std::fs::write(dir.join("ipv6_route"), v6).unwrap();
            carries_traffic(&dir, devs)
        };
        let both = ["enp1s0", "wlp2s0"];
        let wifi = "wlp2s0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n";
        let cable = "enp1s0\t00000000\t0102000A\t0003\t0\t0\t100\t00000000\t0\t0\t0\n";
        let local = "enp1s0\t0002000A\t00000000\t0001\t0\t0\t1\t00FFFFFF\t0\t0\t0\n";
        assert_eq!(by(&format!("{wifi}{local}{cable}"), "", &both).as_deref(), Some("enp1s0"));
        // A route to the network itself is no way out.
        assert_eq!(by(&format!("{local}{wifi}"), "", &both).as_deref(), Some("wlp2s0"));
        // A VPN has the first route and brings no DNS server: the network under it decides.
        let vpn = "tun0\t00000000\t00000000\t0001\t0\t0\t50\t00000000\t0\t0\t0\n";
        assert_eq!(by(&format!("{vpn}{wifi}"), "", &both).as_deref(), Some("wlp2s0"));
        // Only IPv6, with the metric in hexadecimal; the kernel's own line for "unreachable" is on lo.
        assert_eq!(by("", &format!("{}{}{}", six("lo", "ffffffff"), six("wlp2s0", "00000258"), six("enp1s0", "00000064")), &both).as_deref(), Some("enp1s0"));
        assert_eq!(by("", "", &both), None);
        // One network in use decides, also without a way out.
        assert_eq!(by("", "", &both[..1]).as_deref(), Some("enp1s0"));
        assert_eq!(by("", "", &[]), None);
    }

    // ---- a server typed into a network's settings, with automatic DNS off ----

    /// The cable as it comes up: the typed server, asked over TLS and only for the network's names.
    const TYPED: &str = "Link 2 (enp1s0)\n Current Scopes: DNS\n Protocols: +DefaultRoute +DNSOverTLS\n DNS Servers: 10.0.2.53\n";
    const HOME: &[(&str, &str, &str)] = &[("enp1s0", "Home", "-1 (default)")];

    #[tokio::test]
    async fn a_typed_server_is_used_at_once_and_is_the_only_one_asked() {
        let b = ResolvedBench::new("alone4");
        let nm = FakeNmcli::full(HOME, "", "10.0.2.53", ["yes", "no"], ["auto", "auto"], Some(&b.dir));
        b.links(TYPED);
        b.after(OWN, TYPED);
        let r = b.read(nm.path()).await;
        // The router's own IPv6 server goes too, or it would be asked beside the typed one.
        assert_eq!(b.nm_calls(), ["device modify enp1s0 connection.dns-over-tls no ipv4.dns 10.0.2.53 ipv4.ignore-auto-dns yes +ipv4.dns-search ~. \
            ipv6.dns  ipv6.ignore-auto-dns yes +ipv6.dns-search ~."]);
        assert!(!b.running_all(), "the usual server is still asked beside the typed one");
        assert_eq!(r.status, DnsStatus::ForcedPlaintext);
        assert_eq!(r.excepted, set(&[]), "the setting is not the one that allows unencrypted DNS");
        let m = r.entries[0].map();
        assert_eq!(["own", "usual", "typed_used", "alone", "here", "encrypted", "automatic"].map(|k| m[k].as_str()), ["10.0.2.53", "no", "yes", "yes", "typed", "no", "no"]);
        assert_eq!(r.entries[0].state, Is::Changed);
        // It stays so, and nothing is done again.
        for _ in 0..3 { assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext); }
        assert_eq!((b.nm_calls().len(), b.systemctl_calls().len()), (1, 1));

        // The server is taken out again: what is saved comes back, and Quad9 for all names.
        let usual = FakeNmcli::full(HOME, "", "", ["no", "no"], ["auto", "auto"], Some(&b.dir));
        assert_eq!(b.check(usual.path()).await, DnsStatus::Encrypted);
        assert_eq!(b.nm_calls()[1..], ["device reapply enp1s0"]);
        assert!(b.running_all());
        b.check(usual.path()).await;
        assert_eq!(b.nm_calls().len(), 2);

        // On to another network: nothing is left of it there.
        b.links(TYPED);
        b.check(nm.path()).await;
        assert!(!b.running_all());
        b.links(OTHER);
        let other = FakeNmcli::full(&[("wlp2s0", "Cafe", "-1 (default)")], "", "", ["no", "no"], ["auto", "auto"], Some(&b.dir));
        assert_eq!(b.check(other.path()).await, DnsStatus::Encrypted);
        assert!(b.running_all());
        assert_eq!(b.nm_calls().len(), 3);
    }

    /// NetworkManager's number for the running connection.
    struct Version(Arc<Mutex<Option<u64>>>);
    #[async_trait::async_trait]
    impl NmProbe for Version {
        async fn applied_dns_over_tls(&self, _: &str) -> Option<i32> { None }
        async fn device_connectivity(&self, _: &str) -> Option<(u32, u32)> { None }
        async fn connectivity(&self) -> Option<NmReading> { None }
        async fn check_uri(&self) -> Option<String> { None }
        async fn applied_versions(&self, ifaces: &[&str]) -> BTreeMap<String, u64> { self.0.lock().unwrap().map(|v| ifaces.iter().map(|i| (i.to_string(), v)).collect()).unwrap_or_default() }
    }

    type Told = Arc<Mutex<Vec<(String, Option<String>)>>>;
    impl ResolvedBench {
        /// The network's number, and what is told when a value is set back.
        fn hand(&mut self, boot: &str) -> (Arc<Mutex<Option<u64>>>, Told) {
            let (version, told): (_, Told) = (Arc::new(Mutex::new(Some(7))), Arc::default());
            let sink = told.clone();
            self.e.probe = Arc::new(Version(version.clone()));
            self.e.back = Back { record: crate::record::Store::at(&self.dir.join("record.toml")), boot: boot.into(),
                log: Arc::new(move |cat, ev, msg, say| sink.lock().unwrap().push((format!("{cat}/{ev}: {msg}"), say.map(|(say, page)| format!("{say} [{page}]"))))) };
            (version, told)
        }
    }

    const HAND: &str = "Link 2 (enp1s0)\n Current Scopes: DNS\n Protocols: +DefaultRoute -DNSOverTLS\n DNS Servers: 1.1.1.1\n DNS Domain: ~.\n";
    const HAND_LINE: &str = "dns/put-back: The DNS setting in use on \u{201c}Home\u{201d} was changed, so Nizho set it back";
    const HAND_SAY: &str = "The DNS setting in use on \u{201c}Home\u{201d} was changed outside Settings. Nizho set it back, so names are looked up at 10.0.2.53 again. To change it so that it stays, use that network's settings: Wi-Fi in Settings, More network settings. [Wi-Fi]";

    #[tokio::test]
    async fn a_dns_server_changed_by_hand_is_set_back_and_told_once() {
        let mut b = ResolvedBench::new("hand");
        let (_, told) = b.hand("boot-1");
        let told = || std::mem::take(&mut *told.lock().unwrap());
        let typed = |server: &str| FakeNmcli::full(HOME, "", server, ["yes", "no"], ["auto", "auto"], Some(&b.dir));
        let nm = typed("10.0.2.53");
        b.links(TYPED);
        b.after(OWN, TYPED);
        // Nizho's own setting of it.
        for _ in 0..2 { b.check(nm.path()).await; }
        assert_eq!(told(), []);
        // resolvectl dns enp1s0 1.1.1.1
        b.links(HAND);
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        assert_eq!((told(), b.nm_calls().len()), (vec![(HAND_LINE.to_string(), Some(HAND_SAY.to_string()))], 2));
        b.check(nm.path()).await;
        assert_eq!(told(), []);
        for _ in 0..2 {
            b.links(HAND);
            b.check(nm.path()).await;
            assert_eq!(told(), [(HAND_LINE.into(), None)], "only in the list");
            b.check(nm.path()).await;
        }
        // A VPN comes and goes: still told already.
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        b.after(OWN, &format!("{TYPED}{VPN_PLAIN}"));
        for _ in 0..2 { b.check(nm.path()).await; }
        b.links(TYPED);
        for _ in 0..2 { b.check(nm.path()).await; }
        assert_eq!(told(), []);
        b.links(HAND);
        b.check(nm.path()).await;
        assert_eq!(told(), [(HAND_LINE.into(), None)]);
        // It could not be set back: nothing is claimed.
        b.check(nm.path()).await;
        b.flag("nm-fails", true);
        b.links(HAND);
        b.check(nm.path()).await;
        assert_eq!(told(), []);
        b.flag("nm-fails", false);
        // The person typed another server in and the first one again: news again.
        let other = typed("10.0.2.99");
        b.after(&OWN.replace("2.53", "2.99"), TYPED);
        b.links(TYPED);
        for _ in 0..2 { b.check(other.path()).await; }
        b.after(OWN, TYPED);
        for _ in 0..2 { b.check(nm.path()).await; }
        assert_eq!(told(), []);
        b.links(HAND);
        b.check(nm.path()).await;
        assert_eq!(told(), [(HAND_LINE.into(), Some(HAND_SAY.into()))]);
        // NetworkManager says yes and the resolver keeps the other server: nothing is claimed either.
        b.check(nm.path()).await;
        b.after(HAND, TYPED);
        b.links(HAND);
        b.check(nm.path()).await;
        assert_eq!(told(), []);
    }

    #[tokio::test]
    async fn a_dns_server_changed_by_hand_is_set_back_when_networkmanager_sees_no_change() {
        let mut b = ResolvedBench::new("handsame");
        let (_, told) = b.hand("boot-1");
        let nm = FakeNmcli::full(HOME, "", "10.0.2.53", ["yes", "no"], ["auto", "auto"], Some(&b.dir));
        b.links(OWN);
        for _ in 0..2 { b.check(nm.path()).await; }
        // resolvectl dns enp1s0 1.1.1.1. NetworkManager has the right server all the time, so setting it
        // again tells the resolver nothing.
        b.links(HAND);
        b.after(HAND, HAND);
        std::fs::write(b.dir.join("links-reload"), OWN).unwrap();
        for _ in 0..2 { assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext); }
        assert_eq!(b.nm_calls().len(), 2, "{:?}", b.nm_calls());
        assert_eq!(b.nm_calls()[1], "general reload dns-rc");
        assert_eq!(*told.lock().unwrap(), [(HAND_LINE.to_string(), Some(HAND_SAY.to_string()))]);
    }

    #[tokio::test]
    async fn a_typed_server_that_is_not_set_back_is_no_pause_for_a_sign_in_page() {
        struct Off;
        #[async_trait::async_trait]
        impl NmProbe for Off {
            async fn applied_dns_over_tls(&self, _: &str) -> Option<i32> { Some(0) }
            async fn device_connectivity(&self, _: &str) -> Option<(u32, u32)> { None }
            async fn connectivity(&self) -> Option<NmReading> { None }
            async fn check_uri(&self) -> Option<String> { None }
        }
        let mut b = ResolvedBench::new("handpause");
        b.e.probe = Arc::new(Off);
        b.links(HAND);
        b.after(HAND, HAND);
        let typed = FakeNmcli::full(HOME, "", "10.0.2.53", ["yes", "no"], ["auto", "auto"], Some(&b.dir));
        for _ in 0..2 {
            let r = b.read(typed.path()).await;
            assert_eq!((r.status, r.paused.len()), (DnsStatus::Degraded, 0));
            assert_ne!(r.entries[0].map()["here"], "paused");
        }
        // Nothing typed in: a pause, as before.
        let usual = FakeNmcli::full(HOME, "", "", ["no", "no"], ["auto", "auto"], Some(&b.dir));
        let r = b.read(usual.path()).await;
        assert_eq!((r.status, r.paused.len()), (DnsStatus::PausedForSignIn, 1));
    }

    #[tokio::test]
    async fn another_dns_change_than_one_by_hand_is_not_told() {
        let mut b = ResolvedBench::new("nothand");
        let (version, told) = b.hand("boot-1");
        let none = || assert_eq!(*told.lock().unwrap(), []);
        let nm = FakeNmcli::full(&[HOME[0], ("wg9", "Work", "-1 (default)")], "", "10.0.2.53", ["yes", "yes"], ["auto", "auto"], Some(&b.dir));
        b.after(OWN, TYPED);
        // The computer or nizhod starts, also after an update.
        b.links(HAND);
        for _ in 0..2 { b.check(nm.path()).await; }
        none();
        // Another network or the same one again, a pause for its sign-in page, waking from sleep: NetworkManager's number is another.
        for v in [Some(8), None, Some(9)] {
            *version.lock().unwrap() = v;
            b.links(TYPED);
            for _ in 0..2 { b.check(nm.path()).await; }
            none();
        }
        // A VPN with its own DNS takes the names, and gives them back.
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        b.after(OWN, &format!("{TYPED}{VPN_PLAIN}"));
        for _ in 0..2 { assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns); }
        none();
        b.links(TYPED);
        for _ in 0..2 { b.check(nm.path()).await; }
        none();
        // The person took the server out in the network's settings.
        let usual = FakeNmcli::full(HOME, "", "", ["no", "no"], ["auto", "auto"], Some(&b.dir));
        b.after(OWN, TYPED);
        for _ in 0..2 { b.check(usual.path()).await; }
        none();
    }

    #[test]
    fn the_resolver_file_changed_by_hand_is_told_once() {
        use std::sync::atomic::Ordering::SeqCst;
        let mut b = ResolvedBench::new("handfile");
        let (_, told) = b.hand("boot-1");
        let told = || std::mem::take(&mut *told.lock().unwrap());
        let mine = Some("[Resolve]\nDNS=1.1.1.1\n");
        // The first look of this run: what the file was before is not known, an update can bring another.
        b.e.file_put_back(mine);
        b.e.file_put_back(None);
        assert_eq!(told(), []);
        b.e.file_seen.store(true, SeqCst);
        // Nizho's other form, for a VPN.
        for vpn in [false, true] { b.e.file_put_back(Some(&b.e.conf_content(vpn))); }
        assert_eq!(told(), []);
        b.e.file_put_back(mine);
        let line = "dns/put-back: The file with the computer's DNS setting was changed, so Nizho set it back";
        assert_eq!(told(), [(line.to_string(), Some("The file with this computer's DNS setting was changed outside Settings. Nizho set it back. To use a DNS server of your own on a network so that it stays, use that network's settings: Wi-Fi in Settings, More network settings. [Wi-Fi]".to_string()))]);
        b.e.file_put_back(None);
        assert_eq!(told(), [(line.into(), None)]);
    }

    #[tokio::test]
    async fn a_typed_server_with_a_certificate_name_is_asked_over_tls() {
        let b = ResolvedBench::new("alonetls");
        // Beside it one without a name: it would have to be asked in the clear, so it is left out.
        let nm = FakeNmcli::full(HOME, "", "10.0.2.53#dns.example.net,10.0.2.54 fd00\\:\\:53#dns.example.net", ["yes", "yes"], ["auto", "auto"], Some(&b.dir));
        let on = "Link 2 (enp1s0)\n Current Scopes: DNS\n Protocols: +DefaultRoute +DNSOverTLS\n DNS Servers: 10.0.2.53#dns.example.net fd00::53#dns.example.net\n DNS Domain: ~.\n";
        b.links(TYPED);
        b.after(on, TYPED);
        let r = b.read(nm.path()).await;
        assert_eq!(b.nm_calls(), ["device modify enp1s0 connection.dns-over-tls yes ipv4.dns 10.0.2.53#dns.example.net ipv4.ignore-auto-dns yes +ipv4.dns-search ~. \
            ipv6.dns fd00::53#dns.example.net ipv6.ignore-auto-dns yes +ipv6.dns-search ~."]);
        assert_eq!((r.status, b.running_all()), (DnsStatus::Encrypted, false));
        let m = r.entries[0].map();
        assert_eq!(["own", "encrypted", "typed_unused", "alone"].map(|k| m[k].as_str()), ["dns.example.net", "yes", "10.0.2.54", "yes"]);
    }

    #[test]
    fn what_makes_a_typed_server_the_only_one() {
        fn read(tls: &str, servers: [&str; 2], ignored: [&str; 2], methods: [&str; 2]) -> Option<Typed> { Typed::read(tls, servers, ignored, methods) }
        let (yes, no, auto) = (["yes", "yes"], ["no", "no"], ["auto", "auto"]);
        let one = |t: Option<Typed>| t.map(|t| (t.tls, t.servers));
        let plain = Some(("no", [Some("10.0.2.53".to_string()), Some(String::new())]));
        assert_eq!(one(read("-1 (default)", ["10.0.2.53", ""], yes, auto)), plain);
        // The announced servers are not switched off, or nothing is typed: nothing to do.
        for (servers, ignored, methods) in [(["10.0.2.53", ""], no, auto), (["10.0.2.53", ""], ["no", "yes"], auto), (["", ""], yes, auto), (["nonsense", ""], yes, auto),
            // This computer shares its own connection there: the server is what it tells others.
            (["10.0.2.53", ""], yes, ["shared", "auto"]), (["10.0.2.53", ""], yes, ["disabled", "auto"])] {
            assert_eq!(read("-1 (default)", servers, ignored, methods), None, "{servers:?} {ignored:?} {methods:?}");
        }
        // An address set by hand has no announced servers. A kind that is off is left alone.
        assert_eq!(one(read("-1", ["10.0.2.53", ""], no, ["manual", "disabled"])), Some(("no", [Some("10.0.2.53".into()), None])));
        // What the connection itself says about encryption counts.
        for (tls, name, want) in [("0 (no)", "#dns.example.net", "no"), ("2 (yes)", "", "yes"), ("1 (opportunistic)", "", "opportunistic"), ("-1 (default)", "#dns.example.net", "yes"), ("-1 (default)", "#", "no")] {
            assert_eq!(read(tls, [&format!("10.0.2.53{name}"), ""], yes, auto).unwrap().tls, want, "{tls} {name}");
        }
        assert_eq!(read("-1", ["dns+tls://10.0.2.53", ""], yes, auto).unwrap().tls, "yes");
        assert_eq!(read("-1", ["dns+udp://10.0.2.53#x", ""], yes, auto).unwrap().tls, "no");
    }

    #[tokio::test]
    async fn a_typed_server_that_cannot_be_set_leaves_the_usual_one() {
        let b = ResolvedBench::new("alonefail");
        let nm = FakeNmcli::full(HOME, "", "10.0.2.53", ["yes", "yes"], ["auto", "auto"], Some(&b.dir));
        b.links(TYPED);
        b.flag("nm-fails", true);
        for _ in 0..3 {
            let r = b.read(nm.path()).await;
            assert_eq!((r.status, r.entries[0].state, b.running_all()), (DnsStatus::Encrypted, Is::Attention, true));
        }
        assert_eq!(b.nm_calls().len(), 1, "not at every check");
        // A second network that was not allowed. The cable carries the traffic: only its typed server is asked.
        let b = ResolvedBench::new("alonetwo");
        let nm = FakeNmcli::full(&[HOME[0], ("wlp2s0", "Cafe", "-1 (default)")], "", "10.0.2.53", ["yes", "yes"], ["auto", "auto"], Some(&b.dir));
        let nm2 = FakeNmcli::full(&[("wlp2s0", "Cafe", "-1 (default)")], "", "", ["no", "no"], ["auto", "auto"], Some(&b.dir));
        // One stand-in for both: the cable has the typed server, the Wi-Fi nothing.
        let both = join(&nm, &nm2, "uuid-wlp2s0");
        b.links(&format!("{TYPED}{OTHER}"));
        b.after(&format!("{OWN}{OTHER}"), &format!("{TYPED}{OTHER}"));
        b.routes(&["enp1s0", "wlp2s0"]);
        let r = b.read(both.path()).await;
        assert_eq!((r.status, b.running_all()), (DnsStatus::ForcedPlaintext, false));
        assert_eq!(["usual", "alone", "in_use", "decides"].map(|k| r.entries[0].map()[k].clone()), ["no", "no", "10.0.2.53", "yes"]);
        // Now the Wi-Fi does: the cable goes back to what is saved, and only the usual server is asked.
        b.routes(&["wlp2s0", "enp1s0"]);
        for _ in 0..2 {
            let r = b.read(both.path()).await;
            assert_eq!((r.status, b.running_all()), (DnsStatus::Encrypted, true));
            let m = r.entries[0].map();
            assert_eq!((m["decides"].as_str(), m["own"].as_str(), r.entries[0].state), ("no", "", Is::Changed), "nothing is wrong");
        }
        assert_eq!(b.nm_calls()[1..], ["device reapply enp1s0"]);
    }

    #[tokio::test]
    async fn a_vpn_takes_the_typed_server_out_and_it_comes_back() {
        let b = ResolvedBench::new("alonevpn");
        let nm = FakeNmcli::full(&[HOME[0], ("wg9", "Work", "-1 (default)")], "", "10.0.2.53", ["yes", "yes"], ["auto", "auto"], Some(&b.dir));
        b.links(TYPED);
        b.after(OWN, TYPED);
        b.check(nm.path()).await;
        // The VPN starts: the network's link goes back to what is saved, so only the VPN's server has "~.".
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        b.after(OWN, &format!("{TYPED}{VPN_PLAIN}"));
        let r = b.read(nm.path()).await;
        assert_eq!(b.nm_calls()[1..], ["device reapply enp1s0"]);
        assert_eq!((r.status, b.running_all()), (DnsStatus::VpnDns, false));
        assert_eq!(["own", "other", "typed_used"].map(|k| r.entries[0].map()[k].clone()), ["", "yes", "no"]);
        assert_eq!(r.entries[0].state, Is::Changed, "nothing is wrong");
        for _ in 0..2 { assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns); }
        assert_eq!(b.nm_calls().len(), 2);
        // A nizhod that starts now, while the network's link still has "~.", takes it out as well.
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        let mut b = b;
        let log = b.events.clone();
        b.e = DnsEnforcer::with_log_and_probe(&Config::default(), Arc::new(move |_, ev, _| log.lock().unwrap().push(ev.to_string())), Arc::new(NoNm));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert_eq!(b.nm_calls().len(), 3);
        // It ends: the typed server again, alone.
        b.links(TYPED);
        assert_eq!((b.check(nm.path()).await, b.running_all()), (DnsStatus::ForcedPlaintext, false));
        assert_eq!(b.nm_calls().len(), 4);
        assert_eq!(b.events(), ["vpn-dns", "vpn-dns", "vpn-dns-ended"]);
    }

    /// One stand-in for nmcli out of two: the second answers for the UUID `uuid`.
    fn join(a: &FakeNmcli, b: &FakeNmcli, uuid: &str) -> FakeNmcli {
        let path = std::env::temp_dir().join(format!("nizhod-fake-nmcli-join-{}-{uuid}", std::process::id()));
        let body = format!("#!/bin/sh\ncase \"$*\" in *{uuid}) exec '{}' \"$@\" ;; esac\nexec '{}' \"$@\"\n", b.path(), a.path());
        let mut w = std::process::Command::new("sh").args(["-c", "umask 077 && cat > \"$1\" && chmod 700 \"$1\"", "sh"]).arg(&path)
            .stdin(std::process::Stdio::piped()).spawn().unwrap();
        std::io::Write::write_all(&mut w.stdin.take().unwrap(), body.as_bytes()).unwrap();
        assert!(w.wait().unwrap().success());
        FakeNmcli(path)
    }

    #[tokio::test]
    async fn a_network_name_with_line_breaks_is_not_read_as_settings() {
        // Wi-Fi networks choose their own name, and the saved connection is named after it.
        let nm = FakeNmcli::new(&[("enp1s0", "x\nno\n~.\n~.\n6.6.6.6\n", "-1 (default)")]);
        let sys = fake_sys("breaks");
        let networks = saved_networks(nm.path(), OWN, &sys).await;
        assert_eq!(networks.len(), 1);
        assert!(!networks[0].allowed && !networks[0].all_names && networks[0].typed.is_empty());
        assert!(own_dns_links(OWN, &sys, &networks, Some("enp1s0")).is_empty());
        assert!(!networks[0].name.contains('\n'));
        std::fs::remove_dir_all(&sys).unwrap();
    }

    #[test]
    fn server_addresses_are_read_in_every_form_they_are_written_in() {
        for (text, want) in [("10.0.2.53", "10.0.2.53"), ("9.9.9.9#dns.quad9.net", "9.9.9.9"), ("1.1.1.1:5353#x", "1.1.1.1"),
            ("fe80::1%2", "fe80::1"), ("[fd00::1]:53#x", "fd00::1"), ("dns+tls://[2620:fe::fe]#dns.quad9.net", "2620:fe::fe"),
            ("dns+udp://1.1.1.1:53", "1.1.1.1"), ("fd00::1", "fd00::1")] {
            assert_eq!(server_address(text).map(|a| a.to_string()).as_deref(), Some(want), "{text}");
        }
        for text in ["", "DNS", "Domain:", "~.", "home.lan", "yes", "[", "#x", "dns+tls://"] { assert_eq!(server_address(text), None, "{text}"); }
        // A long list wraps, IPv6 addresses contain ":", and the line after the list is not part of it.
        let s = scopes("Link 2 (enp1s0)\n Current Scopes: DNS\n Current DNS Server: 10.0.0.9\n DNS Servers: 10.0.0.1 fd00::1\n              fe80::1%2 10.0.0.2\n DNS Domain: ~.\n Default Route: yes\nLink 3 (x)\n");
        assert_eq!(s[0].servers.iter().map(|a| a.to_string()).collect::<Vec<_>>(), ["10.0.0.1", "fd00::1", "fe80::1", "10.0.0.2"]);
        assert!(s[0].routes_all && s[1].servers.is_empty());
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
        /// The device of each default route, the preferred one first.
        fn routes(&self, devs: &[&str]) {
            let lines: String = devs.iter().enumerate().map(|(i, d)| format!("{d}\t00000000\t0102000A\t0003\t0\t0\t{}\t00000000\t0\t0\t0\n", 100 * (i + 1))).collect();
            std::fs::write(self.dir.join("route"), format!("Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n{lines}")).unwrap();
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
        let nm = FakeNmcli::acting(OWN_AND_VPN, "~.", "", Some(&b.dir));
        b.links(OWN);
        b.after(&format!("{OWN_QUIET}{VPN_PLAIN}"), OWN);
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        // The VPN starts: the network's own server is not asked beside it.
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        for _ in 0..3 {
            let r = b.read(nm.path()).await;
            assert_eq!(r.status, DnsStatus::VpnDns);
            assert!(r.entries.iter().all(|e| !e.map().contains_key("beside_vpn")));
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
        let strict = FakeNmcli::acting(&[("enp1s0", "Home", "-1 (default)")], "~.", "", Some(&b.dir));
        b.links(OWN_QUIET);
        b.restart();
        assert_eq!(b.check(strict.path()).await, DnsStatus::Encrypted);
        assert!(b.running_all());
        assert_eq!(b.nm_calls().len(), 2, "nothing to take back there");
    }

    #[tokio::test]
    async fn a_vpn_is_the_only_one_asked_also_where_a_server_is_typed_in_and_unencrypted_dns_is_allowed() {
        let b = ResolvedBench::new("bothvpn");
        let nm = FakeNmcli::full(OWN_AND_VPN, "~.", "10.0.2.53", ["yes", "yes"], ["auto", "auto"], Some(&b.dir));
        b.links(OWN);
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        b.after(&format!("{OWN_QUIET}{VPN_PLAIN}"), &format!("{OWN}{VPN_PLAIN}"));
        for _ in 0..2 { assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns); }
        b.links(OWN_QUIET);
        b.after(OWN, OWN);
        for _ in 0..2 { assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext); }
        assert_eq!(b.nm_calls().len(), 2, "{:?}", b.nm_calls());
        assert!(!b.running_all());
    }

    #[tokio::test]
    async fn a_vpn_for_its_own_domain_leaves_an_allowed_network_alone() {
        let b = ResolvedBench::new("splitvpn");
        let nm = FakeNmcli::acting(OWN_AND_VPN, "~.", "", Some(&b.dir));
        b.links(&format!("{OWN}{}", VPN_PLAIN.replace("~.", "work.example").replace("-DNSOverTLS", "+DNSOverTLS")));
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        assert!(b.nm_calls().is_empty(), "{:?}", b.nm_calls());
    }

    #[tokio::test]
    async fn a_network_still_asked_beside_a_vpn_is_said_and_not_tried_at_every_check() {
        let b = ResolvedBench::new("besidevpn");
        std::fs::write(b.dir.join("nm-fails"), "").unwrap();
        let nm = FakeNmcli::acting(OWN_AND_VPN, "~.", "", Some(&b.dir));
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        for _ in 0..3 {
            let r = b.read(nm.path()).await;
            assert_eq!(r.status, DnsStatus::ForcedPlaintext, "never the VPN's DNS alone");
            let m = r.entries[0].map();
            assert_eq!((m["beside_vpn"].as_str(), m["state"].as_str()), ("yes", "attention"));
        }
        assert_eq!(b.nm_calls().len(), 1);
        assert!(b.messages()[0].ends_with("usually that of the network you are on, is asked as well."));
        // Not beside a VPN: nothing of that.
        b.links(OWN);
        assert!(!b.read(nm.path()).await.entries[0].map().contains_key("beside_vpn"));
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
        // The gap between counted checks is 20 s.
        e.lift_pause_at(script.to_str().unwrap(), &paused, since_boot() + Duration::from_secs(60)).await;
        assert_eq!(std::fs::read_to_string(&record).unwrap().trim(), "device reapply wlp2s0");
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1, "{events:?}");
        assert!(events[0].starts_with("dns|paused-restored|") && events[0].contains("\"Cafe\""));
        let _ = std::fs::remove_dir_all(&dir);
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
                           connects: std::sync::atomic::AtomicUsize, own: std::sync::atomic::AtomicUsize, hosts: Mutex<Vec<String>>, ips: Mutex<Vec<IpAddr>>,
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
        async fn tls_port(&self, _: &[IpAddr]) -> bool { false }
        async fn answers_over_tls(&self, _: &str, _: &str) -> bool { false }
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
        async fn answers(&self) -> bool {
            self.own.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if let Some(g) = &self.gate { g.acquire().await.unwrap().forget(); }
            self.lookup_ok
        }
    }

    /// The entry of a network whose own server is asked, and whether the usual one is too.
    fn own_entry(server: &str, usual: &str, other: &str) -> Vec<Entry> {
        vec![Entry { id: "dns", scope: "u1".into(), label: "Home".into(), default: "dns.quad9.net".into(), in_use: server.into(),
            chosen: true, state: Is::Changed, more: [("own", server.to_string()), ("usual", usual.into()), ("other", other.into())].into() }]
    }

    fn own_enforcer(reach: &Arc<CountingReach>) -> DnsEnforcer {
        DnsEnforcer::with_probes(&Config::default(), Arc::new(|_, _, _| {}), Arc::new(NoNm), reach.clone(), Duration::ZERO)
    }

    /// One check as `update_state` ends it: the entries go into the state with the last result.
    async fn own_check(e: &DnsEnforcer, st: &SharedState, entries: Vec<Entry>, now: Instant) -> Option<tokio::task::JoinHandle<()>> {
        let job = e.test_own_server(st, &entries, now);
        let mut s = st.write().await;
        s.settings = entries;
        e.own_test.lock().unwrap().mark(&mut s.settings);
        job
    }

    #[tokio::test]
    async fn an_own_server_that_stops_answering_is_reported() {
        let st: SharedState = Arc::new(tokio::sync::RwLock::new(crate::state::NizhodState::default()));
        let minute = Duration::from_secs(60);
        let said = || async { st.read().await.settings[0].map()["test"].clone() };
        let home = || own_entry("10.0.2.53", "no", "no");
        let (up, down) = (CountingReach::new(true, true), CountingReach::new(false, true));
        let mut e = own_enforcer(&up);
        let mut now = Instant::now();
        own_check(&e, &st, home(), now).await.unwrap().await.unwrap();
        assert_eq!(said().await, "answered");
        // It stops: said after the next check, and gone again when it is back.
        e.prober = down.clone();
        now += minute;
        own_check(&e, &st, home(), now).await.unwrap().await.unwrap();
        assert_eq!(said().await, "failed");
        e.prober = up.clone();
        now += minute;
        let job = own_check(&e, &st, home(), now).await.unwrap();
        assert_eq!(said().await, "failed", "the last result stays until the new one is there");
        job.await.unwrap();
        assert_eq!(said().await, "answered");
        // Another server: what the one before did says nothing about it.
        e.prober = down.clone();
        now += minute;
        own_check(&e, &st, home(), now).await.unwrap().await.unwrap();
        now += minute;
        let job = own_check(&e, &st, own_entry("10.0.2.54", "no", "no"), now).await.unwrap();
        assert_eq!(said().await, "");
        job.await.unwrap();
        assert_eq!(said().await, "", "one failure right after a change is not enough");
        now += minute;
        own_check(&e, &st, own_entry("10.0.2.54", "no", "no"), now).await.unwrap().await.unwrap();
        assert_eq!(said().await, "failed");
        // Nothing is looked up where another server is asked too, or none of the network's own.
        for entries in [own_entry("10.0.2.53", "yes", "no"), own_entry("10.0.2.53", "no", "yes"), own_entry("", "yes", "no"), vec![]] {
            now += minute;
            let none = entries.is_empty();
            assert!(own_check(&e, &st, entries, now).await.is_none());
            if !none { assert_eq!(said().await, ""); }
        }
        // That lookup is the only one this makes.
        assert_eq!((up.counts(), down.counts()), ((0, 0), (0, 0)));
    }

    #[tokio::test]
    async fn the_test_lookup_never_holds_up_a_check_and_never_piles_up() {
        use std::sync::atomic::Ordering::SeqCst;
        let st: SharedState = Arc::new(tokio::sync::RwLock::new(crate::state::NizhodState::default()));
        let slow = CountingReach::gated(false, true);
        let e = own_enforcer(&slow);
        let home = || own_entry("10.0.2.53", "no", "no");
        let start = Instant::now();
        let job = own_check(&e, &st, home(), start).await.unwrap();
        // The check is over and the lookup is still running. More checks start no second one.
        for s in 1..100 { assert!(own_check(&e, &st, home(), start + Duration::from_secs(s)).await.is_none()); }
        tokio::task::yield_now().await;
        assert_eq!(slow.own.load(SeqCst), 1);
        // The network changed meanwhile: the late answer is not about the new server.
        let job2 = own_check(&e, &st, own_entry("10.0.2.54", "no", "no"), start).await;
        assert!(job2.is_none());
        slow.gate.as_ref().unwrap().add_permits(100);
        job.await.unwrap();
        assert_eq!(e.own_test.lock().unwrap().failures, 0);
        // Many checks in a short time, as when a network keeps coming up: one lookup in 9 seconds.
        let mut started = 0;
        let begin = start + Duration::from_secs(200);
        for ms in (0..36_000).step_by(100) {
            if let Some(job) = own_check(&e, &st, home(), begin + Duration::from_millis(ms)).await { started += 1; job.await.unwrap(); }
        }
        assert_eq!(started, 4);
    }

    #[test]
    fn no_such_name_is_an_answer_and_silence_is_not() {
        assert!(no_such_name("example.org: resolve call failed: Name 'example.org' not found"));
        assert!(no_such_name("example.org: resolve call failed: Name 'example.org' does not have any RR of the requested type"));
        for text in ["example.org: resolve call failed: All attempts to contact name servers or networks failed",
            "example.org: resolve call failed: Could not resolve 'example.org', server or network returned error SERVFAIL",
            "example.org: resolve call failed: No appropriate name servers or networks for name found",
            "example.org: resolve call failed: Connection timed out", ""] {
            assert!(!no_such_name(text), "{text}");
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

    // ---- domains a network announces ----

    /// A Wi-Fi network whose DHCP answer names domains, and what is left of them. "mine.example" is saved.
    const ANNOUNCES: &str = "Link 3 (wlp2s0)\n Current Scopes: DNS\n Protocols: +DefaultRoute +DNSOverTLS\n DNS Servers: 192.168.1.1 fe80::1%3\n DNS Domain: mine.example com\n             net ~co.uk\n Default Route: yes\n";

    fn domain_calls(b: &ResolvedBench) -> Vec<String> {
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
            let b = ResolvedBench::new("hidden");
            let nm = FakeNmcli::acting(&[("wlp2s0", "Cafe", "-1 (default)")], "", "", Some(&b.dir));
            b.links(&printed("Link 3 (wlp2s0)", "+", &["office.lan", trick, "a.lan", "com"]));
            b.check(nm.path()).await;
            let kept = domain_calls(&b).concat();
            assert!(kept.starts_with("resolvectl domain wlp2s0") && !kept.contains("com"), "{trick}: {kept:?}");
        }
    }

    /// Without this its server is asked for every .com name while the status says that the usual one is.
    #[tokio::test]
    async fn the_domains_a_network_announces_are_taken_off() {
        let b = ResolvedBench::new("announced");
        let nm = FakeNmcli::acting(&[("wlp2s0", "Cafe", "-1 (default)")], "", "", Some(&b.dir));
        b.links(ANNOUNCES);
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert_eq!(domain_calls(&b), ["resolvectl domain wlp2s0 "]);
        assert!(b.nm_calls().is_empty(), "the connection itself is left alone: {:?}", b.nm_calls());
        // They stay away: nothing more to do.
        b.links(WIFI_STRICT);
        b.check(nm.path()).await;
        assert_eq!(domain_calls(&b).len(), 1);
        // Back twice more within a minute: NetworkManager is told to take none of them, and keeps the servers.
        b.links(ANNOUNCES);
        b.check(nm.path()).await;
        assert!(b.nm_calls().is_empty());
        b.check(nm.path()).await;
        assert_eq!(b.nm_calls(), ["device modify wlp2s0 ipv4.ignore-auto-dns yes ipv4.dns 192.168.1.1 ipv6.ignore-auto-dns yes ipv6.dns fe80::1"]);
    }

    /// Also beside a VPN that answers for all names, and on an allowed network that waits for the VPN.
    #[tokio::test]
    async fn announced_domains_do_not_go_past_a_vpn() {
        let b = ResolvedBench::new("announcedvpn");
        let nm = FakeNmcli::acting(&[("wlp2s0", "Cafe", "0 (no)"), ("wg9", "Work VPN", "-1 (default)")], "mine.example,~.", "", Some(&b.dir));
        b.links(&format!("{ANNOUNCES}{VPN_PLAIN}"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns);
        assert_eq!(domain_calls(&b), ["resolvectl domain wlp2s0 mine.example"], "what is saved stays, a VPN's own are its own");
    }

    /// Every kind of network loses them, also one that NetworkManager knows by another name than the link's. A
    /// VPN's domains stay: "vpn0" and the two tunnels by their type, "ppp1" because no connection is on it.
    #[tokio::test]
    async fn only_the_domains_of_a_vpn_stay() {
        for (dev, taken) in [("wlp2s0", true), ("usb0", true), ("ppp0", true), ("wwan0", true), ("vpn0", false), ("ipsec0", false), ("gre0", false), ("ppp1", false)] {
            let b = ResolvedBench::new(&format!("announced{dev}"));
            let nm = FakeNmcli::acting(&[(dev, if dev == "ppp1" { "" } else { "Some" }, "-1 (default)")], "", "", Some(&b.dir));
            b.links(&ANNOUNCES.replace("wlp2s0", dev));
            b.check(nm.path()).await;
            assert_eq!(domain_calls(&b), if taken { vec![format!("resolvectl domain {dev} ")] } else { vec![] }, "{dev}");
        }
    }

    /// Where the network's own server is asked for everything there is nothing to take off.
    #[tokio::test]
    async fn an_allowed_network_keeps_its_domains() {
        let b = ResolvedBench::new("announcedown");
        let nm = FakeNmcli::acting(&[("enp1s0", "Home", "0 (no)")], "~.", "", Some(&b.dir));
        b.links(&OWN.replace("~.", "~. home.example"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::ForcedPlaintext);
        assert!(domain_calls(&b).is_empty() && b.nm_calls().is_empty());
    }

    /// A public ending is not one of them, so a network cannot take over names of the internet this way.
    #[tokio::test]
    async fn a_private_name_stays_with_the_network() {
        let b = ResolvedBench::new("announcedlan");
        let nm = FakeNmcli::acting(&[("wlp2s0", "Home", "-1 (default)")], "", "", Some(&b.dir));
        b.links(&ANNOUNCES.replace("mine.example com", "lan fritz.box"));
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert_eq!(domain_calls(&b), ["resolvectl domain wlp2s0 lan"]);
        for d in ["lan", "home", "corp", "ad.corp", "Office.Internal.", "~lan", "home.arpa", "x.home.arpa", "intranet", "private"] { assert!(private_domain(d), "{d}"); }
        for d in ["com", "co.uk", "fritz.box", "box", "arpa", "in-addr.arpa", "lan.com", "xlan", "", "~.", ".", "company.example", "home.arpa.net", "-lan.com"] { assert!(!private_domain(d), "{d}"); }
    }

    #[test]
    fn what_networkmanager_is_told_about_a_network_that_keeps_announcing() {
        let net = |saved: [(&str, &str); 2]| Network { dev: "wlp2s0".into(), uuid: "u".into(), name: "Cafe".into(), allowed: false, all_names: false,
            typed: Vec::new(), names: BTreeMap::new(), alone: None, search: BTreeSet::new(), saved: saved.map(|(s, m)| (s.into(), m.into())) };
        let on: Vec<IpAddr> = ["9.9.9.10", "192.168.1.1", "fd00::1"].map(|a| a.parse().unwrap()).into();
        let args = |n: Network| n.ignore_announced(&on)[3..].join(" ");
        assert_eq!(args(net([("9.9.9.10#dns.example", "auto"), ("", "disabled")])), "ipv4.ignore-auto-dns yes ipv4.dns 9.9.9.10#dns.example,192.168.1.1");
        assert_eq!(args(net([("", "manual"), ("", "dhcp")])), "ipv6.ignore-auto-dns yes ipv6.dns fd00::1");
    }

    /// A company's VPN: one server, and only its own names. "~." is on Global, so every other name goes to the usual server.
    const OFFICE: &str = "Link 7 (wg9)\n Current Scopes: DNS\n Protocols: +DefaultRoute +DNSOverTLS\n DNS Servers: 10.99.0.1\n DNS Domain: ~corp.example\n";
    const LINE: &str = "Names of corp.example are looked up inside the VPN on \"wg9\", without DNS encryption";
    impl ResolvedBench {
        /// A Wi-Fi network and these links, and a stand-in resolver that does what it is told.
        fn office(tag: &str, links: &str) -> Self {
            let b = Self::new(tag);
            b.flag("obeys", true);
            b.links(&format!("{WIFI_STRICT}{links}"));
            b.route("10.99.0.1", "10.99.0.1 dev wg9 src 10.99.0.2 uid 0 \\    cache");
            b
        }
        fn route(&self, server: &str, says: &str) { std::fs::write(self.dir.join(format!("route-{server}")), says).unwrap(); }
        fn on_link(&self) -> String { std::fs::read_to_string(self.dir.join("links")).unwrap() }
        fn encrypted(&self, dev: &str) -> bool { scopes(&self.on_link()).iter().find(|s| s.name.as_deref() == Some(dev)).unwrap().strict }
        fn set_calls(&self) -> Vec<String> {
            let calls = self.calls().lines().filter_map(|l| l.strip_prefix("resolvectl ")).filter(|l| !l.ends_with("status")).map(String::from).collect();
            let _ = std::fs::remove_file(self.dir.join("calls"));
            calls
        }
    }
    fn of_vpns(r: &Reading) -> Vec<String> {
        r.entries.iter().filter(|e| e.id == "dns-vpn").map(|e| [&e.more["dev"], &e.more["how"], &e.more["domains"], &e.more["what"]].map(|v| v.as_str()).join("|")).collect()
    }
    fn vpn_and_wifi(tls: &'static str) -> FakeNmcli { FakeNmcli::with_search(&[("wg9", "Office", tls), ("tun0", "Lab", "-1 (default)"), ("wlp2s0", "Home", "-1 (default)")], "") }

    #[tokio::test]
    async fn a_vpn_is_asked_for_its_own_names_without_tls_and_for_nothing_else() {
        let b = ResolvedBench::office("ownnames", OFFICE);
        let nm = vpn_and_wifi("-1 (default)");
        let r = b.read(nm.path()).await;
        assert_eq!(b.set_calls(), ["default-route wg9 no", "dnsovertls wg9 no"], "nothing that takes other names");
        assert_eq!(b.door.tried(), ["port 10.99.0.1"], "TLS is tried first");
        assert!(!b.encrypted("wg9") && b.encrypted("wlp2s0"));
        assert_eq!(r.status, DnsStatus::Encrypted, "every other name");
        assert!(b.running_all() && b.systemctl_calls().is_empty(), "the resolver's own \"~.\" stays");
        assert_eq!(of_vpns(&r), ["wg9|plain|corp.example|"]);
        assert_eq!(b.messages(), [format!("vpn-own-names|{LINE}")]);
        // The next check changes and tries nothing.
        assert_eq!(b.check(nm.path()).await, DnsStatus::Encrypted);
        assert!(b.set_calls().is_empty() && b.door.tried().is_empty());
        // NetworkManager gives the link its settings again: TLS is on. It is off again without another try.
        b.links(&format!("{WIFI_STRICT}{OFFICE}"));
        assert_eq!(of_vpns(&b.read(nm.path()).await), ["wg9|plain|corp.example|"]);
        assert!(!b.encrypted("wg9") && b.door.tried().is_empty());
        // The VPN is gone.
        b.links(WIFI_STRICT);
        assert!(of_vpns(&b.read(nm.path()).await).is_empty());
        assert_eq!(b.events(), ["vpn-own-names", "vpn-own-names-ended"]);
    }

    /// Twelve silent servers cost no more than one, or the whole check would take too long and be given up.
    #[tokio::test]
    async fn silent_servers_are_tried_all_at_once() {
        let mut silent = Vec::new();
        for _ in 0..4 {
            // A program that takes no connection, with its queue full: the next one waits.
            let s = tokio::net::TcpSocket::new_v4().unwrap();
            s.bind("127.0.0.1:0".parse().unwrap()).unwrap();
            let l = s.listen(1).unwrap();
            let at = l.local_addr().unwrap();
            let mut queue = Vec::new();
            while let Ok(Ok(c)) = tokio::time::timeout(Duration::from_millis(150), tokio::net::TcpStream::connect(at)).await { queue.push(c); }
            silent.push((l, at, queue));
        }
        let mut all: Vec<_> = silent.iter().map(|(_, at, _)| *at).collect();
        let begun = Instant::now();
        assert!(!any_connects(all.clone(), Duration::from_millis(500)).await);
        assert!(begun.elapsed() < Duration::from_millis(1400), "{:?}", begun.elapsed());
        let open = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        all.push(open.local_addr().unwrap());
        let begun = Instant::now();
        assert!(any_connects(all, Duration::from_millis(500)).await);
        assert!(begun.elapsed() < Duration::from_millis(400), "it does not wait for the silent ones");
        assert!(!any_connects(Vec::new(), Duration::from_millis(500)).await);
    }

    /// Trying the server takes seconds, and NetworkManager can give the link other domains or servers in them.
    #[tokio::test]
    async fn encryption_stays_on_when_the_vpn_claims_something_else_meanwhile() {
        for (i, other) in [OFFICE.replace("~corp.example", "~corp.example com"), OFFICE.replace("10.99.0.1", "10.99.0.1 192.0.2.7"), String::new()].into_iter().enumerate() {
            let b = ResolvedBench::office(&format!("ownmeanwhile{i}"), OFFICE);
            let nm = vpn_and_wifi("-1 (default)");
            *b.door.meanwhile.lock().unwrap() = Some((b.dir.join("links"), format!("{WIFI_STRICT}{other}")));
            let r = b.read(nm.path()).await;
            assert!(!b.set_calls().iter().any(|c| c == "dnsovertls wg9 no") && of_vpns(&r).is_empty(), "{other}");
            // The same when it was off, is tried again and does not answer.
            let b = ResolvedBench::office(&format!("ownmeanwhileoff{i}"), &OFFICE.replace("+DNSOverTLS", "-DNSOverTLS"));
            b.door.set(true, false);
            *b.door.meanwhile.lock().unwrap() = Some((b.dir.join("links"), format!("{WIFI_STRICT}{other}")));
            b.read(nm.path()).await;
            assert!(!b.set_calls().iter().any(|c| c == "dnsovertls wg9 no"), "{other}");
        }
    }

    /// While the link is a default route, the resolver may ask its server for every name.
    #[tokio::test]
    async fn encryption_stays_on_when_the_link_stays_a_default_route() {
        for (i, tls) in ["+DNSOverTLS", "-DNSOverTLS"].into_iter().enumerate() {
            let b = ResolvedBench::office(&format!("owndefault{i}"), &OFFICE.replace("+DNSOverTLS", tls));
            let nm = vpn_and_wifi("-1 (default)");
            b.flag("fails-default-route", true);
            let r = b.read(nm.path()).await;
            assert!(b.encrypted("wg9") && of_vpns(&r).is_empty(), "{tls}");
            b.flag("fails-default-route", false);
            assert_eq!(of_vpns(&b.read(nm.path()).await), ["wg9|plain|corp.example|"]);
        }
    }

    /// An event that says something ended needs one that says it began.
    #[tokio::test]
    async fn only_what_was_asked_without_encryption_is_said_to_end() {
        let b = ResolvedBench::office("ownended", &OFFICE.replace("~corp.example", "~com"));
        let nm = vpn_and_wifi("-1 (default)");
        b.read(nm.path()).await;
        b.links(WIFI_STRICT);
        b.read(nm.path()).await;
        assert_eq!(b.events(), ["vpn-own-names-refused"]);
    }

    /// An OpenVPN connection: NetworkManager's device has a connection of its own, which does not have the setting.
    #[tokio::test]
    async fn a_vpn_of_a_plugin_keeps_the_dns_over_tls_of_its_saved_connection() {
        for (i, (saved, its, tls)) in [("2 (yes)", "10.20.0.2/24\nfe80\\:\\:9/64", true), ("1 (opportunistic)", "\nfe80\\:\\:1/64", true),
            ("-1 (default)", "10.20.0.2/24\n", false), ("2 (yes)", "10.99.9.9/24\n", false)].into_iter().enumerate() {
            let b = ResolvedBench::office(&format!("plugin{i}"), &OFFICE.replace("wg9", "tun0"));
            b.route("10.99.0.1", "10.99.0.1 dev tun0 src 10.20.0.2 uid 0");
            let nm = vpn_and_wifi("-1 (default)");
            let beside = |name: &str, text: &str| std::fs::write(format!("{}.{name}", nm.path()), text).unwrap();
            beside("active", "uuid-wlp2s0:802-11-wireless\noffice:vpn\nuuid-tun0:tun\n");
            beside("office", &format!("{saved}\n{its}\n"));
            let r = b.read(nm.path()).await;
            assert_eq!((b.encrypted("tun0"), of_vpns(&r).is_empty()), (tls, tls), "{saved} {its}");
            // The same for a VPN that takes every name.
            assert_eq!(vpn_profile_sets_tls(nm.path(), "tun0").await, Some(tls));
        }
    }

    #[tokio::test]
    async fn a_domain_is_seen_in_every_form_it_can_have() {
        // OpenVPN's helper hands on what the server pushed, without "~"; also many, wrapped, in capitals, with a dot.
        let many: Vec<String> = (0..100).map(|i| format!("site{i}.example")).collect();
        for (i, (claims, said)) in [("corp.example", "corp.example"), ("~Corp.Example.", "corp.example"), ("corp.example ~corp.example", "corp.example"),
            ("xn--mller-kva.example", "xn--mller-kva.example"), ("m\u{fc}ller.example ~lan", "m\u{fc}ller.example and lan"), (&many.join("\n   "), "site0.example, site1.example and 98 more")].into_iter().enumerate() {
            let b = ResolvedBench::office(&format!("ownform{i}"), &OFFICE.replace("~corp.example", claims));
            let r = b.read(vpn_and_wifi("-1 (default)").path()).await;
            assert_eq!(of_vpns(&r), [format!("wg9|plain|{said}|")]);
            let all = &r.entries.iter().find(|e| e.id == "dns-vpn").unwrap().more["all"];
            assert_eq!(*all, if i == 5 { format!("{} and site99.example", many[..99].join(", ")) } else { said.to_string() });
            assert!(!b.encrypted("wg9"));
        }
    }

    /// A VPN decides itself what it claims, so it must not get all names of the internet this way.
    #[tokio::test]
    async fn a_public_ending_among_its_domains_keeps_tls_on() {
        for (i, (claims, said)) in [("~com", "com|com"), ("~corp.example ~CO.IN.", "corp.example and co.in|co.in"), ("corp.example भारत", "corp.example and भारत|भारत"),
            ("\\224\\164\\173\\224\\164\\190\\224\\164\\176\\224\\164\\164", "भारत|भारत"), ("in-addr.arpa", "in-addr.arpa|in-addr.arpa")].into_iter().enumerate() {
            for protocols in ["+DNSOverTLS", "-DNSOverTLS"] {
                let b = ResolvedBench::office(&format!("ownpublic{i}{}", &protocols[..1]), &OFFICE.replace("~corp.example", claims).replace("+DNSOverTLS", protocols));
                let r = b.read(vpn_and_wifi("-1 (default)").path()).await;
                assert!(b.encrypted("wg9"), "{claims}");
                assert_eq!((r.status.clone(), of_vpns(&r)), (DnsStatus::Encrypted, vec![format!("wg9|public|{said}")]));
                assert_eq!(b.events(), ["vpn-own-names-refused"]);
            }
        }
        // Without the list nothing can be told from a public ending, except what no public name has.
        let b = ResolvedBench::office("ownnolist", OFFICE);
        std::fs::remove_file(&b.endings).unwrap();
        assert_eq!(of_vpns(&b.read(vpn_and_wifi("-1 (default)").path()).await), ["wg9|public|corp.example|corp.example"]);
        b.links(&format!("{WIFI_STRICT}{}", OFFICE.replace("corp.example", "ad.corp")));
        assert_eq!(of_vpns(&b.read(vpn_and_wifi("-1 (default)").path()).await), ["wg9|plain|ad.corp|"]);
    }

    #[tokio::test]
    async fn a_server_that_is_not_behind_the_vpn_is_not_asked_in_the_clear() {
        for (i, says) in ["10.99.0.1 dev wlp2s0 src 192.168.1.7 uid 0", "10.99.0.1 via 192.168.1.1 dev wlp2s0 src 192.168.1.7", "local 10.99.0.1 dev lo src 10.99.0.1", "unreachable 10.99.0.1 dev wg9", "", "10.99.0.9 dev wg9"].into_iter().enumerate() {
            let b = ResolvedBench::office(&format!("ownroute{i}"), OFFICE);
            let nm = vpn_and_wifi("-1 (default)");
            b.check(nm.path()).await;
            assert!(!b.encrypted("wg9"), "as long as the way is right");
            // The way changes while the VPN is on.
            b.route("10.99.0.1", says);
            let r = b.read(nm.path()).await;
            assert!(b.encrypted("wg9"), "{says}");
            assert_eq!((r.status.clone(), of_vpns(&r)), (DnsStatus::Encrypted, vec!["wg9|outside|corp.example|10.99.0.1".to_string()]));
        }
        // One of several is enough. IPv6 is looked at the same way, and a link's own address on that link.
        let b = ResolvedBench::office("ownsix", &OFFICE.replace("10.99.0.1\n", "10.99.0.1\n            fd00::53 fe80::53%7\n"));
        b.route("fd00::53", "fd00::53 from :: dev wg9 proto kernel src fd00::2 metric 256 pref medium");
        b.route("fe80::53", "fe80::53 from :: dev wg9 proto kernel src fe80::2 metric 256 pref medium");
        assert_eq!(of_vpns(&b.read(vpn_and_wifi("-1 (default)").path()).await), ["wg9|plain|corp.example|"]);
        b.route("fd00::53", "fd00::53 from :: via fe80::1 dev wlp2s0 proto ra src 2001:db8::7 metric 600 pref medium");
        assert_eq!(of_vpns(&b.read(vpn_and_wifi("-1 (default)").path()).await), ["wg9|outside|corp.example|fd00::53"]);
        assert!(b.encrypted("wg9"));
    }

    #[tokio::test]
    async fn a_server_that_speaks_tls_is_asked_over_tls() {
        let b = ResolvedBench::office("owntls", OFFICE);
        let nm = vpn_and_wifi("-1 (default)");
        b.door.set(true, true);
        let r = b.read(nm.path()).await;
        assert_eq!(b.door.tried(), ["port 10.99.0.1", "ask wg9 corp.example"]);
        assert!(b.encrypted("wg9") && of_vpns(&r).is_empty() && r.status == DnsStatus::Encrypted);
        b.check(nm.path()).await;
        assert!(b.door.tried().is_empty(), "not at every check");
        // Port 853 is open, but the certificate does not fit: found out once, then not tried while it is on.
        let b = ResolvedBench::office("owntlsbad", OFFICE);
        b.door.set(true, false);
        assert_eq!(of_vpns(&b.read(nm.path()).await), ["wg9|plain|corp.example|"]);
        b.e.own_tls.lock().unwrap().values_mut().for_each(|t| t.at -= RESTART_GAP);
        b.door.tried();
        b.check(nm.path()).await;
        assert!(b.door.tried().is_empty() && !b.encrypted("wg9"));
        // The server was away when it was tried: TLS is used once it answers there. Also after nizhod started again.
        for restarted in [false, true] {
            let b = ResolvedBench::office(&format!("owntlslate{restarted}"), OFFICE);
            b.check(nm.path()).await;
            b.door.set(true, true);
            b.check(nm.path()).await;
            assert!(!b.encrypted("wg9"), "not tried again at every check");
            if restarted { b.e.own_tls.lock().unwrap().clear(); } else { b.e.own_tls.lock().unwrap().values_mut().for_each(|t| t.at -= RESTART_GAP); }
            assert!(of_vpns(&b.read(nm.path()).await).is_empty());
            assert!(b.encrypted("wg9"), "{restarted}");
        }
    }

    #[tokio::test]
    async fn what_the_connection_itself_says_about_tls_stays() {
        for tls in ["2 (yes)", "1 (opportunistic)"] {
            let b = ResolvedBench::office(&format!("ownsaved{}", &tls[..1]), OFFICE);
            let r = b.read(vpn_and_wifi(tls).path()).await;
            assert!(b.set_calls().is_empty() && b.encrypted("wg9") && of_vpns(&r).is_empty());
        }
        // "no" is the person's own. For its own names it is what would be done anyway, and is said the same way.
        let plain = OFFICE.replace("+DNSOverTLS", "-DNSOverTLS").replace("+DefaultRoute", "-DefaultRoute");
        let b = ResolvedBench::office("ownsaved0", &plain);
        let r = b.read(vpn_and_wifi("0 (no)").path()).await;
        assert_eq!((r.status.clone(), of_vpns(&r)), (DnsStatus::Encrypted, vec!["wg9|plain|corp.example|".to_string()]));
        // With a public ending it stays off, and the status says that unencrypted DNS is allowed.
        let b = ResolvedBench::office("ownsaved0com", &plain.replace("corp.example", "com"));
        let r = b.read(vpn_and_wifi("0 (no)").path()).await;
        assert!(b.set_calls().is_empty() && of_vpns(&r).is_empty());
        assert_eq!(r.status, DnsStatus::ForcedPlaintext);
        // NetworkManager does not answer: nothing is touched.
        let b = ResolvedBench::office("ownsilent", OFFICE);
        b.check("/nonexistent/nmcli").await;
        assert!(b.set_calls().is_empty() && b.encrypted("wg9"));
    }

    #[tokio::test]
    async fn only_a_tunnel_in_use_gets_it() {
        for dev in ["wlp2s0", "enp1s0", "usb0", "ghost0"] {
            let b = ResolvedBench::office(&format!("ownnet{dev}"), "");
            b.links(&OFFICE.replace("wg9", dev).replace("~corp.example", "ad.corp"));
            b.route("10.99.0.1", &format!("10.99.0.1 dev {dev} src 10.99.0.2"));
            let r = b.read(FakeNmcli::new(&[(dev, "Cafe", "-1 (default)")]).path()).await;
            assert!(!b.set_calls().iter().any(|c| c.starts_with("dnsovertls")) && of_vpns(&r).is_empty(), "{dev}");
        }
        // Its link went, or it brings no domain any more: TLS is on again, also when an earlier nizhod turned it off.
        for (i, change) in [("Current Scopes: DNS", "Current Scopes: none"), (" DNS Domain: ~corp.example\n", "")].into_iter().enumerate() {
            let b = ResolvedBench::office(&format!("ownunused{i}"), &OFFICE.replace("+DNSOverTLS", "-DNSOverTLS").replace(change.0, change.1));
            let r = b.read(vpn_and_wifi("-1 (default)").path()).await;
            assert!(b.encrypted("wg9") && of_vpns(&r).is_empty());
            assert_eq!(r.status, DnsStatus::Encrypted);
        }
    }

    /// The other rule (`follow_vpn`) is for a VPN with "~.", and this one never takes its place.
    #[tokio::test]
    async fn from_its_own_names_to_all_names_and_back() {
        let b = ResolvedBench::office("ownall", OFFICE);
        let nm = vpn_and_wifi("-1 (default)");
        assert_eq!(of_vpns(&b.read(nm.path()).await), ["wg9|plain|corp.example|"]);
        let all = OFFICE.replace("~corp.example", "~corp.example ~.");
        b.links(&format!("{WIFI_STRICT}{all}"));
        let r = b.read(nm.path()).await;
        assert_eq!((r.status.clone(), of_vpns(&r)), (DnsStatus::VpnDns, vec![]));
        assert!(!b.running_all());
        b.links(&format!("{WIFI_STRICT}{OFFICE}"));
        let r = b.read(nm.path()).await;
        assert_eq!((r.status.clone(), of_vpns(&r)), (DnsStatus::Encrypted, vec!["wg9|plain|corp.example|".to_string()]));
        assert!(b.running_all() && !scopes(&b.on_link()).iter().any(|s| s.name.as_deref() == Some("wg9") && s.default_route));
        assert_eq!(b.events(), ["vpn-own-names", "vpn-own-names-ended", "vpn-dns", "vpn-own-names", "vpn-dns-ended"]);
        // The resolver file could not be switched: a link with "~." is never one of these.
        let b = ResolvedBench::office("ownallfile", &all);
        std::fs::write(&b.conf, "[Resolve]\nDNS=192.0.2.1\n").unwrap();
        assert!(of_vpns(&b.read(nm.path()).await).is_empty());
        assert!(b.set_calls().is_empty() && b.encrypted("wg9"));
    }

    #[tokio::test]
    async fn two_vpns_and_one_for_all_names_beside_it() {
        // Two for the same domain: the resolver asks both, each inside its own tunnel.
        let lab = OFFICE.replace("Link 7 (wg9)", "Link 8 (tun0)").replace("10.99.0.1", "10.8.0.1");
        let b = ResolvedBench::office("owntwo", &format!("{OFFICE}{lab}"));
        b.route("10.8.0.1", "10.8.0.1 dev tun0 src 10.8.0.2");
        let nm = vpn_and_wifi("-1 (default)");
        assert_eq!(of_vpns(&b.read(nm.path()).await), ["wg9|plain|corp.example|", "tun0|plain|corp.example|"]);
        // The server of one is reached through the other: that is not inside its own.
        b.route("10.8.0.1", "10.8.0.1 dev wg9 src 10.99.0.2");
        let r = b.read(nm.path()).await;
        assert_eq!(of_vpns(&r), ["wg9|plain|corp.example|", "tun0|outside|corp.example|10.8.0.1"]);
        assert!(b.encrypted("tun0") && !b.encrypted("wg9") && r.status == DnsStatus::Encrypted);
        // The other takes all names.
        b.route("10.8.0.1", "10.8.0.1 dev tun0 src 10.8.0.2");
        b.links(&format!("{WIFI_STRICT}{OFFICE}{TUN_PLAIN}"));
        let r = b.read(nm.path()).await;
        assert_eq!((r.status.clone(), of_vpns(&r)), (DnsStatus::VpnDns, vec!["wg9|plain|corp.example|".to_string()]));
    }

    #[tokio::test]
    async fn an_allowed_network_and_a_pause_beside_it_keep_their_status() {
        for (tls, applied, want) in [("0 (no)", None, DnsStatus::ForcedPlaintext), ("-1 (default)", Some(0), DnsStatus::PausedForSignIn)] {
            let mut b = ResolvedBench::office(&format!("ownnetwork{}", applied.is_some()), OFFICE);
            b.links(&format!("{OWN}{OFFICE}"));
            if let Some(v) = applied { b.e.probe = Arc::new(FakeProbe { applied: vec![("enp1s0", v)], device: Mutex::default() }); }
            let nm = FakeNmcli::with_search(&[("wg9", "Office", "-1 (default)"), ("enp1s0", "Cafe", tls)], "~.");
            let r = b.read(nm.path()).await;
            assert_eq!((r.status.clone(), of_vpns(&r)), (want, vec!["wg9|plain|corp.example|".to_string()]));
        }
    }

    /// With both, the resolver asks the server of the network for the names of the company too.
    #[tokio::test]
    async fn a_network_that_announces_the_domain_of_a_vpn_loses_it() {
        let b = ResolvedBench::office("ownannounced", "");
        let nm = FakeNmcli::acting(&[("wg9", "Office", "-1 (default)"), ("wlp2s0", "Cafe", "-1 (default)")], "", "", Some(&b.dir));
        b.links(&format!("{}{}", ANNOUNCES.replace("mine.example com", "Office.lan nas.office.lan lan xoffice.lan"), OFFICE.replace("corp.example", "office.lan")));
        assert_eq!(of_vpns(&b.read(nm.path()).await), ["wg9|plain|office.lan|"]);
        assert_eq!(domain_calls(&b), ["resolvectl domain wlp2s0 lan xoffice.lan"]);
        // Without the VPN they are the network's.
        let b = ResolvedBench::office("ownannouncedoff", "");
        b.links(&ANNOUNCES.replace("mine.example com", "office.lan").replace("net ~co.uk", ""));
        b.check(nm.path()).await;
        assert!(domain_calls(&b).is_empty());
    }

    /// The resolver does not take the setting: nothing is claimed.
    #[tokio::test]
    async fn a_setting_that_fails_is_not_said_to_be_in_use() {
        let b = ResolvedBench::office("ownfails", OFFICE);
        b.flag("fails", true);
        let r = b.read(vpn_and_wifi("-1 (default)").path()).await;
        assert!(of_vpns(&r).is_empty() && b.events().is_empty() && b.encrypted("wg9"));
    }

    /// Paused for its sign-in page, then a VPN with its own DNS server starts: the network's server must not
    /// get every name beside the VPN's.
    #[tokio::test]
    async fn a_vpn_ends_a_pause_for_a_sign_in_page() {
        let mut b = ResolvedBench::new("pausevpn");
        let log = b.events.clone();
        b.e = DnsEnforcer::with_log_and_probe(&Config::default(), Arc::new(move |_, ev, msg| log.lock().unwrap().push(format!("{ev}|{msg}"))), probe(vec![("enp1s0", 0)], vec![]));
        let nm = FakeNmcli::acting(&[("enp1s0", "Hotel", "-1 (default)"), ("wg9", "Work VPN", "-1 (default)")], "", "", Some(&b.dir));
        b.links(OWN);
        assert_eq!(b.check(nm.path()).await, DnsStatus::PausedForSignIn, "the pause itself is left alone");
        assert!(b.nm_calls().is_empty());
        b.links(&format!("{OWN}{VPN_PLAIN}"));
        b.after("", &format!("{OWN_QUIET}{VPN_PLAIN}"));
        for _ in 0..2 { assert_eq!(b.check(nm.path()).await, DnsStatus::VpnDns); }
        assert_eq!(b.nm_calls(), ["device reapply enp1s0"]);
        assert_eq!(b.messages(), ["paused-restored|A VPN with its own DNS server is on, so the pause of encrypted DNS on the connection \"Hotel\" was ended",
            "vpn-dns|The VPN on \"wg9\" brings its own DNS server for all names, so names are looked up there and not at dns.quad9.net"]);
    }

    // ---- a pause ends whatever else is going on ----

    /// A network that never lets the check for the internet through cannot keep encrypted DNS off for ever.
    #[tokio::test]
    async fn a_pause_ends_after_thirty_minutes() {
        let (nmcli, log) = pause_nmcli("long", "none");
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let e = DnsEnforcer::with_log_and_probe(&Config::default(), Arc::new(move |_, ev, m| sink.lock().unwrap().push(format!("{ev}|{m}"))),
            probe(PAUSED_WIFI.to_vec(), vec![("wlp2s0", (2, 1))]));
        let nmcli = nmcli.to_str().unwrap();
        let start = Duration::from_secs(90);        // on a computer that has just been started
        let paused = running_pauses(nmcli, e.probe.as_ref()).await.unwrap();
        for minute in 0..29 { e.lift_pause_at(nmcli, &paused, start + Duration::from_secs(60 * minute)).await; }
        assert!(reapplied(&log).is_empty());
        // The check after this one may come a minute later, and that is too late.
        e.lift_pause_at(nmcli, &paused, start + PAUSE_LIMIT - NEXT_CHECK).await;
        assert_eq!(reapplied(&log), ["device reapply wlp2s0"]);
        assert_eq!(*events.lock().unwrap(), ["paused-restored|The pause for the sign-in page has lasted 30 minutes, so encrypted DNS was turned back on for the connection \"Cafe\""]);
        // A new pause on the same network later has its own thirty minutes.
        e.lift_pause_at(nmcli, &BTreeMap::new(), start + PAUSE_LIMIT).await;
        e.lift_pause_at(nmcli, &paused, start + PAUSE_LIMIT + Duration::from_secs(60)).await;
        assert_eq!(reapplied(&log).len(), 1);
    }

    /// The words on the screen say 30 minutes, also when nizhod is started again meanwhile.
    #[tokio::test]
    async fn a_nizhod_that_starts_again_goes_on_counting_a_pause() {
        let (nmcli, log) = pause_nmcli("again", "none");
        let (nmcli, file) = (nmcli.to_str().unwrap(), log.with_file_name("pauses.toml"));
        std::fs::write(&log, "").unwrap();
        let run = |file: &Path| {
            let e = paused_enforcer(probe(PAUSED_WIFI.to_vec(), vec![("wlp2s0", (2, 1))]));
            e.pauses.lock().unwrap().file = Some(file.into());
            e
        };
        // The clock is a number of the test: a computer that has just been started has no 20 minutes to go back.
        let now = Duration::from_secs(50_000);
        let began = |ago: u64| std::fs::write(&file, format!("\"it's \\\"open\\\" [x]\" = {}\n", now.as_secs() - ago)).unwrap();
        let paused: BTreeMap<String, String> = [("it's \"open\" [x]".to_string(), "wlp2s0".to_string())].into();
        // The first run writes the start down, the second reads it and leaves it as it is.
        run(&file).lift_pause_at(nmcli, &paused, now).await;
        let first = std::fs::read_to_string(&file).unwrap();
        run(&file).lift_pause_at(nmcli, &paused, now + Duration::from_secs(5)).await;
        assert_eq!((std::fs::read_to_string(&file).unwrap(), reapplied(&log).len()), (first, 0));
        // It began 20 minutes ago: nine minutes later it is over. One of 40 seconds ago is not.
        for (ago, times) in [(20 * 60, 1), (40, 1)] {
            began(ago);
            let e = run(&file);
            e.lift_pause_at(nmcli, &paused, now).await;
            assert_eq!(reapplied(&log).len(), if ago == 40 { 1 } else { 0 });
            e.lift_pause_at(nmcli, &paused, now + Duration::from_secs(9 * 60)).await;
            assert_eq!(reapplied(&log).len(), times);
        }
        // Over: the next pause there has its own thirty minutes, also after a restart.
        run(&file).lift_pause_at(nmcli, &BTreeMap::new(), now).await;
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
        // Nothing to read, and nothing that can be written: it counts from now, as before.
        for text in ["", "x", "Cafe = -5", "Cafe = 99999999999"] {
            std::fs::write(&file, text).unwrap();
            run(&file).lift_pause_at(nmcli, &paused, now).await;
        }
        // A time after now says nothing.
        std::fs::write(&file, "\"it's \\\"open\\\" [x]\" = 40000\n").unwrap();
        run(&file).lift_pause_at(nmcli, &paused, Duration::from_secs(90)).await;
        run(Path::new("/proc/none/pauses")).lift_pause_at(nmcli, &paused, now).await;
        assert_eq!(reapplied(&log).len(), 1);
        let unit = include_str!("../../nizhod.service");
        for line in ["RuntimeDirectory=nizhod", "RuntimeDirectoryMode=0700", "RuntimeDirectoryPreserve=yes"] { assert!(unit.lines().any(|l| l == line), "{line}"); }
        assert_eq!(Path::new(PAUSES).parent(), Some(Path::new("/run/nizhod")));
    }

    #[tokio::test]
    async fn no_answer_from_networkmanager_is_not_the_end_of_a_pause() {
        let e = paused_enforcer(probe(PAUSED_WIFI.to_vec(), vec![]));
        assert_eq!(running_pauses("false", e.probe.as_ref()).await, None);
    }

    #[tokio::test]
    async fn a_pause_that_cannot_be_ended_is_tried_at_every_check_and_said_once() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let e = DnsEnforcer::with_log_and_probe(&Config::default(), Arc::new(move |_, ev, m| sink.lock().unwrap().push(format!("{ev}|{m}"))),
            probe(PAUSED_WIFI.to_vec(), vec![("wlp2s0", (2, 1))]));
        let paused: BTreeMap<String, String> = [("Cafe".to_string(), "wlp2s0".to_string())].into();
        let start = Duration::from_secs(90);
        for minute in [0, 30, 31, 32] { e.lift_pause_at("false", &paused, start + Duration::from_secs(60 * minute)).await; }
        let failed = "paused-restored|The pause for the sign-in page has lasted 30 minutes, but turning encrypted DNS back on for the connection \"Cafe\" failed";
        assert_eq!(*events.lock().unwrap(), [failed]);
        e.lift_pause_at("true", &paused, start + Duration::from_secs(60 * 33)).await;
        assert!(events.lock().unwrap()[1].contains("so encrypted DNS was turned back on"));
        // The next pause can say it again.
        for (minute, now) in [(34, &BTreeMap::new()), (40, &paused), (70, &paused), (71, &paused)] { e.lift_pause_at("false", now, start + Duration::from_secs(60 * minute)).await; }
        assert_eq!(events.lock().unwrap()[2..], [failed]);
    }

    /// A network picks its own name, which is only shown: everything is looked up by the connection's number.
    #[tokio::test]
    async fn a_pause_and_an_exception_are_seen_whatever_the_network_is_called() {
        let paused = FakeProbe { applied: vec![("wlp2s0", 0)], device: Mutex::new(vec![]) };
        let text = format!("{GLOBAL}{WIFI}");
        for (name, shown) in [("Cafe: Free", "Cafe: Free"), (r"back\slash", r"back\slash"), (r"odd\:mix\\", r"odd\:mix\\"), ("it's \"open\" $(x)", "it's \"open\" $(x)"),
            ("\u{b95}\u{bbe}\u{baa}\u{bbf}", "\u{b95}\u{bbe}\u{baa}\u{bbf}"), ("uuid", "uuid"), ("  two ", "  two "), ("   ", "wlp2s0"), ("\t", "wlp2s0")] {
            let nm = FakeNmcli::new(&[("wlp2s0", name, "-1 (default)")]);
            let links = classify_plaintext_links(nm.path(), &paused, &text, &BTreeSet::new()).await;
            assert_eq!(links.map(|l| l.paused), Some([(shown.to_string(), "wlp2s0".to_string())].into()), "{name:?}");
            let nm = FakeNmcli::new(&[("wlp2s0", name, "0 (no)")]);
            let links = classify_plaintext_links(nm.path(), &paused, &text, &BTreeSet::new()).await;
            assert_eq!(links.map(|l| l.excepted), Some([shown.to_string()].into()), "{name:?}");
        }
    }

    /// A stand-in for nmcli with a Wi-Fi network, a cable and a VPN in use. Writes what it was
    /// asked, and the saved setting of `excepted` is "no".
    fn pause_nmcli(tag: &str, excepted: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("nizhod-pause-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (tool, log) = (dir.join("nmcli"), dir.join("calls"));
        let script = format!("#!/bin/sh\necho \"$*\" >> '{log}'\ncase \"$*\" in\n'-g UUID,TYPE,DEVICE connection show --active') printf 'u-wifi:802-11-wireless:wlp2s0\\nu-wire:802-3-ethernet:enp1s0\\nu-vpn:wireguard:wg9\\n' ;;\n'-g connection.dns-over-tls connection show uuid {excepted}') echo '0 (no)' ;;\n'-g connection.dns-over-tls '*) echo '-1 (default)' ;;\n'-g GENERAL.CONNECTION device show wlp2s0') echo Cafe ;;\n'-g GENERAL.CONNECTION device show enp1s0') echo Office ;;\n'-g GENERAL.CONNECTION device show wg9') echo Tunnel ;;\nesac\n", log = log.display());
        crate::command::write_program(&tool, &script);
        (tool, log)
    }

    fn probe(applied: Vec<(&'static str, i32)>, device: Vec<(&'static str, (u32, u32))>) -> Arc<FakeProbe> {
        Arc::new(FakeProbe { applied, device: Mutex::new(device) })
    }

    fn paused_enforcer(probe: Arc<FakeProbe>) -> DnsEnforcer {
        DnsEnforcer::with_log_and_probe(&Config::default(), Arc::new(|_, _, _| {}), probe)
    }

    /// One check, `seconds` after the first: what is paused, then what was re-applied.
    async fn one_check(e: &DnsEnforcer, nmcli: &str) -> BTreeMap<String, String> {
        let paused = running_pauses(nmcli, e.probe.as_ref()).await.unwrap();
        e.lift_pause_when_online(nmcli, &paused).await;
        paused
    }

    /// Moves the first of two full readings back in time, as a later check would see it.
    fn age(e: &DnsEnforcer) {
        for (_, at) in e.pauses.lock().unwrap().full.values_mut() {
            *at -= FULL_CHECK_GAP;
        }
    }

    fn reapplied(log: &Path) -> Vec<String> {
        std::fs::read_to_string(log).unwrap().lines().filter(|l| l.starts_with("device ")).map(String::from).collect()
    }

    const PAUSED_WIFI: [(&str, i32); 3] = [("wlp2s0", 0), ("enp1s0", -1), ("wg9", 0)];
    const ALL_FULL: [(&str, (u32, u32)); 3] = [("wlp2s0", (4, 1)), ("enp1s0", (4, 4)), ("wg9", (4, 4))];

    #[tokio::test]
    async fn only_the_paused_network_is_found_and_reapplied() {
        let (nmcli, log) = pause_nmcli("one", "none");
        let e = paused_enforcer(probe(PAUSED_WIFI.to_vec(), ALL_FULL.to_vec()));
        let found = one_check(&e, nmcli.to_str().unwrap()).await;
        assert_eq!(found, BTreeMap::from([("Cafe".to_string(), "wlp2s0".to_string())]));
        assert!(reapplied(&log).is_empty(), "one full reading is not enough");
        age(&e);
        one_check(&e, nmcli.to_str().unwrap()).await;
        assert_eq!(reapplied(&log), ["device reapply wlp2s0"]);
        // A saved "no" is the user's exception: found by nobody, changed by nobody.
        let (nmcli, log) = pause_nmcli("kept", "u-wifi");
        let e = paused_enforcer(probe(PAUSED_WIFI.to_vec(), ALL_FULL.to_vec()));
        assert!(one_check(&e, nmcli.to_str().unwrap()).await.is_empty());
        assert!(reapplied(&log).is_empty());
    }

    #[tokio::test]
    async fn another_connection_with_internet_lifts_nothing() {
        let (nmcli, log) = pause_nmcli("other", "none");
        // The cable reaches the internet; the paused Wi-Fi only sees a sign-in page.
        let e = paused_enforcer(probe(PAUSED_WIFI.to_vec(), vec![("wlp2s0", (2, 1)), ("enp1s0", (4, 4))]));
        for _ in 0..3 {
            one_check(&e, nmcli.to_str().unwrap()).await;
            age(&e);
        }
        assert!(reapplied(&log).is_empty());
    }

    #[tokio::test]
    async fn a_disconnect_ends_the_pause_and_a_new_nizhod_finds_one() {
        let (nmcli, log) = pause_nmcli("restart", "none");
        let nmcli = nmcli.to_str().unwrap().to_string();
        let e = paused_enforcer(probe(PAUSED_WIFI.to_vec(), ALL_FULL.to_vec()));
        one_check(&e, &nmcli).await;
        // Disconnected (or asleep and reactivated): the running setting is the saved one again.
        let gone = paused_enforcer(probe(vec![("wlp2s0", -1)], ALL_FULL.to_vec()));
        assert!(one_check(&gone, &nmcli).await.is_empty());
        // nizhod restarted in the middle, or the window that paused is gone: nothing is remembered
        // and nothing needs to be.
        let new = paused_enforcer(probe(PAUSED_WIFI.to_vec(), ALL_FULL.to_vec()));
        one_check(&new, &nmcli).await;
        assert!(reapplied(&log).is_empty(), "its own first reading counts as one");
        age(&new);
        one_check(&new, &nmcli).await;
        assert_eq!(reapplied(&log), ["device reapply wlp2s0"]);
    }

    /// The clock used does not run while the computer sleeps, so two readings are never closer
    /// than the gap in time spent awake.
    #[tokio::test]
    async fn two_readings_close_together_after_sleep_lift_nothing() {
        let (nmcli, log) = pause_nmcli("sleep", "none");
        let e = paused_enforcer(probe(PAUSED_WIFI.to_vec(), ALL_FULL.to_vec()));
        one_check(&e, nmcli.to_str().unwrap()).await;
        one_check(&e, nmcli.to_str().unwrap()).await;
        assert!(reapplied(&log).is_empty());
    }

    /// The check itself cannot be run here (it calls resolvectl), so its source is read: the
    /// pauses are looked for and ended whatever status that check arrived at.
    #[test]
    fn every_check_ends_pauses_whatever_the_status() {
        let code = include_str!("dns.rs");
        // On the clock that goes on while the computer sleeps: the 30 minutes are the person's.
        assert!(code.contains("\n        self.lift_pause_at(nmcli, paused, since_boot()).await;\n"));
        assert!(code.contains("\n        let running = running_pauses(\"nmcli\", self.probe.as_ref()).await;\n        let known = running.is_some();\n        paused_links.extend(running.unwrap_or_default());\n        // Not a pause: the running connection is set to the server typed in there.\n        paused_links.retain(|_, dev| !self.typed_set.lock().unwrap_or_else(|p| p.into_inner()).contains_key(dev));\n        if known || !paused_links.is_empty() { self.lift_pause_when_online(\"nmcli\", &paused_links).await; }\n"));
    }
}
