//! The choice to use a network's own DNS on that network only, and the way back.
//! NetworkManager asks for permission itself.

use crate::state::DashboardState;
use nizho_shell_common::DnsStatus;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DnsMode {
    Allow,
    Restore,
    Resume,
}

/// What the box under the list offers for nizhod's DNS status. nizhod decides
/// whether lookups work; the dashboard does not run any lookup of its own.
pub fn dns_box_mode(status: &DnsStatus) -> Option<DnsMode> {
    match status {
        DnsStatus::PausedForSignIn => Some(DnsMode::Resume),
        DnsStatus::ForcedPlaintext => Some(DnsMode::Restore),
        DnsStatus::ServerUnreachable => Some(DnsMode::Allow),
        DnsStatus::Offline => Some(DnsMode::Allow),
        _ => None,
    }
}

/// The server's name from nizhod's resolver drop-in ("DNS=9.9.9.9#dns.quad9.net"):
/// the name after the '#', else the address, else None.
pub fn dns_server_name(conf: &str) -> Option<String> {
    let line = conf.lines().find_map(|l| l.trim().strip_prefix("DNS="))?;
    let first = line.split_whitespace().next()?;
    let (addr, name) = first.split_once('#').unwrap_or((first, ""));
    let shown = if name.is_empty() { addr } else { name };
    (!shown.is_empty()).then(|| shown.chars().filter(|c| !c.is_control()).take(64).collect())
}

pub fn dns_server_label() -> String {
    std::fs::read_to_string("/etc/systemd/resolved.conf.d/99-nizhod-dot.conf").ok()
        .and_then(|c| dns_server_name(&c))
        .unwrap_or_else(|| "the DNS server".to_string())
}

/// What it means to allow it, said before the button.
fn allow_cost(net: &Net) -> String {
    let name = &net.name;
    let mut words = format!("If you allow unencrypted DNS on \u{201c}{name}\u{201d}, names are looked up only at that network's own server while no \
        other network or VPN is in use. The network can then see which sites you look up and can change the answers. \
        Nizho looks up example.org there about once a minute to see whether the server answers.");
    match net.open {
        Some(true) => words += &format!(" \u{201c}{name}\u{201d} has no password, so anyone can set up a network with the same name. \
            This computer can connect to it and then asks only its server."),
        Some(false) => {}
        None => words += " Nizho could not read whether this network has a password.",
    }
    words
}

pub fn dns_box_note(status: &DnsStatus, mode: DnsMode, net: &Net, server: &str) -> String {
    let conn = &net.name;
    if *status == DnsStatus::Offline {
        return format!("Website names don't load on this network. It may have no internet access, need a sign-in page, or block the DNS server. {}", allow_cost(net));
    }
    match mode {
        DnsMode::Resume => format!("Encrypted DNS paused on \u{201c}{conn}\u{201d} for its sign-in page."),
        DnsMode::Allow => format!(
            "Encrypted DNS is set up, but lookups to its server ({server}) fail on this network, so website names \
             don't load. The network may block encrypted DNS. {}", allow_cost(net)),
        DnsMode::Restore => format!("Unencrypted DNS is allowed on \u{201c}{conn}\u{201d}."),
    }
}

/// Whether the network's own server, where unencrypted DNS is allowed, did not answer Nizho's last test lookup.
pub fn dns_own_silent(s: &DashboardState) -> bool {
    s.available && s.dns_status == DnsStatus::ForcedPlaintext && s.settings.iter().any(|e| {
        let is = |key: &str, value: &str| e.get(key).is_some_and(|v| v == value);
        is("id", "dns") && is("test", "failed")
    })
}

/// Whether the network's own server is asked beside a VPN that brings its own: only the VPN's is to be.
pub fn dns_own_beside_vpn(s: &DashboardState) -> bool {
    s.available && s.dns_status == DnsStatus::ForcedPlaintext && s.settings.iter().any(|e| {
        let is = |key: &str, value: &str| e.get(key).is_some_and(|v| v == value);
        is("id", "dns") && is("beside_vpn", "yes")
    })
}

