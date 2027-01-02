//! Home networks and remote login for Settings: reading what the helpers report, calling them, and
//! the words for each state. Nothing here touches the screen, so it can be tested without one.
//!
//! A network marked as home uses the firewall zone `nizho-home`. Phone linking and remote login open
//! their ports there only (docs/HOME-NETWORKS-PLAN.md). Marking is done by the root helper
//! `nizho-home-network`; remote login by `nizho-remote-login`. Both run through pkexec.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::phone::{outcome_of, Outcome};

const HOME_HELPER: &str = "/usr/libexec/nizho-home-network";
const REMOTE_HELPER: &str = "/usr/libexec/nizho-remote-login";

pub const HOME_ON: &str = "Phone linking and remote login work here while they are on.";
pub const HOME_OFF: &str = "The firewall turns away connections from this network.";
/// The helper refuses these too. The words for one that cannot be home, and for one marked before that rule.
pub const HOME_CANNOT: &str = "This network can't be home: with no password, or only the old WEP kind, anyone nearby could copy it.";
pub const HOME_UNSAFE: &str = "Home, but with no password, or only the old WEP kind, anyone nearby could copy it. Turn this off.";
/// The helper took the mark off by itself.
pub const HOME_REMOVED: &str = "Not home any more: with no password, or only the old WEP kind, anyone nearby could copy it.";
/// Saved, and the firewall still has the running connection in the zone it was in.
pub const HOME_STILL: &str = "Saved as not home, but this connection counts as home until you disconnect and connect again.";
pub const HOME_NOT_YET: &str = "Saved as home. It counts once you disconnect and connect again.";
pub const HOME_UNREAD: &str = "Saved. Could not read whether it counts that way yet; disconnect and connect again to be sure.";
/// The running connection's zone could not be read: what is saved, and nothing about what the firewall does.
pub const HOME_ON_UNREAD: &str = "Saved as home. Whether this connection counts that way yet could not be read.";
pub const HOME_OFF_UNREAD: &str = "Saved as not home. Whether this connection counts that way yet could not be read.";
/// Company sign-in with no certificate set.
pub const HOME_ON_UNCHECKED: &str = "No certificate is set, so someone nearby could pretend to be this network. Whoever runs it can give you one.";
pub const HOME_OFF_UNCHECKED: &str = "No certificate is set, so someone nearby could pretend to be this network.";
/// A cable has no name or password, so the helper remembers the router it was marked on.
pub const HOME_ON_ROUTER: &str = "Nizho remembers this router by its hardware address. With another router this cable does not count as home.";
pub const HOME_OTHER_ROUTER: &str = "Marked as home, but not counted now: another router, no answer from it, or a firewall that was just restarted. At home, unplug the cable and plug it in again. To make another router home, turn this off and on again.";
/// Marked before routers were remembered.
pub const HOME_UNCONFIRMED: &str = "Doesn't count as home yet: marked before Nizho remembered routers. At home, turn this off and on again.";

pub const REMOTE_OFF: &str = "No other computer can sign in.";
pub const REMOTE_ON_KEYS: &str = "Computers with a key you added can sign in, on home networks only.";
pub const REMOTE_ON_PASSWORDS: &str = "On home networks, anyone with a key you added or an account's password can sign in.";
/// Closed by somebody while this is on (nizhod/src/enforcers/firewall.rs).
pub const REMOTE_ON_PORT_CLOSED: &str = "The firewall's port for it is closed on home networks, so no other computer can sign in. Nizho leaves it closed.";
pub const REMOTE_NO_HOME: &str = " No network is marked as home, so nothing can connect.";
pub const REMOTE_TIMER: &str = " Turns itself off within an hour.";
/// Shown before turning on (docs/HOME-NETWORKS-PLAN.md, Warnings).
pub const REMOTE_WARNING: &str = "Anyone on your home network can try to sign in with a key you added.";
pub const PASSWORDS_WARNING: &str = "Passwords can be guessed by anyone on your home network; keys can't.";

#[derive(Debug, Clone, PartialEq)]
pub struct Network {
    pub uuid: String,
    /// "wifi" or "ethernet".
    pub kind: String,
    pub home: bool,
    pub active: bool,
    pub may: May,
    /// Whether the firewall has the running connection in the home zone. None: not active, or not readable;
    /// `active` tells the two apart.
    pub counts: Option<bool>,
    pub name: String,
}

