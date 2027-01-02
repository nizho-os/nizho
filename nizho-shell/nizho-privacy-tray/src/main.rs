//! nizho-privacy-tray — Nizho's privacy notices, run at sign-in. It has no icon of its own.
//!
//! It tells the user when a privacy setting needs attention, offers help with a network's sign-in page,
//! and prints a one-line status for the launcher (`--status`). It only reads:
//!   * enforcement STATE  ← nizhod D-Bus properties (org.nizho.nizhod, system bus)
//!   * notable EVENTS     ← nizhod's world-readable /var/log/nizho/privacy.jsonl
//! It never blocks, never prompts modally, and never logs per-connection or
//! per-domain traffic (that is phase 2 — docs/PHASE2-LOGGING-SCOPE.md).
//!
//! All trust-critical decisions (status level, drift counting, notification tiering + rate-limiting)
//! live in the unit-tested `privacy` module; this file is just the D-Bus binding around it.

mod privacy;

use nizho_shell_common::DnsStatus;
use privacy::{
    browser_active, check_is_fresh, choice_notice, told_until, dns_active, dns_offline, dns_paused, dns_unreachable, dns_user_off, dns_vpn,
    drifts_since, level, parse_log, DNS_OFFLINE_TEXT, DNS_UNREACHABLE_TEXT,
    device_is_full, offer_now, portal_action, portal_failure, portal_offer, reapply_args, Enforcement, Event, Level, Notification,
    Notifier, PortalFailure, ACTION_PAUSE,
};

use std::time::{SystemTime, UNIX_EPOCH};

const LOG_PATH: &str = "/var/log/nizho/privacy.jsonl";
// nizhod normally reconciles every 60 seconds; expire after three polls.
const POLL_SECS: u64 = 30;
const EVENT_CAP: usize = 60;
const NOTIFY_MIN_GAP_SECS: u64 = 600; // ≥10 min between notifications — anti-fatigue
const RECENT_DRIFT_WINDOW: u64 = 6 * 3600; // "self-healed" state lingers 6h

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

// ── one reading ──────────────────────────────────────────────────────────────

#[derive(Default)]
struct Status {
    enf: Enforcement,
    level: Level,
    drifts_recent: usize,
    nizhod_up: bool,
    /// nizhod answered, but its last check is too old to trust (shown as "Not recently checked").
    stale: bool,
}

impl Status {
    fn header(&self) -> String {
        if !self.nizhod_up {
            // Same words as the dashboard: an old check is "Not recently checked"; no answer is "Unavailable".
            return if self.stale {
                "Not recently checked — no fresh privacy check".to_string()
            } else {
                "Unavailable — no fresh privacy check".to_string()
            };
        }
        if self.level == Level::Warn && self.enf.dns_user_off {
            return "DNS isn't encrypted on this network (set for this network)".to_string();
        }
        if self.level == Level::Warn && self.enf.dns_paused {
            return "Encrypted DNS is paused for this network's sign-in page".to_string();
        }
        if self.level == Level::Warn && self.enf.dns_vpn {
            return "Website names are looked up at the VPN's DNS server".to_string();
        }
        if self.level == Level::Warn && self.enf.dns_unreachable {
            return DNS_UNREACHABLE_TEXT.to_string();
        }
        if self.level == Level::Warn && self.enf.dns_offline {
            return DNS_OFFLINE_TEXT.to_string();
        }
        self.level.header(self.drifts_recent)
    }
}

// ── nizhod (system bus, read-only) ────────────────────────────────────────────

