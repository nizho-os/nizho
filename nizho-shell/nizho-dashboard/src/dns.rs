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

/// What the page offers for nizhod's DNS status. nizhod decides whether lookups work; the
/// dashboard does not run any lookup of its own.
pub fn dns_choice(s: &DashboardState) -> Option<DnsMode> {
    if !s.available { return None; }
    // A server of the person's own that is asked over TLS has a way back as well.
    dns_box_mode(&s.dns_status).or_else(|| (!own_networks(s, &Nets::default()).is_empty()).then_some(DnsMode::Restore))
}

fn dns_box_mode(status: &DnsStatus) -> Option<DnsMode> {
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
    let mut words = format!("If you allow unencrypted DNS on \u{201c}{name}\u{201d}, its server answers the lookups, also those used over a second network, while it carries the traffic and no VPN with its own DNS is on. That network can see which sites you look up and can change the answers. Nizho looks up example.org there about once a minute.");
    match net.open {
        Some(true) => words += &format!(" \u{201c}{name}\u{201d} has no password, so anyone can set up a network with the same name, and this computer can connect to it and ask its server."),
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
            "Lookups to {server} fail on this network, so website names don't load. The network may block encrypted DNS. {}", allow_cost(net)),
        DnsMode::Restore => format!("Unencrypted DNS is allowed on \u{201c}{conn}\u{201d}."),
    }
}

type Entry = std::collections::HashMap<String, String>;

fn get<'a>(e: &'a Entry, key: &str) -> &'a str {
    e.get(key).map(String::as_str).unwrap_or_default()
}

fn dns_entries(s: &DashboardState) -> impl Iterator<Item = &Entry> {
    s.settings.iter().filter(|e| get(e, "id") == "dns")
}

/// "10.0.2.53 and fd00::53", from nizhod's list.
fn listed(servers: &str) -> String {
    match servers.rsplit_once(", ") {
        Some((first, last)) => format!("{first} and {last}"),
        None => servers.into(),
    }
}

/// The networks whose own server is asked because the person chose it: typed in, or allowed
/// without encryption. The one that carries the connections first.
fn own_networks<'a>(s: &'a DashboardState, nets: &Nets) -> Vec<&'a Entry> {
    if !s.available || !matches!(s.dns_status, DnsStatus::ForcedPlaintext | DnsStatus::Encrypted) { return Vec::new(); }
    let mut own: Vec<&Entry> = dns_entries(s).filter(|e| matches!(get(e, "here"), "typed" | "allowed") && !get(e, "here_own").is_empty()).collect();
    own.sort_by_key(|e| !nets.list.iter().any(|n| n.main && n.dev == get(e, "dev")));
    own
}

/// Whether the choice for DNS is one the person made, and nothing about it needs them.
pub fn dns_changed(s: &DashboardState) -> bool {
    let own = own_networks(s, &Nets::default());
    !own.is_empty() && own.iter().all(|e| get(e, "test") != "failed")
}

/// Whether the person's own server did not answer Nizho's last test lookup.
pub fn dns_own_silent(s: &DashboardState) -> bool {
    own_networks(s, &Nets::default()).iter().any(|e| get(e, "test") == "failed")
}

/// Whether the network's own server is asked beside a VPN that brings its own: only the VPN's is to be.
pub fn dns_own_beside_vpn(s: &DashboardState) -> bool {
    own_networks(s, &Nets::default()).iter().any(|e| get(e, "beside_vpn") == "yes")
}

/// Whether, with several networks in use, more than one server is asked although one is to be, or
/// nizhod cannot tell which network carries the traffic.
pub fn dns_unsure(s: &DashboardState) -> bool {
    s.available && matches!(s.dns_status, DnsStatus::ForcedPlaintext | DnsStatus::Encrypted)
        && dns_entries(s).any(|e| !get(e, "here").is_empty() && (get(e, "beside_network") == "yes" || get(e, "decides") == "unknown"))
}

/// What becomes of a choice for a network that does not carry the traffic.
fn dns_waiting_words(s: &DashboardState, nets: &Nets) -> Option<String> {
    let e = dns_entries(s).find(|e| matches!(get(e, "here"), "typed" | "allowed") && matches!(get(e, "decides"), "no" | "unknown") && get(e, "here_own").is_empty())?;
    let (default, name) = (get(e, "default"), nets.quoted(e));
    let its = if get(e, "here") == "typed" { format!("server set for {name}") } else { format!("server of {name}") };
    if get(e, "decides") == "unknown" {
        return Some(format!("Nizho could not tell which network carries the traffic: names are looked up at {default}, not at the {its}."));
    }
    let main = nets.quoted(dns_entries(s).find(|e| get(e, "decides") == "yes")?);
    Some(format!("{main} carries the traffic, so names are looked up at {default}, encrypted, also those used over {name}. The {its} is asked when that network carries the traffic."))
}

/// The server that is asked instead of Nizho's, for a short line. None when Nizho's is.
pub fn dns_own_server(s: &DashboardState) -> Option<String> {
    own_networks(s, &Nets::default()).first().map(|e| listed(get(e, "here_own")))
}

/// What the Encrypted DNS line says it does: only what is so at `now`.
pub fn dns_does(s: &DashboardState, now: u64) -> &'static str {
    const START: &str = "Nizho starts with encrypted system DNS lookups.";
    if !s.check_is_fresh_at(now) { return START; }
    if own_networks(s, &Nets::default()).iter().any(|e| get(e, "encrypted") != "yes") { return "System DNS lookups are not encrypted on this network."; }
    match s.dns_status {
        DnsStatus::Encrypted if vpn_entries(s).any(|e| get(e, "how") == "plain") => "Requires system DNS lookups to be encrypted, except for a VPN's own names.",
        DnsStatus::Encrypted | DnsStatus::ServerUnreachable | DnsStatus::Offline => "Requires system DNS lookups to be encrypted.",
        DnsStatus::ForcedPlaintext => "System DNS lookups are not encrypted on this network.",
        DnsStatus::PausedForSignIn => "Encrypted DNS is paused for this network's sign-in page.",
        DnsStatus::VpnDns => "Names are looked up at the VPN's DNS server.",
        _ => START,
    }
}

/// "Changed, not encrypted" or "Changed from default", for the lists.
pub fn dns_changed_words(s: &DashboardState) -> &'static str {
    let own = own_networks(s, &Nets::default());
    if own.iter().any(|e| get(e, "encrypted") != "yes") { "Changed, not encrypted" } else { "Changed from default" }
}

