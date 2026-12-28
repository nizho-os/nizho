//! One entry for each setting and place: what Nizho recommends, what is in use, and whether
//! somebody chose it. Read from the system at every check, never from a file, and published on
//! D-Bus as `Settings`, a list of text maps, so a field can be added without breaking a reader.
//! DNS has one for each network in use, the computer name has one, temporary IPv6
//! addresses have one for the computer and one for each network in use that turned them off.
//!
//! What cannot be read again from the system is in a file (`Record`): which choices the person has
//! been told about, the name setup chose that was set already, and the choices themselves with the
//! version of Nizho that was running. /etc belongs to one version: after going back to an earlier one
//! a choice made since is not there. Then the person is asked; it is never set again by itself. A choice is told once, the first time it is seen in use, not at every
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
            ("origin", if !self.chosen { "nizho" } else if self.scope.is_empty() { "computer" } else { "network" }), ("state", state),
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
            // Not while the usual server is asked beside it: that needs the person, and Settings says so.
            "dns" if more("here") == "typed" && !more("here_own").is_empty() && more("usual") != "yes" => {
                let (net, server) = (&self.label, more("here_own").replace(", ", " and "));
                let beside = if more("decides") == "yes" { " Names used over the other network go there too." } else { "" };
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
            // Opened by somebody while its switch, which is for home networks, is on (enforcers/firewall.rs).
            // The other way round: its switch is on, and somebody closed it at home. Once, until it was open again.
            "firewall" if !more("for").is_empty() && more("zones") == "home" => {
                let on = format!("while {} is on", more("for"));
                let (msg, say) = match (self.in_use == "open", more("saved") == "yes") {
                    (true, _) => (format!("The port for {} is set to close on home networks", self.label), format!("The port for {} is set to close on home networks after the next restart, {on}. Nizho does not change that. Settings, Privacy can keep it open.", self.label)),
                    (_, true) => (format!("The port for {} is closed on home networks", self.label), format!("The port for {} is closed on home networks until the next restart, {on}. Nizho leaves it closed. Settings, Privacy can open it.", self.label)),
                    _ => (format!("The port for {} is closed on home networks", self.label), format!("The port for {} is closed on home networks, {on}. Nizho leaves it closed. Settings, Privacy can open it.", self.label)),
                };
                Some(("closed".into(), Notice { cat: "firewall", msg, say }))
            }
            "firewall" if self.chosen => None,
            "firewall" if more("for").is_empty() => {
                // Told again when it is open after a restart, and when it starts or stops being saved.
                let told = if self.in_use == "open" { format!("open {}", more("until")) } else { self.in_use.clone() };
                let (is, it) = if self.label.starts_with("Ports") { ("are", "them") } else { ("is", "it") };
                // Saved, and not open before the restart.
                if self.in_use != "open" {
                    return Some((told, Notice {
                        cat: "firewall",
                        msg: format!("{} set to open after a restart", self.label),
                        say: format!("{} {is} set to open after the next restart, and Nizho Settings did not set that. Settings, Privacy asks if you want to keep {it}.", self.label),
                    }));
                }
                Some((told, Notice {
                    cat: "firewall",
                    msg: format!("{} found open", self.label),
                    say: format!("{} {is} open, and Nizho Settings did not open {it}. Nizho leaves {it} open. Settings, Privacy asks if you want to keep {it} open.", self.label),
                }))
            }
            "firewall" if self.in_use != "open" => Some((self.in_use.clone(), Notice {
                cat: "firewall",
                msg: format!("The port for {} is set to open away from home", self.label),
                say: format!("The port for {} is set to open after the next restart on networks that are not marked as home. Its switch opens it on home networks only. Settings, Privacy can close it.", self.label),
            })),
            // Told again when it is open after a restart, as above.
            "firewall" => Some((format!("open {}", more("until")), Notice {
                cat: "firewall",
                msg: format!("The port for {} is open away from home", self.label),
                say: format!("The port for {} is open on networks that are not marked as home. Its switch opens it on home networks only. Nizho leaves it open. Settings, Privacy can close it.", self.label),
            })),
            "ipv6" if self.chosen => {
                let how = if self.in_use == "off" { "off" } else { "not preferred" };
                let file = || format!(", as {} says", more("file"));
                let (at, whose) = if self.scope.is_empty() { (String::new(), file()) } else if !more("file").is_empty() { (format!(" on the network card {}", self.label), file()) } else { (format!(" on \u{201c}{}\u{201d}", self.label), " (set for this network)".into()) };
                Some((how.into(), Notice {
                    cat: "ipv6",
                    msg: format!("Temporary IPv6 addresses are {how}{at}"),
                    say: format!("Temporary IPv6 addresses are {how}{at}{whose}. Sites and networks can recognise this computer by its IPv6 address for longer."),
                }))
            }
            _ => None,
        }
    }

    /// What to tell when the names of a second network start to go to this network's own server too: the
    /// server, and the notice.
    fn beside(&self) -> Option<(String, Notice)> {
        let more = |key: &str| self.more.get(key).map(String::as_str).unwrap_or_default();
        if self.id != "dns" || !matches!(more("here"), "typed" | "allowed") || more("here_own").is_empty() || more("usual") == "yes" || more("decides") != "yes" { return None; }
        let (net, server) = (&self.label, more("here_own").replace(", ", " and "));
        let end = if more("encrypted") == "yes" { "Lookups are encrypted on the way to it.".into() } else { format!("These lookups are not encrypted, so \u{201c}{net}\u{201d} can see which sites you look up.") };
        Some((server.clone(), Notice {
            cat: "dns",
            msg: format!("Names of a second network go to {server}"),
            say: format!("Two networks are in use, and \u{201c}{net}\u{201d} carries the traffic. Names used over the other network are looked up at {server} too. {end}"),
        }))
    }
}