#[zbus::proxy(
    interface = "org.nizho.nizhod",
    default_service = "org.nizho.nizhod",
    default_path = "/org/nizho/nizhod",
    gen_blocking = false
)]
trait Nizhod {
    #[zbus(property(emits_changed_signal = "false"))]
    fn last_check(&self) -> zbus::Result<u64>;
    #[zbus(property)]
    fn mac_randomization(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn dns_status(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn hostname_privacy(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn ipv6_privacy(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn firewall(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn browser_sandbox(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn sandbox_status(&self) -> zbus::Result<String>;
}

async fn read_enforcement(p: &NizhodProxy<'_>) -> Option<Enforcement> {
    let last_check = p.last_check().await.ok()?;
    if !check_is_fresh(Some(last_check), now(), POLL_SECS) { return None; }
    // If the first read fails, nizhod isn't up — report None so the tray can say so.
    let mac = p.mac_randomization().await.ok()?;
    let dns = p.dns_status().await.unwrap_or_else(|_| "Unknown".into());
    let hostname = p.hostname_privacy().await.unwrap_or(false);
    let ipv6 = p.ipv6_privacy().await.unwrap_or(false);
    let firewall = p.firewall().await.ok()?;
    let browser = p.browser_sandbox().await.unwrap_or_else(|_| "Unknown".into());
    let sandbox = p.sandbox_status().await.unwrap_or_else(|_| "Unknown".into());
    // A slow read or an intervening reconcile must not bless an old snapshot.
    if p.last_check().await.ok()? != last_check
        || !check_is_fresh(Some(last_check), now(), POLL_SECS) { return None; }
    let dns_ok = dns_active(&dns);
    let dns_off_by_choice = dns_user_off(&dns);
    let dns_is_paused = dns_paused(&dns);
    let dns_blocked = dns_unreachable(&dns);
    let dns_no_internet = dns_offline(&dns);
    let browser_ok = browser_active(&browser, &sandbox);
    Some(Enforcement {
        mac,
        dns_ok,
        dns_user_off: dns_off_by_choice,
        dns_paused: dns_is_paused,
        dns_vpn: dns_vpn(&dns),
        dns_unreachable: dns_blocked,
        dns_offline: dns_no_internet,
        dns_detail: dns,
        hostname,
        ipv6,
        firewall,
        transfer_port: nizho_shell_common::send_port::is_open(),
        browser_ok,
        browser_detail: if browser_ok {
            "Of your files Firefox sees only Downloads, its own folder and files you have picked in the file dialog".to_string()
        } else {
            "Needs attention".to_string()
        },
    })
}

fn read_events() -> Vec<Event> {
    match std::fs::read_to_string(LOG_PATH) {
        Ok(body) => parse_log(&body, EVENT_CAP),
        Err(_) => Vec::new(),
    }
}

// ── desktop notifications (session bus) ──────────────────────────────────────

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications",
    gen_blocking = false
)]
trait Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: std::collections::HashMap<&str, zbus::zvariant::Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    fn close_notification(&self, id: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action_key: String) -> zbus::Result<()>;
}

/// Freedesktop urgency: 0 low, 1 normal, 2 critical. KDE keeps a critical popup on screen until it is
/// closed and ignores its timeout, so the privacy notice stays "normal": it expires and stays in history.
fn urgency_for(_n: &Notification) -> u8 { 1 }

/// How long the popup stays up, in milliseconds. Never 0 or -1 (those mean "no expiry" or "server default").
fn expire_ms_for(n: &Notification) -> i32 { if n.critical { 10_000 } else { 8_000 } }

/// The button of the last notice that has one: the notice's id and the page of Settings it opens.
type OpenPage = std::sync::Arc<std::sync::Mutex<Option<(u32, String)>>>;
const ACTION_OPEN: &str = "open";

/// Opens the page when that button is pressed.
async fn open_pages(ses: zbus::Connection, open: OpenPage) {
    use futures_util::StreamExt;
    let Ok(np) = NotificationsProxy::new(&ses).await else { return };
    let Ok(mut actions) = np.receive_action_invoked().await else { return };
    while let Some(signal) = actions.next().await {
        let Ok(args) = signal.args() else { continue };
        let page = open.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|(id, _)| *id == args.id && args.action_key == ACTION_OPEN);
        if let Some((_, page)) = page {
            let _ = tokio::process::Command::new("nizho-settings-gtk").args(["--page", &page]).spawn();
        }
    }
}

async fn send_notification(p: &NotificationsProxy<'_>, n: &Notification, open: &OpenPage) {
    let mut hints = std::collections::HashMap::new();
    let urgency = urgency_for(n);
    hints.insert("urgency", zbus::zvariant::Value::U8(urgency));
    let icon = if n.critical { "security-low" } else { "security-medium" };
    let actions: &[&str] = if n.page.is_some() { &[ACTION_OPEN, "Open Settings"] } else { &[] };
    let sent = p
        .notify("Nizho Privacy", 0, icon, &n.summary, &privacy::as_text(&n.body), actions, hints, expire_ms_for(n))
        .await;
    if let (Ok(id), Some(page)) = (sent, &n.page) {
        *open.lock().unwrap_or_else(|e| e.into_inner()) = Some((id, page.clone()));
    }
}


// ── sign-in pages (captive portals) ──────────────────────────────────────────
//
// NetworkManager reports Connectivity PORTAL (2) when a network answers its
// check with a sign-in page. The tray then offers, once per activation, to open
// that page, with the network's own DNS until the sign-in is done. It changes only the running
// connection (`nmcli device modify`) and puts it back with `nmcli device
// reapply` when Connectivity is FULL (4). The decisions are in `privacy`.

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager",
    gen_blocking = false
)]
trait NmManager {
    #[zbus(property)]
    fn connectivity(&self) -> zbus::Result<u32>;
    #[zbus(property)]
    fn connectivity_check_uri(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn primary_connection(&self) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
    fn get_device_by_ip_iface(&self, iface: &str) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Connection.Active",
    default_service = "org.freedesktop.NetworkManager",
    gen_blocking = false
)]
trait NmActive {
    #[zbus(property)]
    fn id(&self) -> zbus::Result<String>;
    #[zbus(property, name = "Type")]
    fn connection_type(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn vpn(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn devices(&self) -> zbus::Result<Vec<zbus::zvariant::OwnedObjectPath>>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Device",
    default_service = "org.freedesktop.NetworkManager",
    gen_blocking = false
)]
trait NmDevice {
    #[zbus(property)]
    fn interface(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn ip4_connectivity(&self) -> zbus::Result<u32>;
    #[zbus(property)]
    fn ip6_connectivity(&self) -> zbus::Result<u32>;
}

/// The connection the machine is currently using for its default route.
struct Primary {
    /// D-Bus path of the active connection: one value per activation.
    activation: String,
    name: String,
    iface: String,
    is_vpn: bool,
}

async fn read_primary(sys: &zbus::Connection) -> Option<Primary> {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mgr = NmManagerProxy::builder(sys).cache_properties(zbus::proxy::CacheProperties::No).build().await.ok()?;
        let path = mgr.primary_connection().await.ok()?;
        if path.as_str() == "/" { return None; }
        let activation = path.as_str().to_string();
        let act = NmActiveProxy::builder(sys).path(path).ok()?
            .cache_properties(zbus::proxy::CacheProperties::No).build().await.ok()?;
        let kind = act.connection_type().await.ok()?;
        let is_vpn = act.vpn().await.unwrap_or(false) || kind == "vpn" || kind == "wireguard";
        let dev = act.devices().await.ok()?.into_iter().next()?;
        let dev = NmDeviceProxy::builder(sys).path(dev).ok()?
            .cache_properties(zbus::proxy::CacheProperties::No).build().await.ok()?;
        Some(Primary { activation, name: act.id().await.ok()?, iface: dev.interface().await.ok()?, is_vpn })
    }).await.ok().flatten()
}

