//! One entry for each setting and place: what Nizho recommends, what is in use, and whether
//! somebody chose it. Read from the system at every check, never from a file, and published on
//! D-Bus as `Settings`, a list of text maps, so a field can be added without breaking a reader.
//! DNS has one for each network in use, the computer name has one.
//!
//! What cannot be read again from the system is in a file (`Record`): which choices the person has
//! been told about, and the name setup chose that was set already. A choice is told once, the first time it is seen in use, not at every
//! connection and not after a restart.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

const FILE: &str = "/var/lib/nizhod/record.toml";

/// What the value in use is, seen from the person.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Is {
    /// The recommended value, and nobody chose another.
    Right,
    /// Another value that somebody chose, and it is in use.
    Changed,
    /// Somebody chose a value and it is not the one in use.
    Attention,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The control's name, as in `AsyncEnforcer::name`.
    pub id: &'static str,
    /// The place it is for: a network's UUID. Not published, like `label`: every account on this
    /// computer can read the property, and none needs to learn from it where the computer is.
    /// "dev" in `more` says which network card it is about.
    pub scope: String,
    /// The place's name for a person. Chosen outside nizhod, so already cleaned and cut.
    pub label: String,
    /// The recommended value.
    pub default: String,
    /// Read from the running system. Empty when it is not known.
    pub in_use: String,
    pub chosen: bool,
    pub state: Is,
    /// What only this setting has.
    pub more: BTreeMap<&'static str, String>,
}

impl Entry {
    pub fn map(&self) -> HashMap<String, String> {
        let state = match self.state { Is::Right => "right", Is::Changed => "changed", Is::Attention => "attention" };
        let mut out: HashMap<String, String> = [
            ("id", self.id), ("default", &self.default),
            ("in_use", &self.in_use), ("chosen", if self.chosen { "yes" } else { "no" }),
            // A choice for a network is read from that network's saved connection. Who wrote it
            // there, Settings or another program, cannot be told.
            ("origin", if self.chosen { "network" } else { "nizho" }), ("state", state),
        ].map(|(k, v)| (k.to_string(), v.to_string())).into();
        out.extend(self.more.iter().map(|(k, v)| (k.to_string(), v.clone())));
        out
    }
}

/// One message for the person: the line in the event log, and the sentences the notice shows.
#[derive(Debug, PartialEq)]
pub struct Notice {
    pub cat: &'static str,
    pub msg: String,
    pub say: String,
}

impl Entry {
    /// What to tell when this choice is seen in use: the value it is told for, and the notice. None
    /// while it is not in use, for example during a VPN with its own DNS.
    fn notice(&self) -> Option<(String, Notice)> {
        let more = |key: &str| self.more.get(key).map(String::as_str).unwrap_or_default();
        match self.id {
            "dns" if more("here") == "typed" && !more("here_own").is_empty() => {
                let (net, server) = (&self.label, more("here_own").replace(", ", " and "));
                let beside = if more("usual") == "yes" { format!(" While another network is in use too, {} is asked as well.", self.default) } else { String::new() };
                let end = if more("encrypted") == "yes" {
                    "Lookups are encrypted on the way to it."
                } else {
                    "These lookups are not encrypted, so that network can see which sites you look up."
                };
                Some((format!("{server}|{}", more("encrypted")), Notice {
                    cat: "dns",
                    msg: format!("DNS server set for \u{201c}{net}\u{201d}"),
                    say: format!("Names are looked up at {server}, the server set for \u{201c}{net}\u{201d}. {end}{beside}"),
                }))
            }
            "hostname" if self.chosen => Some((self.in_use.clone(), Notice {
                cat: "hostname",
                msg: format!("Changed to \u{201c}{}\u{201d}", self.in_use),
                say: format!("This computer's name is now \u{201c}{}\u{201d}. Nizho keeps it.", self.in_use),
            })),
            _ => None,
        }
    }
}

/// What nizhod keeps between restarts. An older nizhod, after going back a version, does not
/// know this file and leaves it alone.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// "id scope" of a choice, and the value the person was told about.
    told: BTreeMap<String, String>,
    /// The name from nizhod.toml that was set, or was in use, when it was last looked at.
    #[serde(skip_serializing_if = "Option::is_none")]
    name_set: Option<String>,
}

