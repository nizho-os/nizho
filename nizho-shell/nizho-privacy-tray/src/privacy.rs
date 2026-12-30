//! Pure, binding-agnostic core of the privacy notices (formerly a tray icon, whose name the crate keeps).
//!
//! No D-Bus and no GUI live here — only the honest state/event model and the
//! rules that decide (a) the status level, (b) the per-setting rows, (c) how many
//! drifts happened today, and (d) whether a new event is worth a notification.
//! Keeping this pure makes the trust-critical behaviour unit-testable without a
//! running Plasma session.
//!
//! Honesty rules baked in (the project's standing honesty rules):
//!   * We report enforcement STATE and NOTABLE EVENTS — never per-connection or
//!     per-domain traffic (that would be a surveillance layer; phase 2 only).
//!   * The positive default is silence: "Privacy settings are in place".
//!   * Only a real, new drift (warn) or a protection currently DOWN (critical)
//!     may notify. Routine/info events never do. Notifications are rate-limited
//!     and coalesced so warning-fatigue can't set in.

use std::time::Duration;

use serde::Deserialize;
use nizho_shell_common::{BrowserSandbox, DnsStatus, SandboxStatus};

pub fn dns_active(value: &str) -> bool {
    DnsStatus::from(value).is_encrypted()
}

/// The user allowed unencrypted DNS on the current network (nizhod reports
/// ForcedPlaintext only for an explicit per-network exception).
pub fn dns_user_off(value: &str) -> bool {
    DnsStatus::from(value) == DnsStatus::ForcedPlaintext
}

/// Encrypted DNS is switched off on the running connection only, for the
/// network's sign-in page (nizhod reports PausedForSignIn).
pub fn dns_paused(value: &str) -> bool {
    DnsStatus::from(value) == DnsStatus::PausedForSignIn
}

/// A VPN is on and its own DNS server answers the lookups (nizhod: VpnDns).
pub fn dns_vpn(value: &str) -> bool {
    DnsStatus::from(value) == DnsStatus::VpnDns
}

/// The tray's wording for that state.
pub const DNS_VPN_TEXT: &str = "Using the VPN's DNS server";

/// Encrypted DNS is set up and its server answers on port 443, but name
/// lookups fail on this network (nizhod: ServerUnreachable).
pub fn dns_unreachable(value: &str) -> bool {
    DnsStatus::from(value) == DnsStatus::ServerUnreachable
}

/// Website names don't load and the encrypted DNS server can't be connected to
/// (nizhod: Offline).
pub fn dns_offline(value: &str) -> bool {
    DnsStatus::from(value) == DnsStatus::Offline
}

/// The tray's wording for those two states.
pub const DNS_UNREACHABLE_TEXT: &str = "Encrypted DNS lookups fail on this network.";
pub const DNS_OFFLINE_TEXT: &str = "Website names don't load on this network. It may have no internet access, need a sign-in page, or block the DNS server.";

pub fn browser_active(mode: &str, sandbox: &str) -> bool {
    BrowserSandbox::from(mode).is_isolated() && SandboxStatus::from(sandbox).is_active()
}

/// Live snapshot of nizhod's enforcement, read from its D-Bus properties.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Enforcement {
    pub mac: bool,
    pub dns_detail: String,
    pub dns_ok: bool,
    /// DNS is unencrypted because the user chose that for this network.
    pub dns_user_off: bool,
    /// Encrypted DNS is paused for this network's sign-in page.
    pub dns_paused: bool,
    /// A VPN's own DNS server answers the lookups.
    pub dns_vpn: bool,
    /// Lookups to the encrypted DNS server fail on this network.
    pub dns_unreachable: bool,
    /// Lookups fail and the server can't be connected to either.
    pub dns_offline: bool,
    pub hostname: bool,
    pub ipv6: bool,
    pub firewall: bool,
    /// Phone Transfer has its one port open.
    pub transfer_port: bool,
    pub browser_detail: String,
    pub browser_ok: bool,
}

/// One row in the tray panel: a protection and its live status.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: &'static str,
    pub detail: String,
    pub active: bool,
}

impl Enforcement {
    /// The six setting rows, in a stable order.
    pub fn rows(&self) -> Vec<Row> {
        vec![
            Row { name: "Private network address", detail: if self.mac { "Random on each network".into() } else { "Not random".into() }, active: self.mac },
            Row {
                name: "Encrypted DNS",
                detail: if self.dns_user_off {
                    "Unencrypted on this network (set for this network)".into()
                } else if self.dns_paused {
                    "Paused for this network's sign-in page".into()
                } else if self.dns_vpn {
                    DNS_VPN_TEXT.into()
                } else if self.dns_unreachable {
                    DNS_UNREACHABLE_TEXT.into()
                } else if self.dns_offline {
                    DNS_OFFLINE_TEXT.into()
                } else if self.dns_detail == "Unknown" {
                    // "Unknown" is the internal value for an unreadable status; people see "Unavailable".
                    "Unavailable".into()
                } else {
                    self.dns_detail.clone()
                },
                active: self.dns_ok,
            },
            Row { name: "Computer name", detail: if self.hostname { "Nizho keeps the saved name".into() } else { "No usable name is saved".into() }, active: self.hostname },
            Row { name: "Temporary IPv6 addresses", detail: if self.ipv6 { "On".into() } else { "Off".into() }, active: self.ipv6 },
            Row { name: "Sandboxed browser", detail: self.browser_detail.clone(), active: self.browser_ok },
            Row { name: "Firewall", detail: if self.firewall { nizho_shell_common::send_port::rejects("Rejects incoming connections", self.transfer_port) } else { "Needs attention".into() }, active: self.firewall },
        ]
    }

    /// True only when every protection is currently active.
    pub fn all_active(&self) -> bool {
        self.mac && self.dns_ok && self.hostname && self.ipv6 && self.browser_ok && self.firewall
    }

    /// Settings that are NOT in place and that the user didn't choose to turn
    /// off (for a critical alert).
    pub fn down(&self) -> Vec<&'static str> {
        self.rows()
            .into_iter()
            .filter(|r| !r.active && !(r.name == "Encrypted DNS" && (self.dns_user_off || self.dns_paused || self.dns_vpn || self.dns_unreachable || self.dns_offline)))
            .map(|r| r.name)
            .collect()
    }
}

/// Overall state, driving the tray icon and header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Level {
    #[default]
    Ok,       // all protections active, no recent drift
    Warn,     // all active now, but a drift was auto-corrected recently
    Critical, // a protection is currently down
}

