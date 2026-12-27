//! The devices on the hotspot and the blocked ones, as `GetDevices` and `GetBlocked` give them.
//!
//! Three sources: the kernel's list of joined devices (iw, no root needed), the root helper's
//! `names` (address, IP and the name a device gave itself, already cleaned there), and the user's
//! own file with the names they chose and when they blocked something. The blocked list itself is
//! the helper's (`/etc/nizho/hotspot-blocked`): what is not on it is not shown as blocked.

use crate::Error;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// As many as the helper lists and blocks.
pub const MAX: usize = 64;

/// A joined device: its address, and how long it has been joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Joined { pub address: String, pub seconds: u32 }

/// A unicast hardware address in lower case, or None: the same rule as in the helper.
pub fn address(text: &str) -> Option<String> {
    let t = text.to_ascii_lowercase();
    let b = t.as_bytes();
    let form = b.len() == 17 && b.iter().enumerate().all(|(i, c)| if i % 3 == 2 { *c == b':' } else { c.is_ascii_hexdigit() });
    if !form || t == "00:00:00:00:00:00" { return None; }
    let first = u8::from_str_radix(&t[..2], 16).ok()?;
    (first & 1 == 0).then_some(t)
}

/// The devices in `iw dev <card> station dump` that have passed the password (`authorized: yes`),
/// joined longest first. One that only associated is left out: anybody nearby can do that, under
/// any address.
pub fn parse_joined(dump: &[u8]) -> Vec<Joined> {
    let (mut found, mut current, mut passed): (Vec<Joined>, Option<Joined>, bool) = (vec![], None, false);
    let mut keep = |d: Option<Joined>, passed: bool| {
        if let Some(d) = d { if passed && !found.iter().any(|f| f.address == d.address) { found.push(d); } }
    };
    for line in String::from_utf8_lossy(dump).split('\n') {
        if let Some(rest) = line.strip_prefix("Station ") {
            keep(current.take(), passed);
            passed = false;
            current = rest.split(' ').next().and_then(address).map(|address| Joined { address, seconds: 0 });
            continue;
        }
        let Some(d) = current.as_mut() else { continue };
        if !line.starts_with(['\t', ' ']) { continue; }
        match line.split_whitespace().collect::<Vec<_>>()[..] {
            ["authorized:", "yes"] => passed = true,
            ["connected", "time:", n, "seconds"] => d.seconds = n.parse().unwrap_or(0),
            _ => {}
        }
    }
    keep(current, passed);
    found.sort_by(|a, b| b.seconds.cmp(&a.seconds).then(a.address.cmp(&b.address)));
    found
}

/// The helper's `names`: address -> (IP or "", the name the device gave itself or "").
pub fn parse_names(out: &str) -> HashMap<String, (String, String)> {
    out.split('\n').take(MAX).filter_map(|line| {
        let parts: Vec<&str> = line.split('\t').collect();
        let [mac, ip, name] = parts[..] else { return None };
        let ip = ip.parse::<std::net::Ipv4Addr>().map(|i| i.to_string()).unwrap_or_default();
        Some((address(mac)?, (ip, plain(name))))
    }).collect()
}

/// One line of ordinary text: no control characters and none that turn or hide what follows.
pub fn plain(text: &str) -> String {
    let kept: String = text.chars().filter(|c| !c.is_control() && !matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
        | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{00ad}' | '\u{feff}')).take(32).collect();
    kept.trim().to_string()
}

/// The blocked addresses, in the order they were blocked. Err when the list is there and cannot be read.
pub fn read_blocked(path: &Path) -> Result<Vec<String>, Error> {
    let Some(text) = read_small(path).map_err(|_| Error::Devices)? else { return Ok(vec![]) };
    let mut found: Vec<String> = vec![];
    for a in text.split('\n').filter_map(address) {
        if found.len() < MAX && !found.contains(&a) { found.push(a); }
    }
    Ok(found)
}

/// Whether the rules the root helper loaded last are still in the kernel: it notes until when they live, in seconds
/// of the clock `now` comes from. No note, or one that cannot be right, is a no.
pub fn rules_held(path: &Path, now: std::time::Duration) -> bool {
    let until = read_small(path).ok().flatten().and_then(|t| t.strip_suffix('\n')?.parse::<u64>().ok());
    until.is_some_and(|u| now.as_secs() < u && u - now.as_secs() <= 60)
}

/// None when there is no such file. Never through a link, never more than 64 KiB.
fn read_small(path: &Path) -> std::io::Result<Option<String>> {
    let f = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !f.metadata()?.is_file() { return Err(std::io::ErrorKind::InvalidData.into()); }
    let mut data = vec![];
    f.take((64 << 10) + 1).read_to_end(&mut data)?;
    if data.len() > 64 << 10 { return Err(std::io::ErrorKind::InvalidData.into()); }
    Ok(Some(String::from_utf8_lossy(&data).into_owned()))
}

/// What this account knows about an address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Note {
    /// The name the user gave it, or "".
    pub given: String,
    /// The name it gave itself when it was blocked, or "".
    pub reported: String,
    /// When this account blocked it (Unix seconds), or 0.
    pub blocked_at: u64,
}