/// Which server is really asked, where a network has its own: one that was typed in and is not
/// used, or the network's own server where unencrypted DNS is allowed. None when there is nothing
/// to say, and during a pause for a sign-in page, which has its own sentence.
pub fn dns_server_words(s: &DashboardState, nets: &Nets) -> Option<String> {
    if !s.available || s.dns_status == DnsStatus::PausedForSignIn { return None; }
    let entries = || s.settings.iter().filter(|e| e.get("id").is_some_and(|id| id == "dns"));
    let is = |e: &std::collections::HashMap<String, String>, key: &str, value: &str| e.get(key).is_some_and(|v| v == value);
    if let Some(own) = entries().find(|e| is(e, "beside_vpn", "yes")).and_then(|e| e.get("own")).filter(|_| dns_own_beside_vpn(s)) {
        return Some(format!("A VPN is on and brings its own DNS server, but names are looked up at {} too, not encrypted.", own.replace(", ", " and ")));
    }
    let e = entries().find(|e| is(e, "typed_used", "no")).or_else(|| entries().next())?;
    let get = |key: &str| e.get(key).map(String::as_str).unwrap_or_default();
    // With two networks "this network" would not say which one.
    let place = nets.place(e).map_or("this network".to_string(), |n| format!("\u{201c}{n}\u{201d}"));
    let unused = is(e, "typed_used", "no").then(|| match get("typed_unused") {
        "" => format!("A DNS server is set for {place} ({}), but it is not used.", get("typed")),
        one if !one.contains(", ") => format!("A DNS server is set for {place} ({one}), but it is not used."),
        more => format!("DNS servers are set for {place} ({more}), but they are not used."),
    });
    // Only nizhod knows whether another connection, such as a VPN for its own domain, answers too.
    let alone = is(e, "alone", "yes");
    let asked = match (get("own"), get("usual"), get("other")) {
        ("", "yes", "no") => unused.is_some().then(|| format!("Names are looked up at {}.", get("default"))),
        ("", ..) => None,
        (own, "no", "no") if get("test") == "failed" => {
            let own = own.replace(", ", " and ");
            let end = if alone { " No other server is asked, so website names may not load." } else { " Website names may not load." };
            Some(format!("Names are looked up at {own}, not encrypted. Nizho's last test lookup at {own} failed.{end}"))
        }
        (own, "no", "no") => {
            let end = if alone { " No other server is asked." } else { " Another connection, such as a VPN, may look up names of its own." };
            Some(format!("Names are looked up at {}, not encrypted.{end}", own.replace(", ", " and ")))
        }
        (_, "yes", "no") => {
            // The entry of the network it is allowed on, which need not be the one found above.
            let at = entries().find(|e| is(e, "here", "allowed")).and_then(|e| nets.place(e));
            let at = at.map_or("this network's server".to_string(), |n| format!("the server of \u{201c}{n}\u{201d}"));
            Some(format!("Names are looked up at {at} and at {}, and the first answer is used.", get("default")))
        }
        _ => None,
    };
    let words: Vec<String> = unused.into_iter().chain(asked).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

pub fn dns_box_button(mode: DnsMode) -> &'static str {
    match mode {
        DnsMode::Resume => "Turn encrypted DNS back on",
        DnsMode::Allow => "Allow on this network only",
        DnsMode::Restore => "Require encryption here again",
    }
}

/// A network in use, as NetworkManager has it. Told apart by its UUID: two saved networks can have
/// the same name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Net {
    pub dev: String,
    pub name: String,
    pub uuid: String,
    /// The one that carries the connections to the internet.
    pub main: bool,
    /// Wi-Fi without a password: anyone can copy it by its name, as nizho-home-network says too.
    /// None when NetworkManager did not say.
    pub open: Option<bool>,
}

/// The networks in use and the name of Nizho's server, read together for the DNS page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nets {
    pub list: Vec<Net>,
    pub server: String,
}

impl Nets {
    pub fn read() -> Nets {
        let out = std::process::Command::new("nmcli")
            .args(["-t", "-f", "UUID,TYPE,DEVICE,NAME", "connection", "show", "--active"]).output();
        let text = out.ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let routes = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
        let routes6 = std::fs::read_to_string("/proc/net/ipv6_route").unwrap_or_default();
        let mut list = active_networks(&text, default_route(&routes, &routes6).as_deref());
        for net in list.iter_mut().filter(|n| text.contains(&format!("{}:802-11-wireless:", n.uuid))) {
            let out = std::process::Command::new("nmcli")
                .args(["-g", "802-11-wireless-security.key-mgmt", "connection", "show", "uuid", &net.uuid]).output();
            let security = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
            net.open = has_no_password("802-11-wireless", security.as_deref());
        }
        Nets { list, server: dns_server_label() }
    }