/// Under the page's name: on which network, and that it is not encrypted if that is so.
pub fn dns_changed_on(s: &DashboardState, nets: &Nets) -> Option<String> {
    let own = own_networks(s, nets);
    let named: Vec<String> = own.iter().map(|e| nets.quoted(e)).collect();
    let on = match &named[..] {
        [] => return None,
        [one] => one.clone(),
        [first, rest @ ..] => format!("{first} and {}", rest.join(" and ")),
    };
    let plain = if own.iter().any(|e| get(e, "encrypted") != "yes") { " Not encrypted." } else { "" };
    Some(format!("Changed from default on {on}.{plain}"))
}

/// Which server is really asked, where a network has its own: one that was typed in, or the
/// network's own server where unencrypted DNS is allowed; and a typed one that is not used. None
/// when there is nothing to say, and during a pause for a sign-in page, which has its own sentence.
pub fn dns_server_words(s: &DashboardState, nets: &Nets) -> Option<String> {
    if !s.available || matches!(s.dns_status, DnsStatus::PausedForSignIn | DnsStatus::VpnDns) { return None; }
    if let Some(e) = own_networks(s, nets).into_iter().find(|e| get(e, "beside_vpn") == "yes") {
        return Some(format!("A VPN is on and brings its own DNS server, but names are looked up at {} too, not encrypted.", listed(get(e, "here_own"))));
    }
    let own = own_networks(s, nets);
    if own.is_empty() {
        if let Some(words) = dns_waiting_words(s, nets) { return Some(words); }
    }
    let mut words = Vec::new();
    // One that waits for its network to carry the traffic is no fault, and has its own words above.
    for e in dns_entries(s).filter(|e| get(e, "typed_used") == "no" && !(get(e, "here") == "typed" && get(e, "decides") == "no")) {
        // With two networks "this network" would not say which one.
        let place = if nets.list.len() > 1 { nets.quoted(e) } else { "this network".into() };
        let automatic = get(e, "automatic") == "yes";
        words.push(match get(e, "typed_unused") {
            "" => format!("A DNS server is set for {place} ({}), but it is not used.", listed(get(e, "typed"))),
            one if !one.contains(", ") => format!("A DNS server is set for {place} ({one}), but it is not used."),
            more => format!("DNS servers are set for {place} ({more}), but they are not used."),
        });
        if automatic {
            // The words of the network editor, Plasma's own.
            words.push("Automatic DNS is still on there. For your server only, choose \u{201c}Automatic (Only addresses)\u{201d} in that network's settings.".into());
        }
    }
    let Some(first) = own.first() else {
        let usual = dns_entries(s).next().filter(|e| get(e, "usual") == "yes" && get(e, "other") == "no");
        if let Some(e) = usual.filter(|_| !words.is_empty()) { words.push(format!("Names are looked up at {}.", get(e, "default"))); }
        return (!words.is_empty()).then(|| words.join(" "));
    };
    // Something else, such as a VPN that nizhod does not follow yet, takes the names too.
    if get(first, "other") != "no" { return (!words.is_empty()).then(|| words.join(" ")); }
    let (default, usual) = (get(first, "default"), get(first, "usual") == "yes");
    let mut asked: Vec<String> = own.iter().map(|e| {
        let servers = get(e, "here_own");
        let kind = match (get(e, "here"), servers.contains(", ")) {
            ("typed", false) => "the server set for",
            ("typed", true) => "the servers set for",
            (_, false) => "the server of",
            (_, true) => "the servers of",
        };
        format!("{}, {kind} {}", listed(servers), nets.quoted(e))
    }).collect();
    if usual { asked.push(default.into()); }
    let several = asked.len() > 1;
    words.push(format!("Names are looked up at {}{}.", asked.join(", and at "), if several { ", and the first answer is used" } else { "" }));
    let plain: Vec<String> = own.iter().filter(|e| get(e, "encrypted") != "yes").map(|e| nets.quoted(e)).collect();
    words.push(match (&plain[..], several) {
        ([], false) => "Lookups are encrypted on the way to it.".into(),
        ([], true) => "Lookups are encrypted on the way to them.".into(),
        ([_], false) => "These lookups are not encrypted, so that network can see which sites you look up.".into(),
        ([net], true) => format!("The lookups at the server of {net} are not encrypted, so that network can see which sites you look up."),
        (nets, _) => format!("The lookups at the servers of {} are not encrypted, so those networks can see which sites you look up.", nets.join(" and ")),
    });
    if get(first, "beside_network") == "yes" {
        words.push("Only one of them should be asked, but Nizho could not make sure of that.".into());
    } else if get(first, "decides") == "yes" {
        let others: Vec<String> = dns_entries(s).filter(|e| get(e, "decides") == "no").map(|e| nets.quoted(e)).collect();
        words.push(format!("Names used over {} go to this server too, except names under a search domain set in that network's settings and home names such as nas.lan.", others.join(" and ")));
    } else if !usual {
        // Only nizhod knows whether another connection, such as a VPN for its own domain, answers too.
        if get(first, "alone") != "yes" && dns_own_names_words(s).is_none() { words.push("Another connection, such as a VPN, may look up names of its own.".into()); }
        words.push(format!("Other networks use {default}, encrypted."));
    }
    Some(words.join(" "))
}

fn vpn_entries(s: &DashboardState) -> impl Iterator<Item = &Entry> {
    s.settings.iter().filter(|e| s.available && get(e, "id") == "dns-vpn")
}