impl Note {
    pub fn name(&self) -> &str { if self.given.is_empty() { &self.reported } else { &self.given } }
}

/// `~/.config/nizho/hotspot-devices`: `address TAB when TAB given TAB reported`, one per line, newest
/// last, readable by the user only. It only holds devices that were renamed or are blocked.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Book { notes: Vec<(String, Note)> }

impl Book {
    /// A file that is missing or cannot be read is an empty book: names are a comfort, not a rule.
    pub fn load(path: &Path) -> Book {
        let mut book = Book::default();
        for line in read_small(path).ok().flatten().unwrap_or_default().split('\n') {
            let parts: Vec<&str> = line.split('\t').collect();
            let [mac, when, given, reported] = parts[..] else { continue };
            let Some(mac) = address(mac) else { continue };
            book.put(&mac, Note { given: plain(given), reported: plain(reported), blocked_at: when.parse().unwrap_or(0) });
        }
        book
    }

    pub fn get(&self, address: &str) -> Note {
        self.notes.iter().find(|(a, _)| a == address).map(|(_, n)| n.clone()).unwrap_or_default()
    }

    /// Replace what is known about an address; an empty note removes it. The oldest goes when it is full.
    pub fn put(&mut self, address: &str, note: Note) {
        self.notes.retain(|(a, _)| a != address);
        if note == Note::default() { return; }
        self.notes.push((address.to_string(), note));
        if self.notes.len() > MAX * 2 { self.notes.remove(0); }
    }

    pub fn save(&self, path: &Path) -> Result<(), Error> {
        let text: String = self.notes.iter().map(|(a, n)| format!("{a}\t{}\t{}\t{}\n", n.blocked_at, n.given, n.reported)).collect();
        write_own(path, &text, ".hotspot-devices.")
    }
}

