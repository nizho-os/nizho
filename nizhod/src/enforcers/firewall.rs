use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

use crate::config::Config;
use crate::error::NizhodError;
use crate::state::SharedState;
use super::AsyncEnforcer;

/// The Nizho zone (shipped in /usr/lib/firewalld/zones/nizho.xml): rejects
/// unsolicited incoming connections; replies to the computer's own
/// connections are still allowed. Every network the user has not marked as
/// home uses it, so it never holds an exception.
const ZONE: &str = "nizho";

/// The zone of networks the user marked as home (NetworkManager sets
/// connection.zone; see nizho-home-network). The same rules as `nizho`, plus
/// the exceptions below while the user has turned them on.
const HOME: &str = "nizho-home";

/// The zone NetworkManager uses for a network this computer shares (a hotspot or a shared cable).
/// Nizho ships its own definition (system/firewalld/nm-shared.xml): DHCP and DNS only.
const SHARED: &str = "nm-shared";

/// An incoming opening the user can allow, on home networks only.
struct Exception {
    /// firewalld's service name.
    service: &'static str,
    /// What that service must be defined as; a widened definition is unconfirmed.
    ports: &'static [&'static str],
    /// Holds the word "on" while the user allows it (written by the helper).
    flag: PathBuf,
    /// Event text when the rule is found while the setting is off.
    found_while_off: &'static str,
    /// Event text when the rule is found and the setting could not be read.
    found_unreadable: &'static str,
    /// Event text when the rule is found on networks that are not home.
    found_away: &'static str,
}

/// firewalld's own service for KDE Connect: 1714-1764 tcp and udp.
const KDECONNECT: &str = "kdeconnect";
const KDECONNECT_PORTS: &[&str] = &["1714-1764/tcp", "1714-1764/udp"];
/// firewalld's own service for the SSH server.
const SSH: &str = "ssh";
const SSH_PORTS: &[&str] = &["22/tcp"];

type EventLog = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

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
}

/// The last full check: when it ran, what it found, and which exceptions the flag files allowed then.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LastCheck {
    at: Instant,
    found: Found,
    allowed: Option<Vec<&'static str>>,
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