    /// The network that carries the connections. None when that is something else, such as a VPN,
    /// and more than one network is in use.
    pub fn main(&self) -> Option<&Net> {
        self.list.iter().find(|n| n.main).or_else(|| self.only())
    }

    fn only(&self) -> Option<&Net> {
        (self.list.len() == 1).then(|| &self.list[0])
    }

    /// The network a choice is about. nizhod says on which one unencrypted DNS is allowed or encrypted
    /// DNS is paused; with two networks in use that is not always the one that carries the connections.
    /// None when it cannot be told: no button is better than one that changes the wrong network.
    pub fn for_choice(&self, s: &DashboardState, mode: DnsMode) -> Option<&Net> {
        let here = match mode {
            DnsMode::Allow => return self.main(),
            DnsMode::Restore => "allowed",
            DnsMode::Resume => "paused",
        };
        let is = |n: &&Net| s.settings.iter().any(|e| e.get("here").is_some_and(|v| v == here) && e.get("dev") == Some(&n.dev));
        self.list.iter().find(|n| n.main && is(n)).or_else(|| self.list.iter().find(is)).or_else(|| self.only())
    }

    /// How a sentence calls the network of an entry: by its name when there is more than one.
    fn place(&self, e: &std::collections::HashMap<String, String>) -> Option<&str> {
        let net = self.list.iter().find(|n| e.get("dev") == Some(&n.dev))?;
        (self.list.len() > 1).then_some(net.name.as_str())
    }
}

/// Whether a network is Wi-Fi without a password. `security` is its key management as nmcli prints
/// it, None when it could not be read. "owe" is encrypted and still has none.
fn has_no_password(kind: &str, security: Option<&str>) -> Option<bool> {
    if kind != "802-11-wireless" { return Some(false); }
    security.map(|s| matches!(s.trim(), "" | "owe"))
}

/// The networks among nmcli's active connections (no VPN, bridge or loopback).
fn active_networks(nmcli: &str, route: Option<&str>) -> Vec<Net> {
    nmcli.lines().filter_map(|l| {
        // The name comes last and is the only field that can hold a ":", written as "\\:".
        let mut f = l.splitn(4, ':');
        let (uuid, kind, dev, name) = (f.next()?, f.next()?, f.next()?, f.next()?);
        let net = Net { dev: dev.into(), name: unescape_nmcli(name), uuid: uuid.into(), main: route == Some(dev), open: Some(false) };
        (matches!(kind, "802-11-wireless" | "802-3-ethernet" | "gsm" | "wifi" | "ethernet") && !dev.is_empty()).then_some(net)
    }).collect()
}

/// The device of the default route with the lowest metric, from /proc/net/route, or for a network
/// that has only IPv6 from /proc/net/ipv6_route.
fn default_route(routes: &str, routes6: &str) -> Option<String> {
    let fields = |l: &str| l.split_whitespace().map(String::from).collect::<Vec<_>>();
    // Interface, destination, gateway, flags, ref, use, metric, mask
    let four = routes.lines().skip(1).map(fields)
        .filter(|f| f.len() >= 8 && f[1] == "00000000" && f[7] == "00000000")
        .filter_map(|f| Some((f[6].parse::<u32>().ok()?, f[0].clone()))).min();
    // Destination, prefix, source, prefix, next hop, metric, ref, use, flags, interface
    let zero = "0".repeat(32);
    let six = || routes6.lines().map(fields)
        .filter(|f| f.len() == 10 && f[0] == zero && f[1] == "00" && f[9] != "lo")
        .filter_map(|f| Some((u32::from_str_radix(&f[5], 16).ok()?, f[9].clone()))).min();
    four.or_else(six).map(|r| r.1)
}

/// The name of the network that carries the connections.
pub fn active_connection() -> Option<String> {
    Nets::read().main().map(|n| n.name.clone())
}

/// nmcli's terse output writes ':' as "\\:" and a backslash as "\\\\".
fn unescape_nmcli(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(n) = chars.next() { out.push(n); }
        } else {
            out.push(c);
        }
    }
    out
}