impl Level {
    /// `drifts_recent` counts the times a setting stopped matching in the last 6 hours, the same window
    /// that makes the level Warn. A drift can also be a check that timed out, so it is never called a change.
    pub fn header(self, drifts_recent: usize) -> String {
        match self {
            Level::Ok => "Privacy settings are in place".to_string(),
            Level::Warn if drifts_recent <= 1 => "A privacy setting stopped matching in the last 6 hours".to_string(),
            Level::Warn => format!("Privacy settings stopped matching {drifts_recent} times in the last 6 hours"),
            Level::Critical => "A privacy setting needs attention".to_string(),
        }
    }
}

/// Fail closed on missing/zero, future (clock rollback), or expired timestamps.
/// Freshness describes the check, not whether any control succeeded.
pub fn check_is_fresh(last_check: Option<u64>, now: u64, poll_secs: u64) -> bool {
    last_check.filter(|&last| last != 0)
        .and_then(|last| now.checked_sub(last))
        .is_some_and(|age| age < poll_secs.saturating_mul(3))
}

fn plural(n: usize) -> &'static str { if n == 1 { "" } else { "s" } }

/// Decide the tray level from live enforcement plus whether a drift happened
/// recently. A protection currently down always wins (critical).
pub fn level(enf: &Enforcement, recent_drift: bool) -> Level {
    if !enf.down().is_empty() {
        Level::Critical
    } else if !enf.all_active() || recent_drift {
        // Something is off by the user's own choice, or a drift was corrected.
        Level::Warn
    } else {
        Level::Ok
    }
}

/// One structured event as nizhod writes it to /var/log/nizho/privacy.jsonl.
/// The writer emits `{"ts":N,"cat":"..","ev":"..","msg":".."}` per line.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Event {
    pub ts: u64,
    pub cat: String,
    pub ev: String,
    pub msg: String,
    /// The sentences for a notice, on an event the person is told about.
    #[serde(default)]
    pub say: Option<String>,
    /// The page of Settings with the switch it is about.
    #[serde(default)]
    pub page: Option<String>,
}

impl Event {
    /// Info-level events never notify (started/ready/recovered/etc.).
    pub fn is_drift(&self) -> bool {
        self.ev == "drift"
    }
}

/// Parse one JSONL line into an Event, tolerating blank/garbled lines.
pub fn parse_line(line: &str) -> Option<Event> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    serde_json::from_str::<Event>(line).ok()
}

/// Parse a whole log body, keeping only the most recent `cap` events.
pub fn parse_log(body: &str, cap: usize) -> Vec<Event> {
    let mut all: Vec<Event> = body.lines().filter_map(parse_line).collect();
    if all.len() > cap {
        all.drain(0..all.len() - cap);
    }
    all
}

/// Number of drift events at or after `since_ts` (used for "N drifts today"
/// with `since_ts` = local midnight).
pub fn drifts_since(events: &[Event], since_ts: u64) -> usize {
    events.iter().filter(|e| e.is_drift() && e.ts >= since_ts).count()
}

/// A notification the tray should raise.
#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub summary: String,
    pub body: String,
    pub critical: bool,
    /// The page of Settings the notice's button opens; no button without one.
    pub page: Option<String>,
}

/// Decides, honestly and sparingly, when to raise a desktop notification.
///
/// * Only new drift events (warn) and a protection that is currently down
///   (critical) qualify. Info events are ignored entirely.
/// * At most one notification per `min_gap_secs`; extra events coalesce.
/// * `last_seen_ts` guarantees an event is considered at most once, so a
///   restart re-reading the log can't re-fire old notifications.
pub struct Notifier {
    pub min_gap_secs: u64,
    last_fire: Option<u64>,
    last_seen_ts: u64,
    /// When the current "something is down" episode started, if one is open.
    /// Critical fires once per episode, and only after it has lasted
    /// DOWN_CONFIRM_SECS: a setting that heals by the next check (a slow
    /// firewalld right after boot) is not worth an alarm.
    down_since: Option<u64>,
    fired_this_episode: bool,
}

/// Two tray polls apart (POLL_SECS is 30), with a little slack.
pub const DOWN_CONFIRM_SECS: u64 = 25;

impl Notifier {
    pub fn new(min_gap_secs: u64, start_ts: u64) -> Self {
        Self { min_gap_secs, last_fire: None, last_seen_ts: start_ts, down_since: None, fired_this_episode: false }
    }

    fn rate_ok(&self, now: u64) -> bool {
        match self.last_fire {
            Some(t) => now.saturating_sub(t) >= self.min_gap_secs,
            None => true,
        }
    }

    /// Evaluate one tick. `events` is the full recent log; `enf` is the live
    /// state; `now` is the current unix time. Returns a notification to raise,
    /// or None. Mutates internal bookkeeping either way.
    pub fn evaluate(&mut self, events: &[Event], enf: &Enforcement, now: u64) -> Option<Notification> {
        // Critical: a protection is down and has stayed down across two checks.
        // Fire once per episode and respect the rate limit.
        let down = enf.down();
        let is_down = !down.is_empty();
        if !is_down {
            self.down_since = None;
            self.fired_this_episode = false;
        } else if self.down_since.is_none() {
            self.down_since = Some(now);
        }
        let lasted = self.down_since.is_some_and(|s| now.saturating_sub(s) >= DOWN_CONFIRM_SECS);
        let critical = if is_down && lasted && !self.fired_this_episode && self.rate_ok(now) {
            Some(Notification {
                summary: "A privacy setting needs attention".to_string(),
                body: format!("Needs attention: {}. Privacy in Settings shows it.", down.join(", ")),
                critical: true,
                page: None,
            })
        } else {
            None
        };
        if let Some(n) = critical {
            self.fired_this_episode = true;
            self.last_fire = Some(now);
            // still advance last_seen so drift events up to now aren't re-counted
            self.advance_seen(events);
            return Some(n);
        }

        // Warn: new drift events since we last looked, once they are
        // DOWN_CONFIRM_SECS old and still not fixed. nizhod often repairs a
        // drift within the same second (an interface coming back after
        // sleep); a popup for something already fixed is only noise. The
        // status line still says it for six hours either way.
        let settled = now.saturating_sub(DOWN_CONFIRM_SECS);
        let fresh: Vec<&Event> = events.iter()
            .filter(|e| e.is_drift() && e.ts > self.last_seen_ts && e.ts <= settled)
            .filter(|d| !events.iter().any(|r| r.ev == "recovered" && r.cat == d.cat && r.ts >= d.ts))
            .collect();
        // Events newer than `settled` stay unseen until they can be judged.
        if let Some(max) = events.iter().map(|e| e.ts).filter(|ts| *ts <= settled).max() {
            if max > self.last_seen_ts {
                self.last_seen_ts = max;
            }
        }
        if fresh.is_empty() || !self.rate_ok(now) {
            return None;
        }
        let n = fresh.len();
        let summary = "Privacy configuration drift detected".to_string();
        let body = if n == 1 {
            fresh[0].msg.clone()
        } else {
            format!("{n} privacy configuration drifts detected.")
        };
        self.last_fire = Some(now);
        Some(Notification { summary, body, critical: false, page: None })
    }