/// Whether a network can be home.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum May {
    Yes,
    /// Yes, but this computer does not check who it signs in to.
    Unchecked,
    /// Wi-Fi without a password, which anyone nearby can copy.
    No,
    /// The same, and it was home until the helper took the mark off.
    Removed,
    /// A cable marked as home, with its router remembered.
    Router,
    /// A cable marked as home before routers were remembered: it does not count until it is marked again.
    Unconfirmed,
}

impl May {
    pub fn allowed(self) -> bool {
        matches!(self, May::Yes | May::Unchecked | May::Router | May::Unconfirmed)
    }
}

/// `nizho-home-network list`: uuid, kind, home, active, can be home, counts, name, tab-separated. Lines of any other
/// shape are skipped, never guessed at.
pub fn parse_list(text: &str) -> Vec<Network> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.splitn(7, '\t');
            let (uuid, kind, home, active, can, counts, name) = (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
            let yes = |v: &str| match v { "yes" => Some(true), "no" => Some(false), _ => None };
            let may = match can { "yes" => May::Yes, "unchecked" => May::Unchecked, "no" => May::No, "removed" => May::Removed, "router" => May::Router, "unconfirmed" => May::Unconfirmed, _ => return None };
            let counts = match counts { "home" => Some(true), "other" => Some(false), "unknown" | "-" => None, _ => return None };
            if !matches!(kind, "wifi" | "ethernet") || uuid.is_empty() { return None; }
            Some(Network { uuid: uuid.into(), kind: kind.into(), home: yes(home)?, active: yes(active)?, may, counts, name: name.into() })
        })
        .collect()
}

fn helper(env: &str, path: &str) -> Command {
    match std::env::var(env).ok().filter(|s| !s.is_empty()) {
        Some(script) => Command::new(script),
        None => {
            let mut c = Command::new("pkexec");
            c.arg(path);
            c
        }
    }
}

fn run(mut cmd: Command, missing: &str) -> Outcome {
    match cmd.stdin(Stdio::null()).output() {
        Err(_) => Outcome::Failed(missing.into()),
        Ok(out) => outcome_of(out.status.code(), &String::from_utf8_lossy(&out.stderr)),
    }
}

/// Saved Wi-Fi and wired networks. Listing needs no password, so it runs the helper directly.
/// None when the helper could not read them.
pub fn networks() -> Option<Vec<Network>> {
    let path = std::env::var("NIZHO_HOME_NETWORK_HELPER").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| HOME_HELPER.into());
    let out = Command::new(path).arg("list").stdin(Stdio::null()).output().ok()?;
    out.status.success().then(|| parse_list(&String::from_utf8_lossy(&out.stdout)))
}

pub fn any_home(nets: &[Network]) -> bool {
    nets.iter().any(|n| n.home)
}

/// The network this computer is on now, if it is a saved Wi-Fi or wired one that is not home yet
/// and can be without a warning.
pub fn current_not_home(nets: &[Network]) -> Option<&Network> {
    nets.iter().find(|n| n.active && !n.home && n.may == May::Yes)
}

/// The line under a network's Home network switch.
pub fn home_words(home: bool, may: May) -> &'static str {
    match (home, may) {
        (true, May::Yes) => HOME_ON,
        (true, May::Unchecked) => HOME_ON_UNCHECKED,
        (true, May::No | May::Removed) => HOME_UNSAFE,
        (false, May::Yes) => HOME_OFF,
        (false, May::Unchecked) => HOME_OFF_UNCHECKED,
        (false, May::No) => HOME_CANNOT,
        (false, May::Removed) => HOME_REMOVED,
        (true, May::Router) => HOME_ON_ROUTER,
        (true, May::Unconfirmed) => HOME_UNCONFIRMED,
        // The helper says these two only for a cable that is marked.
        (false, May::Router | May::Unconfirmed) => HOME_OFF,
    }
}