/// The paused interface's own (Ip4Connectivity, Ip6Connectivity). None when unreadable.
async fn read_device_connectivity(sys: &zbus::Connection, iface: &str) -> Option<(u32, u32)> {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mgr = NmManagerProxy::builder(sys).cache_properties(zbus::proxy::CacheProperties::No).build().await.ok()?;
        let path = mgr.get_device_by_ip_iface(iface).await.ok()?;
        let dev = NmDeviceProxy::builder(sys).path(path).ok()?
            .cache_properties(zbus::proxy::CacheProperties::No).build().await.ok()?;
        Some((dev.ip4_connectivity().await.ok()?, dev.ip6_connectivity().await.ok()?))
    }).await.ok().flatten()
}

/// nizhod's DNS status right now (not the 30 s snapshot), Unknown when unreadable.
async fn read_dns_status(sys: &zbus::Connection) -> DnsStatus {
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        let proxy = NizhodProxy::builder(sys).cache_properties(zbus::proxy::CacheProperties::No).build().await.ok()?;
        proxy.dns_status().await.ok()
    }).await.ok().flatten().map(DnsStatus::from).unwrap_or_default()
}

async fn run_nmcli(args: Vec<String>) -> bool {
    let child = tokio::process::Command::new("nmcli").args(&args).env("LC_ALL", "C").kill_on_drop(true).status();
    match tokio::time::timeout(std::time::Duration::from_secs(10), child).await {
        Ok(Ok(status)) => status.success(),
        _ => false,
    }
}

