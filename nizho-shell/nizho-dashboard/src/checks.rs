//! What each of the six settings' state means, in rows, a count and words. The
//! dashboard window and the Settings page show the same answers.

use crate::state::DashboardState;
use gtk4::glib;
use nizho_shell_common::{BrowserSandbox, DnsStatus, SandboxStatus};

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// "4:07:33 PM" -> "4:07 PM", "16:07:33" -> "16:07". The time follows the system's language settings
/// (12 or 24 hours), like the clock in the top bar, instead of a fixed 24-hour format. Anything that
/// does not look like hours:minutes:seconds is returned unchanged.
pub fn without_seconds(full: &str) -> String {
    let mut parts = full.splitn(3, ':');
    let (Some(h), Some(m), Some(rest)) = (parts.next(), parts.next(), parts.next()) else { return full.to_string() };
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits != 2 || h.is_empty() || m.len() != 2 || !m.chars().all(|c| c.is_ascii_digit()) {
        return full.to_string();
    }
    format!("{h}:{m}{}", &rest[digits..])
}

pub fn clock_text(dt: &glib::DateTime) -> String {
    dt.format("%X").map(|s| without_seconds(&s)).unwrap_or_else(|_| "??:??".to_string())
}

/// The service's last check as local date and time, never the raw epoch number.
pub fn last_check_text(secs: u64) -> String {
    if secs == 0 {
        return "not yet".to_string();
    }
    i64::try_from(secs).ok()
        .and_then(|t| glib::DateTime::from_unix_local(t).ok())
        .and_then(|dt| dt.format("%x %X").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "unreadable".to_string())
}

pub fn ago(secs: u64) -> String {
    match secs {
        0..=59 => format!("{secs} s ago"),
        60..=3599 => format!("{} min ago", secs / 60),
        _ => format!("{} h ago", secs / 3600),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row { Checking, Configured, Changed, Attention, Unavailable, Stale, OffHere, Paused, Blocked, Vpn, NoTemporary, Missing }

impl Row {
    /// The words for the state.
    pub fn words(self) -> &'static str {
        match self {
            Row::Checking => "Checking…",
            Row::Configured => "Configured",
            // A choice of the person's own is in use. Neither in place nor a fault.
            Row::Changed => "Changed from default",
            Row::Attention => "Needs attention",
            Row::Unavailable => "Unavailable",
            Row::Stale => "Not recently checked",
            Row::OffHere => "Off on this network",
            Row::Paused => "Paused for sign-in",
            // Encrypted DNS is set up but its server can't be reached here. The
            // note under the list says so, and Re-apply cannot change a network.
            Row::Blocked => "Needs attention",
            // Neither in place nor a fault: the VPN the user turned on answers the lookups.
            Row::Vpn => "Using the VPN's DNS",
            // Set up, but not in effect here.
            Row::NoTemporary => "No temporary address",
            // Nizho's own setting is used, until the person says whether theirs is wanted again.
            Row::Missing => "Your choice is missing",
        }
    }

    /// The longer line under a row that needs one.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Row::Vpn => Some(VPN_DNS_NOTE),
            Row::OffHere => Some("Unencrypted DNS is allowed on a network you're connected to. While that network carries the traffic, its server also gets the names used over a second network."),
            Row::Missing => Some("It was there before Nizho went to another version. Settings, Privacy asks if you want it again."),
            Row::Paused => Some("Encrypted DNS is paused on this network so its sign-in page can load. It goes back on when NetworkManager reports full internet access on this network, after 30 minutes, when you disconnect, or when you turn it back on here."),
            Row::Attention => Some("Try Re-apply settings below. If it stays this way, the Activity page shows what Nizho saw."),
            _ => None,
        }
    }
}

/// Shown under the DNS row while a VPN's own DNS server answers the lookups.
pub const VPN_DNS_NOTE: &str = "A VPN is on and brings its own DNS server. Website names are looked up there, not at the encrypted DNS server Nizho sets up. Nizho does not check the VPN's server. This ends within a minute after the VPN is turned off.";

/// The exceptions the user turned on, named next to the count so it never reads as all closed:
/// "phone link on at home". None when there are none.
pub fn exceptions_note(phone: bool, remote: bool) -> Option<&'static str> {
    match (phone, remote) {
        (true, true) => Some("phone link and remote login on at home"),
        (true, false) => Some("phone link on at home"),
        (false, true) => Some("remote login on at home"),
        (false, false) => None,
    }
}