/// The same, when what is saved and what the running connection counts as are not the same.
pub fn home_line(home: bool, may: May, counts: Option<bool>, active: bool) -> &'static str {
    match (home, counts) {
        // These two say what the connection does, which nobody knows while the firewall does not answer.
        (true, None) if active && may == May::Yes => HOME_ON_UNREAD,
        (false, None) if active && may == May::Yes => HOME_OFF_UNREAD,
        (false, Some(true)) => HOME_STILL,
        // A cable on another router: connecting again changes nothing.
        (true, Some(false)) if may == May::Router => HOME_OTHER_ROUTER,
        (true, _) if may == May::Unconfirmed => HOME_UNCONFIRMED,
        (true, None) if active && may == May::Router => HOME_ON_UNREAD,
        (true, Some(false)) if may.allowed() => HOME_NOT_YET,
        _ => home_words(home, may),
    }
}

/// How marking a network ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Marked {
    /// Saved, and true for the running connection too, when there is one.
    Now,
    /// Saved, but the running connection counts as before until it connects again.
    Later,
    /// Saved, but the firewall could not be asked about the running connection.
    Unread,
    NotAllowed,
    Failed(String),
}

fn marked(code: Option<i32>, stderr: &str) -> Marked {
    match (code, outcome_of(code, stderr)) {
        (Some(3), _) => Marked::Later,
        (Some(4), _) => Marked::Unread,
        (_, Outcome::Done) => Marked::Now,
        (_, Outcome::Cancelled) => Marked::NotAllowed,
        (_, Outcome::Failed(why)) => Marked::Failed(why),
    }
}

pub fn set_home(uuid: &str, on: bool) -> Marked {
    let mut c = helper("NIZHO_HOME_NETWORK_HELPER", HOME_HELPER);
    c.args(["set", uuid, if on { "on" } else { "off" }]);
    match c.stdin(Stdio::null()).output() {
        Err(_) => Marked::Failed("The home network helper is not available on this system.".into()),
        Ok(out) => marked(out.status.code(), &String::from_utf8_lossy(&out.stderr)),
    }
}

// ---- the hardware address a network sees ----

pub const ADDRESS_COST: &str = "This network will see this computer's real hardware address. It never changes, and other networks set to use it see the same one.";

/// What a saved network is shown.
#[derive(Debug, Clone, PartialEq)]
pub enum Address {
    /// Nizho's default: made up, and the same each time on this connection.
    MadeUp,
    Real,
    /// Something another program set; left alone unless the user switches.
    Other,
}

pub fn address_words(address: &Address, wired: bool) -> &'static str {
    match address {
        Address::MadeUp if wired => "Made-up address, kept for this cable connection.",
        Address::MadeUp => "Made-up address, kept for this network name.",
        Address::Real => "Real address, the same on every network that uses it.",
        Address::Other => "Set by another program.",
    }
}

/// Said after going back to a made-up address, while the connection still uses the real one.
pub const STILL_REAL: &str = "Still the real address. The made-up one is used the next time this network connects.";

fn address_property(kind: &str) -> &'static str {
    if kind == "ethernet" { "802-3-ethernet.cloned-mac-address" } else { "802-11-wireless.cloned-mac-address" }
}

fn nmcli() -> Command {
    // The variable is for tests, which must never reach the real NetworkManager.
    let mut c = Command::new(std::env::var("NIZHO_NMCLI").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "nmcli".into()));
    c.env("LC_ALL", "C").stdin(Stdio::null());
    c
}

pub fn address(uuid: &str, kind: &str) -> Option<Address> {
    let out = nmcli().args(["-g", address_property(kind), "connection", "show", "uuid", uuid]).output().ok()?;
    out.status.success().then(|| match String::from_utf8_lossy(&out.stdout).trim() {
        "" => Address::MadeUp,
        "permanent" => Address::Real,
        _ => Address::Other,
    })
}

/// Saved with the connection; it takes effect the next time the network connects. An empty value
/// goes back to the default in /etc/NetworkManager/conf.d.
pub fn set_real_address(uuid: &str, kind: &str, real: bool) -> Result<(), &'static str> {
    let done = nmcli()
        .args(["connection", "modify", "uuid", uuid, address_property(kind), if real { "permanent" } else { "" }])
        .output()
        .is_ok_and(|o| o.status.success());
    if done { Ok(()) } else { Err("Couldn't change this network. Nothing was changed.") }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Remote {
    pub on: bool,
    pub passwords: bool,
    pub timer: bool,
}