/// Write a file of the user's in one step (a new file beside it, then a rename), for the user only.
pub fn write_own(path: &Path, text: &str, prefix: &str) -> Result<(), Error> {
    let failed = || Error::Settings("saved");
    let folder = path.parent().ok_or_else(failed)?;
    std::fs::create_dir_all(folder).map_err(|_| failed())?;
    // Left by a kill between writing and renaming.
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(prefix) { let _ = std::fs::remove_file(e.path()); }
    }
    let mut tag = [0u8; 8];
    crate::secret::random_bytes(&mut tag)?;
    let tmp = folder.join(format!("{prefix}{}", tag.iter().map(|b| format!("{b:02x}")).collect::<String>()));
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    };
    write().map_err(|_| { let _ = std::fs::remove_file(&tmp); failed() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(address("02:00:00:00:00:0A").as_deref(), Some("02:00:00:00:00:0a"));
        for bad in ["", "02:00:00:00:00", "02-00-00-00-00-0a", "01:00:00:00:00:0a", "ff:ff:ff:ff:ff:ff", "00:00:00:00:00:00",
                    "02:00:00:00:00:0a ", "02:00:00:00:00:0g", "02:00:00:00:00:0a;x", "٠٢:00:00:00:00:0"] {
            assert_eq!(address(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn only_devices_that_passed_the_password_longest_first() {
        let dump = b"Station 02:00:00:00:00:0a (on wlan0)\n\tauthorized:\tyes\n\tconnected time:\t5 seconds\n\
Station 02:00:00:00:00:0b (on wlan0)\n\tauthorized:\tno\n\tconnected time:\t900 seconds\n\
Station 02:00:00:00:00:0c (on wlan0)\n\tconnected time:\t700 seconds\n\
Station 02:00:00:00:00:0d (on wlan0)\n\tauthorized:\tyes\n\tauthorized:\tyes\n\tconnected time:\t60 seconds\n\
Station nonsense\n\tauthorized:\tyes\n";
        assert_eq!(parse_joined(dump), [Joined { address: "02:00:00:00:00:0d".into(), seconds: 60 },
                                        Joined { address: "02:00:00:00:00:0a".into(), seconds: 5 }]);
        assert!(parse_joined(b"").is_empty());
        assert!(parse_joined(b"\tauthorized:\tyes\n").is_empty(), "no station line, no device");
        assert!(parse_joined(b"Station 02:00:00:00:00:0a (on wlan0)\nauthorized: yes\n\tauthorized:\tyes please\n").is_empty());
        assert!(parse_joined(b"\xff\xfeStation\nStation \xff\xff\n\tauthorized:\tyes\n").is_empty());
    }

    #[test]
    fn helper_rows() {
        let rows = parse_names("02:00:00:00:00:0a\t10.42.0.23\tKurinji-phone\n02:00:00:00:00:0b\t-\t\nbad\trow\n01:00:00:00:00:0c\t10.42.0.9\tx\n");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows["02:00:00:00:00:0a"], ("10.42.0.23".into(), "Kurinji-phone".into()));
        assert_eq!(rows["02:00:00:00:00:0b"], (String::new(), String::new()));
    }

    #[test]
    fn a_name_is_one_line_of_plain_text() {
        assert_eq!(plain(" Asha\u{202e}s\tphone\n "), "Ashasphone");
        assert_eq!(plain(&"x".repeat(80)).len(), 32);
        assert_eq!(plain("குறிஞ்சி"), "குறிஞ்சி");
    }

    #[test]
    fn the_book_keeps_names_and_times_for_the_user_only() {
        let d = std::env::temp_dir().join(format!("nizho-hotspot-book-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let path = d.join("nizho/hotspot-devices");
        assert_eq!(Book::load(&path), Book::default());
        let mut b = Book::default();
        b.put("02:00:00:00:00:0a", Note { given: "Asha's phone".into(), reported: "android-1".into(), blocked_at: 7 });
        b.put("02:00:00:00:00:0b", Note { reported: "Tab".into(), ..Default::default() });
        b.save(&path).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(Book::load(&path), b);
        assert_eq!(b.get("02:00:00:00:00:0a").name(), "Asha's phone");
        b.put("02:00:00:00:00:0a", Note::default());
        assert_eq!(b.get("02:00:00:00:00:0a"), Note::default());
        for i in 0..200u32 { b.put(&format!("02:00:00:00:{:02x}:01", i), Note { given: "x".into(), ..Default::default() }); }
        assert_eq!(b.notes.len(), MAX * 2);
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink("/etc/hostname", &path).unwrap();
        assert_eq!(Book::load(&path), Book::default(), "a link is not followed");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn rules_are_held_only_until_the_noted_time() {
        let d = std::env::temp_dir().join(format!("nizho-hotspot-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("nizho-hotspot-held");
        let held = |now: u64| rules_held(&path, std::time::Duration::from_secs(now));
        assert!(!held(1000), "no note");
        std::fs::write(&path, "1055\n").unwrap();
        assert!(held(1000) && held(1054));
        assert!(!held(1055) && !held(5000), "over");
        assert!(!held(900), "more than a rule can live");
        for bad in ["", "1055", "-1\n", "1055 x\n", "x\n"] {
            std::fs::write(&path, bad).unwrap();
            assert!(!held(1000), "{bad:?}");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_blocked_list() {
        let d = std::env::temp_dir().join(format!("nizho-hotspot-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("hotspot-blocked");
        assert_eq!(read_blocked(&path), Ok(vec![]));
        std::fs::write(&path, "02:00:00:00:00:0a\nrubbish\n02:00:00:00:00:0a\n02:00:00:00:00:0b\n").unwrap();
        assert_eq!(read_blocked(&path).unwrap(), ["02:00:00:00:00:0a", "02:00:00:00:00:0b"]);
        std::fs::write(&path, vec![b'x'; 70 << 10]).unwrap();
        assert_eq!(read_blocked(&path), Err(Error::Devices), "unreadable is not the same as empty");
        std::fs::remove_dir_all(d).unwrap();
    }
}