impl Entry {
    /// The choice as it can be made again after going back a version: a name; "typed SERVERS HOW" (IPv4,
    /// space, IPv6, as nmcli takes them, and "tls" or "plain") or "allowed"; "off" or "not preferred". Empty without one.
    /// None where nizhod keeps none, as for a file of an administrator.
    fn choice(&self) -> Option<String> {
        if !self.chosen { return Some(String::new()); }
        match self.id {
            "hostname" => Some(self.in_use.clone()),
            "dns" => match (self.more.get("again"), self.more.get("here").map(String::as_str)) {
                (Some(servers), _) if !servers.is_empty() => Some(format!("typed {servers}")),
                (_, Some("allowed")) => Some("allowed".into()),
                _ => None,
            },
            "ipv6" if !self.scope.is_empty() && !self.more.contains_key("file") => Some(self.in_use.clone()),
            _ => None,
        }
    }

    /// The question after going back a version, as a notice.
    fn question(&self, had: &str) -> Notice {
        let net = &self.label;
        let (cat, what) = match (self.id, had.split_once(' ')) {
            ("hostname", _) => ("hostname", format!("The name \u{201c}{had}\u{201d} that this computer had before is not set now.")),
            ("ipv6", _) => ("ipv6", format!("The setting for temporary IPv6 addresses that \u{201c}{net}\u{201d} had before is not set now.")),
            (_, Some(("typed", _))) => ("dns", format!("The DNS server that was set for \u{201c}{net}\u{201d} before is not set now.")),
            _ => ("dns", format!("Unencrypted DNS that was allowed on \u{201c}{net}\u{201d} before is not allowed now.")),
        };
        Notice { cat, msg: "A choice of yours is missing".into(), say: format!("{what} Settings, Privacy asks if you want it again.") }
    }
}

/// A choice nizhod saw, and under which version.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Had {
    choice: String,
    version: String,
    /// What was there instead when another version first looked. If that changes, the person has
    /// decided since.
    #[serde(skip_serializing_if = "Option::is_none")]
    instead: Option<String>,
}