    fn advance_seen(&mut self, events: &[Event]) {
        if let Some(max) = events.iter().map(|e| e.ts).max() {
            if max > self.last_seen_ts {
                self.last_seen_ts = max;
            }
        }
    }
}

/// The notice for choices nizhod saw for the first time, for what it changed back and for what a new version opened, and the time up to which they are told.
/// nizhod writes each of them once (nizhod/src/record.rs), so none is repeated here, and none waits
/// for `NOTIFY_MIN_GAP_SECS`. Events of the running second stay for the next look: another one can
/// still be written in it.
pub fn choice_notice(events: &[Event], told_until: u64, now: u64) -> Option<(Notification, u64)> {
    let new: Vec<&Event> = events.iter().filter(|e| matches!(e.ev.as_str(), "choice" | "put-back" | "opened") && e.ts > told_until && e.ts < now && e.say.is_some()).collect();
    let last = new.iter().map(|e| e.ts).max()?;
    let body = new.iter().filter_map(|e| e.say.clone()).collect::<Vec<_>>().join("\n");
    let summary = match new[..] {
        [one] => one.msg.clone(),
        _ if new.iter().all(|e| e.ev == "choice") => format!("{} settings changed from default", new.len()),
        _ => format!("{} changes to privacy settings", new.len()),
    };
    // The page goes into a command line: letters, "/" and "-" only, a letter first.
    let plain = |p: &&String| p.starts_with(|c: char| c.is_ascii_alphabetic()) && p.chars().all(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '-'));
    let page = new[0].page.as_ref().filter(plain).filter(|p| new.iter().all(|e| e.page.as_ref() == Some(*p))).cloned();
    Some((Notification { summary, body, critical: false, page }, last))
}

/// What the file with that time holds. Without it, as after an update or for a new account, the
/// choices since this computer started are told: nizhod can see one before anybody signs in.
pub fn told_until(file: Option<&str>, uptime: &str, now: u64) -> u64 {
    let up = || uptime.split('.').next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    file.and_then(|t| t.trim().parse().ok()).unwrap_or_else(|| now.saturating_sub(up()))
}

// ── sign-in pages (captive portals) ──────────────────────────────────────────

/// NetworkManager's NMConnectivityState values the tray cares about.
pub const CONNECTIVITY_PORTAL: u32 = 2;
pub const CONNECTIVITY_LIMITED: u32 = 3;
pub const CONNECTIVITY_FULL: u32 = 4;

/// What the tray does when NetworkManager's Connectivity changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortalAction {
    Nothing,
    /// Ask whether to open the sign-in page, with the network's own DNS until the sign-in is done.
    Offer,
}

/// `new` is the Manager's Connectivity now, `dns` the status nizhod reports,
/// `primary_is_vpn` whether the primary connection is a VPN, `activation` the
/// D-Bus path of the primary active connection and `offered_for` the activation
/// the tray last offered on.
///
/// PORTAL asks once per activation. Under strict encrypted DNS NetworkManager
/// often reports LIMITED first and PORTAL later, so nothing is keyed on the
/// previous value: LIMITED then PORTAL still asks, and a repeated PORTAL on the
/// same activation does not. It asks only while DNS is reported Encrypted, so
/// it never offers to pause what is already off or paused, and never over a VPN.
/// ServerUnreachable and Offline count too: a sign-in page is the usual reason
/// the encrypted server can't be reached (before sign-in the network often
/// blocks port 443 to it as well), and pausing is the way past it.
/// LIMITED and FULL ask nothing.
pub fn portal_action(new: u32, dns: &DnsStatus, primary_is_vpn: bool, activation: &str, offered_for: Option<&str>) -> PortalAction {
    if new == CONNECTIVITY_PORTAL
        && !primary_is_vpn
        && (dns.is_encrypted() || matches!(dns, DnsStatus::ServerUnreachable | DnsStatus::Offline))
        && offered_for != Some(activation)
    {
        PortalAction::Offer
    } else {
        PortalAction::Nothing
    }
}

/// nizhod ends a pause after 30 minutes at most: at its last check before that. It starts to count a little before
/// this program does.
const PAUSE_RAN_OUT: Duration = Duration::from_secs(28 * 60);

/// Follows one pause in nizhod's status, to offer it again when the sign-in page is still there after nizhod ended
/// it: after 30 minutes, or for a VPN, and then not before that VPN is off.
#[derive(Default)]
pub struct PauseWatch {
    /// On the clock of `dns_pause::since_boot`, as nizhod counts: sleep is part of the 30 minutes.
    since: Option<Duration>,
    vpn: bool,
    /// NetworkManager reported a sign-in page during the pause.
    page: bool,
}

impl PauseWatch {
    /// One reading. None while the pause goes on, and when the status says nothing about it (a failed check).
    /// When it is over, whether to offer it again: not when the person ended it.
    pub fn over(&mut self, dns: &DnsStatus, connectivity: u32, now: Duration) -> Option<bool> {
        match dns {
            DnsStatus::PausedForSignIn => {
                self.since.get_or_insert(now);
                self.page |= connectivity == CONNECTIVITY_PORTAL;
                None
            }
            DnsStatus::VpnDns => { self.vpn |= self.since.is_some(); None }
            DnsStatus::Encrypted | DnsStatus::ServerUnreachable | DnsStatus::Offline => {
                let since = self.since?;
                let was = std::mem::take(self);
                Some(was.page && connectivity != CONNECTIVITY_FULL && (was.vpn || now.saturating_sub(since) >= PAUSE_RAN_OUT))
            }
            _ => None,
        }
    }
}

