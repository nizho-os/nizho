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

/// What a network that can see lookups learns if the user takes the exception.
pub const DNS_ALLOW_COST: &str = "If you allow unencrypted DNS on this network only, that network can see which sites you look up.";

pub fn dns_box_note(status: &DnsStatus, mode: DnsMode, conn: &str, server: &str) -> String {
    if *status == DnsStatus::Offline {
        return format!("Website names don't load on this network. It may have no internet access, need a sign-in page, or block the DNS server. {DNS_ALLOW_COST}");
    }
    match mode {
        DnsMode::Resume => format!("Encrypted DNS paused on \u{201c}{conn}\u{201d} for its sign-in page."),
        DnsMode::Allow => format!(
            "Encrypted DNS is set up, but lookups to its server ({server}) fail on this network, so website names \
             don't load. The network may block encrypted DNS. {DNS_ALLOW_COST}"),
        DnsMode::Restore => format!("Unencrypted DNS is allowed on \u{201c}{conn}\u{201d}."),
    }
}

/// Which server is really asked, where a network has its own: one that was typed in and is not
/// used, or the network's own server where unencrypted DNS is allowed. None when there is nothing
/// to say, and during a pause for a sign-in page, which has its own sentence.
pub fn dns_server_words(s: &DashboardState) -> Option<String> {
    if !s.available || s.dns_status == DnsStatus::PausedForSignIn { return None; }
    let entries = || s.settings.iter().filter(|e| e.get("id").is_some_and(|id| id == "dns"));
    let is = |e: &std::collections::HashMap<String, String>, key: &str, value: &str| e.get(key).is_some_and(|v| v == value);
    let e = entries().find(|e| is(e, "typed_used", "no")).or_else(|| entries().next())?;
    let get = |key: &str| e.get(key).map(String::as_str).unwrap_or_default();
    let unused = is(e, "typed_used", "no").then(|| format!("A DNS server is set for this network ({}), but it is not used.", get("typed")));
    let asked = match (get("own"), get("usual"), get("other")) {
        ("", "yes", "no") => unused.is_some().then(|| format!("Names are looked up at {}.", get("default"))),
        ("", ..) => None,
        (own, "no", "no") if get("test") == "failed" => {
            let own = own.replace(", ", " and ");
            Some(format!("Names are looked up at {own}, not encrypted. Nizho's last test lookup at {own} failed. No other server is asked, so website names may not load."))
        }
        (own, "no", "no") => Some(format!("Names are looked up at {}, not encrypted. No other server is asked.", own.replace(", ", " and "))),
        (_, "yes", "no") => Some(format!("Names are looked up at this network's server and at {}, and the first answer is used.", get("default"))),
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

/// The active network connection's NetworkManager name (not loopback/bridges).
pub fn active_connection() -> Option<String> {
    let out = std::process::Command::new("nmcli")
        .args(["-t", "-f", "NAME,TYPE", "connection", "show", "--active"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().find_map(|l| {
        let (name, ty) = l.rsplit_once(':')?;
        matches!(ty, "802-11-wireless" | "802-3-ethernet" | "gsm" | "wifi" | "ethernet")
            .then(|| name.replace("\\:", ":"))
    })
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

/// The network interface a connection is active on.
fn connection_device(conn: &str) -> Option<String> {
    let out = std::process::Command::new("nmcli")
        .args(["-t", "-f", "NAME,DEVICE", "connection", "show", "--active"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().find_map(|l| {
        let (name, dev) = l.rsplit_once(':')?;
        (unescape_nmcli(name) == conn && !dev.is_empty()).then(|| unescape_nmcli(dev))
    })
}

/// Turn encrypted DNS back on for a connection paused for its sign-in page:
/// re-apply the saved profile to the running connection.
pub fn resume_encrypted_dns(conn: &str) -> Result<(), String> {
    let dev = connection_device(conn).ok_or_else(|| "Could not find the network interface for this connection.".to_string())?;
    resume_encrypted_dns_with(&dev, |args| {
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
pub fn set_dns_exception(conn: &str, allow: bool) -> Result<(), String> {
    // "id" keeps a network named like an nmcli word ("uuid") from being read as one.
    let out = std::process::Command::new("nmcli")
        .args(["-g", "ipv4.method,ipv6.method", "connection", "show", "id", conn]).output();
    let methods = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .ok_or("Could not read this connection's settings, so nothing was changed.")?;
    let mut methods = methods.lines().map(str::trim);
    let (ipv4, ipv6) = (methods.next().unwrap_or(""), methods.next().unwrap_or(""));
    set_dns_exception_with(conn, allow, (ipv4, ipv6), |args| {
        std::process::Command::new("nmcli").args(args)
            .status().map(|s| s.success()).unwrap_or(false)
    })
}

fn set_dns_exception_with(conn: &str, allow: bool, (ipv4, ipv6): (&str, &str), mut run: impl FnMut(&[&str]) -> bool) -> Result<(), String> {
    // nizhod sends names to the encrypted server alone (the "~." routing domain). A network allowed
    // to use its own DNS gets "~." instead, so only its server is asked; stopping removes it.
    // NetworkManager refuses a search domain where the method does not allow one (IPv6 disabled).
    // One command, so either everything is saved or nothing is.
    let mut args = vec!["connection", "modify", "id", conn, "connection.dns-over-tls", if allow { "no" } else { "default" }];
    if allow {
        if matches!(ipv4, "auto" | "manual") { args.extend(["+ipv4.dns-search", "~."]); }
        if matches!(ipv6, "auto" | "dhcp" | "manual") { args.extend(["+ipv6.dns-search", "~."]); }
    } else {
        args.extend(["-ipv4.dns-search", "~.", "-ipv6.dns-search", "~."]);
    }
    if !run(&args) {
        return Err("Could not save the DNS setting. Recheck the connection settings before retrying.".into());
    }
    if !run(&["connection", "up", "id", conn]) {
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
            "connection modify id test connection.dns-over-tls no +ipv4.dns-search ~. +ipv6.dns-search ~.", "connection up id test"]);
        assert_eq!(calls(false, AUTO), [
            "connection modify id test connection.dns-over-tls default -ipv4.dns-search ~. -ipv6.dns-search ~.", "connection up id test"]);
    }
    #[test]
    fn a_family_that_is_off_gets_no_search_domain() {
        for off in ["disabled", "ignore", "link-local", ""] {
            assert_eq!(calls(true, ("auto", off))[0], "connection modify id test connection.dns-over-tls no +ipv4.dns-search ~.", "{off}");
        }
        assert_eq!(calls(true, ("disabled", "dhcp"))[0], "connection modify id test connection.dns-over-tls no +ipv6.dns-search ~.");
    }
}

#[cfg(test)]
mod dns_status_tests {
    use super::*;

    /// nizhod's entry for one network, as nizhod/src/record.rs writes it.
    fn entry(typed: &str, used: &str, own: &str, usual: &str, other: &str) -> std::collections::HashMap<String, String> {
        [("id", "dns"), ("scope", "u1"), ("label", "Home"), ("default", "dns.quad9.net"), ("typed", typed), ("typed_used", used),
         ("own", own), ("usual", usual), ("other", other)].map(|(k, v)| (k.to_string(), v.to_string())).into()
    }

    #[test]
    fn the_words_name_the_server_that_is_asked_and_nothing_that_is_not_known() {
        let say = |status: DnsStatus, settings: Vec<_>| dns_server_words(&DashboardState { available: true, dns_status: status, settings, ..Default::default() });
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
        // The network that has something to say is found beside one that has not.
        assert!(say(DnsStatus::Encrypted, vec![entry("", "", "", "yes", "no"), typed.clone()]).unwrap().contains("10.0.2.53"));
        // Nothing chosen, nothing known, a pause, another setting's entry, no service: nothing is said.
        assert_eq!(say(DnsStatus::Encrypted, vec![entry("", "", "", "yes", "no")]), None);
        assert_eq!(say(DnsStatus::Encrypted, vec![]), None);
        assert_eq!(say(DnsStatus::PausedForSignIn, vec![entry("10.0.2.53", "yes", "10.0.2.53", "yes", "no")]), None);
        let mut other = typed.clone();
        other.insert("id".into(), "hostname".into());
        assert_eq!(say(DnsStatus::Encrypted, vec![other]), None);
        assert_eq!(dns_server_words(&DashboardState { settings: vec![typed], ..Default::default() }), None);
    }

    #[test]
    fn the_box_follows_nizhods_status_and_the_wording_is_exact() {
        assert_eq!(dns_box_mode(&DnsStatus::Encrypted), None);
        assert_eq!(dns_box_mode(&DnsStatus::Plaintext), None);
        assert_eq!(dns_box_mode(&DnsStatus::Unknown("Initializing".into())), None);
        assert_eq!(dns_box_mode(&DnsStatus::ServerUnreachable), Some(DnsMode::Allow));
        assert_eq!(dns_box_mode(&DnsStatus::Offline), Some(DnsMode::Allow));
        assert_eq!(dns_box_mode(&DnsStatus::PausedForSignIn), Some(DnsMode::Resume));
        assert_eq!(dns_box_mode(&DnsStatus::ForcedPlaintext), Some(DnsMode::Restore));
        assert_eq!(dns_box_note(&DnsStatus::ServerUnreachable, DnsMode::Allow, "Cafe", "dns.quad9.net"),
            "Encrypted DNS is set up, but lookups to its server (dns.quad9.net) fail on this network, so website names don't load. The network may block encrypted DNS. If you allow unencrypted DNS on this network only, that network can see which sites you look up.");
        assert_eq!(dns_box_button(DnsMode::Allow), "Allow on this network only");
        assert_eq!(dns_box_note(&DnsStatus::Offline, DnsMode::Allow, "Cafe", ""),
            "Website names don't load on this network. It may have no internet access, need a sign-in page, or block the DNS server. If you allow unencrypted DNS on this network only, that network can see which sites you look up.");
    }

    #[test]
    fn the_server_name_comes_from_the_resolver_drop_in() {
        assert_eq!(dns_server_name("[Resolve]\nDNS=9.9.9.9#dns.quad9.net\nDNSOverTLS=yes\n").as_deref(), Some("dns.quad9.net"));
        assert_eq!(dns_server_name("[Resolve]\nDNS=9.9.9.9\n").as_deref(), Some("9.9.9.9"));
        assert_eq!(dns_server_name("[Resolve]\nDNSOverTLS=yes\n"), None);
        assert_eq!(dns_server_name("DNS=\n"), None);
    }
}