/// Whether --list-services or --list-all names this service.
fn lists_service(answer: &str, service: &str) -> bool {
    let list = answer.lines().find_map(|l| l.trim().strip_prefix("services:")).unwrap_or(answer);
    list.split_whitespace().any(|s| s == service)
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
    systemctl: String,
    exceptions: Vec<Exception>,
    log: EventLog,
    /// Set when firewalld reported a change; the next observation runs the full check.
    changed: Arc<AtomicBool>,
    last: Mutex<Option<LastCheck>>,
    full_every: Duration,
    /// True while the watcher is subscribed to firewalld's signals.
    watching: Arc<AtomicBool>,
    unwatched_every: Duration,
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
        Self::with_parts("firewall-cmd", &cfg.phone_link.state_path, &cfg.remote_login.state_path,
                         Arc::new(crate::log::log_event))
    }

    fn with_parts(firewall_cmd: &str, phone_flag: &str, ssh_flag: &str, log: EventLog) -> Self {
        let exceptions = vec![
            Exception {
                service: KDECONNECT,
                ports: KDECONNECT_PORTS,
                flag: phone_flag.into(),
                found_while_off: "A rule opening KDE Connect ports was found while phone linking is off, so it was removed",
                found_unreadable: "A rule opening KDE Connect ports was found and the phone linking setting could not be read, so it was removed",
                found_away: "A rule opening KDE Connect ports was found on networks that are not marked as home, so it was removed",
            },
            Exception {
                service: SSH,
                ports: SSH_PORTS,
                flag: ssh_flag.into(),
                found_while_off: "A rule opening the remote login port was found while remote login is off, so it was removed",
                found_unreadable: "A rule opening the remote login port was found and the remote login setting could not be read, so it was removed",
                found_away: "A rule opening the remote login port was found on networks that are not marked as home, so it was removed",
            },
        ];
        Self { firewall_cmd: firewall_cmd.into(), systemctl: "systemctl".into(), exceptions, log,
               changed: Arc::new(AtomicBool::new(false)), last: Mutex::new(None), full_every: FULL_CHECK_EVERY,
               watching: Arc::new(AtomicBool::new(false)), unwatched_every: UNWATCHED_CHECK_EVERY }
    }

    /// The flag the firewalld watcher sets to say "check now".
    /// The flag the watcher keeps true while it is subscribed.
    pub fn watching_flag(&self) -> Arc<AtomicBool> { self.watching.clone() }

    /// How old the last full check may get: ten minutes with the watcher up, a minute without it.
    fn check_every(&self) -> Duration {
        if self.watching.load(Ordering::SeqCst) { self.full_every } else { self.unwatched_every }
    }

    pub fn changed_flag(&self) -> Arc<AtomicBool> { self.changed.clone() }

    async fn fw(&self, args: &[&str]) -> Result<String, NizhodError> {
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

    /// Removes a service from a zone (runtime and permanent). True if it was there.
    async fn remove_from(&self, zone: &str, service: &str) -> Result<bool, NizhodError> {
        let z = format!("--zone={zone}");
        let remove = format!("--remove-service={service}");
        let runtime = self.zone_services(zone, false).await?.iter().any(|s| s == service);
        let permanent = self.zone_services(zone, true).await?.iter().any(|s| s == service);
        if permanent { self.fw(&["--permanent", &z, &remove]).await?; }
        if runtime { self.fw(&[&z, &remove]).await?; }
        Ok(runtime || permanent)
    }

    /// Makes each exception match its flag: present in the home zone (runtime
    /// and permanent) while on, absent otherwise, and never in the default
    /// zone. A rule found where the flag does not allow it is drift (for
    /// example added by hand with firewall-cmd, or left by an older Nizho that
    /// opened phone linking on every network) and is removed with a plain event.
    async fn enforce_exceptions(&self) -> Result<(), NizhodError> {
        for x in &self.exceptions {
            if self.remove_from(ZONE, x.service).await? {
                (self.log)("firewall", "drift", x.found_away);
            }
            let flag = read_flag(&x.flag);
            if flag == Flag::On {
                let home = format!("--zone={HOME}");
                let add = format!("--add-service={}", x.service);
                if !self.zone_services(HOME, true).await?.iter().any(|s| s == x.service) {
                    self.fw(&["--permanent", &home, &add]).await?;
                }
                if !self.zone_services(HOME, false).await?.iter().any(|s| s == x.service) {
                    self.fw(&[&home, &add]).await?;
                }
            } else if self.remove_from(HOME, x.service).await? {
                let msg = if flag == Flag::Unreadable { x.found_unreadable } else { x.found_while_off };
                (self.log)("firewall", "drift", msg);
            }
        }
        Ok(())
    }

    async fn enforce_zone(&self) -> Result<(), NizhodError> {
        if crate::command::run(&self.systemctl, &["is-active", "--quiet", "firewalld"]).await.is_err() {
            crate::command::run(&self.systemctl, &["start", "firewalld"]).await?;
        }
        let out = self.fw(&["--get-default-zone"]).await?;
        if out.trim() != ZONE {
            self.fw(&["--set-default-zone", ZONE]).await?;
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
    /// both now and after a firewalld reload.
    async fn shared_is_narrow(&self) -> Result<bool, NizhodError> {
        let zone = format!("--zone={SHARED}");
        let now = [zone.as_str(), "--list-all"];
        let saved = ["--permanent", zone.as_str(), "--list-all"];
        let (now, saved, dhcp, dns) = tokio::try_join!(
            self.fw(&now),
            self.fw(&saved),
            self.fw(&["--info-service=dhcp"]),
            self.fw(&["--info-service=dns"]),
        )?;
        Ok(shared_zone_is_narrow(&now) && shared_zone_is_narrow(&saved)
            && service_is_narrow(&dhcp, &["67/udp"]) && service_is_narrow(&dns, &["53/tcp", "53/udp"]))
    }

    async fn check(&self) -> Found {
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
        let all: Result<Vec<String>, NizhodError> = answers.into_iter().collect();
        let judged = match (&allowed, &all) {
            (_, Err(_)) => None,
            (None, Ok(_)) => Some(false),
            (Some(allowed), Ok(all)) => self.judge(allowed, all).await.ok(),
        };
        let seen = match &all {
            Ok(all) if judged == Some(false) && !self.can_be_repaired(allowed.as_deref().unwrap_or_default(), all) => {
                // Differs after every start of firewalld, so a restart is a reason to repair again.
                let id = crate::command::run(&self.systemctl, &["show", "--property=InvocationID", "--value", "firewalld"]).await;
                let id = id.map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).into_owned());
                Some(format!("{allowed:?}\n{}{id}", all.iter().map(|a| in_order(a)).collect::<String>()))
            }
            // Also when an answer is missing: firewalld may be stopped, and enforce() starts it.
            _ => None,
        };
        Found { confirmed: judged == Some(true), answered: judged.is_some(), seen }
    }

    /// Whether the answers `check` collected (in its order) show something `enforce` puts right: another
    /// default zone, or one of the exceptions where it does not belong or missing where it does.
    fn can_be_repaired(&self, allowed: &[&str], answers: &[String]) -> bool {
        let [zones, now, home_now, _, _, _, _, saved, home_saved] = answers else { return true };
        let other_default = zones.lines().any(|l| l.ends_with(" (default)") && l != "nizho (default)");
        other_default || self.exceptions.iter().any(|x| {
            let home = allowed.contains(&x.service);
            [(now, false), (saved, false), (home_now, home), (home_saved, home)].into_iter()
                .any(|(answer, wanted)| lists_service(answer, x.service) != wanted)
        })
    }

    /// Whether the answers `check` collected (in its order) leave only what is allowed open.
    async fn judge(&self, allowed: &[&str], answers: &[String]) -> Result<bool, NizhodError> {
        let [z, r, rh, d, t, p, h, perm, perm_home] = answers else { return Ok(false) };
        // firewalld always lists the default zone, marked, also when no network is in it.
        let base = z.lines().any(|l| l == "nizho (default)")
            && only_zones_active(z, &[ZONE, HOME, SHARED])
            && restrictive_zone(r, &[])
            && restrictive_zone(rh, allowed)
            && d.trim().is_empty()
            && t.trim().is_empty()
            && !has_inbound_policy(p)
            && dhcp_service_is_narrow(h);
        if !base { return Ok(false); }
        if zone_is_active(z, SHARED) && !self.shared_is_narrow().await? { return Ok(false); }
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
        self.enforce_exceptions().await
    }

    async fn update_state(&self, state: &SharedState) {
        // The flag files are read every time (cheap). The firewall-cmd checks run only when needed.
        let allowed_now = self.allowed_at_home();
        let changed = self.changed.swap(false, Ordering::SeqCst);
        let now = Instant::now();
        // Taken out while the check runs: one that is cut off leaves no older result to rely on.
        let last = self.last.lock().unwrap_or_else(|e| e.into_inner()).take();
        let last = match last {
            Some(l) if !needs_full_check(Some(&l), now, changed, &allowed_now, self.check_every()) => l,
            _ => LastCheck { found: self.check().await, at: Instant::now(), allowed: allowed_now.clone() },
        };
        let on = last.found.confirmed;
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(last);
        let at_home = allowed_now.unwrap_or_default();
        let mut s = state.write().await;
        s.firewall = on;
        s.phone_link_at_home = on && at_home.contains(&KDECONNECT);
        s.remote_login_at_home = on && at_home.contains(&SSH);
    }

    fn finding(&self) -> Option<String> {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.found.seen.clone()
    }

    /// `judge` asks for a running firewalld, our default zone, and each exception right in both zones, in
    /// the rules in use and in the saved ones.
    fn check_covers_repair(&self) -> bool { true }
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
                                     ("kdeconnect-info", KDE_INFO), ("ssh-info", SSH_INFO), ("invocation", "first\n"),
                                     ("active-zones", "nizho (default)\n  interfaces: wlp2s0\n")] {
                    std::fs::write(dir.join(file), text).unwrap();
                }
                let policies = concat!(env!("CARGO_MANIFEST_DIR"), "/src/enforcers/testdata/fedora44-list-all-policies.txt");
                let script = format!(r#"#!/bin/sh
[ "$1" = --ready ] && exit 0
d='{dir}'
case "${{0##*/}} $*" in
  "systemctl show "*) cat "$d/invocation"; exit 0 ;;
  "systemctl is-active "*) [ ! -e "$d/stopped" ]; exit $? ;;
  "systemctl start "*) echo start >> "$d/starts"
    case "$(cat "$d/stopped")" in fails) exit 1 ;; dies) exit 0 ;; esac
    rm "$d/stopped"; exit 0 ;;