const REMOTE_STATE: &str = "/etc/nizho/remote-login";
const REMOTE_DROPIN: &str = "/etc/ssh/sshd_config.d/10-nizho-remote-login.conf";

/// Reading the status needs no password: the state file and the sshd drop-in are readable by everyone.
/// Tests set NIZHO_REMOTE_LOGIN_STATE to a file of their own.
pub fn remote_status() -> Remote {
    let state = std::env::var("NIZHO_REMOTE_LOGIN_STATE").ok().filter(|s| !s.is_empty());
    let on = std::fs::read_to_string(state.as_deref().unwrap_or(REMOTE_STATE)).map(|t| t.trim() == "on").unwrap_or(false);
    let passwords = std::fs::read_to_string(REMOTE_DROPIN)
        .map(|t| t.lines().any(|l| l.trim() == "PasswordAuthentication yes")).unwrap_or(false);
    let timer = Command::new("systemctl").args(["is-active", "--quiet", "nizho-remote-login-off.timer"])
        .stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    Remote { on, passwords: on && passwords, timer: on && timer }
}

/// Turns remote login on (with these choices) or off.
pub fn set_remote(on: bool, passwords: bool, timer: bool) -> Outcome {
    let mut c = helper("NIZHO_REMOTE_LOGIN_HELPER", REMOTE_HELPER);
    if on {
        c.arg("on");
        if passwords { c.arg("passwords"); }
        if timer { c.arg("1h"); }
    } else {
        c.arg("off");
    }
    run(c, "The remote login helper is not available on this system.")
}

pub fn remote_subtitle(r: Remote, any_home: bool) -> String {
    if !r.on { return REMOTE_OFF.into(); }
    let mut s = String::from(if r.passwords { REMOTE_ON_PASSWORDS } else { REMOTE_ON_KEYS });
    if !any_home { s.push_str(REMOTE_NO_HOME); }
    if r.timer { s.push_str(REMOTE_TIMER); }
    s
}

// ---- keys in ~/.ssh/authorized_keys ----

const KEY_TYPES: &[&str] = &[
    "ssh-ed25519", "ssh-rsa", "ecdsa-sha2-nistp256", "ecdsa-sha2-nistp384", "ecdsa-sha2-nistp521",
    "sk-ssh-ed25519@openssh.com", "sk-ecdsa-sha2-nistp256@openssh.com",
];

pub fn authorized_keys() -> PathBuf {
    gtk4::glib::home_dir().join(".ssh").join("authorized_keys")
}

/// One saved key, as a row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedKey {
    /// The whole line of the file; it is what is taken out.
    pub line: String,
    /// The comment at its end, most often the user and computer it was made on.
    pub name: String,
    /// The type and the last letters, to tell two keys of one name apart.
    pub about: String,
}

pub fn saved_keys(text: &str) -> Vec<SavedKey> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        // Options such as from= can stand in front of the type.
        let at = words.iter().position(|w| KEY_TYPES.contains(w));
        let name = at.map(|i| words[(i + 2).min(words.len())..].join(" ")).filter(|n| !n.is_empty());
        let about = match at.and_then(|i| Some((words[i], words.get(i + 1)?.trim_end_matches('=')))) {
            Some((kind, data)) => format!("{kind}, ends in {}", data.chars().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<String>()),
            None => line.to_string(),
        };
        SavedKey { line: line.into(), name: name.unwrap_or_else(|| "Key without a name".into()), about }
    }).collect()
}

/// Takes one key out of the file; every other line stays. A key that is gone already is fine.
pub fn remove_key(path: &Path, line: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let path = path.canonicalize()?; // a link stays a link
    let text = std::fs::read_to_string(&path)?;
    let left: String = text.split_inclusive('\n').filter(|l| l.trim() != line).collect();
    if left == text { return Ok(()); }
    let new = path.with_file_name(format!(".authorized_keys.{}", std::process::id()));
    let mode = std::fs::metadata(&path)?.permissions().mode() & 0o777;
    let write = || {
        let mut f = std::fs::OpenOptions::new().create_new(true).write(true).mode(mode).open(&new)?;
        f.write_all(left.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&new, &path)
    };
    write().inspect_err(|_| { let _ = std::fs::remove_file(&new); })
}