/// The version of the system that is running. The kernel's command line names a link to it; the
/// link's own name is given out again for other versions, what it points at is not.
fn version(cmdline: &str, link: impl Fn(&str) -> Option<PathBuf>) -> String {
    let Some(at) = cmdline.split_whitespace().find_map(|w| w.strip_prefix("ostree=")) else { return String::new() };
    link(at).and_then(|to| Some(to.file_name()?.to_string_lossy().into_owned())).unwrap_or_else(|| at.into())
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
    /// The open ports the person kept (enforcers/firewall.rs), and "saved" or the start of the computer
    /// they are kept for.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    ports: BTreeMap<String, String>,
    /// A system value Nizho set back (`Back`), and the start of the computer it was told for.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    back: BTreeMap<String, String>,
    /// Whether the messages by which printers are found were seen let in on home networks (enforcers/firewall.rs):
    /// on a computer that came from a version without them the person was told then.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    printers: bool,
    /// "id scope" of a choice, and what it was.
    had: BTreeMap<String, Had>,
}

/// (category, event, text, what the person is told and the page of Settings the notice opens)
pub type BackLog = Arc<dyn Fn(&str, &str, &str, Option<(&str, &str)>) + Send + Sync>;

/// Says that a system value was changed by somebody else and that Nizho set it back: each time in the list of
/// events, and to the person once for each value until the computer starts again or `forget` is called.
#[derive(Clone)]
pub struct Back { pub record: Store, pub boot: String, pub log: BackLog }

impl Back {
    pub fn new() -> Back {
        Back { record: store(), boot: std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().into(), log: Arc::new(crate::log::log_put_back) }
    }