esac
echo "$*" >> "$d/calls"
[ ! -e "$d/down" ] || exit 252
case "$(cat "$d/stopped" 2>/dev/null) $*" in
  "fails "*) exit 252 ;;
  # it lives as long as the repair lasts: what only a check asks gets no answer
  "dies "*--get-active-zones*|"dies "*--list-all*|"dies "*--direct*|"dies "*--info-service*) exit 252 ;;
esac
[ ! -e "$d/slow" ] || sleep 2
zone=nizho; kind=runtime
for a in "$@"; do
  case "$a" in --permanent) kind=permanent ;; --zone=*) zone=${{a#--zone=}} ;; esac
done
list="$d/$zone-$kind"
case "$*" in
  *--get-default-zone*) echo nizho ;;
  *--get-active-zones*) cat "$d/active-zones" ;;
  *--list-services*) cat "$list" ;;
  *--list-all-policies*) cat '{policies}' ;;
  *--list-all*) printf '%s (active)\n  target: %%%%REJECT%%%%\n  services: dhcpv6-client %s\n  ports: %s\n  protocols: \n  source-ports: \n  forward-ports: \n  rich rules: \n' "$zone" "$(tr "\n" " " < "$d/$zone-runtime")" "$(cat "$d/$zone-ports" 2>/dev/null)" ;;
  *--direct*) ;;
  *--info-service=dhcpv6-client*) printf 'dhcpv6-client\n  ports: 546/udp\n  protocols: \n  source-ports: \n  helpers: \n  destination: ipv6:fe80::/64\n  includes: \n' ;;
  *--info-service=*) s=${{1#--info-service=}}; cat "$d/$s-info" ;;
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
                let events = Arc::new(Mutex::new(Vec::new()));
                let sink = events.clone();
                let log: EventLog = Arc::new(move |cat, ev, msg| sink.lock().unwrap().push(format!("{cat}/{ev}: {msg}")));
                let mut enforcer = FirewallEnforcer::with_parts(cmd.to_str().unwrap(), dir.join("phone-link").to_str().unwrap(),
                                                            dir.join("remote-login").to_str().unwrap(), log);
                enforcer.systemctl = dir.join("systemctl").to_str().unwrap().into();
                Self { dir, events, enforcer, _serial: serial }
            }
            fn flag(&self, content: &str) { std::fs::write(self.dir.join("phone-link"), content).unwrap(); }
            fn ssh_flag(&self, content: &str) { std::fs::write(self.dir.join("remote-login"), content).unwrap(); }
            fn list(&self, which: &str) -> Vec<String> {
                std::fs::read_to_string(self.dir.join(which)).unwrap().split_whitespace().map(str::to_owned).collect()
            }
            async fn confirmed(&self) -> bool { self.enforcer.check().await.confirmed }
            fn events(&self) -> Vec<String> { self.events.lock().unwrap().clone() }
        }
        impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }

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
        async fn flag_on_and_service_missing_is_not_confirmed_and_is_added_at_home_only() {
            let f = Fixture::new("on-missing", "", "");
            f.flag("on");
            assert!(!f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert_eq!(f.list("nizho-home-runtime"), ["kdeconnect"]);
            assert_eq!(f.list("nizho-home-permanent"), ["kdeconnect"]);
            assert!(f.list("nizho-runtime").is_empty() && f.list("nizho-permanent").is_empty());
            assert!(f.confirmed().await);
        }

        #[tokio::test]
        async fn flag_on_with_only_the_saved_rule_missing_is_repaired() {
            let f = Fixture::new("on-runtime-only", "kdeconnect\n", "");
            f.flag("on");
            assert!(!f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert_eq!(f.list("nizho-home-permanent"), ["kdeconnect"]);
            assert_eq!(f.list("nizho-home-runtime"), ["kdeconnect"], "not added twice");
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
            assert_eq!(f.events(), ["firewall/drift: A rule opening KDE Connect ports was found while phone linking is off, so it was removed"]);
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
        async fn an_exception_in_the_default_zone_is_never_confirmed_even_while_on() {
            // What an older Nizho left behind: phone linking on, rule in zone nizho (every network).
            let f = Fixture::zones("away", "kdeconnect\n", "kdeconnect\n", "", "");
            f.flag("on");
            assert!(!f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert!(f.list("nizho-runtime").is_empty() && f.list("nizho-permanent").is_empty(), "moved off other networks");
            assert_eq!(f.list("nizho-home-runtime"), ["kdeconnect"], "and kept for home networks");
            assert_eq!(f.list("nizho-home-permanent"), ["kdeconnect"]);
            assert_eq!(f.events(), ["firewall/drift: A rule opening KDE Connect ports was found on networks that are not marked as home, so it was removed"]);
            assert!(f.confirmed().await);
        }

        #[tokio::test]
        async fn a_saved_rule_in_the_default_zone_alone_is_unconfirmed() {
            let f = Fixture::zones("away-saved", "", "kdeconnect\n", "kdeconnect\n", "kdeconnect\n");
            f.flag("on");
            assert!(!f.confirmed().await);
        }

        #[tokio::test]
        async fn remote_login_opens_ssh_at_home_only_and_closes_it_when_off() {
            let f = Fixture::new("ssh-on", "", "");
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
            assert_eq!(f.events(), ["firewall/drift: A rule opening the remote login port was found while remote login is off, so it was removed"]);
            assert!(f.confirmed().await);
        }

        #[tokio::test]
        async fn both_exceptions_on_together() {
            let f = Fixture::new("both", "", "");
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
        async fn ssh_in_the_default_zone_is_removed_even_while_remote_login_is_on() {
            let f = Fixture::zones("ssh-away", "ssh\n", "ssh\n", "ssh\n", "ssh\n");
            f.ssh_flag("on");
            assert!(!f.confirmed().await);
            f.enforcer.enforce_exceptions().await.unwrap();
            assert!(f.list("nizho-runtime").is_empty() && f.list("nizho-permanent").is_empty());
            assert_eq!(f.list("nizho-home-runtime"), ["ssh"]);
            assert!(f.confirmed().await);
        }

        #[tokio::test]
        async fn state_says_which_exceptions_are_on_only_when_confirmed() {
            let f = Fixture::new("state", "", "");
            f.flag("on");
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            assert!(!state.read().await.phone_link_at_home, "not confirmed yet");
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
            LastCheck { at, found: Found { confirmed: answered, answered, seen: None }, allowed: Some(vec![]) }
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
            let f = Fixture::new("flagchange", "", "");
            let state: SharedState = Default::default();
            f.enforcer.update_state(&state).await;
            let first = calls(&f);
            // The user turns phone linking on: the exceptions differ, so the full check runs.
            f.flag("on");
            f.enforcer.update_state(&state).await;
            assert!(calls(&f) > first);
            assert!(!state.read().await.firewall, "service not open yet, so not confirmed");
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
                let idle = FirewallEnforcer::with_parts("false", "", "", Arc::new(|_, _, _| {}));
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

        /// Every repair asks for the default zone once; a check never does.
        fn repairs(f: &Fixture) -> usize {
            std::fs::read_to_string(f.dir.join("calls")).unwrap().lines().filter(|l| *l == "--get-default-zone").count()
        }

        #[tokio::test]
        async fn a_firewall_no_repair_can_fix_is_repaired_every_ten_minutes_and_stays_unconfirmed() {
            for (what, file, text) in [("a port", "nizho-ports", "8080/tcp"),
                                       ("a foreign zone", "active-zones", "nizho (default)\n  interfaces: wlp2s0\ndocker\n  interfaces: docker0\n")] {
                let mut f = Fixture::new("stuck", "", "");
                let good = std::fs::read_to_string(f.dir.join(file)).unwrap_or_default();
                std::fs::write(f.dir.join(file), text).unwrap();
                let d = Daemon::start(&mut f).await;
                assert!(!d.healthy().await);
                assert_eq!((repairs(&f), calls(&f)), (1, 27), "{what}: check, repair, check");
                for minute in 1..=60 {
                    d.minute().await;
                    assert!(!d.healthy().await, "{what}: needs attention the whole time");
                    assert_eq!(repairs(&f), 1 + minute / 10, "{what}, minute {minute}");
                }
                // Two checks and a repair every ten minutes; every minute it was 27 x 60 = 1620.
                assert_eq!(calls(&f) - 27, 6 * 27, "{what}: firewall-cmd starts in an hour");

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
                let idle = FirewallEnforcer::with_parts("false", "", "", Arc::new(|_, _, _| {}));
                let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(std::mem::replace(&mut f.enforcer, idle))];
                let state: SharedState = Default::default();
                let failed = crate::reconcile::reconcile_at_start(&es, &state).await;
                assert_eq!(repairs(&f), wanted, "{what}");
                assert!(f.list("nizho-permanent").is_empty() && f.list("nizho-home-permanent").is_empty(), "{what}");
                assert_eq!(failed.is_empty(), zones.is_none(), "{what}");
                assert_eq!(state.read().await.firewall, zones.is_none(), "{what}");
                if wanted == 0 { assert_eq!(calls(&f), 9, "one check; check, repair, check were 27"); }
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
    }
}