/// A public key as `ssh-keygen` prints it: a known type, base64 data, an optional comment, one line.
/// Options in front of the type (from=, command=) are not accepted here; add those by hand.
pub fn valid_key(line: &str) -> bool {
    let line = line.trim();
    if line.contains('\n') || line.contains('\r') { return false; }
    let mut words = line.split_whitespace();
    let (Some(kind), Some(data)) = (words.next(), words.next()) else { return false };
    KEY_TYPES.contains(&kind)
        && data.len() >= 68
        && data.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
}

pub fn keys_subtitle(n: usize) -> String {
    match n {
        0 => "No keys. Nobody can sign in without one, unless you allow passwords.".into(),
        1 => "1 key can sign in to this account.".into(),
        n => format!("{n} keys can sign in to this account."),
    }
}

/// Appends a key to this account's authorized_keys, creating ~/.ssh (0700) and the file (0600).
pub fn add_key(path: &Path, key: &str) -> Result<(), &'static str> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    if !valid_key(key) { return Err("Not a public key. Paste one line that starts with ssh-ed25519, ssh-rsa or ecdsa-."); }
    let dir = path.parent().ok_or("No home folder.")?;
    std::fs::create_dir_all(dir).map_err(|_| "Couldn't create the .ssh folder.")?;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    if existing.lines().any(|l| l.trim() == key.trim()) { return Err("That key is already added."); }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(path)
        .map_err(|_| "Couldn't open the list of keys.")?;
    let sep = if existing.is_empty() || existing.ends_with('\n') { "" } else { "\n" };
    f.write_all(format!("{sep}{}\n", key.trim()).as_bytes()).map_err(|_| "Couldn't save the key.")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGq3lFQh4C2bq5n4mFjI4Kq2xXz6aGvB0lRZ1m3vYbQx kim@laptop";

    #[test]
    fn a_cable_says_that_home_goes_with_its_router() {
        let nets = parse_list("u1\tethernet\tyes\tyes\trouter\thome\tWired connection 1\nu2\tethernet\tyes\tyes\trouter\tother\tDock\n\
                               u3\tethernet\tyes\tyes\tunconfirmed\tother\tOld\nu4\tethernet\tyes\tno\trouter\t-\tAway\n");
        let line = |n: &Network| home_line(n.home, n.may, n.counts, n.active);
        assert_eq!(nets.iter().map(line).collect::<Vec<_>>(), [HOME_ON_ROUTER, HOME_OTHER_ROUTER, HOME_UNCONFIRMED, HOME_ON_ROUTER]);
        assert!(nets.iter().all(|n| n.may.allowed()), "the switch stays usable: off and on again marks it anew");
        assert_eq!(home_line(true, May::Router, None, true), HOME_ON_UNREAD);
        assert_eq!(home_line(true, May::Unconfirmed, Some(true), true), HOME_UNCONFIRMED);
        // After a new start of the firewall it is the right router all the same, and connecting again settles it.
        assert!(HOME_OTHER_ROUTER.contains("a firewall that was just restarted") && HOME_OTHER_ROUTER.contains("unplug the cable"));
        // The address can be copied, so the words say what is compared.
        assert!(HOME_ON_ROUTER.contains("by its hardware address"));
        // No line says "Disconnect": that alone would not change it.
        for words in [HOME_ON_ROUTER, HOME_OTHER_ROUTER, HOME_UNCONFIRMED] {
            assert!(!words.contains("Disconnect") && words.contains("router"), "{words}");
        }
        assert!(current_not_home(&nets).is_none());
    }

    #[test]
    fn the_list_is_parsed_and_odd_lines_are_skipped() {
        let text = "u1\twifi\tyes\tno\tyes\t-\tCafé: Kim\\x\nu2\tethernet\tno\tyes\tyes\thome\tWired connection 1\n\
                    u3\tbridge\tno\tno\tyes\t-\tbr9\nu4\twifi\tmaybe\tno\tyes\t-\tx\nbroken line\n\twifi\tno\tno\tyes\t-\tempty uuid\n";
        let nets = parse_list(text);
        assert_eq!(nets.len(), 2);
        assert_eq!(nets[0], Network { uuid: "u1".into(), kind: "wifi".into(), home: true, active: false, may: May::Yes, counts: None, name: "Café: Kim\\x".into() });
        assert!(nets[1].active && !nets[1].home && nets[1].counts == Some(true));
        assert!(any_home(&nets));
        assert_eq!(current_not_home(&nets).map(|n| n.uuid.as_str()), Some("u2"));
        assert_eq!(parse_list("u\twifi\tno\tno\tyes\t-\tname\twith\ttabs")[0].name, "name\twith\ttabs");
    }

    #[test]
    fn a_network_without_a_password_is_never_offered_as_home() {
        let nets = parse_list("u1\twifi\tno\tyes\tno\tother\tFree Wi-Fi\n");
        assert!(!nets[0].may.allowed());
        assert_eq!(current_not_home(&nets), None);
        assert_eq!(home_words(false, May::No), HOME_CANNOT);
        assert_eq!(home_words(true, May::No), HOME_UNSAFE);
        assert_eq!((home_words(true, May::Yes), home_words(false, May::Yes)), (HOME_ON, HOME_OFF));
    }

    #[test]
    fn what_is_saved_and_what_the_connection_counts_as_are_told_apart() {
        assert_eq!(home_line(false, May::Yes, Some(true), true), HOME_STILL);
        assert_eq!(home_line(false, May::Removed, Some(true), true), HOME_STILL);
        assert_eq!(home_line(true, May::Yes, Some(false), true), HOME_NOT_YET);
        assert_eq!(home_line(true, May::No, Some(false), true), HOME_UNSAFE);
        for (home, counts) in [(true, Some(true)), (true, None), (false, Some(false)), (false, None)] {
            assert_eq!(home_line(home, May::Yes, counts, counts.is_some()), home_words(home, May::Yes));
        }
        // Connected, and the firewall did not answer: neither side is claimed.
        assert_eq!(home_line(false, May::Yes, None, true), HOME_OFF_UNREAD);
        assert_eq!(home_line(true, May::Yes, None, true), HOME_ON_UNREAD);
        assert_eq!(home_line(true, May::No, None, true), HOME_UNSAFE);
        assert_eq!((marked(Some(0), ""), marked(Some(3), "x"), marked(Some(4), "x")), (Marked::Now, Marked::Later, Marked::Unread));
        assert_eq!((marked(Some(127), ""), marked(Some(1), "nizho-home-network: no")), (Marked::NotAllowed, Marked::Failed("no".into())));
    }

    #[test]
    fn a_mark_that_was_taken_off_and_a_sign_in_that_is_not_checked_are_said() {
        let nets = parse_list("u1\twifi\tno\tyes\tremoved\tunknown\tOld\nu2\twifi\tno\tyes\tunchecked\tother\tCollege\nu3\twifi\tno\tyes\tperhaps\tother\tx\n");
        assert_eq!(nets.iter().map(|n| n.may).collect::<Vec<_>>(), [May::Removed, May::Unchecked]);
        assert!(!nets[0].may.allowed() && nets[1].may.allowed());
        assert_eq!(home_words(false, nets[0].may), HOME_REMOVED);
        assert_eq!((home_words(true, May::Unchecked), home_words(false, May::Unchecked)), (HOME_ON_UNCHECKED, HOME_OFF_UNCHECKED));
        // Devices offers the current network with one press, without room for the warning.
        assert_eq!(current_not_home(&nets), None);
    }

    #[test]
    fn the_real_address_choice_goes_to_the_right_setting_and_back() {
        let dir = std::env::temp_dir().join(format!("nizho-address-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("nmcli");
        crate::backup::stand_in(&fake, "#!/bin/sh\nd=$(dirname \"$0\")\n\
            case \"$1 $2\" in\n\"-g \"*) cat \"$d/value\" 2>/dev/null; true ;;\n\
            \"connection modify\") [ \"$4\" = bad ] && exit 1; printf '%s\\n' \"$5\" >> \"$d/props\"; printf '%s' \"$6\" > \"$d/value\" ;;\n\
            *) exit 2 ;;\nesac\n");
        // The only test that sets this variable.
        std::env::set_var("NIZHO_NMCLI", &fake);
        assert_eq!(address("u", "wifi"), Some(Address::MadeUp));
        set_real_address("u", "wifi", true).unwrap();
        assert_eq!(address("u", "wifi"), Some(Address::Real));
        set_real_address("u", "ethernet", false).unwrap();
        assert_eq!(address("u", "ethernet"), Some(Address::MadeUp));
        std::fs::write(dir.join("value"), "02:00:00:00:00:01").unwrap();
        assert_eq!(address("u", "wifi"), Some(Address::Other));
        assert!(set_real_address("bad", "wifi", true).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("props")).unwrap(),
                   "802-11-wireless.cloned-mac-address\n802-3-ethernet.cloned-mac-address\n");
        std::env::remove_var("NIZHO_NMCLI");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remote_subtitles_say_what_is_true() {
        assert_eq!(remote_subtitle(Remote::default(), true), REMOTE_OFF);
        assert_eq!(remote_subtitle(Remote { on: true, ..Default::default() }, true), REMOTE_ON_KEYS);
        let s = remote_subtitle(Remote { on: true, passwords: true, timer: true }, false);
        assert!(s.starts_with(REMOTE_ON_PASSWORDS) && s.contains("No network is marked as home") && s.ends_with("within an hour."));
    }

    #[test]
    fn only_real_public_keys_are_accepted() {
        assert!(valid_key(KEY));
        assert!(valid_key(&format!("  {KEY}  ")));
        assert!(valid_key("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGq3lFQh4C2bq5n4mFjI4Kq2xXz6aGvB0lRZ1m3vYbQx"));
        for bad in ["", "hello", "ssh-ed25519", "ssh-ed25519 short", "ssh-dss AAAAB3NzaC1kc3MAAACBAP+long+enough+data+here+for+the+length+check+to+pass+ok",
                    "-----BEGIN OPENSSH PRIVATE KEY-----", "command=\"rm -rf /\" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGq3lFQh4C2bq5n4mFjI4Kq2xXz6aGvB0lRZ1m3vYbQx",
                    &format!("{KEY}\nssh-rsa AAAA"), "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGq3lFQh4C2bq5n4mFjI4Kq2xXz6aGvB0lRZ1m3vYb$x"] {
            assert!(!valid_key(bad), "{bad}");
        }
    }

    #[test]
    fn keys_are_counted_and_added_once_with_safe_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nizho-keys-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(".ssh").join("authorized_keys");
        assert_eq!(saved_keys(""), []);
        assert_eq!(saved_keys("# comment\n\nssh-rsa AAA x\n  ssh-ed25519 BBB\n").len(), 2);
        add_key(&path, KEY).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("{KEY}\n"));
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(add_key(&path, KEY), Err("That key is already added."));
        std::fs::write(&path, "ssh-rsa AAAA old").unwrap();
        add_key(&path, KEY).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("ssh-rsa AAAA old\n{KEY}\n"), "a missing newline is added first");
        assert!(add_key(&path, "nonsense").is_err());

        // each can be told apart and taken out; nothing else in the file changes
        let limited = r#"from="192.168.1.0/24" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIabcdefgh== my old laptop"#;
        std::fs::write(&path, format!("# mine\n{KEY}\n\n{limited}\nssh-rsa AAAA")).unwrap();
        let keys = saved_keys(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(keys.iter().map(|k| (k.name.as_str(), k.about.as_str())).collect::<Vec<_>>(), [
            ("kim@laptop", "ssh-ed25519, ends in 1m3vYbQx"), ("my old laptop", "ssh-ed25519, ends in abcdefgh"), ("Key without a name", "ssh-rsa, ends in AAAA")]);
        remove_key(&path, &keys[1].line).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("# mine\n{KEY}\n\nssh-rsa AAAA"));
        remove_key(&path, &keys[1].line).unwrap();
        remove_key(&path, &keys[2].line).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("# mine\n{KEY}\n\n"));
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "nothing is left beside it");
        assert!(remove_key(&dir.join("none"), KEY).is_err());
        assert_eq!(keys_subtitle(0).split('.').next(), Some("No keys"));
        assert_eq!(keys_subtitle(2), "2 keys can sign in to this account.");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