/// The record, for those who need it. Read the first time it is asked for.
#[derive(Debug, Clone)]
pub struct Store(Arc<Mutex<(PathBuf, Option<Record>)>>);

/// The one nizhod uses.
pub fn store() -> Store {
    static STORE: OnceLock<Store> = OnceLock::new();
    STORE.get_or_init(|| Store::at(Path::new(FILE))).clone()
}

impl Store {
    pub fn at(file: &Path) -> Store { Store(Arc::new(Mutex::new((file.into(), None)))) }

    fn with<T>(&self, then: impl FnOnce(&mut Record) -> T) -> T {
        let mut inner = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let (file, record) = &mut *inner;
        then(record.get_or_insert_with(|| {
            let (record, damaged) = Record::load(file);
            if damaged {
                crate::log::log_event("system", "record-damaged", "The list of your changes could not be read and was started again");
            }
            record
        }))
    }

    pub fn name_set(&self) -> Option<String> { self.with(|r| r.kept.name_set.clone()) }

    pub fn set_name(&self, name: &str) {
        self.with(|r| if r.kept.name_set.as_deref() != Some(name) {
            r.kept.name_set = Some(name.into());
            r.write();
        });
    }

    /// Tells the person, through the event log and the notices that read it, what a check found that
    /// is new to them.
    pub fn tell(&self, entries: &[Entry]) {
        if entries.is_empty() { return; }
        for n in self.with(|r| r.see(entries)) { crate::log::log_notice(n.cat, "choice", &n.msg, &n.say); }
    }
}

#[derive(Debug)]
struct Record { path: PathBuf, kept: Kept }