/// The same change the first-apps window makes, on a thread of its own.
async fn pause_encrypted_dns(iface: &str) -> bool {
    let iface = iface.to_string();
    tokio::task::spawn_blocking(move || nizho_shell_common::dns_pause::pause(&iface)).await.unwrap_or(false)
}

async fn send_offer(p: &NotificationsProxy<'_>, connection: &str) -> Option<u32> {
    let offer = portal_offer(connection);
    let actions: Vec<&str> = offer.actions.iter().flat_map(|(k, l)| [*k, *l]).collect();
    let mut hints = std::collections::HashMap::new();
    hints.insert("urgency", zbus::zvariant::Value::U8(1));
    p.notify("Nizho Privacy", 0, "network-wireless", &offer.summary, &privacy::as_text(&offer.body), &actions, hints, 0).await.ok()
}

/// Opens the page in the person's browser. False when no program did. An opener that is still running after `limit`
/// is the browser itself, or waits for it.
async fn open_page(opener: &str, uri: &str, limit: std::time::Duration) -> bool {
    let Ok(mut child) = tokio::process::Command::new(opener).arg(uri).stdin(std::process::Stdio::null()).spawn() else { return false };
    match tokio::time::timeout(limit, child.wait()).await {
        Ok(done) => done.is_ok_and(|status| status.success()),
        Err(_) => true,
    }
}

async fn send_failure(p: &NotificationsProxy<'_>, connection: &str, what: PortalFailure) {
    let (title, body) = portal_failure(connection, what);
    let hints = std::collections::HashMap::from([("urgency", zbus::zvariant::Value::U8(1))]);
    let _ = p.notify("Nizho Privacy", 0, "network-wireless", title, &privacy::as_text(&body), &[], hints, 10_000).await;
}

use nizho_shell_common::dns_pause::{sign_in_page, since_boot, ASKING_NAME};