/// Turn encrypted DNS back on for a connection paused for its sign-in page:
/// re-apply the saved profile to the running connection.
pub fn resume_encrypted_dns(net: &Net) -> Result<(), String> {
    resume_encrypted_dns_with(&net.dev, |args| {
        std::process::Command::new("nmcli").args(args)
            .status().map(|s| s.success()).unwrap_or(false)
    })
}

fn resume_encrypted_dns_with(dev: &str, mut run: impl FnMut(&[&str]) -> bool) -> Result<(), String> {
    if run(&["device", "reapply", dev]) {
        Ok(())
    } else {
        Err("Could not turn encrypted DNS back on. Recheck the connection before retrying.".into())
    }
}

/// Allow (or stop allowing) unencrypted DNS on one connection. NetworkManager
/// asks for permission itself; nizhod keeps every other network strict.
pub fn set_dns_exception(net: &Net, allow: bool) -> Result<(), String> {
    let uuid = net.uuid.as_str();
    let out = std::process::Command::new("nmcli")
        .args(["-g", "ipv4.method,ipv6.method", "connection", "show", "uuid", uuid]).output();
    let methods = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .ok_or("Could not read this connection's settings, so nothing was changed.")?;
    let mut methods = methods.lines().map(str::trim);
    let (ipv4, ipv6) = (methods.next().unwrap_or(""), methods.next().unwrap_or(""));
    set_dns_exception_with(uuid, allow, (ipv4, ipv6), |args| {
        std::process::Command::new("nmcli").args(args)
            .status().map(|s| s.success()).unwrap_or(false)
    })
}

fn set_dns_exception_with(uuid: &str, allow: bool, (ipv4, ipv6): (&str, &str), mut run: impl FnMut(&[&str]) -> bool) -> Result<(), String> {
    // nizhod sends names to the encrypted server alone (the "~." routing domain). A network allowed
    // to use its own DNS gets "~." instead, so only its server is asked; stopping removes it.
    // NetworkManager refuses a search domain where the method does not allow one (IPv6 disabled).
    // One command, so either everything is saved or nothing is.
    let mut args = vec!["connection", "modify", "uuid", uuid, "connection.dns-over-tls", if allow { "no" } else { "default" }];
    if allow {
        if matches!(ipv4, "auto" | "manual") { args.extend(["+ipv4.dns-search", "~."]); }
        if matches!(ipv6, "auto" | "dhcp" | "manual") { args.extend(["+ipv6.dns-search", "~."]); }
    } else {
        args.extend(["-ipv4.dns-search", "~.", "-ipv6.dns-search", "~."]);
    }
    if !run(&args) {
        return Err("Could not save the DNS setting. Recheck the connection settings before retrying.".into());
    }
    if !run(&["connection", "up", "uuid", uuid]) {
        return Err("The DNS setting was saved, but reconnecting failed. It will apply when this connection next activates. Check the network settings.".into());
    }
    Ok(())
}

#[cfg(test)]
mod dns_resume_tests {
    use super::{resume_encrypted_dns_with, unescape_nmcli};

    #[test]
    fn nmcli_escapes_are_undone() {
        assert_eq!(unescape_nmcli("Cafe\\: Free"), "Cafe: Free");
        assert_eq!(unescape_nmcli("a\\\\b"), "a\\b");
        assert_eq!(unescape_nmcli("plain"), "plain");
    }

    #[test]
    fn turning_encrypted_dns_back_on_reapplies_the_running_connection() {
        let mut calls = Vec::new();
        assert!(resume_encrypted_dns_with("wlp2s0", |a| { calls.push(a.join(" ")); true }).is_ok());
        assert_eq!(calls, ["device reapply wlp2s0"]);
        assert!(resume_encrypted_dns_with("wlp2s0", |_| false).is_err());
    }
}