/// Phone linking or remote login in one word. The service says "not on" also while the firewall is
/// not confirmed, and an old answer may have changed: on or off is said only while it is confirmed.
pub fn home_words(on: bool, firewall: Row) -> &'static str {
    match (firewall, on) {
        (Row::Configured | Row::Changed, true) => "On",
        (Row::Configured | Row::Changed, false) => "Off",
        _ => "Not confirmed",
    }
}

/// "6 of 6 settings in place", "4 of 6 in place, 1 changed, 1 needs attention", or that nothing can be checked.
pub fn summary_title(states: &[Row]) -> String {
    if states.iter().all(|s| matches!(s, Row::Unavailable)) {
        return "Can't check right now".to_string();
    }
    if states.iter().any(|s| *s == Row::Checking) {
        return "Checking…".to_string();
    }
    let n = states.len();
    let in_place = states.iter().filter(|s| **s == Row::Configured).count();
    let attention = states.iter().filter(|s| matches!(s, Row::Attention | Row::Paused | Row::Blocked)).count();
    let changed = states.iter().filter(|s| matches!(s, Row::Changed | Row::OffHere)).count();
    let decide = states.iter().filter(|s| **s == Row::Missing).count();
    if attention + changed + decide == 0 { return format!("{in_place} of {n} settings in place"); }
    let mut words = format!("{in_place} of {n} in place");
    if changed > 0 { words += &format!(", {changed} changed"); }
    if decide > 0 { words += &format!(", {decide} to decide"); }
    match attention {
        0 => {}
        1 => words += ", 1 needs attention",
        a => words += &format!(", {a} need attention"),
    }
    words
}

/// How nizhod's DNS status is shown in the list. A server that can't be reached
/// needs attention; no lookups and no server connection means it can't be checked, so
/// it is unavailable and not counted as in place.
pub fn dns_row(status: &DnsStatus) -> Row {
    match status {
        DnsStatus::Unknown(_) => Row::Checking,
        DnsStatus::ForcedPlaintext => Row::OffHere,
        DnsStatus::PausedForSignIn => Row::Paused,
        DnsStatus::VpnDns => Row::Vpn,
        DnsStatus::ServerUnreachable => Row::Blocked,
        DnsStatus::Offline => Row::Unavailable,
        d => if d.is_encrypted() { Row::Configured } else { Row::Attention },
    }
}

/// The same with what nizhod says about the network's own server: one the person chose is a change
/// and no fault, and one that does not answer, or is asked beside another's, needs them. Without that record the status decides.
fn dns_state(s: &DashboardState) -> Row {
    if crate::dns::dns_own_silent(s) || crate::dns::dns_own_beside_vpn(s) || crate::dns::dns_unsure(s) { Row::Blocked } else if crate::dns::dns_changed(s) { Row::Changed } else { dns_row(&s.dns_status) }
}

/// The computer's name when the person gave it one, and the one it had: (name, default, the default
/// was chosen in setup). None when it has the default, or nizhod does not say.
pub fn own_name(s: &DashboardState) -> Option<(&str, &str, bool)> {
    let entry = s.settings.iter().find(|e| e.get("id").is_some_and(|v| v == "hostname") && e.get("chosen").is_some_and(|v| v == "yes"))?;
    let text = |key: &str| entry.get(key).map(String::as_str).filter(|v| !v.is_empty());
    Some((text("in_use")?, text("default")?, text("setup") == Some("yes")))
}

/// Where the person turned temporary IPv6 addresses off: a network each, or the whole computer.
pub fn ipv6_choices(s: &DashboardState) -> Vec<&std::collections::HashMap<String, String>> {
    s.settings.iter().filter(|e| e.get("id").is_some_and(|v| v == "ipv6") && e.get("chosen").is_some_and(|v| v == "yes")).collect()
}

/// The cards that have an IPv6 address and no temporary one, although nobody turned them off.
pub fn ipv6_missing(s: &DashboardState) -> Vec<&std::collections::HashMap<String, String>> {
    s.settings.iter().filter(|e| e.get("id").is_some_and(|v| v == "ipv6") && e.get("in_use").is_some_and(|v| v == "none")).collect()
}