async fn portal_watch(sys: zbus::Connection, ses: zbus::Connection) {
    use futures_util::StreamExt;
    let (Ok(mgr), Ok(np)) = (NmManagerProxy::new(&sys).await, NotificationsProxy::new(&ses).await) else { return };
    let Ok(mut actions) = np.receive_action_invoked().await else { return };
    let mut changes = mgr.receive_connectivity_changed().await;
    // The first-apps window asks the same question on its Wi-Fi page.
    let Ok(bus) = zbus::fdo::DBusProxy::new(&ses).await else { return };
    let Ok(mut window) = bus.receive_name_owner_changed_with_args(&[(0, ASKING_NAME)]).await else { return };
    let Ok(asking) = zbus::names::BusName::try_from(ASKING_NAME) else { return };
    // The offer on screen: (notification id, interface to pause, the network's name).
    let mut offer: Option<(u32, String, String)> = None;
    // The activation the last offer was made for: one offer per activation.
    let mut offered_for: Option<String> = None;
    // An interface this tray paused. Restoring it waits for that device's own
    // full access, which is polled while it is paused (the Manager's overall
    // value may already be FULL through another link).
    let mut paused_iface: Option<String> = None;
    let mut watch = privacy::PauseWatch::default();
    // The offer on screen was made after a pause.
    let mut again = false;
    let mut pending = mgr.connectivity().await.ok();
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(5));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        let mut new = None;
        if let Some(v) = pending.take() {
            new = Some(v);
        } else {
            tokio::select! {
                Some(change) = changes.next() => match change.get().await { Ok(v) => new = Some(v), Err(_) => continue },
                Some(signal) = actions.next() => {
                    let Ok(args) = signal.args() else { continue };
                    let Some((id, iface, name)) = offer.clone() else { continue };
                    if args.id != id { continue }
                    offer = None;
                    if args.action_key != ACTION_PAUSE { continue }
                    if !pause_encrypted_dns(&iface).await {
                        send_failure(&np, &name, PortalFailure::Pause).await;
                        continue
                    }
                    (paused_iface, watch) = (Some(iface), privacy::PauseWatch::default());
                    let page = sign_in_page(&mgr.connectivity_check_uri().await.unwrap_or_default());
                    let np = np.clone();
                    // The opener can take its time; what the network does meanwhile is not to wait for it.
                    tokio::spawn(async move {
                        if !open_page("xdg-open", &page, std::time::Duration::from_secs(10)).await { send_failure(&np, &name, PortalFailure::Page).await; }
                    });
                    continue
                },
                Some(owner) = window.next() => {
                    let Ok(args) = owner.args() else { continue };
                    if args.new_owner.is_some() {
                        // The window asks now: no offer stays on screen beside it.
                        if let Some((id, ..)) = offer.take() {
                            let _ = np.close_notification(id).await;
                            offered_for = None;
                        }
                        continue
                    }
                    // Closed, or gone: ask as before.
                    pending = mgr.connectivity().await.ok();
                    continue
                },
                _ = tick.tick(), if paused_iface.is_some() => {}
                else => return,
            }
        }

        if let Some(new) = new {
            let dns = read_dns_status(&sys).await;
            let primary = read_primary(&sys).await;
            if let Some(p) = primary.as_ref() {
                let action = portal_action(new, &dns, p.is_vpn, &p.activation, offered_for.as_deref());
                let window_asks = bus.name_has_owner(asking.clone()).await.unwrap_or(false);
                if offer_now(action, window_asks) {
                    if let Some(id) = send_offer(&np, &p.name).await {
                        if let Some((old, ..)) = offer.replace((id, p.iface.clone(), p.name.clone())) { let _ = np.close_notification(old).await; }
                        offered_for = Some(p.activation.clone());
                    }
                }
            }
            if new == privacy::CONNECTIVITY_FULL { offered_for = None; }
            // Drop the offer together with its notification (it has no timeout), so no dead button stays on screen.
            again &= offer.is_some();
            if !privacy::offer_stands(new, again) {
                if let Some((id, ..)) = offer.take() { let _ = np.close_notification(id).await; }
            }
            // Every link is down: the pause ended with it.
            if new <= 1 { (paused_iface, watch) = (None, privacy::PauseWatch::default()); }
            // Paused by a tray that was restarted, or by something else: nizhod says so.
            if paused_iface.is_none() && dns == DnsStatus::PausedForSignIn {
                paused_iface = primary.map(|p| p.iface);
            }
        }

        // Restore: the interface this tray paused wins over whatever is primary now.
        if let Some(iface) = paused_iface.clone() {
            if let Some((ip4, ip6)) = read_device_connectivity(&sys, &iface).await {
                if device_is_full(ip4, ip6) {
                    run_nmcli(reapply_args(&iface)).await;
                    (paused_iface, watch) = (None, privacy::PauseWatch::default());
                    continue;
                }
            }
            let now = mgr.connectivity().await.unwrap_or(0);
            if let Some(offer_again) = watch.over(&read_dns_status(&sys).await, now, since_boot()) {
                paused_iface = None;
                if offer_again {
                    // As on the first report of the sign-in page, also when NetworkManager no longer finds it.
                    (offered_for, again, pending) = (None, true, Some(privacy::CONNECTIVITY_PORTAL));
                }
            }
        }
    }
}

/// Remembers up to when the choices are told, for this account.
fn told_file() -> Option<std::path::PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME").map(std::path::PathBuf::from).filter(|p| p.is_absolute())
        .or_else(|| Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?;
    Some(state.join("nizho/told-until"))
}

// ── main loop ────────────────────────────────────────────────────────────────

/// One reading of nizhod and the event log.
async fn snapshot(t: u64) -> (Status, Vec<Event>) {
    let (enf, stale) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let sys = zbus::Connection::system().await.ok()?;
        let proxy = NizhodProxy::builder(&sys)
            .cache_properties(zbus::proxy::CacheProperties::No).build().await.ok()?;
        let enf = read_enforcement(&proxy).await;
        // An answer that is too old is a stale check; no answer at all is unavailable.
        let stale = enf.is_none()
            && proxy.last_check().await.ok()
                .is_some_and(|last| last != 0 && !check_is_fresh(Some(last), t, POLL_SECS));
        Some((enf, stale))
    }).await.ok().flatten().unwrap_or((None, false));
    let events = read_events();
    let drifts_recent = drifts_since(&events, t.saturating_sub(RECENT_DRIFT_WINDOW));
    let recent_drift = events.iter().any(|e| e.is_drift() && e.ts >= t.saturating_sub(RECENT_DRIFT_WINDOW));

    let (enf_now, nizhod_up) = match enf {
        Some(e) => (e, true),
        None => (Enforcement::default(), false),
    };
    let lvl = if nizhod_up { level(&enf_now, recent_drift) } else { Level::Critical };
    let status = Status { enf: enf_now, level: lvl, drifts_recent, nizhod_up, stale };
    (status, events)
}