/// Which names a VPN is asked for without encryption, all of them, or why its own names may not be found. Rows.js of the
/// top bar has the same words and says only the first two names (scripts/test-privacy-words.py compares the words).
pub fn dns_own_names_words(s: &DashboardState) -> Option<String> {
    let words: Vec<String> = vpn_entries(s).filter_map(|e| {
        let (names, what) = (Some(get(e, "all")).filter(|n| !n.is_empty()).unwrap_or(get(e, "domains")), get(e, "what"));
        match get(e, "how") {
            "plain" => Some(format!("Names of {names} are looked up inside the VPN, without DNS encryption.")),
            "public" => Some(format!("Names of {names} may not be found. The VPN claims every name under {what}, so Nizho asks its server only with encryption.")),
            "outside" => Some(format!("Names of {names} may not be found. The VPN's DNS server {what} is not reached through the VPN, so Nizho asks it only with encryption.")),
            _ => None,
        }
    }).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// Said when the server of the person's own is the only one asked and does not answer.
pub fn dns_silent_words(s: &DashboardState, nets: &Nets) -> Option<String> {
    let own = own_networks(s, nets);
    let e = own.iter().find(|e| get(e, "test") == "failed")?;
    let it = listed(get(e, "here_own"));
    Some(format!("Nizho's last test lookup at {it} failed, so website names may not load."))
}

/// The lines under "Now" while the person's own server is asked.
pub fn dns_own_lines(s: &DashboardState, nets: &Nets) -> Vec<(String, String)> {
    let own = own_networks(s, nets);
    let Some(first) = own.first() else { return Vec::new() };
    let how = |e: &Entry| if get(e, "encrypted") == "yes" { "encrypted" } else { "not encrypted" };
    let mut out: Vec<(String, String)> = own.iter().map(|e| (format!("In use on {}", nets.quoted(e)), format!("{}, {}", listed(get(e, "here_own")), how(e)))).collect();
    let default = format!("{}, encrypted", get(first, "default"));
    if get(first, "usual") == "yes" {
        out.push(("Also in use".into(), default.clone()));
    } else {
        let end = if get(first, "alone") == "yes" { "Names are not found. No other server is asked" } else { "Website names may not load" };
        out.push((if own.len() == 1 { "If it does not answer" } else { "If they do not answer" }.into(), end.into()));
    }
    out.push(("Nizho's default".into(), default));
    for e in &own {
        out.push(("Where it was set".into(), format!("In the settings of {}", nets.quoted(e))));
    }
    out
}

/// The VPN to name: its server is among those nizhod saw being asked. Another VPN, for its own domain
/// only, can be the one NetworkManager has a server for while a VPN program of its own answers every lookup.
fn asked_vpn<'a>(s: &DashboardState, nets: &'a Nets) -> Option<&'a Vpn> {
    let asked: Vec<&str> = dns_entries(s).flat_map(|e| get(e, "in_use").split(", ")).filter(|a| !a.is_empty()).collect();
    nets.vpn.as_ref().filter(|v| asked.is_empty() || v.servers.split(", ").any(|a| asked.contains(&a)))
}

/// What the page says while a VPN's own server answers every lookup.
pub fn dns_vpn_words(s: &DashboardState, nets: &Nets) -> Option<[String; 2]> {
    if !s.available || s.dns_status != DnsStatus::VpnDns { return None; }
    let vpn = asked_vpn(s, nets).map_or("A VPN is on".to_string(), |v| format!("The VPN \u{201c}{}\u{201d} is on", v.name));
    // A server of the person's own comes back when the VPN ends (nizhod takes it out for that time).
    let mine = dns_entries(s).find(|e| matches!(get(e, "here"), "typed" | "allowed"));
    let back = match mine.map(|e| (get(e, "here"), get(e, "typed"), nets.quoted(e))) {
        Some(("typed", servers, net)) if !servers.is_empty() => format!("{}, set for {net}", listed(servers)),
        Some((_, _, net)) => format!("the server of {net}"),
        None => nets.server.clone(),
    };
    let comma = if mine.is_some() { "," } else { "" };
    Some([
        format!("{vpn} and brings its own DNS server: names are looked up there, not at {back}. Nizho does not check whether that server uses encryption."),
        format!("With the VPN off, names are looked up at {back}{comma} again within a minute."),
    ])
}

/// The lines under "Now" for the same.
pub fn dns_vpn_lines(s: &DashboardState, nets: &Nets) -> Vec<(String, String)> {
    let vpn = asked_vpn(s, nets);
    let servers = vpn.map(|v| listed(&v.servers)).filter(|s| !s.is_empty()).unwrap_or("The VPN's server".into());
    vec![
        ("In use".into(), format!("{servers}, encryption not checked")),
        ("Nizho's default".into(), format!("{}, encrypted", nets.server)),
        ("Where it was set".into(), vpn.map_or("In the VPN".into(), |v| format!("In the VPN \u{201c}{}\u{201d}", v.name))),
    ]
}

pub fn dns_box_button(mode: DnsMode, net: &Net, server: &str) -> String {
    match mode {
        DnsMode::Resume => "Turn encrypted DNS back on".into(),
        DnsMode::Allow => "Allow on this network only".into(),
        DnsMode::Restore => format!("Use {server} on \u{201c}{}\u{201d}", net.name),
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

/// The networks in use, a VPN, and the name of Nizho's server, read together for the DNS page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nets {
    pub list: Vec<Net>,
    pub server: String,
    /// The VPN with DNS servers of its own, when there is exactly one.
    pub vpn: Option<Vpn>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vpn {
    pub name: String,
    /// Its DNS servers, "10.8.0.1, fd00::1".
    pub servers: String,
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
        let mut vpns: Vec<Vpn> = active_vpns(&text).into_iter().filter_map(|(uuid, name)| {
            let out = std::process::Command::new("nmcli")
                .args(["-g", "IP4.DNS,IP6.DNS", "connection", "show", "uuid", &uuid]).output().ok()?;
            let servers = dns_servers(&String::from_utf8_lossy(&out.stdout));
            (!servers.is_empty()).then_some(Vpn { name, servers })
        }).collect();
        // With two of them it is not known here which one answers.
        let vpn = if vpns.len() == 1 { vpns.pop() } else { None };
        Nets { list, server: dns_server_label(), vpn }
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
            DnsMode::Restore => ["allowed", "typed"],
            DnsMode::Resume => ["paused", ""],
        };
        let is = |n: &&Net| s.settings.iter().any(|e| e.get("here").is_some_and(|v| !v.is_empty() && here.contains(&v.as_str())) && e.get("dev") == Some(&n.dev));
        self.list.iter().find(|n| n.main && is(n)).or_else(|| self.list.iter().find(is)).or_else(|| self.only())
    }

    /// How a sentence calls the network of an entry: by its name, once it is read.
    pub fn quoted(&self, e: &Entry) -> String {
        self.list.iter().find(|n| n.dev == get(e, "dev")).map_or("this network".into(), |n| format!("\u{201c}{}\u{201d}", n.name))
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
        // A network can be called by spaces only, or by marks that turn the words around it around.
        let name = nizho_shell_common::plain_name(&unescape_nmcli(name)).unwrap_or(dev.into());
        let net = Net { dev: dev.into(), name, uuid: uuid.into(), main: route == Some(dev), open: Some(false) };
        (matches!(kind, "802-11-wireless" | "802-3-ethernet" | "gsm" | "wifi" | "ethernet") && !dev.is_empty()).then_some(net)
    }).collect()
}