/// Whether an offer on screen still stands. After a pause NetworkManager may no longer find the sign-in page, because
/// the network blocks the encrypted DNS server and the address of its check is not found: that offer stays.
pub fn offer_stands(connectivity: u32, after_a_pause: bool) -> bool {
    connectivity == CONNECTIVITY_PORTAL || (after_a_pause && connectivity == CONNECTIVITY_LIMITED)
}


/// A paused connection goes back to encrypted DNS when the paused device itself
/// has full access on IPv4 or IPv6 (its own Ip4Connectivity / Ip6Connectivity,
/// not the Manager's overall value: a working ethernet link must not restore
/// Wi-Fi that is still waiting for its sign-in).
pub fn device_is_full(ip4: u32, ip6: u32) -> bool {
    ip4 == CONNECTIVITY_FULL || ip6 == CONNECTIVITY_FULL
}

/// The notification that offers the pause. Not subject to NOTIFY_MIN_GAP_SECS.
#[derive(Clone, Debug, PartialEq)]
pub struct PortalOffer {
    pub summary: String,
    pub body: String,
    /// (key, label) pairs in the order the notification shows them.
    pub actions: Vec<(&'static str, &'static str)>,
}

pub const ACTION_PAUSE: &str = "pause";
pub const ACTION_DECLINE: &str = "no";

/// While the first-apps window is on its Wi-Fi page it asks the same question itself.
pub fn offer_now(action: PortalAction, window_is_asking: bool) -> bool {
    action == PortalAction::Offer && !window_is_asking
}

pub fn portal_offer(connection: &str) -> PortalOffer {
    PortalOffer {
        summary: "This network needs a sign-in page".to_string(),
        body: format!(
            "If you open it, the names of the sites you look up go to \u{201c}{}\u{201d} unencrypted until the internet works, at most 30 minutes.",
            shown_name(connection)
        ),
        actions: vec![(ACTION_PAUSE, "Open sign-in page"), (ACTION_DECLINE, "Not now")],
    }
}

/// What went wrong after "Open sign-in page".
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PortalFailure {
    /// The network's own DNS could not be turned on, so the page was not tried. Connecting again brings a new offer.
    Pause,
    /// The network's own DNS is on, and no program opened the page.
    Page,
}

/// The title and the words that say it.
pub fn portal_failure(connection: &str, what: PortalFailure) -> (&'static str, String) {
    ("The sign-in page could not be opened", match what {
        PortalFailure::Pause => format!("Disconnect from \u{201c}{}\u{201d}, connect again and press \u{201c}Open sign-in page\u{201d} once more.", shown_name(connection)),
        PortalFailure::Page => nizho_shell_common::dns_pause::NO_BROWSER.to_string(),
    })
}