/// `--status`: print the level and the header line once, for the launcher.
fn status_line(status: &Status) -> String {
    let lvl = if !status.nizhod_up {
        "unknown"
    } else {
        match status.level {
            Level::Ok => "ok",
            Level::Warn => "warn",
            Level::Critical => "critical",
        }
    };
    format!("{lvl}\t{}", status.header())
}

#[tokio::main]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("--status") {
        let (status, _) = snapshot(now()).await;
        println!("{}", status_line(&status));
        return;
    }

    tracing_subscriber::fmt().with_target(false).without_time().init();

    let ses = zbus::Connection::session().await.ok();
    let notifier_proxy = match &ses {
        Some(c) => NotificationsProxy::new(c).await.ok(),
        None => None,
    };

    let open = OpenPage::default();
    if let Some(ses) = ses.clone() { tokio::spawn(open_pages(ses, open.clone())); }

    if let (Some(ses), Ok(sys)) = (ses.clone(), zbus::Connection::system().await) {
        tokio::spawn(portal_watch(sys, ses));
    }

    // start_ts = now so pre-existing log lines from earlier boots never fire.
    let mut notifier = Notifier::new(NOTIFY_MIN_GAP_SECS, now());

    let told_file = told_file();
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let mut told = told_until(told_file.as_deref().and_then(|f| std::fs::read_to_string(f).ok()).as_deref(), &read("/proc/uptime"), now());

    loop {
        let t = now();
        let (next, events) = snapshot(t).await;

        if let (Some(np), Some((n, last))) = (&notifier_proxy, choice_notice(&events, told, t)) {
            send_notification(np, &n, &open).await;
            told = last;
            if let Some(file) = &told_file {
                let _ = file.parent().map(std::fs::create_dir_all);
                let _ = std::fs::write(file, format!("{last}\n"));
            }
        }

        // Notify (only when nizhod is reachable — otherwise state is unknown, not "down").
        if next.nizhod_up {
            if let (Some(np), Some(n)) = (&notifier_proxy, notifier.evaluate(&events, &next.enf, t)) {
                send_notification(np, &n, &open).await;
            }
        }

        tokio::time::sleep(std::time::Duration::from_secs(POLL_SECS)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn critical_privacy_notice_is_normal_urgency_and_expires() {
        // KDE never expires a critical popup (it sat over App Library for 19 minutes on the Nokia).
        for critical in [true, false] {
            let n = Notification { summary: String::new(), body: String::new(), critical, page: None };
            assert_eq!(urgency_for(&n), 1, "never critical urgency");
            let ms = expire_ms_for(&n);
            assert!((1_000..=15_000).contains(&ms), "has a real expiry, got {ms}");
        }
    }

    /// A browser that does not come up is noticed; an opener that stays is taken for the browser.
    #[tokio::test]
    async fn a_page_counts_as_opened_only_when_a_program_took_it() {
        let limit = std::time::Duration::from_secs(10);
        assert!(open_page("true", "http://example.org", limit).await);
        assert!(!open_page("false", "http://example.org", limit).await);
        assert!(!open_page("/nonexistent/opener", "http://example.org", limit).await);
        assert!(open_page("sleep", "2", limit / 100).await);
    }

    #[test]
    fn unknown_status_says_so() {
        let status = Status::default();
        assert!(status.header().starts_with("Unavailable"));
        let stale = Status { stale: true, ..Status::default() };
        assert!(stale.header().starts_with("Not recently checked"));
    }

    #[test]
    fn status_line_never_reports_ok_without_a_fresh_check() {
        let status = Status::default();
        assert!(status_line(&status).starts_with("unknown\tUnavailable"));
        let up = Status { nizhod_up: true, ..Status::default() };
        assert_eq!(status_line(&up), "ok\tPrivacy settings are in place");
    }
}