#[cfg(test)]
mod dns_exception_tests {
    use super::set_dns_exception_with;
    const AUTO: (&str, &str) = ("auto", "auto");
    #[test]
    fn failed_reconnect_reports_the_saved_change() {
        let mut calls = 0;
        let err = set_dns_exception_with("test", true, AUTO, |_| { calls += 1; calls == 1 }).unwrap_err();
        assert_eq!(calls, 2);
        assert!(err.contains("was saved"));
        assert!(!err.contains("nothing was changed"));
    }
    #[test]
    fn failed_save_does_not_reconnect() {
        let mut calls = 0;
        assert!(set_dns_exception_with("test", true, AUTO, |_| { calls += 1; false }).is_err());
        assert_eq!(calls, 1);
    }
    /// The nmcli calls for one choice.
    fn calls(allow: bool, methods: (&str, &str)) -> Vec<String> {
        let mut calls = Vec::new();
        assert!(set_dns_exception_with("test", allow, methods, |a| { calls.push(a.join(" ")); true }).is_ok());
        calls
    }
    #[test]
    fn both_choices_save_in_one_step_before_reconnecting() {
        assert_eq!(calls(true, AUTO), [
            "connection modify uuid test connection.dns-over-tls no +ipv4.dns-search ~. +ipv6.dns-search ~.", "connection up uuid test"]);
        assert_eq!(calls(false, AUTO), [
            "connection modify uuid test connection.dns-over-tls default -ipv4.dns-search ~. -ipv6.dns-search ~.", "connection up uuid test"]);
    }
    #[test]
    fn a_family_that_is_off_gets_no_search_domain() {
        for off in ["disabled", "ignore", "link-local", ""] {
            assert_eq!(calls(true, ("auto", off))[0], "connection modify uuid test connection.dns-over-tls no +ipv4.dns-search ~.", "{off}");
        }
        assert_eq!(calls(true, ("disabled", "dhcp"))[0], "connection modify uuid test connection.dns-over-tls no +ipv6.dns-search ~.");
    }
}

#[cfg(test)]
mod dns_status_tests {
    use super::*;

    /// nizhod's entry for one network, as nizhod/src/record.rs writes it.
    fn entry(typed: &str, used: &str, own: &str, usual: &str, other: &str) -> std::collections::HashMap<String, String> {
        let alone = if !own.is_empty() && usual == "no" && other == "no" { "yes" } else { "no" };
        [("id", "dns"), ("dev", "enp1s0"), ("default", "dns.quad9.net"), ("typed", typed), ("typed_used", used), ("typed_unused", if used == "no" { typed } else { "" }),
         ("own", own), ("usual", usual), ("other", other), ("alone", alone)].map(|(k, v)| (k.to_string(), v.to_string())).into()
    }

    #[test]
    fn no_other_server_is_said_only_when_nizhod_knows_it() {
        let say = |e: &std::collections::HashMap<String, String>| dns_server_words(&DashboardState { available: true, dns_status: DnsStatus::ForcedPlaintext, settings: vec![e.clone()], ..Default::default() }, &Nets::default()).unwrap();
        // A VPN for its own domain is on beside the allowed network. An older nizhod says nothing about it.
        let mut e = entry("", "", "10.0.2.53", "no", "no");
        for alone in [Some("no"), None] {
            e.remove("alone");
            if let Some(v) = alone { e.insert("alone".into(), v.into()); }
            e.insert("test".into(), String::new());
            assert_eq!(say(&e), "Names are looked up at 10.0.2.53, not encrypted. Another connection, such as a VPN, may look up names of its own.");
            e.insert("test".into(), "failed".into());
            assert_eq!(say(&e), "Names are looked up at 10.0.2.53, not encrypted. Nizho's last test lookup at 10.0.2.53 failed. Website names may not load.");
        }
    }

    #[test]
    fn of_several_typed_servers_only_the_unused_ones_are_named_as_unused() {
        let say = |e: std::collections::HashMap<String, String>| dns_server_words(&DashboardState { available: true, dns_status: DnsStatus::ForcedPlaintext, settings: vec![e], ..Default::default() }, &Nets::default()).unwrap();
        let mut e = entry("10.0.2.54, 10.0.2.53", "no", "10.0.2.53", "no", "no");
        e.insert("typed_unused".into(), "10.0.2.54".into());
        assert_eq!(say(e.clone()), "A DNS server is set for this network (10.0.2.54), but it is not used. Names are looked up at 10.0.2.53, not encrypted. No other server is asked.");
        e.insert("typed_unused".into(), "10.0.2.54, 10.0.2.55".into());
        assert!(say(e).starts_with("DNS servers are set for this network (10.0.2.54, 10.0.2.55), but they are not used. Names"));
    }