/// A choice for this setting that is missing after Nizho went back a version: what it was, as nizhod
/// keeps it (nizhod/src/record.rs), and the card of its network, empty for the whole computer.
pub fn missing_choice<'a>(s: &'a DashboardState, id: &str) -> Option<(&'a str, &'a str)> {
    if !s.available { return None; }
    s.settings.iter().filter(|e| e.get("id").is_some_and(|v| v == id))
        .find_map(|e| Some((e.get("missing")?.as_str(), e.get("dev").map(String::as_str).unwrap_or_default())))
}

/// The open ports that somebody else opened (nizhod/src/enforcers/firewall.rs): the ones of Phone linking
/// and Remote login away from home while their switch, named in "for", is on; and every other one.
pub fn open_ports(s: &DashboardState) -> Vec<&std::collections::HashMap<String, String>> {
    s.settings.iter().filter(|e| s.available && e.get("id").is_some_and(|v| v == "firewall") && !is_shut(e)).collect()
}

/// A port of Phone linking or Remote login on home networks is there only when somebody closed it, now or
/// from the next restart, while its switch is on.
fn is_shut(e: &std::collections::HashMap<String, String>) -> bool {
    e.get("id").is_some_and(|v| v == "firewall") && e.contains_key("for") && e.get("zones").is_some_and(|v| v == "home")
}

/// Those closed ports. nizhod leaves them closed.
pub fn shut_ports(s: &DashboardState) -> Vec<&std::collections::HashMap<String, String>> {
    s.settings.iter().filter(|e| s.available && is_shut(e)).collect()
}

/// Whether the port of this switch is closed now on home networks while it is on.
pub fn port_is_shut(s: &DashboardState, switch: &str) -> bool {
    shut_ports(s).iter().any(|e| e.get("for").is_some_and(|v| v == switch) && e.get("in_use").is_some_and(|v| v == "closed"))
}

/// `home_words` for the switch with this name, which can be on while its port is closed.
pub fn home_port_words(s: &DashboardState, switch: &str, on: bool, firewall: Row) -> &'static str {
    match home_words(on, firewall) {
        "Off" if port_is_shut(s, switch) => "On, port closed",
        words => words,
    }
}

/// The firewall's row for what is on at home: known also while only such a port keeps it from being confirmed.
pub fn home_row(s: &DashboardState, row: Row) -> Row {
    let rest = |e: &std::collections::HashMap<String, String>| e.get("rest").is_some_and(|v| v == "closed");
    if row == Row::Attention && open_ports(s).into_iter().any(rest) { Row::Changed } else { row }
}

/// The six settings in the order they are listed: DNS, network address, computer
/// name, IPv6, sandboxed browser, firewall. An old check confirms nothing. While a choice of the
/// person's own is missing, the setting is not shown as in place or changed: there is something to decide.
pub fn setting_rows(s: &DashboardState, now: u64) -> [Row; 6] {
    let mut rows = checked_rows(s, now);
    for (i, id) in [(0, "dns"), (2, "hostname"), (3, "ipv6")] {
        if matches!(rows[i], Row::Configured | Row::Changed | Row::OffHere | Row::Vpn | Row::NoTemporary) && missing_choice(s, id).is_some() { rows[i] = Row::Missing; }
    }
    rows
}

/// The same without what is missing: how each setting is now, for its own page.
pub fn checked_rows(s: &DashboardState, now: u64) -> [Row; 6] {
    if !s.available {
        return [Row::Unavailable; 6];
    }
    let b = |v: bool| if v { Row::Configured } else { Row::Attention };
    let sandbox = match (&s.sandbox_status, &s.browser_sandbox) {
        (SandboxStatus::Unknown(_), _) | (_, BrowserSandbox::Unknown(_)) => Row::Checking,
        (st, br) => b(st.is_active() && br.is_isolated()),
    };
    // A name of the person's own is a change and no fault.
    let name_state = if s.hostname_privacy && own_name(s).is_some() { Row::Changed } else { b(s.hostname_privacy) };
    let ipv6_state = match b(s.ipv6_privacy) {
        Row::Configured if !ipv6_choices(s).is_empty() => Row::Changed,
        Row::Configured if !ipv6_missing(s).is_empty() => Row::NoTemporary,
        st => st,
    };
    // Ports the person kept open, or closed.
    let firewall = if s.firewall && (!shut_ports(s).is_empty() || open_ports(s).iter().any(|e| e.get("chosen").is_some_and(|v| v == "yes"))) { Row::Changed } else { b(s.firewall) };
    let stale = !s.check_is_fresh_at(now);
    [dns_state(s), b(s.mac_randomization), name_state, ipv6_state, sandbox, firewall]
        .map(|st| if stale && st != Row::Checking { Row::Stale } else { st })
}