/// The VPNs among them: (UUID, name).
fn active_vpns(nmcli: &str) -> Vec<(String, String)> {
    nmcli.lines().filter_map(|l| {
        let mut f = l.splitn(4, ':');
        let (uuid, kind, _, name) = (f.next()?, f.next()?, f.next()?, f.next()?);
        matches!(kind, "vpn" | "wireguard" | "tun").then(|| (uuid.into(), nizho_shell_common::plain_text(&unescape_nmcli(name))))
    }).collect()
}

/// The servers nmcli lists for a connection, one line for IPv4 and one for IPv6, " | " between them.
fn dns_servers(nmcli: &str) -> String {
    nmcli.lines().flat_map(|l| l.split('|')).map(|w| unescape_nmcli(w.trim())).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ")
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

/// Goes back to Nizho's temporary IPv6 addresses on one network: its own setting is taken out, and the
/// running connection follows without connecting again.
pub fn use_temporary_addresses(net: &Net) -> Result<(), String> {
    use_temporary_addresses_with(net, |args| {
        std::process::Command::new("nmcli").args(args)
            .status().map(|s| s.success()).unwrap_or(false)
    })
}

fn use_temporary_addresses_with(net: &Net, mut run: impl FnMut(&[&str]) -> bool) -> Result<(), String> {
    if !run(&["connection", "modify", "uuid", &net.uuid, "ipv6.ip6-privacy", "-1"]) {
        return Err("Could not save the setting, so nothing was changed.".into());
    }
    if !run(&["device", "reapply", &net.dev]) {
        return Err("Saved. It applies the next time this network connects.".into());
    }
    Ok(())
}

/// What a missing choice of a network was, the words for the question, and what to do about it.
/// `had` is nizhod's text (nizhod/src/record.rs).
pub struct Again { pub question: String, pub yes: String, pub no: String }

/// The IPv4 and the IPv6 servers of a typed choice, and whether they were asked over TLS.
fn typed_again(had: &str) -> Option<(&str, &str, bool)> {
    let mut parts = had.strip_prefix("typed ")?.split(' ');
    Some((parts.next()?, parts.next()?, parts.next()? == "tls"))
}

pub fn again_words(had: &str, net: &Net, server: &str) -> Option<Again> {
    let name = &net.name;
    let lost = "is not set now.";
    let ask = "Do you want it again?";
    if let Some((four, six, tls)) = typed_again(had) {
        let all: Vec<&str> = [four, six].iter().flat_map(|l| l.split(',')).filter(|s| !s.is_empty()).collect();
        let shown = listed(&all.iter().map(|s| s.split_once('#').map_or(*s, |(_, n)| n)).collect::<Vec<_>>().join(", "));
        let plain = if tls { String::new() } else { format!(" Lookups there are not encrypted, so that network can see which sites you look up. It also gets the names used over a second network while \u{201c}{name}\u{201d} carries the traffic.") };
        return Some(Again { question: format!("The DNS server {shown} that was set for \u{201c}{name}\u{201d} before {lost}{plain} {ask}"), yes: format!("Use {shown} again"), no: format!("Keep {server}") });
    }
    let (what, yes, no) = match had {
        "allowed" => return Some(Again { question: format!("Unencrypted DNS that was allowed on \u{201c}{name}\u{201d} before is not allowed now. {} Do you want to allow it again?", allow_cost(net)), yes: "Allow again".into(), no: format!("Keep {server}") }),
        "off" => ("turned temporary IPv6 addresses off", "Turn off again", "Keep them on"),
        "not preferred" => ("made temporary IPv6 addresses not preferred", "Set it again", "Keep them preferred"),
        _ => return None,
    };
    Some(Again { question: format!("The setting that {what} on \u{201c}{name}\u{201d} before {lost} {ask}"), yes: yes.into(), no: no.into() })
}

/// Makes it again in the network's saved settings.
pub fn choose_again(had: &str, net: &Net) -> Result<(), String> {
    if had == "allowed" { return set_dns_exception(net, true); }
    choose_again_with(had, net, |args| {
        std::process::Command::new("nmcli").args(args)
            .status().map(|s| s.success()).unwrap_or(false)
    })
}

fn choose_again_with(had: &str, net: &Net, mut run: impl FnMut(&[&str]) -> bool) -> Result<(), String> {
    let mut args = vec!["connection", "modify", "uuid", &net.uuid];
    if let Some((four, six, tls)) = typed_again(had) {
        // Never less than before: a server that was asked over TLS is asked so again.
        if tls { args.extend(["connection.dns-over-tls", "yes"]); }
        for (servers, dns, ignore) in [(four, "ipv4.dns", "ipv4.ignore-auto-dns"), (six, "ipv6.dns", "ipv6.ignore-auto-dns")] {
            args.extend([dns, servers, ignore, "yes"]);
        }
    } else {
        args.extend(["ipv6.ip6-privacy", match had { "off" => "0", "not preferred" => "1", _ => return Err("This choice cannot be made again here.".into()) }]);
    }
    if !run(&args) { return Err("Could not save the setting, so nothing was changed.".into()); }
    if !run(&["connection", "up", "uuid", &net.uuid]) { return Err("Saved. It applies the next time this network connects.".into()); }
    Ok(())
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
        // A server somebody typed in goes too, or it would be the only one asked again at once.
        args.extend(["ipv4.dns", "", "ipv6.dns", "", "ipv4.ignore-auto-dns", "no", "ipv6.ignore-auto-dns", "no"]);
    }
    if !run(&args) {
        return Err("Could not save the DNS setting. Recheck the connection settings before retrying.".into());
    }
    if !run(&["connection", "up", "uuid", uuid]) {
        return Err("Saved, but reconnecting failed. It applies when this network next connects. Check the network settings.".into());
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
    fn a_missing_choice_is_made_again_as_it_was() {
        let net = super::Net { dev: "wlan0".into(), name: "Home".into(), uuid: "u1".into(), ..Default::default() };
        let calls = |had: &str| { let mut calls = Vec::new(); let _ = super::choose_again_with(had, &net, |a| { calls.push(a.join(" ")); true }); calls };
        assert_eq!(calls("typed 10.0.2.53#dns.example.net,10.0.2.54#dns.example.net  tls"),
            ["connection modify uuid u1 connection.dns-over-tls yes ipv4.dns 10.0.2.53#dns.example.net,10.0.2.54#dns.example.net ipv4.ignore-auto-dns yes ipv6.dns  ipv6.ignore-auto-dns yes", "connection up uuid u1"]);
        assert_eq!(calls("typed 192.168.1.5  plain")[0], "connection modify uuid u1 ipv4.dns 192.168.1.5 ipv4.ignore-auto-dns yes ipv6.dns  ipv6.ignore-auto-dns yes");
        assert_eq!(calls("off"), ["connection modify uuid u1 ipv6.ip6-privacy 0", "connection up uuid u1"]);
        assert!(calls("something else").is_empty());
        let words = |had: &str| super::again_words(had, &net, "dns.quad9.net").map(|a| (a.question, a.yes, a.no));
        assert_eq!(words("typed 192.168.1.5  plain").unwrap(), ("The DNS server 192.168.1.5 that was set for \u{201c}Home\u{201d} before is not set now. Lookups there are not encrypted, so that network can see which sites you look up. It also gets the names used over a second network while \u{201c}Home\u{201d} carries the traffic. Do you want it again?".into(), "Use 192.168.1.5 again".into(), "Keep dns.quad9.net".into()));
        assert!(!words("typed  fd00::53 tls").unwrap().0.contains("not encrypted"));
        // What it costs is said before it is allowed again.
        let allowed = words("allowed").unwrap().0;
        assert!(allowed.starts_with("Unencrypted DNS that was allowed on \u{201c}Home\u{201d} before is not allowed now. If you allow") && allowed.contains("can change the answers") && allowed.ends_with(" Do you want to allow it again?"), "{allowed}");
        assert_eq!(words("off").unwrap().0, "The setting that turned temporary IPv6 addresses off on \u{201c}Home\u{201d} before is not set now. Do you want it again?");
        assert!(words("x").is_none());
    }

    #[test]
    fn temporary_addresses_come_back_without_connecting_again() {
        let net = super::Net { dev: "wlan0".into(), uuid: "u1".into(), ..Default::default() };
        let run = |fails: usize| {
            let mut calls = Vec::new();
            let result = super::use_temporary_addresses_with(&net, |a| { calls.push(a.join(" ")); calls.len() != fails });
            (calls, result)
        };
        assert_eq!(run(0), (vec!["connection modify uuid u1 ipv6.ip6-privacy -1".into(), "device reapply wlan0".into()], Ok(())));
        assert!(run(1).0.len() == 1 && run(1).1.unwrap_err().contains("nothing was changed"));
        assert!(run(2).1.unwrap_err().contains("Saved. It applies the next time"));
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
        assert!(err.starts_with("Saved, but reconnecting failed."));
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
            "connection modify uuid test connection.dns-over-tls default -ipv4.dns-search ~. -ipv6.dns-search ~. ipv4.dns  ipv6.dns  ipv4.ignore-auto-dns no ipv6.ignore-auto-dns no", "connection up uuid test"]);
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

    /// nizhod's entry for one network, as nizhod/src/record.rs writes it. `own`: its own server that
    /// is asked, `here`: why.
    fn entry(here: &str, own: &str, encrypted: &str, usual: &str) -> Entry {
        let alone = if !own.is_empty() && usual == "no" { "yes" } else { "no" };
        [("id", "dns"), ("dev", "enp1s0"), ("default", "dns.quad9.net"), ("typed", if here == "typed" { own } else { "" }), ("typed_used", if here == "typed" { "yes" } else { "" }), ("typed_unused", ""),
         ("here", here), ("here_own", own), ("own", own), ("encrypted", encrypted), ("usual", usual), ("other", "no"), ("alone", alone)].map(|(k, v)| (k.to_string(), v.to_string())).into()
    }
    /// A server that is typed in and not asked.
    fn unused(servers: &str, own: &str) -> Entry {
        let mut e = entry("", own, if own.is_empty() { "" } else { "no" }, if own.is_empty() { "yes" } else { "no" });
        e.extend([("typed", servers), ("typed_unused", servers), ("typed_used", "no"), ("here", if own.is_empty() { "" } else { "typed" })].map(|(k, v)| (k.to_string(), v.to_string())));
        e
    }
    fn with(status: DnsStatus, settings: Vec<Entry>) -> DashboardState {
        DashboardState { available: true, dns_status: status, settings, ..Default::default() }
    }
    fn set(mut e: Entry, changes: &[(&str, &str)]) -> Entry {
        e.extend(changes.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        e
    }
    fn home() -> Nets {
        Nets { list: vec![Net { dev: "enp1s0".into(), name: "Home".into(), uuid: "u1".into(), main: true, open: Some(false) }], server: "dns.quad9.net".into(), vpn: None }
    }
    fn say(status: DnsStatus, e: Entry) -> Option<String> { dns_server_words(&with(status, vec![e]), &home()) }
    use DnsStatus::{Encrypted, ForcedPlaintext};

    #[test]
    fn the_line_says_encrypted_only_while_that_is_so() {
        let (required, plain) = ("Requires system DNS lookups to be encrypted.", "System DNS lookups are not encrypted on this network.");
        let own = |encrypted: &str| vec![set(entry("typed", "10.0.2.53", "no", "yes"), &[("encrypted", encrypted)])];
        for (status, settings, words) in [
            (Encrypted, vec![], required), (Encrypted, own("yes"), required), (Encrypted, own("no"), plain),
            (ForcedPlaintext, own("no"), plain), (ForcedPlaintext, vec![], plain),
            (DnsStatus::ServerUnreachable, vec![], required),
            (DnsStatus::PausedForSignIn, vec![], "Encrypted DNS is paused for this network's sign-in page."),
            (DnsStatus::VpnDns, vec![], "Names are looked up at the VPN's DNS server."),
            (DnsStatus::Plaintext, vec![], "Nizho starts with encrypted system DNS lookups."),
        ] {
            let s = DashboardState { last_check: 100, ..with(status, settings) };
            assert_eq!(dns_does(&s, 110), words);
            assert_eq!(dns_does(&s, 1000), "Nizho starts with encrypted system DNS lookups.", "an old reading says nothing about now");
        }
    }

    #[test]
    fn no_other_server_is_said_only_when_nizhod_knows_it() {
        let end = |e: Entry| { let l = dns_own_lines(&with(ForcedPlaintext, vec![e]), &home()); l[1].clone() };
        let own = entry("allowed", "10.0.2.53", "no", "no");
        assert_eq!(end(own.clone()), ("If it does not answer".into(), "Names are not found. No other server is asked".into()));
        // A VPN for its own domain is on beside the network. An older nizhod says nothing about it.
        let beside = set(own.clone(), &[("alone", "no")]);
        let mut older = own;
        older.remove("alone");
        for e in [beside, older] {
            assert_eq!(end(e.clone()).1, "Website names may not load");
            assert!(say(ForcedPlaintext, e).unwrap().contains("Another connection, such as a VPN, may look up names of its own."));
        }
        // Nizho's server is asked too.
        let both = entry("typed", "10.0.2.53", "no", "yes");
        assert_eq!(end(both.clone()), ("Also in use".into(), "dns.quad9.net, encrypted".into()));
        let words = say(ForcedPlaintext, both).unwrap();
        assert_eq!(words, "Names are looked up at 10.0.2.53, the server set for \u{201c}Home\u{201d}, and at dns.quad9.net, and the first answer is used. \
            The lookups at the server of \u{201c}Home\u{201d} are not encrypted, so that network can see which sites you look up.");
    }

    #[test]
    fn a_server_is_called_encrypted_only_when_it_is_and_the_reason_it_is_not_used_is_given() {
        let own = |how: &str| entry("typed", "dns.example.net", how, "no");
        assert_eq!(say(Encrypted, own("yes")).unwrap(), "Names are looked up at dns.example.net, the server set for \u{201c}Home\u{201d}. Lookups are encrypted on the way to it. Other networks use dns.quad9.net, encrypted.");
        for other in ["no", ""] {
            assert!(say(Encrypted, own(other)).unwrap().contains("These lookups are not encrypted"));
            assert_eq!(dns_changed_words(&with(Encrypted, vec![own(other)])), "Changed, not encrypted");
        }
        assert_eq!(dns_changed_words(&with(Encrypted, vec![own("yes")])), "Changed from default");
        assert_eq!(say(Encrypted, set(unused("10.0.2.53", ""), &[("automatic", "yes")])).unwrap(), "A DNS server is set for this network (10.0.2.53), but it is not used. \
            Automatic DNS is still on there. For your server only, choose \u{201c}Automatic (Only addresses)\u{201d} in that network's settings. Names are looked up at dns.quad9.net.");
    }

    #[test]
    fn with_two_networks_the_one_that_carries_the_traffic_is_named() {
        let mut nets = home();
        nets.list.push(Net { dev: "wlan0".into(), name: "Cafe".into(), uuid: "u2".into(), main: false, open: Some(false) });
        let cafe = |more: &[(&str, &str)]| set(set(entry("", "", "", "no"), &[("dev", "wlan0")]), more);
        let page = |status: DnsStatus, e: Vec<Entry>| dns_server_words(&with(status, e), &nets).unwrap_or_default();
        let row = |status: DnsStatus, e: Vec<Entry>| crate::checks::setting_rows(&DashboardState { last_check: 100, ..with(status, e) }, 110)[0];
        use crate::checks::Row;
        // The one with a server of its own.
        let own = set(entry("typed", "10.0.2.53", "no", "no"), &[("alone", "no"), ("decides", "yes")]);
        assert_eq!(page(ForcedPlaintext, vec![own.clone(), cafe(&[("decides", "no")])]), "Names are looked up at 10.0.2.53, the server set for \u{201c}Home\u{201d}. \
            These lookups are not encrypted, so that network can see which sites you look up. \
            Names used over \u{201c}Cafe\u{201d} go to this server too, except names under a search domain set in that network's settings and home names such as nas.lan.");
        // The other one: Nizho's server, and what becomes of the typed one.
        let waits = set(entry("typed", "", "", "yes"), &[("typed", "10.0.2.53"), ("typed_used", "no"), ("typed_unused", "10.0.2.53"), ("decides", "no")]);
        let e = vec![waits.clone(), set(cafe(&[("decides", "yes")]), &[("usual", "yes")])];
        assert_eq!(page(Encrypted, e.clone()), "\u{201c}Cafe\u{201d} carries the traffic, so names are looked up at dns.quad9.net, encrypted, also those used over \u{201c}Home\u{201d}. \
            The server set for \u{201c}Home\u{201d} is asked when that network carries the traffic.");
        assert_eq!(row(Encrypted, e), Row::Configured);
        // Both are asked although one is to be, or nobody can tell which one: it needs the person.
        let both = vec![set(own, &[("usual", "yes"), ("beside_network", "yes")]), cafe(&[])];
        assert!(page(ForcedPlaintext, both.clone()).ends_with("Only one of them should be asked, but Nizho could not make sure of that."), "{}", page(ForcedPlaintext, both.clone()));
        assert_eq!(row(ForcedPlaintext, both), Row::Blocked);
        let unknown = vec![set(waits, &[("decides", "unknown")]), cafe(&[("decides", "unknown")])];
        assert_eq!(page(Encrypted, unknown.clone()), "Nizho could not tell which network carries the traffic: names are looked up at dns.quad9.net, not at the server set for \u{201c}Home\u{201d}.");
        assert_eq!(row(Encrypted, unknown), Row::Blocked);
    }

    #[test]
    fn of_several_typed_servers_only_the_unused_ones_are_named_as_unused() {
        let e = set(unused("10.0.2.54", "10.0.2.53"), &[("typed", "10.0.2.54, 10.0.2.53")]);
        assert!(say(ForcedPlaintext, e).unwrap().starts_with("A DNS server is set for this network (10.0.2.54), but it is not used. Names are looked up at 10.0.2.53, the server set for"));
        assert!(say(ForcedPlaintext, unused("10.0.2.54, 10.0.2.55", "10.0.2.53")).unwrap().starts_with("DNS servers are set for this network (10.0.2.54, 10.0.2.55), but they are not used. Names"));
    }

    #[test]
    fn the_words_name_the_server_that_is_asked_and_nothing_that_is_not_known() {
        let typed = unused("10.0.2.53", "");
        assert_eq!(say(Encrypted, typed.clone()).as_deref(), Some("A DNS server is set for this network (10.0.2.53), but it is not used. Names are looked up at dns.quad9.net."));
        // The network's own servers, nothing typed.
        assert!(say(ForcedPlaintext, entry("allowed", "192.168.1.1, fd00::1", "no", "no")).unwrap().starts_with("Names are looked up at 192.168.1.1 and fd00::1, the servers of \u{201c}Home\u{201d}. These lookups"));
        // Nizho's test lookup there failed. A test that worked is not worth a sentence.
        for (test, row) in [("failed", crate::checks::Row::Blocked), ("answered", crate::checks::Row::Changed), ("", crate::checks::Row::Changed)] {
            let s = DashboardState { last_check: 100, ..with(ForcedPlaintext, vec![set(entry("typed", "10.0.2.53", "no", "no"), &[("test", test)])]) };
            assert_eq!(dns_silent_words(&s, &home()).is_some(), test == "failed");
            assert_eq!(crate::checks::setting_rows(&s, 110)[0], row);
            assert_eq!(dns_choice(&s), Some(DnsMode::Restore));
        }
        // Something else takes the names too, and the page has no words for that.
        assert_eq!(say(ForcedPlaintext, set(entry("allowed", "10.0.2.53", "no", "no"), &[("other", "yes")])), None);
        // The VPN's server is to be the only one asked, and nizhod sees that it is not.
        assert_eq!(say(ForcedPlaintext, set(entry("allowed", "10.0.2.53", "no", "no"), &[("other", "yes"), ("beside_vpn", "yes")])).as_deref(),
            Some("A VPN is on and brings its own DNS server, but names are looked up at 10.0.2.53 too, not encrypted."));
        // The network that has something to say is found beside one that has not.
        assert!(dns_server_words(&with(Encrypted, vec![entry("", "", "", "yes"), typed.clone()]), &home()).unwrap().contains("10.0.2.53"));
        // Nothing chosen, nothing known, a pause, another setting's entry, no service: nothing is said.
        assert_eq!(say(Encrypted, entry("", "", "", "yes")), None);
        assert_eq!(dns_server_words(&with(Encrypted, vec![]), &home()), None);
        assert_eq!(say(DnsStatus::PausedForSignIn, entry("typed", "10.0.2.53", "no", "yes")), None);
        assert_eq!(say(Encrypted, set(typed.clone(), &[("id", "hostname")])), None);
        let gone = DashboardState { settings: vec![entry("typed", "10.0.2.53", "no", "no")], ..Default::default() };
        assert_eq!((dns_server_words(&gone, &home()), dns_choice(&gone), dns_own_lines(&gone, &home()).len()), (None, None, 0));
        // nizhod reports the exception and no record of it, as an older one does.
        assert_eq!(crate::checks::setting_rows(&DashboardState { last_check: 100, ..with(ForcedPlaintext, vec![]) }, 110)[0], crate::checks::Row::OffHere);
    }

    /// The words of the approved picture b3.
    #[test]
    fn a_vpn_is_named_with_its_server_and_what_comes_back() {
        let mut nets = Nets { vpn: Some(Vpn { name: "Office".into(), servers: "10.8.0.1".into() }), ..home() };
        let page = |nets: &Nets, e: Vec<Entry>| dns_vpn_words(&with(DnsStatus::VpnDns, e), nets).unwrap();
        assert_eq!(page(&nets, vec![]), ["The VPN \u{201c}Office\u{201d} is on and brings its own DNS server: names are looked up there, not at dns.quad9.net. Nizho does not check whether that server uses encryption.",
            "With the VPN off, names are looked up at dns.quad9.net again within a minute."]);
        let text = |l: Vec<(String, String)>| l.into_iter().map(|(a, b)| format!("{a}: {b}")).collect::<Vec<_>>();
        let none = with(DnsStatus::VpnDns, vec![]);
        assert_eq!(text(dns_vpn_lines(&none, &nets)), ["In use: 10.8.0.1, encryption not checked", "Nizho's default: dns.quad9.net, encrypted", "Where it was set: In the VPN \u{201c}Office\u{201d}"]);
        // A server of the person's own comes back, not Nizho's.
        let mine = set(entry("typed", "", "", "no"), &[("typed", "192.168.1.5"), ("other", "yes")]);
        assert_eq!(page(&nets, vec![mine])[1], "With the VPN off, names are looked up at 192.168.1.5, set for \u{201c}Home\u{201d}, again within a minute.");
        assert!(page(&nets, vec![entry("allowed", "", "", "no")])[1].contains("at the server of \u{201c}Home\u{201d}, again"));
        // What nizhod saw being asked decides: another VPN than this one answers.
        let seen = |servers: &str| vec![set(entry("", "", "", "no"), &[("in_use", servers)])];
        assert!(page(&nets, seen("10.8.0.1"))[0].starts_with("The VPN \u{201c}Office\u{201d} is on"));
        assert!(page(&nets, seen("10.64.0.1"))[0].starts_with("A VPN is on and brings"));
        assert_eq!(text(dns_vpn_lines(&with(DnsStatus::VpnDns, seen("10.64.0.1")), &nets))[2], "Where it was set: In the VPN");
        // Two VPNs, or one NetworkManager does not have: not named.
        nets.vpn = None;
        assert!(page(&nets, vec![])[0].starts_with("A VPN is on and brings"));
        assert_eq!(text(dns_vpn_lines(&none, &nets))[0], "In use: The VPN's server, encryption not checked");
        assert_eq!(dns_vpn_words(&with(Encrypted, vec![]), &nets), None);
    }

    #[test]
    fn a_vpn_for_its_own_names_is_said_in_one_line() {
        let vpn = |how: &str, what: &str| Entry::from([("id", "dns-vpn"), ("dev", "wg0"), ("domains", "corp.example"), ("how", how), ("what", what)].map(|(k, v)| (k.into(), v.into())));
        let say = |e: Vec<Entry>| dns_own_names_words(&with(Encrypted, e));
        assert_eq!(say(vec![vpn("plain", "")]).unwrap(), "Names of corp.example are looked up inside the VPN, without DNS encryption.");
        assert_eq!(say(vec![vpn("public", "com")]).unwrap(), "Names of corp.example may not be found. The VPN claims every name under com, so Nizho asks its server only with encryption.");
        assert_eq!(say(vec![vpn("outside", "192.168.1.1")]).unwrap(), "Names of corp.example may not be found. The VPN's DNS server 192.168.1.1 is not reached through the VPN, so Nizho asks it only with encryption.");
        let many = set(vpn("plain", ""), &[("domains", "a.example, b.example and 1 more"), ("all", "a.example, b.example and bank.example")]);
        assert_eq!(say(vec![many]).unwrap(), "Names of a.example, b.example and bank.example are looked up inside the VPN, without DNS encryption.");
        assert_eq!((say(vec![]), say(vec![vpn("later", "")]), say(vec![entry("", "", "", "yes")])), (None, None, None));
        // What the setting says it does has the same exception, and only then.
        let does = |e: Vec<Entry>| dns_does(&DashboardState { last_check: 100, ..with(Encrypted, e) }, 110);
        assert_eq!(does(vec![vpn("plain", "")]), "Requires system DNS lookups to be encrypted, except for a VPN's own names.");
        assert_eq!(does(vec![vpn("public", "com")]), does(vec![]));
        // It is no choice of the person's, and "a VPN may look up names of its own" is not said as well.
        assert!(!dns_changed(&with(Encrypted, vec![vpn("plain", "")])));
        let mine = set(entry("typed", "10.0.2.53", "no", "no"), &[("alone", "no")]);
        assert!(dns_server_words(&with(Encrypted, vec![mine.clone()]), &home()).unwrap().contains("Another connection, such as a VPN"));
        assert!(!dns_server_words(&with(Encrypted, vec![mine, vpn("plain", "")]), &home()).unwrap().contains("Another connection"));
        assert_eq!(dns_own_names_words(&DashboardState { settings: vec![vpn("plain", "")], ..Default::default() }), None);
    }

    #[test]
    fn a_vpn_and_its_servers_are_read() {
        assert_eq!(active_vpns("u1:802-11-wireless:wlan0:Cafe\nu3:wireguard:wg0:Work\\: A\nu4:vpn:wlan0:Office\nu5:bridge:br0:x\n"), [("u3".to_string(), "Work: A".to_string()), ("u4".into(), "Office".into())]);
        assert_eq!(dns_servers("10.8.0.1 | 10.8.0.2\nfd00\\:\\:1\n"), "10.8.0.1, 10.8.0.2, fd00::1");
        assert_eq!(dns_servers("\n\n"), "");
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
            "Lookups to dns.quad9.net fail on this network, so website names don't load. The network may block encrypted DNS. If you allow unencrypted DNS on \u{201c}Cafe\u{201d}, its server answers the lookups, also those used over a second network, while it carries the traffic and no VPN with its own DNS is on. That network can see which sites you look up and can change the answers. Nizho looks up example.org there about once a minute.");
        // A Wi-Fi without a password is told apart by its name only.
        let open = Net { open: Some(true), ..cafe.clone() };
        for status in [DnsStatus::ServerUnreachable, DnsStatus::Offline] {
            let (copied, usual) = (dns_box_note(&status, DnsMode::Allow, &open, "x"), dns_box_note(&status, DnsMode::Allow, &cafe, "x"));
            assert_eq!(copied, format!("{usual} \u{201c}Cafe\u{201d} has no password, so anyone can set up a network with the same name, and this computer can connect to it and ask its server."));
        }
        let unread = Net { open: None, ..cafe.clone() };
        assert!(dns_box_note(&DnsStatus::Offline, DnsMode::Allow, &unread, "x").ends_with(" Nizho could not read whether this network has a password."));
        for net in [&open, &unread] {
            assert!(!dns_box_note(&DnsStatus::ForcedPlaintext, DnsMode::Restore, net, "x").contains("password"));
        }
        assert_eq!(dns_box_button(DnsMode::Allow, &cafe, "x"), "Allow on this network only");
        assert_eq!(dns_box_button(DnsMode::Restore, &cafe, "dns.quad9.net"), "Use dns.quad9.net on \u{201c}Cafe\u{201d}");
        assert_eq!(dns_box_note(&DnsStatus::Offline, DnsMode::Allow, &cafe, ""),
            "Website names don't load on this network. It may have no internet access, need a sign-in page, or block the DNS server. If you allow unencrypted DNS on \u{201c}Cafe\u{201d}, its server answers the lookups, also those used over a second network, while it carries the traffic and no VPN with its own DNS is on. That network can see which sites you look up and can change the answers. Nizho looks up example.org there about once a minute.");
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
        let entry = |(dev, here): &(&str, &str)| [("id", "dns"), ("dev", *dev), ("here", *here), ("here_own", if here.is_empty() { "" } else { "10.0.2.53" }), ("own", "10.0.2.53"), ("usual", "yes"), ("other", "no"),
            ("default", "dns.quad9.net"), ("typed", ""), ("alone", "no")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        DashboardState { available: true, dns_status: DnsStatus::ForcedPlaintext, settings: here.iter().map(entry).collect(), ..Default::default() }
    }
    fn nets(list: Vec<Net>) -> Nets { Nets { list, ..Default::default() } }

    #[test]
    fn a_choice_is_about_the_network_nizhod_names_and_not_the_first_in_a_list() {
        // The Wi-Fi was not allowed, carries the connections and stands first. The cable was allowed.
        let two = nets(vec![net("wlan0", "Cafe", true), net("enp1s0", "Home", false)]);
        let s = state(&[("wlan0", ""), ("enp1s0", "allowed")]);
        assert_eq!(two.for_choice(&s, DnsMode::Restore).unwrap().name, "Home");
        assert_eq!(two.for_choice(&s, DnsMode::Allow).unwrap().name, "Cafe");
        assert_eq!(two.for_choice(&state(&[("wlan0", ""), ("enp1s0", "paused")]), DnsMode::Resume).unwrap().name, "Home");
        assert_eq!(dns_server_words(&s, &two).unwrap(), "Names are looked up at 10.0.2.53, the server of \u{201c}Home\u{201d}, and at dns.quad9.net, and the first answer is used. The lookups at the server of \u{201c}Home\u{201d} are not encrypted, so that network can see which sites you look up.");
        // Both allowed: the one that carries the connections.
        assert_eq!(two.for_choice(&state(&[("wlan0", "allowed"), ("enp1s0", "allowed")]), DnsMode::Restore).unwrap().name, "Cafe");
        // Not known which one: none, unless there is only one. A sentence then says "this network".
        assert_eq!(two.for_choice(&state(&[]), DnsMode::Restore), None);
        assert_eq!(nets(vec![net("wlan0", "Cafe", false), net("enp1s0", "Home", false)]).for_choice(&s, DnsMode::Allow), None);
        let one = nets(vec![net("enp1s0", "Home", false)]);
        assert_eq!(one.for_choice(&state(&[]), DnsMode::Restore).unwrap().name, "Home");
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
        assert_eq!(active_networks("u6:802-11-wireless:wlan1:  \n", None)[0].name, "wlan1");
        assert_eq!(active_networks("u6:802-11-wireless:wlan1:Cafe\u{202e}\u{2067} x\n", None)[0].name, "Cafe x");
        assert_eq!(active_vpns("u3:wireguard:wg0:Wo\u{202e}rk\n"), [("u3".to_string(), "Work".to_string())]);
        let head = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n";
        let four = format!("{head}wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\nenp1s0\t00000000\t0202000A\t0003\t0\t0\t100\t00000000\nenp1s0\t0002000A\t00000000\t0001\t0\t0\t1\t00FFFFFF\n");
        assert_eq!(default_route(&four, "").as_deref(), Some("enp1s0"));
        let zero = "0".repeat(32);
        let six = format!("{zero} 00 {zero} 00 fe80 ffffffff 1 0 200 lo\n{zero} 00 {zero} 00 fe80 00000258 1 0 3 wlan0\n");
        assert_eq!(default_route(head, &six).as_deref(), Some("wlan0"));
        assert_eq!(default_route("", ""), None);
    }
}