    #[test]
    fn the_words_name_the_server_that_is_asked_and_nothing_that_is_not_known() {
        let say = |status: DnsStatus, settings: Vec<_>| dns_server_words(&DashboardState { available: true, dns_status: status, settings, ..Default::default() }, &Nets::default());
        let typed = entry("10.0.2.53", "no", "", "yes", "no");
        assert_eq!(say(DnsStatus::Encrypted, vec![typed.clone()]).as_deref(),
            Some("A DNS server is set for this network (10.0.2.53), but it is not used. Names are looked up at dns.quad9.net."));
        assert_eq!(say(DnsStatus::ForcedPlaintext, vec![entry("10.0.2.53", "yes", "10.0.2.53", "no", "no")]).as_deref(),
            Some("Names are looked up at 10.0.2.53, not encrypted. No other server is asked."));
        // The network's own servers, nothing typed.
        assert_eq!(say(DnsStatus::ForcedPlaintext, vec![entry("", "", "192.168.1.1, fd00::1", "no", "no")]).as_deref(),
            Some("Names are looked up at 192.168.1.1 and fd00::1, not encrypted. No other server is asked."));
        // Nizho's test lookup there failed. A test that worked is not worth a sentence.
        let mut silent = entry("10.0.2.53", "yes", "10.0.2.53", "no", "no");
        silent.insert("test".into(), "failed".into());
        assert_eq!(say(DnsStatus::ForcedPlaintext, vec![silent.clone()]).as_deref(),
            Some("Names are looked up at 10.0.2.53, not encrypted. Nizho's last test lookup at 10.0.2.53 failed. No other server is asked, so website names may not load."));
        silent.insert("test".into(), "answered".into());
        assert!(!say(DnsStatus::ForcedPlaintext, vec![silent]).unwrap().contains("test"));
        // Both are asked: never "no other server".
        assert_eq!(say(DnsStatus::ForcedPlaintext, vec![entry("10.0.2.53", "yes", "10.0.2.53", "yes", "no")]).as_deref(),
            Some("Names are looked up at this network's server and at dns.quad9.net, and the first answer is used."));
        // A VPN takes the names: only that the typed server is not used, the VPN has its own words.
        assert_eq!(say(DnsStatus::VpnDns, vec![entry("10.0.2.53", "no", "", "no", "yes")]).as_deref(),
            Some("A DNS server is set for this network (10.0.2.53), but it is not used."));
        assert_eq!(say(DnsStatus::ForcedPlaintext, vec![entry("", "", "10.0.2.53", "no", "yes")]), None);
        // The VPN's server is to be the only one asked, and nizhod sees that it is not.
        let mut beside = entry("", "", "10.0.2.53", "no", "yes");
        beside.insert("beside_vpn".into(), "yes".into());
        assert_eq!(say(DnsStatus::ForcedPlaintext, vec![entry("", "", "10.0.2.53", "no", "yes"), beside]).as_deref(),
            Some("A VPN is on and brings its own DNS server, but names are looked up at 10.0.2.53 too, not encrypted."));
        // The network that has something to say is found beside one that has not.
        assert!(say(DnsStatus::Encrypted, vec![entry("", "", "", "yes", "no"), typed.clone()]).unwrap().contains("10.0.2.53"));
        // Nothing chosen, nothing known, a pause, another setting's entry, no service: nothing is said.
        assert_eq!(say(DnsStatus::Encrypted, vec![entry("", "", "", "yes", "no")]), None);
        assert_eq!(say(DnsStatus::Encrypted, vec![]), None);
        assert_eq!(say(DnsStatus::PausedForSignIn, vec![entry("10.0.2.53", "yes", "10.0.2.53", "yes", "no")]), None);
        let mut other = typed.clone();
        other.insert("id".into(), "hostname".into());
        assert_eq!(say(DnsStatus::Encrypted, vec![other]), None);
        assert_eq!(dns_server_words(&DashboardState { settings: vec![typed], ..Default::default() }, &Nets::default()), None);
    }

