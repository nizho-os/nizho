//! The one port Phone Transfer may have open in the firewall, as its root helper (system/nizho-send-port)
//! writes it down. nizhod judges the firewall by this, and every page that says that connections are
//! rejected names the port while it is open.

use std::io::Read;
use std::net::Ipv4Addr;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;

/// The zones the helper may open a port in.
const ZONES: [&str; 3] = ["nizho", "nizho-home", "nm-shared"];

/// Where a phone that scanned a Quick Share code answers (the mDNS group): the only address that is not this
/// computer's own, opened for UDP and only on networks marked as home.
const GROUP: (Ipv4Addr, u16) = (Ipv4Addr::new(224, 0, 0, 251), 5353);
const GROUP_ZONE: &str = "nizho-home";

/// The longest the helper keeps a port open, in seconds, and a little for writing the file.
const LONGEST: u64 = 1805;

// open(2) flags, spelled out so no crate is needed for two numbers.
const O_NONBLOCK: i32 = 0o4000;
#[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
const O_NOFOLLOW: i32 = 0o100000;
#[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
const O_NOFOLLOW: i32 = 0o400000;

/// One port that is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    pub zone: &'static str,
    pub address: Ipv4Addr,
    pub port: u16,
    /// Seconds of uptime at which the helper closes it.
    pub end: u64,
}

impl Opening {
    pub fn rule(&self) -> String { rule(self.address, self.port) }
}

/// The one rich rule the helper adds, as firewalld prints it.
fn rule(address: Ipv4Addr, port: u16) -> String {
    let protocol = if (address, port) == GROUP { "udp" } else { "tcp" };
    format!("rule family=\"ipv4\" destination address=\"{address}\" port port=\"{port}\" protocol=\"{protocol}\" accept")
}

// The same rules as the helper's, in its one spelling: no sign, no leading zero.
fn address(text: &str) -> Option<Ipv4Addr> {
    let a: Ipv4Addr = text.parse().ok()?;
    let first = a.octets()[0];
    (a.to_string() == text && first != 0 && first != 127 && first <= 223).then_some(a)
}

fn number(text: &str) -> Option<u64> {
    let n: u64 = text.parse().ok()?;
    (n.to_string() == text).then_some(n)
}

fn port_number(text: &str) -> Option<u16> {
    number(text).filter(|p| (32768..=60999).contains(p)).map(|p| p as u16)
}

/// An address and port the helper would accept.
fn place(at: &str, port: &str) -> Option<(Ipv4Addr, u16)> {
    if (at, port) == (GROUP.0.to_string().as_str(), GROUP.1.to_string().as_str()) { return Some(GROUP); }
    Some((address(at)?, port_number(port)?))
}

/// Exactly the helper's shape of rule, for any address and port it would accept.
pub fn is_rule(text: &str) -> bool {
    let quoted: Vec<&str> = text.split('"').collect();
    let [_, _, _, a, _, p, ..] = quoted[..] else { return false };
    place(a, p).is_some_and(|(a, p)| text == rule(a, p))
}

/// When a process started, in clock ticks since the computer did.
pub fn started(pid: u64) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name in brackets may hold anything: count from after it.
    stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()
}

/// The helper's state file. Read only; anything unexpected counts as no file.
pub struct SendPort {
    pub state: PathBuf,
    /// The uid the file must belong to (root).
    pub owner: u32,
    pub uptime: PathBuf,
}

impl Default for SendPort {
    fn default() -> SendPort {
        SendPort { state: "/run/nizho/send-port".into(), owner: 0, uptime: "/proc/uptime".into() }
    }
}

impl SendPort {
    /// The port that is open now. None also when the helper that opened it is gone: then nothing closes
    /// it at the end of the transfer, and it is a leftover.
    pub fn read(&self) -> Option<Opening> {
        // No symlinks, and a FIFO must not block the caller.
        let file = std::fs::OpenOptions::new().read(true).custom_flags(O_NOFOLLOW | O_NONBLOCK).open(&self.state).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.uid() != self.owner || meta.mode() & 0o022 != 0 { return None; }
        let mut text = String::new();
        file.take(129).read_to_string(&mut text).ok()?;
        if text.len() > 128 { return None; }
        let fields: Vec<&str> = text.strip_suffix('\n')?.split(' ').collect();
        let [zone, at, port, end, pid, since] = fields[..] else { return None };
        let zone = ZONES.into_iter().find(|z| *z == zone)?;
        let (address, port) = place(at, port)?;
        if (address, port) == GROUP && zone != GROUP_ZONE { return None; }
        let opening = Opening { zone, address, port, end: number(end)? };
        let uptime = std::fs::read_to_string(&self.uptime).ok()?;
        let now: u64 = uptime.split(['.', ' ']).next()?.parse().ok()?;
        let lasts = opening.end <= now.saturating_add(LONGEST) && now < opening.end.saturating_add(15);
        (lasts && started(number(pid)?)? == number(since)?).then_some(opening)
    }
}