/// When the settings were last checked, or why that cannot be said.
pub fn checked_text(s: &DashboardState, now: u64) -> String {
    if !s.available {
        "The Nizho privacy service isn't answering. Statuses can't be shown until it does.".to_string()
    } else if s.last_check == 0 {
        "Waiting for the privacy service's first check…".to_string()
    } else if s.last_check > now {
        "The check time is in the future. These settings are not confirmed.".to_string()
    } else if !s.check_is_fresh_at(now) {
        format!("Last checked {}. These may be out of date.", ago(now - s.last_check))
    } else {
        format!("Checked {}.", ago(now.saturating_sub(s.last_check)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_counts_settings_and_never_claims_more_than_it_checked() {
        use Row::*;
        assert_eq!(summary_title(&[Configured; 6]), "6 of 6 settings in place");
        assert_eq!(summary_title(&[Attention, Configured, Configured, Configured, Configured, Configured]),
                   "5 of 6 in place, 1 needs attention");
        assert_eq!(summary_title(&[OffHere, Attention, Configured, Configured, Configured, Configured]),
                   "4 of 6 in place, 1 changed, 1 needs attention");
        // Allowed by the person: neither in place nor a fault.
        assert_eq!(summary_title(&[OffHere, Configured, Configured, Configured, Configured, Configured]),
                   "5 of 6 in place, 1 changed");
        // Stale rows are not counted as in place.
        assert_eq!(summary_title(&[Stale, Configured, Configured, Configured, Configured, Configured]),
                   "5 of 6 settings in place");
        // A choice of the person's own is counted as one, and hides nothing that needs them.
        assert_eq!(summary_title(&[Configured, Configured, Changed, Configured, Configured, Configured]), "5 of 6 in place, 1 changed");
        assert_eq!(summary_title(&[Changed, Changed, Attention, Configured, Configured, Configured]), "3 of 6 in place, 2 changed, 1 needs attention");
        assert_eq!(summary_title(&[Configured, Configured, Missing, Configured, Configured, Configured]), "5 of 6 in place, 1 to decide");
        assert_eq!(summary_title(&[Missing, Changed, Missing, Attention, Configured, Configured]), "2 of 6 in place, 1 changed, 2 to decide, 1 needs attention");
        assert_eq!(summary_title(&[Unavailable; 6]), "Can't check right now");
        assert_eq!(exceptions_note(false, false), None);
        assert_eq!(exceptions_note(true, false), Some("phone link on at home"));
        assert_eq!(exceptions_note(false, true), Some("remote login on at home"));
        assert_eq!(exceptions_note(true, true), Some("phone link and remote login on at home"));
        assert_eq!(summary_title(&[Checking, Configured, Configured, Configured, Configured, Configured]), "Checking…");
        for t in [summary_title(&[Configured; 6]), summary_title(&[Unavailable; 6])] {
            assert!(!t.contains('%') && !t.contains("score") && !t.contains("safe"), "{t}");
        }
    }

    #[test]
    fn last_check_is_local_time_not_a_raw_epoch() {
        assert_eq!(last_check_text(0), "not yet");
        let t = last_check_text(1_766_000_000);
        assert!(!t.contains("1766000000"), "{t}");
        assert!(t.contains(':'), "a time of day: {t}");
    }

    #[test]
    fn clock_text_drops_seconds_in_both_12_and_24_hour_forms() {
        assert_eq!(without_seconds("4:07:33 PM"), "4:07 PM");
        assert_eq!(without_seconds("04:07:33 pm"), "04:07 pm");
        assert_eq!(without_seconds("16:07:33"), "16:07");
        assert_eq!(without_seconds("9:05:00"), "9:05");
        // not hours:minutes:seconds: left alone rather than mangled
        assert_eq!(without_seconds("noon"), "noon");
        assert_eq!(without_seconds("16:07"), "16:07");
        assert_eq!(without_seconds("16:7:33"), "16:7:33");
        assert_eq!(without_seconds(":07:33"), ":07:33");
    }

    #[test]
    fn allowed_unencrypted_dns_needs_attention_only_when_its_server_does_not_answer() {
        let mut s = DashboardState { available: true, last_check: 1_000, mac_randomization: true, dns_status: DnsStatus::ForcedPlaintext, ..Default::default() };
        let mut own: std::collections::HashMap<String, String> = [("id", "dns"), ("here", "allowed"), ("here_own", "10.0.2.53"), ("test", "answered")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        s.settings = vec![own.clone()];
        assert_eq!(setting_rows(&s, 1_010)[0], Row::Changed);
        // A service that does not say which network: still the person's choice.
        s.settings = Vec::new();
        assert_eq!(setting_rows(&s, 1_010)[0], Row::OffHere);
        own.insert("test".into(), "failed".into());
        s.settings = vec![own];
        assert_eq!(setting_rows(&s, 1_010)[0], Row::Blocked);
        // Asked beside a VPN that brings its own DNS server: that is not what was chosen.
        s.settings[0].insert("test".into(), "answered".into());
        s.settings[0].insert("beside_vpn".into(), "yes".into());
        assert_eq!(setting_rows(&s, 1_010)[0], Row::Blocked);
        s.settings[0].remove("beside_vpn");
        // Encrypted, and no server of the network's own is asked: in place.
        s.settings[0].insert("here_own".into(), String::new());
        s.dns_status = DnsStatus::Encrypted;
        assert_eq!(setting_rows(&s, 1_010)[0], Row::Configured);
    }

    #[test]
    fn each_dns_status_has_its_row_and_only_encrypted_is_configured() {
        assert_eq!(dns_row(&DnsStatus::Encrypted), Row::Configured);
        assert_eq!(dns_row(&DnsStatus::ServerUnreachable), Row::Blocked);
        assert_eq!(dns_row(&DnsStatus::Offline), Row::Unavailable);
        assert_eq!(dns_row(&DnsStatus::PausedForSignIn), Row::Paused);
        assert_eq!(dns_row(&DnsStatus::ForcedPlaintext), Row::OffHere);
        assert_eq!(dns_row(&DnsStatus::VpnDns), Row::Vpn);
        assert_eq!(dns_row(&DnsStatus::Unknown("x".into())), Row::Checking);
        for d in [DnsStatus::Plaintext, DnsStatus::Degraded, DnsStatus::Error] {
            assert_eq!(dns_row(&d), Row::Attention);
        }
    }

    #[test]
    fn neither_new_state_lets_the_summary_say_six_of_six() {
        use Row::*;
        let rest = [Configured; 5];
        let with = |d: Row| { let mut v = vec![d]; v.extend(rest); v };
        assert_eq!(summary_title(&with(dns_row(&DnsStatus::ServerUnreachable))), "5 of 6 in place, 1 needs attention");
        assert_eq!(summary_title(&with(dns_row(&DnsStatus::Offline))), "5 of 6 settings in place");
        // A VPN's own DNS is not counted as in place and is not a fault either.
        assert_eq!(summary_title(&with(dns_row(&DnsStatus::VpnDns))), "5 of 6 settings in place");
        assert_eq!(crate::dns::dns_choice(&DashboardState { available: true, dns_status: DnsStatus::VpnDns, ..Default::default() }), None, "nothing to allow or restore");
        assert!(VPN_DNS_NOTE.contains("Nizho does not check the VPN's server"));
    }

    #[test]
    fn a_paused_dns_row_needs_attention_and_is_never_counted_as_in_place() {
        use Row::*;
        assert_eq!(summary_title(&[Paused, Configured, Configured, Configured, Configured, Configured]),
                   "5 of 6 in place, 1 needs attention");
    }

    #[test]
    fn an_old_or_missing_check_confirms_nothing() {
        let mut s = DashboardState { available: true, last_check: 1_000, mac_randomization: true,
                                     dns_status: DnsStatus::Encrypted, ..Default::default() };
        assert_eq!(setting_rows(&s, 1_010)[..2], [Row::Configured, Row::Configured]);
        assert_eq!(setting_rows(&s, 1_010)[2], Row::Attention);
        // The sandbox has not answered: it stays "checking", never "in place".
        assert_eq!(setting_rows(&s, 1_010)[4], Row::Checking);
        assert_eq!(checked_text(&s, 1_010), "Checked 10 s ago.");
        assert_eq!(setting_rows(&s, 1_200)[..4], [Row::Stale; 4]);
        assert_eq!(checked_text(&s, 1_200), "Last checked 3 min ago. These may be out of date.");
        assert!(checked_text(&s, 900).contains("not confirmed"));
        s.available = false;
        assert_eq!(setting_rows(&s, 1_010), [Row::Unavailable; 6]);
        assert!(checked_text(&s, 1_010).contains("isn't answering"));
    }
}