/// The body of a notification for the desktop, which reads `<b>`, `<img>` and `&amp;` in it as markup.
/// Every body goes through here: it can hold a name that a network or another person chose.
pub fn as_text(body: &str) -> String {
    body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// A connection name as shown in a notification. The network chooses it: signs that turn the words after it around, or
/// add a line, are left out, and the length is bounded.
fn shown_name(name: &str) -> String {
    let name = nizho_shell_common::plain_name(name).unwrap_or_else(|| "Unnamed network".into());
    let mut out: String = name.chars().take(64).collect();
    if name.chars().count() > 64 { out.push_str("..."); }
    out
}

#[cfg(test)]
use nizho_shell_common::dns_pause::pause_args;

/// Arguments for `nmcli` that re-apply the saved profile to the running connection.
pub fn reapply_args(iface: &str) -> Vec<String> {
    ["device", "reapply", iface].map(String::from).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_choice_is_told_once_and_one_made_before_signing_in_too() {
        let line = |ts: u64, n: &str| format!(r#"{{"ts":{ts},"cat":"dns","ev":"choice","msg":"DNS server set for \u201c{n}\u201d","say":"Names on {n}."}}"#);
        let log = format!("{}\n{}\n{}\n", line(100, "Home"), r#"{"ts":150,"cat":"dns","ev":"recovered","msg":"Setting confirmed again"}"#, line(200, "Office"));
        let events = parse_log(&log, 60);
        let (n, last) = choice_notice(&events, 150, 300).unwrap();
        assert_eq!((n.summary.as_str(), n.body.as_str(), n.critical, last), ("DNS server set for \u{201c}Office\u{201d}", "Names on Office.", false, 200));
        assert_eq!(choice_notice(&events, last, 330), None);
        // Several since the last look: one notice.
        let (n, last) = choice_notice(&events, 0, 300).unwrap();
        assert_eq!((n.summary.as_str(), n.body.as_str(), last), ("2 settings changed from default", "Names on Home.\nNames on Office.", 200));
        // Written in this second: told at the next look, with any other one of that second.
        assert_eq!(choice_notice(&events, 100, 200), None);
        // No file yet: from the start of the computer. A file that is no number is no file.
        assert_eq!((told_until(None, "950.20 3000.1", 1000), told_until(Some("x"), "950.20 1", 1000), told_until(Some("170\n"), "950.20 1", 1000)), (50, 50, 170));
        assert_eq!(told_until(None, "", 1000), 1000);
    }

    #[test]
    fn what_nizho_put_back_is_told_with_the_page_of_its_switch() {
        let back = r#"{"ts":100,"cat":"firewall","ev":"put-back","msg":"The port was closed","say":"Nizho closed it.","page":"Advanced"}"#;
        let choice = r#"{"ts":110,"cat":"dns","ev":"choice","msg":"DNS server set","say":"Names on Home."}"#;
        let told = |log: &str| choice_notice(&parse_log(log, 60), 0, 300).unwrap().0;
        let n = told(back);
        assert_eq!((n.summary.as_str(), n.body.as_str(), n.page.as_deref()), ("The port was closed", "Nizho closed it.", Some("Advanced")));
        assert_eq!(told(choice).page, None);
        let n = told(&format!("{back}\n{choice}"));
        assert_eq!((n.summary.as_str(), n.page.as_deref()), ("2 changes to privacy settings", None), "one button cannot be about both");
        for page in ["Wi-Fi", "Privacy/dns"] {
            assert_eq!(told(&back.replace("Advanced", page)).page.as_deref(), Some(page));
        }
        // A port the version itself opened. Without sentences it is only a line in the list.
        let opened = back.replace("put-back", "opened").replace("Advanced", "Privacy/firewall");
        let n = told(&opened);
        assert_eq!((n.body.as_str(), n.page.as_deref()), ("Nizho closed it.", Some("Privacy/firewall")));
        assert_eq!(choice_notice(&parse_log(&opened.replace(r#","say":"Nizho closed it.""#, ""), 60), 0, 300), None);
        // Only a page of Settings is opened, whatever the log says.
        for page in ["--help", "-Wi",  "/bin/sh", "Devices phone", ""] {
            assert_eq!(told(&back.replace("Advanced", page)).page, None, "{page}");
        }
        // Put back is not a drift: nothing else is told about it.
        assert!(!parse_log(back, 60)[0].is_drift());
    }

    #[test]
    fn freshness_requires_a_completed_recent_check() {
        for last in [None, Some(0), Some(101), Some(10)] {
            assert!(!check_is_fresh(last, 100, 30), "{last:?}");
        }
        assert!(check_is_fresh(Some(11), 100, 30));
        assert!(check_is_fresh(Some(100), 100, 30));
        assert!(!check_is_fresh(Some(100), 100, 0));
        assert!(!check_is_fresh(Some(88), 100, 4));
        assert!(check_is_fresh(Some(89), 100, 4));
    }

    #[test]
    fn failed_daemon_values_raise_attention() {
        for dns in ["Plaintext", "Degraded", "Error", "Initializing", "Unknown", "", "future-state"] {
            let mut e = enf_all_on();
            e.dns_ok = dns_active(dns);
            assert_eq!(level(&e, false), Level::Critical, "{dns}");
        }
        assert!(dns_active("Encrypted"));
        for (mode, sandbox) in [("None", "Active"), ("Ephemeral", "Inactive"), ("Ephemeral", "Partial"), ("Unknown", "Active"), ("Ephemeral", "Unknown")] {
            let mut e = enf_all_on();
            e.browser_ok = browser_active(mode, sandbox);
            assert_eq!(level(&e, false), Level::Critical, "{mode}/{sandbox}");
        }
        assert!(browser_active("Ephemeral", "Active"));
    }

    #[test]
    fn a_dns_exception_the_user_chose_is_shown_but_never_alarms() {
        let mut e = enf_all_on();
        e.dns_ok = dns_active("ForcedPlaintext");
        e.dns_user_off = dns_user_off("ForcedPlaintext");
        assert!(!e.dns_ok && e.dns_user_off);
        assert!(!e.all_active(), "never claims everything is in place");
        assert!(e.down().is_empty(), "a user choice isn't a failure");
        assert_eq!(level(&e, false), Level::Warn);
        let mut n = Notifier::new(60, 0);
        assert!(n.evaluate(&[], &e, 1000).is_none(), "no alarm for the user's own choice");
        assert!(e.rows().iter().any(|r| r.name == "Encrypted DNS" && r.detail == "Unencrypted on this network (set for this network)"));
    }

    #[test]
    fn alerts_never_promise_protection() {
        let mut e = enf_all_on();
        e.mac = false;
        let mut notifier = Notifier::new(60, 0);
        assert!(notifier.evaluate(&[], &e, 1000).is_none(), "not on the first check");
        let n = notifier.evaluate(&[], &e, 1030).unwrap();
        let text = format!("{} {}", n.summary, n.body).to_lowercase();
        assert!(!text.contains("protect"), "{text}");
        for l in [Level::Ok, Level::Warn, Level::Critical] {
            assert!(!l.header(0).to_lowercase().contains("protect"));
        }
    }

    fn enf_all_on() -> Enforcement {
        Enforcement {
            mac: true,
            dns_detail: "Quad9 (DoT)".into(),
            dns_ok: true,
            dns_user_off: false,
            dns_paused: false,
            dns_vpn: false,
            dns_unreachable: false,
            dns_offline: false,
            hostname: true,
            ipv6: true,
            firewall: true,
            transfer_port: false,
            browser_detail: "Ephemeral sandbox".into(),
            browser_ok: true,
        }
    }

    #[test]
    fn the_open_port_of_a_transfer_is_named() {
        let line = |open| Enforcement { transfer_port: open, ..enf_all_on() }.rows()[5].detail.clone();
        assert_eq!(line(false), "Rejects incoming connections");
        assert_eq!(line(true), "Rejects incoming connections, except one port that Phone Transfer has open now");
    }

    #[test]
    fn unconfirmed_firewall_cannot_show_a_green_tray() {
        let mut e = enf_all_on();
        e.firewall = false;
        assert!(!e.all_active());
        assert_eq!(level(&e, false), Level::Critical);
        assert_eq!(e.down(), vec!["Firewall"]);
        assert!(!e.rows().last().unwrap().active);
    }

    #[test]
    fn all_active_and_rows() {
        let e = enf_all_on();
        assert!(e.all_active());
        assert_eq!(e.rows().len(), 6);
        assert!(e.rows().iter().all(|r| r.active));
        assert!(e.down().is_empty());
    }

    #[test]
    fn a_setting_that_is_not_in_place_is_worded_one_way() {
        let e = Enforcement::default();
        let fw = e.rows().into_iter().find(|r| r.name == "Firewall").unwrap();
        assert_eq!(fw.detail, "Needs attention");
        let h = Level::Critical.header(0);
        assert_eq!(h, "A privacy setting needs attention");
        assert!(!h.contains("off"), "a running setting is never called off");
    }

    #[test]
    fn level_transitions() {
        let e = enf_all_on();
        assert_eq!(level(&e, false), Level::Ok);
        assert_eq!(level(&e, true), Level::Warn); // recent drift but all active now
        let mut d = e.clone();
        d.mac = false;
        assert_eq!(level(&d, false), Level::Critical); // down beats everything
        assert_eq!(level(&d, true), Level::Critical);
        assert_eq!(d.down(), vec!["Private network address"]);
    }

    #[test]
    fn level_headers() {
        assert_eq!(Level::Ok.header(0), "Privacy settings are in place");
        assert_eq!(Level::Ok.header(2), "Privacy settings are in place");
        assert_eq!(Level::Warn.header(1), "A privacy setting stopped matching in the last 6 hours");
        assert_eq!(Level::Warn.header(3), "Privacy settings stopped matching 3 times in the last 6 hours");
        for n in 0..5 {
            for l in [Level::Ok, Level::Warn, Level::Critical] {
                let h = l.header(n);
                assert!(!h.contains("put back") && !h.contains("changed") && !h.contains(" 0 "), "{h}");
            }
        }
        assert_eq!(Level::Critical.header(0), "A privacy setting needs attention");
    }

    #[test]
    fn parse_nizhod_jsonl() {
        let body = "\n{\"ts\":100,\"cat\":\"system\",\"ev\":\"ready\",\"msg\":\"all controls active\"}\n\
                    {\"ts\":200,\"cat\":\"system\",\"ev\":\"drift\",\"msg\":\"drift detected\"}\n\
                    garbage line\n\
                    {\"ts\":205,\"cat\":\"system\",\"ev\":\"recovered\",\"msg\":\"restored\"}\n";
        let evs = parse_log(body, 50);
        assert_eq!(evs.len(), 3); // blank + garbage skipped
        assert_eq!(evs[1].ev, "drift");
        assert_eq!(drifts_since(&evs, 0), 1);
        assert_eq!(drifts_since(&evs, 201), 0); // drift at 200 is before cutoff
    }

    #[test]
    fn parse_log_caps_to_recent() {
        let mut body = String::new();
        for i in 0..100 {
            body.push_str(&format!("{{\"ts\":{i},\"cat\":\"c\",\"ev\":\"x\",\"msg\":\"m\"}}\n"));
        }
        let evs = parse_log(&body, 10);
        assert_eq!(evs.len(), 10);
        assert_eq!(evs[0].ts, 90); // oldest kept is the 10th-from-last
        assert_eq!(evs[9].ts, 99);
    }

    #[test]
    fn notifier_positive_default_is_silent() {
        let mut n = Notifier::new(60, 0);
        let e = enf_all_on();
        // ready/recovered events, no drift → no notification ever
        let evs = vec![
            Event { ts: 10, cat: "system".into(), ev: "ready".into(), msg: "up".into(), say: None, page: None },
            Event { ts: 20, cat: "system".into(), ev: "recovered".into(), msg: "ok".into(), say: None, page: None },
        ];
        assert_eq!(n.evaluate(&evs, &e, 30), None);
    }

    #[test]
    fn notifier_fires_once_on_new_drift_then_rate_limits() {
        let mut n = Notifier::new(60, 0);
        let e = enf_all_on();
        let evs = vec![Event { ts: 100, cat: "system".into(), ev: "drift".into(), msg: "drifted".into(), say: None, page: None }];
        assert_eq!(n.evaluate(&evs, &e, 100), None, "too fresh to judge");
        let first = n.evaluate(&evs, &e, 130);
        assert!(first.is_some());
        assert!(!first.unwrap().critical);
        // same event again → already seen, no re-fire
        assert_eq!(n.evaluate(&evs, &e, 131), None);
        // a second drift arrives but within the rate-limit window → suppressed
        let evs2 = vec![
            Event { ts: 100, cat: "system".into(), ev: "drift".into(), msg: "drifted".into(), say: None, page: None },
            Event { ts: 140, cat: "system".into(), ev: "drift".into(), msg: "again".into(), say: None, page: None },
        ];
        assert_eq!(n.evaluate(&evs2, &e, 170), None); // 170-130 < 60
    }

    #[test]
    fn a_drift_fixed_at_once_never_pops_up() {
        // The Nokia case after sleep: ipv6 drift and recovery in the same second.
        let mut n = Notifier::new(60, 0);
        let e = enf_all_on();
        let evs = vec![
            Event { ts: 100, cat: "ipv6".into(), ev: "drift".into(), msg: "could not be confirmed".into(), say: None, page: None },
            Event { ts: 100, cat: "ipv6".into(), ev: "recovered".into(), msg: "confirmed again".into(), say: None, page: None },
        ];
        for t in [100, 130, 160, 400] {
            assert_eq!(n.evaluate(&evs, &e, t), None, "t={t}");
        }
        // A drift in another setting that stays unfixed still warns.
        let mut evs2 = evs.clone();
        evs2.push(Event { ts: 500, cat: "dns".into(), ev: "drift".into(), msg: "dns drifted".into(), say: None, page: None });
        assert_eq!(n.evaluate(&evs2, &e, 510), None);
        assert_eq!(n.evaluate(&evs2, &e, 530).unwrap().body, "dns drifted");
    }

    #[test]
    fn notifier_critical_on_down_edge_only() {
        let mut n = Notifier::new(60, 0);
        let mut e = enf_all_on();
        e.dns_ok = false;
        e.dns_detail = "Unknown".into();
        let evs: Vec<Event> = vec![];
        assert_eq!(n.evaluate(&evs, &e, 500), None, "first check: wait for the next one");
        let second = n.evaluate(&evs, &e, 530);
        assert!(second.as_ref().unwrap().critical);
        assert!(second.unwrap().body.contains("DNS"));
        // still down next tick → no repeat (once per episode)
        assert_eq!(n.evaluate(&evs, &e, 560), None);
    }

    #[test]
    fn a_setting_that_heals_by_the_next_check_never_alarms() {
        // The Nokia case: firewalld slow right after boot, fine 30 s later.
        let mut n = Notifier::new(60, 0);
        let mut down = enf_all_on();
        down.firewall = false;
        assert_eq!(n.evaluate(&[], &down, 100), None);
        assert_eq!(n.evaluate(&[], &enf_all_on(), 130), None);
        // A later, lasting failure still alarms.
        assert_eq!(n.evaluate(&[], &down, 700), None);
        assert!(n.evaluate(&[], &down, 730).unwrap().body.contains("Firewall"));
    }

    #[test]
    fn a_paused_dns_is_shown_amber_and_never_alarms() {
        let mut e = enf_all_on();
        e.dns_ok = dns_active("PausedForSignIn");
        e.dns_user_off = dns_user_off("PausedForSignIn");
        e.dns_paused = dns_paused("PausedForSignIn");
        assert!(!e.dns_ok && !e.dns_user_off && e.dns_paused);
        assert!(!e.all_active(), "never claims everything is in place");
        assert!(e.down().is_empty(), "a pause the user chose is not a failure");
        assert_eq!(level(&e, false), Level::Warn);
        let mut n = Notifier::new(60, 0);
        assert!(n.evaluate(&[], &e, 1000).is_none());
        assert!(n.evaluate(&[], &e, 1100).is_none());
        assert!(e.rows().iter().any(|r| r.name == "Encrypted DNS" && r.detail.contains("sign-in")));
        assert!(!dns_paused("ForcedPlaintext") && !dns_paused("Encrypted"));
    }

    #[test]
    fn a_vpn_dns_is_named_as_such_and_never_alarms() {
        let mut e = enf_all_on();
        e.dns_ok = dns_active("VpnDns");
        e.dns_vpn = dns_vpn("VpnDns");
        e.dns_detail = "VpnDns".into();
        assert!(!e.dns_ok && e.dns_vpn);
        assert!(!e.all_active(), "never claims everything is in place");
        assert!(e.down().is_empty(), "a VPN the user turned on is not a failure");
        assert_eq!(level(&e, false), Level::Warn);
        let mut n = Notifier::new(60, 0);
        assert!(n.evaluate(&[], &e, 1000).is_none());
        let dns = e.rows().into_iter().find(|r| r.name == "Encrypted DNS").unwrap();
        assert_eq!(dns.detail, "Using the VPN's DNS server");
        assert!(!dns.active);
        assert!(!dns_vpn("Encrypted") && !dns_vpn("ForcedPlaintext"));
    }

    #[test]
    fn an_unreachable_or_offline_dns_is_amber_with_its_own_wording_and_never_alarms() {
        for (value, text) in [("ServerUnreachable", DNS_UNREACHABLE_TEXT), ("Offline", DNS_OFFLINE_TEXT)] {
            let mut e = enf_all_on();
            e.dns_ok = dns_active(value);
            e.dns_user_off = dns_user_off(value);
            e.dns_paused = dns_paused(value);
            e.dns_unreachable = dns_unreachable(value);
            e.dns_offline = dns_offline(value);
            e.dns_detail = value.into();
            assert!(!e.dns_ok && !e.all_active(), "never claims everything is in place");
            assert!(e.down().is_empty(), "the network's doing is not a failure of the setting");
            assert_eq!(level(&e, false), Level::Warn);
            let mut n = Notifier::new(60, 0);
            assert!(n.evaluate(&[], &e, 1000).is_none());
            assert!(n.evaluate(&[], &e, 1100).is_none());
            let dns = e.rows().into_iter().find(|r| r.name == "Encrypted DNS").unwrap();
            assert_eq!(dns.detail, text);
            assert!(!dns.active);
        }
        assert_eq!(DNS_UNREACHABLE_TEXT, "Encrypted DNS lookups fail on this network.");
        assert!(dns_unreachable("ServerUnreachable") && !dns_unreachable("Offline") && !dns_unreachable("Encrypted"));
        assert!(dns_offline("Offline") && !dns_offline("ServerUnreachable"));
    }

    #[test]
    fn connectivity_changes_decide_the_portal_action() {
        use DnsStatus::*;
        use PortalAction::*;
        let (p, l, f) = (CONNECTIVITY_PORTAL, CONNECTIVITY_LIMITED, CONNECTIVITY_FULL);
        let act = "/org/freedesktop/NetworkManager/ActiveConnection/7";
        let other = "/org/freedesktop/NetworkManager/ActiveConnection/8";
        // (new, dns, primary is a VPN, activation last offered on, expected)
        let table: Vec<(u32, DnsStatus, bool, Option<&str>, PortalAction)> = vec![
            (p, Encrypted, false, None, Offer),
            // LIMITED came first (nothing offered), then PORTAL on the same activation: asks.
            (l, Encrypted, false, None, Nothing),
            (p, Encrypted, false, None, Offer),
            // The same activation reports PORTAL again: no second offer.
            (p, Encrypted, false, Some(act), Nothing),
            // A new activation (another network, or the same one reconnected) asks again.
            (p, Encrypted, false, Some(other), Offer),
            (p, ForcedPlaintext, false, None, Nothing),
            (p, PausedForSignIn, false, None, Nothing),
            // The encrypted server can't be reached: a sign-in page is the likely cause.
            (p, ServerUnreachable, false, None, Offer),
            (p, ServerUnreachable, false, Some(act), Nothing),
            (p, ServerUnreachable, true, None, Nothing),
            (l, ServerUnreachable, false, None, Nothing),
            (f, ServerUnreachable, false, None, Nothing),
            // Before sign-in a real portal usually blocks the server on 443 too.
            (p, Offline, false, None, Offer),
            (p, Offline, false, Some(act), Nothing),
            (p, Offline, true, None, Nothing),
            (l, Offline, false, None, Nothing),
            (f, Offline, false, None, Nothing),
            (p, Encrypted, true, None, Nothing),
            (p, Degraded, false, None, Nothing),
            (p, Unknown("Initializing".into()), false, None, Nothing),
            (l, PausedForSignIn, false, None, Nothing),
            (f, Encrypted, false, None, Nothing),
            (f, PausedForSignIn, false, None, Nothing),
            (1, Encrypted, false, None, Nothing),
            (0, Encrypted, false, None, Nothing),
        ];
        for (new, dns, vpn, offered, want) in table {
            assert_eq!(portal_action(new, &dns, vpn, act, offered), want, "{new}, {dns:?}, vpn={vpn}, offered={offered:?}");
        }
    }

    #[test]
    fn a_paused_device_is_restored_only_by_its_own_full_access() {
        let (p, l, f) = (CONNECTIVITY_PORTAL, CONNECTIVITY_LIMITED, CONNECTIVITY_FULL);
        assert!(device_is_full(f, 0));
        assert!(device_is_full(0, f));
        assert!(device_is_full(f, p));
        assert!(!device_is_full(p, l));
        assert!(!device_is_full(p, 0));
        assert!(!device_is_full(l, l));
        assert!(!device_is_full(1, 1));
    }

    #[test]
    fn a_pause_that_ran_out_is_offered_again_and_one_the_person_ended_is_not() {
        let at = |minutes: u64| Duration::from_secs(90 + 60 * minutes);
        use DnsStatus::*;
        // (minute, nizhod, NetworkManager) for each reading, and what the last one gives.
        let run = |readings: &[(u64, DnsStatus, u32)]| {
            let mut w = PauseWatch::default();
            let mut got = Vec::new();
            for (m, dns, nm) in readings { got.push(w.over(dns, *nm, at(*m))); }
            assert!(got[..got.len() - 1].iter().all(Option::is_none), "{got:?}");
            // Said once for each pause, so "Not now" holds.
            assert_eq!(w.over(&Encrypted, 2, at(90)), None);
            got.pop().unwrap()
        };
        // Just pressed: nizhod has not looked yet. Then a failed check, and the end by nizhod.
        assert_eq!(run(&[(0, Encrypted, 2), (1, PausedForSignIn, 2), (9, Error, 2), (10, Degraded, 2), (31, Encrypted, 2)]), Some(true));
        assert_eq!(run(&[(0, PausedForSignIn, 2), (29, Encrypted, 2)]), Some(true), "nizhod's last check before the 30 minutes");
        // The network blocks the encrypted server: the page is only seen during the pause.
        assert_eq!(run(&[(0, PausedForSignIn, 3), (1, PausedForSignIn, 2), (30, PausedForSignIn, 3), (31, Offline, 3)]), Some(true));
        assert_eq!(run(&[(0, PausedForSignIn, 2), (2, VpnDns, 2), (9, VpnDns, 3), (10, ServerUnreachable, 3)]), Some(true), "ended by a VPN");
        assert_eq!(run(&[(0, PausedForSignIn, 2), (5, Encrypted, 2)]), Some(false), "the person ended it");
        assert_eq!(run(&[(0, PausedForSignIn, 2), (31, Encrypted, 4)]), Some(false), "signed in");
        assert_eq!(run(&[(0, PausedForSignIn, 3), (31, Offline, 3)]), Some(false), "no sign-in page was seen");
    }

    #[test]
    fn only_an_offer_after_a_pause_stays_when_the_page_is_no_longer_found() {
        assert_eq!([0, 1, 2, 3, 4].map(|c| offer_stands(c, false)), [false, false, true, false, false]);
        assert_eq!([0, 1, 2, 3, 4].map(|c| offer_stands(c, true)), [false, false, true, true, false]);
    }

    #[test]
    fn the_portal_offer_says_what_the_network_gets_and_never_promises_protection() {
        let o = portal_offer("Cafe Free WiFi");
        assert_eq!(o.summary, "This network needs a sign-in page");
        assert_eq!(o.body, "If you open it, the names of the sites you look up go to \u{201c}Cafe Free WiFi\u{201d} unencrypted until the internet works, at most 30 minutes.");
        assert_eq!(o.actions, vec![("pause", "Open sign-in page"), ("no", "Not now")]);
        let text = format!("{} {}", o.summary, o.body).to_lowercase();
        for banned in ["secure", "safe", "private", "protect", "anonymous", "100%"] {
            assert!(!text.contains(banned), "{banned}");
        }
        assert!(portal_offer("a\nb").body.contains("\u{201c}ab\u{201d}"), "a name cannot add lines");
        // The first-apps window and Settings call the button the same.
        for other in [include_str!("../../nizho-welcome/src/network.rs"), include_str!("../../nizho-settings/src/wifi.rs")] { assert!(other.contains("\"Open sign-in page\"")); }
    }

    /// U+202E shows what follows it backwards: a network with it in its name could turn the warning around.
    #[test]
    fn a_name_cannot_turn_the_warning_around() {
        for mark in ['\u{202a}', '\u{202b}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{200e}', '\u{200f}', '\u{61c}'] {
            let name = format!("Cafe{mark} x{mark}");
            for words in [portal_offer(&name).body, portal_failure(&name, PortalFailure::Pause).1] {
                assert!(words.contains("\u{201c}Cafe x\u{201d}") && !words.contains(mark), "{words:?}");
            }
        }
        assert!(portal_offer("\u{202e}\n").body.contains("\u{201c}Unnamed network\u{201d}"));
        assert!(portal_offer(&"x".repeat(500)).body.contains(&format!("\u{201c}{}...\u{201d}", "x".repeat(64))));
    }

    #[test]
    fn a_page_that_does_not_open_is_said_with_the_way_on() {
        for what in [PortalFailure::Pause, PortalFailure::Page] {
            let (title, body) = portal_failure("Cafe\n<b>", what);
            assert_eq!(title, "The sign-in page could not be opened");
            assert!(body.ends_with('.') && !body.contains('\n'), "{body}");
        }
        assert_eq!(portal_failure("Cafe", PortalFailure::Pause).1, "Disconnect from \u{201c}Cafe\u{201d}, connect again and press \u{201c}Open sign-in page\u{201d} once more.");
        assert_eq!(portal_failure("Cafe", PortalFailure::Page).1, "Your browser could not be started. Open it yourself and type http://example.org there.");
        // The first-apps window and Settings open the same page and say the same.
        for other in [include_str!("../../nizho-welcome/src/network.rs"), include_str!("../../nizho-settings/src/wifi.rs")] {
            assert!(other.contains("dns_pause::NO_BROWSER") && other.contains("Nm::system().sign_in_page()"));
        }
    }

    #[test]
    fn a_name_cannot_give_a_notice_a_form_of_its_own() {
        let name = "<b>Free</b> <img src=\"file:///a.png\"/> R&D";
        let plain = "&lt;b&gt;Free&lt;/b&gt; &lt;img src=\"file:///a.png\"/&gt; R&amp;D";
        let event = Event { ts: 100, cat: "dns".into(), ev: "choice".into(), msg: "DNS server set".into(), say: Some(format!("The server set for \u{201c}{name}\u{201d}.")), page: None };
        let (notice, _) = choice_notice(&[event], 0, 200).unwrap();
        for body in [notice.body, portal_offer(name).body, portal_failure(name, PortalFailure::Pause).1] {
            let shown = as_text(&body);
            assert!(shown.contains(plain) && !shown.contains('<'), "{shown}");
        }
    }

    #[test]
    fn pausing_changes_the_running_connection_only_and_restoring_reapplies() {
        let both = pause_args("wlp2s0", Some("auto\nauto\n"));
        assert_eq!(both, ["device", "modify", "wlp2s0", "connection.dns-over-tls", "no",
                          "+ipv4.dns-search", "~.", "+ipv6.dns-search", "~."]);
        for ipv4_only in [Some("auto\ndisabled\n"), Some("manual\nignore\n"), Some("auto\nlink-local\n"), None] {
            assert_eq!(pause_args("wlp2s0", ipv4_only), ["device", "modify", "wlp2s0", "connection.dns-over-tls", "no",
                                                         "+ipv4.dns-search", "~."], "{ipv4_only:?}");
        }
        assert_eq!(reapply_args("wlp2s0"), ["device", "reapply", "wlp2s0"]);
        assert!(!both.iter().any(|a| a == "connection" || a == "resolvectl"), "no saved-profile edit");
    }

    #[test]
    fn the_tray_stays_quiet_while_the_window_asks() {
        assert!(offer_now(PortalAction::Offer, false));
        assert!(!offer_now(PortalAction::Offer, true));
        assert!(!offer_now(PortalAction::Nothing, false));
    }
}