    #[test]
    fn the_box_follows_nizhods_status_and_the_wording_is_exact() {
        let cafe = Net { name: "Cafe".into(), open: Some(false), ..Default::default() };
        assert_eq!(dns_box_mode(&DnsStatus::Encrypted), None);
        assert_eq!(dns_box_mode(&DnsStatus::Plaintext), None);
        assert_eq!(dns_box_mode(&DnsStatus::Unknown("Initializing".into())), None);
        assert_eq!(dns_box_mode(&DnsStatus::ServerUnreachable), Some(DnsMode::Allow));
        assert_eq!(dns_box_mode(&DnsStatus::Offline), Some(DnsMode::Allow));
        assert_eq!(dns_box_mode(&DnsStatus::PausedForSignIn), Some(DnsMode::Resume));
        assert_eq!(dns_box_mode(&DnsStatus::ForcedPlaintext), Some(DnsMode::Restore));
        assert_eq!(dns_box_note(&DnsStatus::ServerUnreachable, DnsMode::Allow, &cafe, "dns.quad9.net"),
            "Encrypted DNS is set up, but lookups to its server (dns.quad9.net) fail on this network, so website names don't load. The network may block encrypted DNS. If you allow unencrypted DNS on \u{201c}Cafe\u{201d}, names are looked up only at that network's own server while no other network or VPN is in use. The network can then see which sites you look up and can change the answers. Nizho looks up example.org there about once a minute to see whether the server answers.");
        // A Wi-Fi without a password is told apart by its name only.
        let open = Net { open: Some(true), ..cafe.clone() };
        for status in [DnsStatus::ServerUnreachable, DnsStatus::Offline] {
            let (copied, usual) = (dns_box_note(&status, DnsMode::Allow, &open, "x"), dns_box_note(&status, DnsMode::Allow, &cafe, "x"));
            assert_eq!(copied, format!("{usual} \u{201c}Cafe\u{201d} has no password, so anyone can set up a network with the same name. This computer can connect to it and then asks only its server."));
        }
        let unread = Net { open: None, ..cafe.clone() };
        assert!(dns_box_note(&DnsStatus::Offline, DnsMode::Allow, &unread, "x").ends_with(" Nizho could not read whether this network has a password."));
        for net in [&open, &unread] {
            assert!(!dns_box_note(&DnsStatus::ForcedPlaintext, DnsMode::Restore, net, "x").contains("password"));
        }
        assert_eq!(dns_box_button(DnsMode::Allow), "Allow on this network only");
        assert_eq!(dns_box_note(&DnsStatus::Offline, DnsMode::Allow, &cafe, ""),
            "Website names don't load on this network. It may have no internet access, need a sign-in page, or block the DNS server. If you allow unencrypted DNS on \u{201c}Cafe\u{201d}, names are looked up only at that network's own server while no other network or VPN is in use. The network can then see which sites you look up and can change the answers. Nizho looks up example.org there about once a minute to see whether the server answers.");
    }

    #[test]
    fn the_server_name_comes_from_the_resolver_drop_in() {
        assert_eq!(dns_server_name("[Resolve]\nDNS=9.9.9.9#dns.quad9.net\nDNSOverTLS=yes\n").as_deref(), Some("dns.quad9.net"));
        assert_eq!(dns_server_name("[Resolve]\nDNS=9.9.9.9\n").as_deref(), Some("9.9.9.9"));
        assert_eq!(dns_server_name("[Resolve]\nDNSOverTLS=yes\n"), None);
        assert_eq!(dns_server_name("DNS=\n"), None);
    }
}

#[cfg(test)]
mod network_tests {
    use super::*;