/// Whether Phone Transfer has a port open right now.
pub fn is_open() -> bool {
    SendPort::default().read().is_some()
}

/// Words whose first sentence says the firewall rejects connections, with the port in it while it is open.
/// The same words in Settings, the dashboard, the notices and setup.
pub fn rejects(sentence: &str, open: bool) -> String {
    if !open { return sentence.into(); }
    let (words, rest) = sentence.split_at(sentence.find('.').unwrap_or(sentence.len()));
    let and = if words.contains(", except ") { ", and" } else { ", except" };
    format!("{words}{and} one port that Phone Transfer has open now{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> (Folder, SendPort) {
            let dir = std::env::temp_dir().join(format!("nizho-send-port-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("uptime"), "1000.99 1.00\n").unwrap();
            let owner = std::fs::metadata(&dir).unwrap().uid();
            let port = SendPort { state: dir.join("send-port"), owner, uptime: dir.join("uptime") };
            (Folder(dir), port)
        }
        fn write(&self, line: &str) {
            std::fs::write(self.0.join("send-port"), format!("{line}\n")).unwrap();
            std::fs::set_permissions(self.0.join("send-port"), std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn open_only_while_the_helper_that_opened_it_runs() {
        let (dir, port) = Folder::new("alive");
        assert_eq!(port.read(), None, "no file");
        let mut helper = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = u64::from(helper.id());
        let since = started(pid).unwrap();
        dir.write(&format!("nizho 192.168.1.20 42167 2800 {pid} {since}"));
        assert_eq!(port.read(), Some(Opening { zone: "nizho", address: [192, 168, 1, 20].into(), port: 42167, end: 2800 }));
        dir.write(&format!("nizho 192.168.1.20 42167 2800 {pid} {}", since + 1));
        assert_eq!(port.read(), None, "another process has the number now");
        dir.write(&format!("nizho 192.168.1.20 42167 2800 {pid} {since}"));
        helper.kill().unwrap();
        helper.wait().unwrap();
        assert_eq!(port.read(), None, "killed");
    }

    #[test]
    fn the_group_counts_only_on_home_networks_and_only_for_udp() {
        let (dir, port) = Folder::new("group");
        let pid = u64::from(std::process::id());
        let since = started(pid).unwrap();
        dir.write(&format!("nizho-home 224.0.0.251 5353 1660 {pid} {since}"));
        let opening = port.read().unwrap();
        let udp = "rule family=\"ipv4\" destination address=\"224.0.0.251\" port port=\"5353\" protocol=\"udp\" accept";
        assert_eq!((opening.zone, opening.rule().as_str()), ("nizho-home", udp));
        assert!(is_rule(udp));
        for other in [udp.replace("udp", "tcp"), udp.replace("251", "252"), udp.replace("5353", "5354"), udp.replace("224.0.0.251", "192.168.1.20"),
            udp.replace(" destination address=\"224.0.0.251\"", "")]
        {
            assert!(!is_rule(&other), "{other}");
        }
        for place in ["nizho 224.0.0.251 5353", "nm-shared 224.0.0.251 5353", "nizho-home 224.0.0.251 42167", "nizho-home 192.168.1.20 5353"] {
            dir.write(&format!("{place} 1660 {pid} {since}"));
            assert_eq!(port.read(), None, "{place}");
        }
    }

    #[test]
    fn rejected_is_said_with_the_port_only_while_it_is_open() {
        assert_eq!(rejects("Rejected", false), "Rejected");
        assert_eq!(rejects("Rejected", true), "Rejected, except one port that Phone Transfer has open now");
        assert_eq!(rejects("Rejects connections.", true), "Rejects connections, except one port that Phone Transfer has open now.");
        assert_eq!(rejects("Rejected, except what is on below", true),
            "Rejected, except what is on below, and one port that Phone Transfer has open now");
        assert_eq!(rejects(crate::FIREWALL_WORDS, false), crate::FIREWALL_WORDS);
        let words = rejects(crate::FIREWALL_WORDS, true);
        assert!(words.starts_with("Rejects connections from other computers, except one port that Phone Transfer has open now. At home"), "{words}");
    }

    #[test]
    fn the_shipped_file_is_roots_in_run_and_as_long_as_the_helpers() {
        let port = SendPort::default();
        assert_eq!((port.state, port.owner, port.uptime), ("/run/nizho/send-port".into(), 0, "/proc/uptime".into()));
        assert!(include_str!("../../../system/nizho-send-port").contains(&format!("\nLONGEST={}\n", LONGEST - 5)));
    }
}