impl Record {
    /// Starts empty when there is no file or it cannot be read as one. That file is put aside, and
    /// true is returned with it. nizhod always starts.
    fn load(path: &Path) -> (Record, bool) {
        let read = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Kept::default()),
            Err(_) => None,
        };
        let damaged = read.is_none();
        if damaged { let _ = std::fs::rename(path, path.with_extension("toml.damaged")); }
        (Record { path: path.into(), kept: read.unwrap_or_default() }, damaged)
    }

    /// Looks at the entries of one check and returns what is new to the person. A choice that is
    /// gone is forgotten, so the same one is told again when it is made again. A network that is
    /// not in use keeps its mark.
    fn see(&mut self, entries: &[Entry]) -> Vec<Notice> {
        let (mut notices, mut changed) = (Vec::new(), false);
        for e in entries {
            let key = format!("{} {}", e.id, e.scope);
            if !e.chosen {
                changed |= self.kept.told.remove(&key).is_some();
            } else if let Some((value, notice)) = e.notice() {
                if self.kept.told.get(&key) != Some(&value) {
                    self.kept.told.insert(key, value);
                    notices.push(notice);
                    changed = true;
                }
            }
        }
        if changed { self.write(); }
        notices
    }

    fn write(&self) {
        if let Err(e) = self.save() { tracing::warn!("could not write {}: {e}", self.path.display()); }
    }

    /// Written beside the file and moved over it, so a cut in between leaves the old one whole.
    fn save(&self) -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let text = toml::to_string(&self.kept).map_err(std::io::Error::other)?;
        let new = self.path.with_extension("toml.new");
        let _ = std::fs::remove_file(&new);
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&new, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dns(uuid: &str, name: &str, server: &str, encrypted: &str) -> Entry {
        Entry { id: "dns", scope: uuid.into(), label: name.into(), default: "dns.quad9.net".into(), in_use: server.into(), chosen: true, state: Is::Changed,
            more: [("here", "typed"), ("here_own", server), ("usual", "no"), ("encrypted", encrypted)].map(|(k, v)| (k, v.to_string())).into() }
    }
    fn folder(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nizhod-record-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("record.toml")
    }
    fn says(record: &mut Record, entries: &[Entry]) -> Vec<String> { record.see(entries).into_iter().map(|n| n.say).collect() }

    #[test]
    fn a_choice_is_told_once_also_over_a_restart() {
        use std::os::unix::fs::PermissionsExt;
        let file = folder("once");
        let (mut r, damaged) = Record::load(&file);
        assert!(!damaged, "no file yet is no damage");
        let home = dns("u1", "Home", "192.168.1.5", "no");
        let notices = r.see(std::slice::from_ref(&home));
        assert_eq!(notices, [Notice { cat: "dns", msg: "DNS server set for \u{201c}Home\u{201d}".into(),
            say: "Names are looked up at 192.168.1.5, the server set for \u{201c}Home\u{201d}. These lookups are not encrypted, so that network can see which sites you look up.".into() }]);
        assert!(says(&mut r, std::slice::from_ref(&home)).is_empty(), "a second check, a reconnect");
        // Only root may read which networks are in it.
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o7777, 0o600);
        // A restart of nizhod, and the network away for a while.
        let (mut r, _) = Record::load(&file);
        assert!(says(&mut r, &[]).is_empty() && says(&mut r, std::slice::from_ref(&home)).is_empty());
        // Another server, another network and TLS are new.
        assert_eq!(says(&mut r, &[dns("u1", "Home", "dns.example.net", "yes")]),
            ["Names are looked up at dns.example.net, the server set for \u{201c}Home\u{201d}. Lookups are encrypted on the way to it."]);
        assert_eq!(says(&mut r, &[dns("u2", "Office", "dns.example.net", "yes")]).len(), 1);
        // Not in use at the moment: nothing is said, and it stays told.
        let mut away = dns("u2", "Office", "dns.example.net", "yes");
        away.more.insert("here_own", String::new());
        assert!(says(&mut r, &[away]).is_empty() && says(&mut r, &[dns("u2", "Office", "dns.example.net", "yes")]).is_empty());
        // Taken out and typed in again: a new choice.
        let mut none = dns("u2", "Office", "", "");
        none.chosen = false;
        assert!(says(&mut r, &[none]).is_empty());
        assert_eq!(says(&mut r, &[dns("u2", "Office", "dns.example.net", "yes")]).len(), 1);
        // Beside a network that was not chosen the usual server is asked too, and that is said.
        let mut both = dns("u3", "Lab", "10.0.2.53", "no");
        both.more.insert("usual", "yes".into());
        assert!(says(&mut r, &[both])[0].ends_with("While another network is in use too, dns.quad9.net is asked as well."));
    }

    #[test]
    fn a_new_name_is_told_once_and_again_when_it_is_changed_again() {
        let (mut r, _) = Record::load(&folder("name"));
        let name = |n: &str| Entry { id: "hostname", scope: String::new(), label: String::new(), default: "nizho".into(), in_use: n.into(), chosen: n != "nizho", state: Is::Changed, more: BTreeMap::new() };
        assert!(says(&mut r, &[name("nizho")]).is_empty());
        assert_eq!(r.see(&[name("asha-laptop")]), [Notice { cat: "hostname", msg: "Changed to \u{201c}asha-laptop\u{201d}".into(), say: "This computer's name is now \u{201c}asha-laptop\u{201d}. Nizho keeps it.".into() }]);
        assert!(says(&mut r, &[name("asha-laptop")]).is_empty());
        assert_eq!(says(&mut r, &[name("study")]).len(), 1);
        assert!(says(&mut r, &[name("nizho")]).is_empty());
        assert_eq!(says(&mut r, &[name("study")]).len(), 1);
    }

    #[test]
    fn a_damaged_file_is_put_aside_and_nizhod_goes_on() {
        let file = folder("damaged");
        std::fs::write(&file, "told = [broken").unwrap();
        let (mut r, damaged) = Record::load(&file);
        assert!(damaged && file.with_extension("toml.damaged").exists() && !file.exists());
        assert_eq!(says(&mut r, &[dns("u1", "Home", "10.0.2.53", "no")]).len(), 1);
        assert!(!Record::load(&file).1);
        // A key a later version writes is no damage.
        std::fs::write(&file, "later = 1\n[told]\n\"dns u1\" = \"10.0.2.53|no\"\n").unwrap();
        let (mut r, damaged) = Record::load(&file);
        assert!(!damaged && says(&mut r, &[dns("u1", "Home", "10.0.2.53", "no")]).is_empty());
        // A folder that cannot be written to: told, and nothing stops.
        let (mut r, _) = Record::load(Path::new("/proc/nizhod/record.toml"));
        assert_eq!(says(&mut r, &[dns("u1", "Home", "10.0.2.53", "no")]).len(), 1);
    }
}