    fn net(dev: &str, name: &str, main: bool) -> Net {
        Net { dev: dev.into(), name: name.into(), uuid: format!("u-{dev}"), main, open: Some(false) }
    }
    fn state(here: &[(&str, &str)]) -> DashboardState {
        let entry = |(dev, here): &(&str, &str)| [("id", "dns"), ("dev", *dev), ("here", *here), ("own", "10.0.2.53"), ("usual", "yes"), ("other", "no"),
            ("default", "dns.quad9.net"), ("typed", ""), ("alone", "no")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        DashboardState { available: true, dns_status: DnsStatus::ForcedPlaintext, settings: here.iter().map(entry).collect(), ..Default::default() }
    }
    fn nets(list: Vec<Net>) -> Nets { Nets { list, server: String::new() } }

    #[test]
    fn a_choice_is_about_the_network_nizhod_names_and_not_the_first_in_a_list() {
        // The Wi-Fi was not allowed, carries the connections and stands first. The cable was allowed.
        let two = nets(vec![net("wlan0", "Cafe", true), net("enp1s0", "Home", false)]);
        let s = state(&[("wlan0", ""), ("enp1s0", "allowed")]);
        assert_eq!(two.for_choice(&s, DnsMode::Restore).unwrap().name, "Home");
        assert_eq!(two.for_choice(&s, DnsMode::Allow).unwrap().name, "Cafe");
        assert_eq!(two.for_choice(&state(&[("wlan0", ""), ("enp1s0", "paused")]), DnsMode::Resume).unwrap().name, "Home");
        assert_eq!(dns_server_words(&s, &two).unwrap(), "Names are looked up at the server of \u{201c}Home\u{201d} and at dns.quad9.net, and the first answer is used.");
        // Both allowed: the one that carries the connections.
        assert_eq!(two.for_choice(&state(&[("wlan0", "allowed"), ("enp1s0", "allowed")]), DnsMode::Restore).unwrap().name, "Cafe");
        // Not known which one: none, unless there is only one. A sentence then says "this network".
        assert_eq!(two.for_choice(&state(&[]), DnsMode::Restore), None);
        assert_eq!(nets(vec![net("wlan0", "Cafe", false), net("enp1s0", "Home", false)]).for_choice(&s, DnsMode::Allow), None);
        let one = nets(vec![net("enp1s0", "Home", false)]);
        assert_eq!(one.for_choice(&state(&[]), DnsMode::Restore).unwrap().name, "Home");
        assert!(dns_server_words(&s, &one).unwrap().contains("this network's server"));
        assert_eq!(nets(vec![]).for_choice(&s, DnsMode::Allow), None);
    }

    #[test]
    fn a_typed_server_is_named_with_its_network_when_there_are_two() {
        let mut s = state(&[("wlan0", ""), ("enp1s0", "")]);
        s.dns_status = DnsStatus::Encrypted;
        for e in &mut s.settings { e.insert("own".into(), String::new()); }
        s.settings[1].extend([("typed", "10.0.2.53"), ("typed_used", "no"), ("typed_unused", "10.0.2.53")].map(|(k, v)| (k.to_string(), v.to_string())));
        let two = nets(vec![net("wlan0", "Cafe", true), net("enp1s0", "Home", false)]);
        assert_eq!(dns_server_words(&s, &two).unwrap(), "A DNS server is set for \u{201c}Home\u{201d} (10.0.2.53), but it is not used. Names are looked up at dns.quad9.net.");
    }

    #[test]
    fn the_networks_in_use_and_the_default_route_are_read() {
        let text = "u1:802-11-wireless:wlan0:Cafe\\: Free\nu2:loopback:lo:lo\nu3:wireguard:wg0:Work\nu4:802-3-ethernet:enp1s0:Home\nu5:802-3-ethernet::Old\nbroken\n";
        let list = active_networks(text, Some("enp1s0"));
        // No security section, or "owe": encrypted, still no password.
        for (kind, security, open) in [("802-11-wireless", "\n", true), ("802-11-wireless", "owe\n", true), ("802-11-wireless", "wpa-psk\n", false),
            ("802-11-wireless", "sae\n", false), ("802-11-wireless", "none\n", false), ("802-3-ethernet", "\n", false)] {
            assert_eq!(has_no_password(kind, Some(security)), Some(open), "{kind} {security}");
        }
        assert_eq!(has_no_password("802-11-wireless", None), None, "not known");
        assert_eq!(list.iter().map(|n| (n.name.as_str(), n.uuid.as_str(), n.main)).collect::<Vec<_>>(), [("Cafe: Free", "u1", false), ("Home", "u4", true)]);
        let head = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n";
        let four = format!("{head}wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\nenp1s0\t00000000\t0202000A\t0003\t0\t0\t100\t00000000\nenp1s0\t0002000A\t00000000\t0001\t0\t0\t1\t00FFFFFF\n");
        assert_eq!(default_route(&four, "").as_deref(), Some("enp1s0"));
        let zero = "0".repeat(32);
        let six = format!("{zero} 00 {zero} 00 fe80 ffffffff 1 0 200 lo\n{zero} 00 {zero} 00 fe80 00000258 1 0 3 wlan0\n");
        assert_eq!(default_route(head, &six).as_deref(), Some("wlan0"));
        assert_eq!(default_route("", ""), None);
    }
}