    /// `values` are the names of what was set back, `msg` the line for the list. `say` makes the sentences for
    /// those the person was not told about yet, with the page.
    pub fn say(&self, cat: &str, values: &[String], msg: &str, say: impl FnOnce(&[String]) -> (String, &'static str)) {
        let new: Vec<String> = self.record.with(|r| {
            let new: Vec<String> = values.iter().filter(|v| r.kept.back.get(*v) != Some(&self.boot)).cloned().collect();
            if !new.is_empty() {
                r.kept.back.retain(|_, boot| *boot == self.boot);
                r.kept.back.extend(new.iter().map(|v| (v.clone(), self.boot.clone())));
                r.write();
            }
            new
        });
        let told = (!new.is_empty()).then(|| say(&new));
        (self.log)(cat, "put-back", msg, told.as_ref().map(|(say, page)| (say.as_str(), *page)));
    }

    /// The person changed the setting this value belongs to, so the next time is news.
    pub fn forget(&self, value: impl Fn(&str) -> bool) {
        self.record.with(|r| {
            let before = r.kept.back.len();
            r.kept.back.retain(|v, _| !value(v));
            if r.kept.back.len() != before { r.write(); }
        });
    }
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

    pub fn kept_ports(&self) -> BTreeMap<String, String> { self.with(|r| r.kept.ports.clone()) }

    pub fn keep_ports(&self, ports: Vec<(String, String)>) {
        self.with(|r| { r.kept.ports.extend(ports); r.write(); });
    }

    pub fn forget_ports(&self, gone: impl Fn(&str, &str) -> bool) {
        self.with(|r| {
            let before = r.kept.ports.len();
            r.kept.ports.retain(|scope, how| !gone(scope, how));
            if r.kept.ports.len() != before { r.write(); }
        });
    }

    pub fn printers_seen(&self) -> bool { self.with(|r| r.kept.printers) }

    pub fn set_printers_seen(&self) { self.with(|r| { r.kept.printers = true; r.write(); }); }

    pub fn name_set(&self) -> Option<String> { self.with(|r| r.kept.name_set.clone()) }

    pub fn set_name(&self, name: &str) {
        self.with(|r| if r.kept.name_set.as_deref() != Some(name) {
            r.kept.name_set = Some(name.into());
            r.write();
        });
    }

    /// Tells the person, through the event log and the notices that read it, what a check found that
    /// is new to them, and marks the entries with a choice that went missing.
    /// `ipv6` says that the IPv6 entries were read just now: after a check of DNS alone they can still
    /// be about the network this computer was on before.
    /// `closed`: the firewall was just confirmed, so a port without an entry is closed.
    pub fn tell(&self, entries: &mut Vec<Entry>, ipv6: bool, closed: bool) {
        if entries.is_empty() { return; }
        for n in self.with(|r| { r.miss(entries, ipv6); r.close(entries, closed); r.see(entries) }) {
            // The page that shows the port and can close it.
            if n.cat == "firewall" { crate::log::log_put_back(n.cat, "choice", &n.msg, Some((&n.say, "Privacy/firewall"))) } else { crate::log::log_notice(n.cat, "choice", &n.msg, &n.say) }
        }
    }

    /// The missing choice of a setting for the whole computer.
    pub fn missing(&self, id: &str) -> Option<String> {
        self.with(|r| r.kept.had.get(&format!("{id} ")).filter(|h| h.version != r.version).map(|h| h.choice.clone()))
    }

    /// The person does not want it again.
    pub fn forget(&self, id: &str, scope: &str) {
        self.with(|r| if r.kept.had.get(&format!("{id} {scope}")).is_some_and(|h| h.version != r.version) {
            r.kept.had.remove(&format!("{id} {scope}"));
            r.write();
        });
    }
}

#[derive(Debug)]
struct Record { path: PathBuf, kept: Kept, version: String }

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
        (Record { path: path.into(), kept: read.unwrap_or_default(), version: version(&std::fs::read_to_string("/proc/cmdline").unwrap_or_default(), |at| std::fs::read_link(at).ok()) }, damaged)
    }

    /// Compares each choice with the one that was there before. Under the same version a change is the
    /// person's. Under another one the old choice is marked as missing until they say.
    fn miss(&mut self, entries: &mut Vec<Entry>, ipv6: bool) {
        // Temporary IPv6 addresses have an entry for a network only while they are off there. "on" names
        // the cards that have one in use: there a choice is really gone.
        let on: Vec<String> = entries.iter().filter(|_| ipv6).find_map(|e| e.more.get("on")).map(|l| l.split(' ').map(String::from).collect()).unwrap_or_default();
        let known: Vec<String> = entries.iter().filter(|e| e.id == "ipv6").map(|e| e.scope.clone()).collect();
        let back: Vec<Entry> = entries.iter().filter(|e| e.id == "dns" && !known.contains(&e.scope) && e.more.get("dev").is_some_and(|d| on.contains(d)) && self.kept.had.contains_key(&format!("ipv6 {}", e.scope)))
            .map(|e| Entry { id: "ipv6", default: "on".into(), in_use: "on".into(), chosen: false, state: Is::Right, more: [("dev", e.more["dev"].clone())].into(), scope: e.scope.clone(), label: e.label.clone() }).collect();
        entries.extend(back);
        let mut changed = false;
        for e in entries.iter_mut() {
            let Some(now) = e.choice() else { continue };
            let key = format!("{} {}", e.id, e.scope);
            let new = Had { choice: now.clone(), version: self.version.clone(), instead: None };
            match self.kept.had.get_mut(&key) {
                Some(had) if had.choice != now && had.version != self.version && had.instead.as_ref().is_none_or(|i| *i == now) => {
                    e.more.insert("missing", had.choice.clone());
                    if had.instead.is_none() { had.instead = Some(now); changed = true; }
                }
                Some(had) if *had == new => (),
                Some(_) if now.is_empty() => { self.kept.had.remove(&key); changed = true; }
                None if now.is_empty() => (),
                _ => { self.kept.had.insert(key, new); changed = true; }
            }
        }
        if changed { self.write(); }
    }

    /// A port that was told and is closed now: told again when it is opened again.
    fn close(&mut self, entries: &[Entry], closed: bool) {
        let open: Vec<String> = entries.iter().filter(|e| e.id == "firewall").map(|e| format!("firewall {}", e.scope)).collect();
        if !closed && open.is_empty() { return; }
        let before = self.kept.told.len();
        self.kept.told.retain(|key, _| !key.starts_with("firewall ") || open.contains(key));
        if self.kept.told.len() != before { self.write(); }
    }

    /// Looks at the entries of one check and returns what is new to the person. A choice that is
    /// gone is forgotten, so the same one is told again when it is made again. A network that is
    /// not in use keeps its mark.
    fn see(&mut self, entries: &[Entry]) -> Vec<Notice> {
        let (mut notices, mut changed) = (Vec::new(), false);
        for e in entries {
            let key = format!("{} {}", e.id, e.scope);
            let asked = format!("missing {key}");
            match e.more.get("missing") {
                Some(had) if self.kept.told.get(&asked) != Some(had) => {
                    notices.push(e.question(had));
                    self.kept.told.insert(asked, had.clone());
                    changed = true;
                }
                Some(_) => (),
                None => changed |= self.kept.told.remove(&asked).is_some(),
            }
            let beside = format!("beside {key}");
            if !e.chosen && e.id != "firewall" {
                changed |= self.kept.told.remove(&key).is_some() | self.kept.told.remove(&beside).is_some();
                continue;
            }
            let mut said = false;
            if let Some((value, notice)) = e.notice() {
                if self.kept.told.get(&key) != Some(&value) {
                    self.kept.told.insert(key, value);
                    notices.push(notice);
                    said = true;
                }
            }
            if let Some((value, notice)) = e.beside() {
                if self.kept.told.get(&beside) != Some(&value) {
                    self.kept.told.insert(beside, value);
                    // The first message about a server already says it.
                    if !said { notices.push(notice); }
                    said = true;
                }
            }
            changed |= said;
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
        // Two networks: told when it is the only one asked, with what that means for the other.
        let mut both = dns("u3", "Lab", "10.0.2.53", "no");
        both.more.insert("usual", "yes".into());
        assert!(says(&mut r, &[both.clone()]).is_empty());
        both.more.extend([("usual", "no".into()), ("decides", "yes".into())]);
        assert!(says(&mut r, &[both.clone()])[0].ends_with("Names used over the other network go there too."));
        assert!(says(&mut r, &[both]).is_empty());
    }

    #[test]
    fn it_is_told_once_when_the_names_of_a_second_network_go_to_an_own_server_too() {
        let (mut r, _) = Record::load(&folder("beside"));
        // Told at home about one network; then a second one is used as well.
        let mut home = dns("u1", "Home", "192.168.1.5", "no");
        assert_eq!(says(&mut r, &[home.clone()]).len(), 1);
        home.more.insert("decides", "yes".into());
        let said = "Two networks are in use, and \u{201c}Home\u{201d} carries the traffic. Names used over the other network are looked up at 192.168.1.5 too. These lookups are not encrypted, so \u{201c}Home\u{201d} can see which sites you look up.";
        assert_eq!(says(&mut r, &[home.clone()]), [said]);
        home.more.insert("decides", "no".into());
        assert!(says(&mut r, &[home.clone()]).is_empty());
        home.more.insert("decides", "yes".into());
        assert!(says(&mut r, &[home]).is_empty(), "once");
        // Where unencrypted DNS was allowed the button said it; the second network is told.
        let mut cafe = dns("u2", "Cafe", "10.0.2.53", "no");
        cafe.more.insert("here", "allowed".into());
        assert!(says(&mut r, &[cafe.clone()]).is_empty());
        cafe.more.insert("decides", "yes".into());
        assert!(says(&mut r, &[cafe.clone()])[0].contains("\u{201c}Cafe\u{201d} carries the traffic"));
        // Not while the usual server is asked beside it: then it needs attention.
        cafe.more.extend([("here_own", "10.0.2.54".into()), ("usual", "yes".into())]);
        assert!(says(&mut r, &[cafe]).is_empty());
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
    fn temporary_addresses_that_were_turned_off_are_told_once() {
        let (mut r, _) = Record::load(&folder("ipv6"));
        let off = |scope: &str, label: &str, more: &[(&'static str, &str)]| Entry { id: "ipv6", scope: scope.into(), label: label.into(), default: "on".into(), in_use: "off".into(), chosen: true, state: Is::Changed, more: more.iter().map(|(k, v)| (*k, v.to_string())).collect() };
        let long = "Sites and networks can recognise this computer by its IPv6 address for longer.";
        assert_eq!(says(&mut r, &[off("u1", "Home", &[("dev", "wlan0")])]), [format!("Temporary IPv6 addresses are off on \u{201c}Home\u{201d} (set for this network). {long}")]);
        assert!(says(&mut r, &[off("u1", "Home", &[("dev", "wlan0")])]).is_empty());
        let file = off("", "", &[("file", "/etc/sysctl.d/50-mine.conf")]);
        assert_eq!(says(&mut r, &[file.clone()]), [format!("Temporary IPv6 addresses are off, as /etc/sysctl.d/50-mine.conf says. {long}")]);
        let card = off("card wlan0", "wlan0", &[("dev", "wlan0"), ("file", "/etc/sysctl.d/50-mine.conf")]);
        assert_eq!(says(&mut r, &[card]), [format!("Temporary IPv6 addresses are off on the network card wlan0, as /etc/sysctl.d/50-mine.conf says. {long}")]);
        assert_eq!((file.map()["origin"].as_str(), off("u1", "Home", &[]).map()["origin"].as_str()), ("computer", "network"));
    }

    #[test]
    fn an_open_port_is_told_once_and_again_after_it_was_closed() {
        let (mut r, _) = Record::load(&folder("port"));
        let port = |scope: &str| Entry { id: "firewall", scope: scope.into(), label: "remote login".into(), default: "closed".into(), in_use: "open".into(), chosen: false, state: Is::Attention, more: [("for", "Remote login".to_string())].into() };
        let mut look = |all: &[Entry], confirmed: bool| { r.close(all, confirmed); says(&mut r, all) };
        assert_eq!(look(&[port("22/tcp")], false), ["The port for remote login is open on networks that are not marked as home. Its switch opens it on home networks only. Nizho leaves it open. Settings, Privacy can close it."]);
        assert!(look(&[port("22/tcp")], false).is_empty());
        // The firewall gave no answer: not known to be closed.
        assert!(look(&[], false).is_empty() && look(&[port("22/tcp")], false).is_empty());
        assert!(look(&[], true).is_empty());
        assert_eq!(look(&[port("22/tcp")], false).len(), 1);
        assert_eq!((look(&[port("ssh")], false).len(), look(&[port("22/tcp")], false).len()), (1, 1));
        // Another port is told by its number, and not once it is kept.
        let mut other = Entry { label: "Port 8080 (TCP)".into(), more: BTreeMap::new(), ..port("8080/tcp away") };
        assert_eq!(look(&[other.clone()], false), ["Port 8080 (TCP) is open, and Nizho Settings did not open it. Nizho leaves it open. Settings, Privacy asks if you want to keep it open."]);
        (other.scope, other.chosen) = ("9000/udp away".into(), true);
        assert!(look(&[other], true).is_empty());
    }

    #[test]
    fn a_port_that_is_open_again_after_a_restart_or_was_saved_since_is_told_again() {
        let (mut r, _) = Record::load(&folder("port-again"));
        let port = |kept: bool, until: &str| Entry { id: "firewall", scope: "8080/tcp away".into(), label: "Port 8080 (TCP)".into(), default: "closed".into(), in_use: "open".into(), chosen: kept, state: Is::Attention, more: [("until", until.to_string())].into() };
        let mut look = |e: Entry| { r.close(&[e.clone()], false); says(&mut r, &[e]).len() };
        // Kept until the restart. An app opens it again while the computer starts, before a check saw it closed.
        assert_eq!((look(port(false, "boot-1")), look(port(true, "boot-1")), look(port(false, "boot-1"))), (1, 0, 0));
        assert_eq!((look(port(false, "boot-2")), look(port(false, "boot-2"))), (1, 0), "told for this start of the computer");
        // Somebody saved it: it no longer closes with the restart, which is news.
        assert_eq!((look(port(false, "saved")), look(port(false, "saved")), look(port(true, "saved"))), (1, 0, 0));
        assert_eq!(look(port(false, "boot-2")), 1, "and when it stops being saved");
        // Saved, and not open before the restart: said as it is, and once more when it has opened.
        let waits = |e: Entry| Entry { in_use: "closed".into(), scope: "9000/udp home".into(), label: "Port 9000 (UDP)".into(), ..e };
        assert_eq!(says(&mut r, &[waits(port(false, "saved"))]), ["Port 9000 (UDP) is set to open after the next restart, and Nizho Settings did not set that. Settings, Privacy asks if you want to keep it."]);
        assert!(says(&mut r, &[waits(port(false, "saved"))]).is_empty());
        assert_eq!(says(&mut r, &[Entry { in_use: "open".into(), ..waits(port(false, "saved")) }]).len(), 1);
        let of_switch = Entry { label: "remote login".into(), scope: "22/tcp".into(), more: [("for", "Remote login".to_string())].into(), ..waits(port(false, "saved")) };
        assert_eq!(says(&mut r, &[of_switch.clone()]), ["The port for remote login is set to open after the next restart on networks that are not marked as home. Its switch opens it on home networks only. Settings, Privacy can close it."]);
        // The port of a switch, open by its number, is told again after a restart too.
        let open = |until: &str| Entry { in_use: "open".into(), more: [("for", "Remote login".to_string()), ("until", until.to_string())].into(), ..of_switch.clone() };
        assert_eq!([open("boot-2"), open("boot-2"), open("boot-3")].map(|e| says(&mut r, &[e]).len()), [1, 0, 1]);
    }

    #[test]
    fn a_port_closed_at_home_while_its_switch_is_on_is_told_once() {
        let (mut r, _) = Record::load(&folder("shut"));
        let shut = |now: &str, saved: &str| Entry { id: "firewall", scope: "ssh home".into(), label: "remote login".into(), default: "open".into(), in_use: now.into(), chosen: true, state: Is::Changed,
            more: [("for", "Remote login".to_string()), ("zones", "home".into()), ("saved", saved.into())].into() };
        let mut look = |all: &[Entry], confirmed: bool| { r.close(all, confirmed); says(&mut r, all) };
        assert_eq!(look(&[shut("closed", "no")], true), ["The port for remote login is closed on home networks, while Remote login is on. Nizho leaves it closed. Settings, Privacy can open it."]);
        // Not again, whatever is saved, also when nizhod starts again.
        for e in [shut("closed", "no"), shut("closed", "yes"), shut("open", "no")] { assert!(look(&[e], true).is_empty()); }
        // Open in between: told again.
        assert!(look(&[], true).is_empty());
        assert_eq!(look(&[shut("closed", "yes")], true), ["The port for remote login is closed on home networks until the next restart, while Remote login is on. Nizho leaves it closed. Settings, Privacy can open it."]);
        assert!(look(&[], true).is_empty());
        assert_eq!(look(&[shut("open", "no")], true), ["The port for remote login is set to close on home networks after the next restart, while Remote login is on. Nizho does not change that. Settings, Privacy can keep it open."]);
    }

    #[test]
    fn a_choice_that_is_missing_after_going_back_a_version_is_asked_about() {
        let file = folder("back");
        let start = |version: &str| { let (mut r, _) = Record::load(&file); r.version = version.into(); r };
        let name = |n: &str| Entry { id: "hostname", scope: String::new(), label: String::new(), default: "nizho".into(), in_use: n.into(), chosen: n != "nizho", state: Is::Changed, more: BTreeMap::new() };
        let look = |r: &mut Record, e: Entry| { let mut all = vec![e]; r.miss(&mut all, true); (all[0].more.get("missing").cloned(), says(r, &all)) };
        let mut r = start("new");
        look(&mut r, name("asha-laptop"));
        // The person takes it back themselves, and chooses again.
        assert_eq!(look(&mut r, name("nizho")), (None, vec![]));
        look(&mut r, name("asha-laptop"));
        // An update brings /etc along: nothing is missing.
        assert_eq!(look(&mut start("newer"), name("asha-laptop")).0, None);
        // Back to an earlier version, where the name was never given. Asked once, and offered until answered.
        let mut r = start("old");
        let question = "The name \u{201c}asha-laptop\u{201d} that this computer had before is not set now. Settings, Privacy asks if you want it again.";
        assert_eq!(look(&mut r, name("nizho")), (Some("asha-laptop".into()), vec![question.into()]));
        assert_eq!(look(&mut start("old"), name("nizho")), (Some("asha-laptop".into()), vec![]));
        // Another name since then is the answer.
        let mut other = start("old");
        assert_eq!(look(&mut other, name("study")).0, None);
        assert_eq!(other.kept.had["hostname "].choice, "study");
        // No, thank you.
        let store = Store::at(&file);
        store.with(|r| { r.version = "older".into(); assert_eq!(look(r, name("nizho")).0.as_deref(), Some("study")); });
        assert_eq!(store.missing("hostname").as_deref(), Some("study"));
        store.forget("hostname", "");
        assert_eq!(store.missing("hostname"), None);
        store.with(|r| assert_eq!(look(r, name("nizho")), (None, vec![])));
    }

    #[test]
    fn a_version_is_what_the_link_points_at() {
        let line = "BOOT_IMAGE=/boot/vmlinuz quiet ostree=/ostree/boot.1/default/ab/0 rw\n";
        assert_eq!(version(line, |at| (at == "/ostree/boot.1/default/ab/0").then(|| "../../../deploy/default/deploy/c0ffee.0".into())), "c0ffee.0");
        assert_eq!(version(line, |_| None), "/ostree/boot.1/default/ab/0");
        assert_eq!(version("quiet rw", |_| None), "");
    }

    #[test]
    fn a_missing_choice_of_a_network_is_asked_about_on_that_network() {
        let file = folder("back-net");
        let start = |version: &str| { let (mut r, _) = Record::load(&file); r.version = version.into(); r };
        let missing = |r: &mut Record, mut all: Vec<Entry>| { r.miss(&mut all, true); all.iter().filter_map(|e| Some(format!("{} {} {}", e.id, e.scope, e.more.get("missing")?))).collect::<Vec<_>>() };
        let net = |uuid: &str, more: &[(&'static str, &str)]| {
            let mut e = dns(uuid, "Home", "", ""); e.chosen = !more.is_empty(); e.more.insert("here", String::new()); e.more.insert("dev", "wlan0".into());
            e.more.extend(more.iter().map(|(k, v)| (*k, v.to_string()))); e
        };
        let v6 = |uuid: &str, on: &str| Entry { id: "ipv6", scope: uuid.into(), label: "Home".into(), default: "on".into(), in_use: if uuid.is_empty() { "on" } else { "off" }.into(), chosen: !uuid.is_empty(), state: Is::Right, more: [("on", on.to_string())].into() };
        let mut r = start("new");
        assert!(missing(&mut r, vec![net("u1", &[("here", "typed"), ("again", "10.0.2.53 fd00::53 plain")]), v6("u1", ""), v6("", "")]).is_empty());
        assert!(missing(&mut r, vec![net("u2", &[("here", "allowed")])]).is_empty());
        let mut r = start("old");
        assert_eq!(missing(&mut r, vec![net("u1", &[]), v6("", "wlan0")]), ["dns u1 typed 10.0.2.53 fd00::53 plain", "ipv6 u1 off"]);
        // No temporary address yet, just after connecting: nothing is known about it.
        assert_eq!(missing(&mut r, vec![net("u1", &[]), v6("", "")]), ["dns u1 typed 10.0.2.53 fd00::53 plain"]);
        assert_eq!(missing(&mut r, vec![net("u2", &[])]), ["dns u2 allowed"]);
        assert!(missing(&mut r, vec![net("u3", &[])]).is_empty());
        // Under the same version turning them on again is the person's own doing.
        let mut r = start("new");
        assert!(missing(&mut r, vec![net("u1", &[]), v6("", "wlan0")]).is_empty());
        assert!(!r.kept.had.contains_key("ipv6 u1") && !r.kept.had.contains_key("dns u1"));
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
