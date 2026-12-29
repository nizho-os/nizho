//! Temporary IPv6 addresses. On for every card, unless the person turned them off: in the settings of
//! one network (ipv6.ip6-privacy), or in a file of their own in /etc/sysctl.d, for the whole computer or
//! for the network cards it names.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::config::Config;
use crate::error::NizhodError;
use crate::record::{Back, Entry, Is};
use crate::state::SharedState;
use super::dns::{DbusProbe, NmProbe};
use super::AsyncEnforcer;

const OWN_FILE: &str = "99-nizhod-ipv6-privacy.conf";
pub(super) const SYSCTL_CONTENT: &str =
    "net.ipv6.conf.all.use_tempaddr=2\nnet.ipv6.conf.default.use_tempaddr=2\n";

pub struct Ipv6Enforcer {
    /// The kernel's values, a folder for each card.
    kernel: PathBuf,
    /// The network cards; one of the computer's own has a "device" in its folder, a VPN's has not.
    net: PathBuf,
    /// The addresses in use.
    addresses: PathBuf,
    sysctl_d: PathBuf,
    sysctl: String,
    nmcli: String,
    probe: Arc<dyn NmProbe>,
    /// The cards an earlier check of this run saw as Nizho sets them, "all" and "default" too, with the state
    /// of NetworkManager's running connection then (`NmProbe::applied_versions`; 0 for those two).
    seen: Mutex<BTreeMap<String, u64>>,
    /// Of those, the ones that are not so any more although NetworkManager did nothing.
    by_hand: Mutex<Vec<String>>,
    back: Back,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// A network whose own settings say something else than Nizho.
struct Choice { uuid: String, name: String, off: bool }

fn how(off: bool) -> &'static str { if off { "off" } else { "not preferred" } }

impl Ipv6Enforcer {
    pub fn new(_cfg: &Config) -> Self {
        Self { kernel: "/proc/sys/net/ipv6/conf".into(), net: "/sys/class/net".into(), addresses: "/proc/net/if_inet6".into(), sysctl_d: "/etc/sysctl.d".into(), sysctl: "sysctl".into(), nmcli: "nmcli".into(),
            probe: Arc::new(DbusProbe), seen: Mutex::default(), by_hand: Mutex::default(), back: Back::new() }
    }

    /// The cards that use IPv6 and what the kernel is set to for each, with "all" and "default".
    /// None when one of them cannot be read.
    fn cards(&self) -> Option<BTreeMap<String, String>> {
        let read = |path: PathBuf| std::fs::read_to_string(path).ok().map(|t| t.trim().to_string());
        let mut out = BTreeMap::new();
        for entry in std::fs::read_dir(&self.kernel).ok()? {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            if name == "lo" { continue; }
            match read(entry.path().join("disable_ipv6"))?.as_str() {
                "1" => continue,
                "0" => out.insert(name, read(entry.path().join("use_tempaddr"))?),
                _ => return None,
            };
        }
        Some(out)
    }

    /// Notes which cards are as Nizho sets them, and which of `wrong` somebody changed: right at the last check,
    /// and NetworkManager's running connection is still the same one, unchanged. Not after connecting or
    /// waking up, and not for a card without a network of NetworkManager's: there it cannot be told.
    async fn note_by_hand(&self, cards: &BTreeMap<String, String>, wrong: &[String]) {
        let real: Vec<&str> = cards.keys().map(String::as_str).filter(|c| self.net.join(c).join("device").exists()).collect();
        let mut now = self.probe.applied_versions(&real).await;
        now.extend(["all", "default"].map(|c| (c.to_string(), 0)));
        let mut seen = lock(&self.seen);
        *lock(&self.by_hand) = wrong.iter().filter(|c| seen.contains_key(*c) && seen.get(*c) == now.get(*c)).cloned().collect();
        seen.retain(|c, _| wrong.contains(c));
        // Read again: NetworkManager may have begun to connect since the check read them.
        seen.extend(now.into_iter().filter(|(c, _)| !wrong.contains(c) && self.is_set(c)));
    }

    fn is_set(&self, card: &str) -> bool { std::fs::read_to_string(self.kernel.join(card).join("use_tempaddr")).is_ok_and(|v| v.trim() == "2") }

    /// Tells which values were set back, once they are.
    fn tell_by_hand(&self) {
        let cards: Vec<String> = std::mem::take(&mut *lock(&self.by_hand)).into_iter().filter(|c| self.is_set(c)).collect();
        if cards.is_empty() { return; }
        let on = |cards: &[String]| {
            let named: Vec<String> = cards.iter().filter(|c| !whole(c)).map(|c| super::dns::shown(c)).collect();
            if named.is_empty() { String::new() } else { format!(" on the network card{} {}", if named.len() > 1 { "s" } else { "" }, named.join(" and ")) }
        };
        // "all" and "default" are the computer's one setting.
        let keys: std::collections::BTreeSet<String> = cards.iter().map(|c| format!("ipv6 {}", if whole(c) { "all" } else { c })).collect();
        let keys: Vec<String> = keys.into_iter().collect();
        self.back.say("ipv6", &keys, &format!("The setting for temporary IPv6 addresses{} was changed, so Nizho set it back", on(&cards)), |new| {
            let new: Vec<String> = new.iter().filter_map(|k| Some(k.strip_prefix("ipv6 ")?.to_string())).collect();
            (format!("The setting for temporary IPv6 addresses{} was changed outside Settings. Nizho set it back. To turn them off for a network so that it stays, use that network's settings: Wi-Fi in Settings, More network settings.", on(&new)), "Wi-Fi")
        });
    }

    /// Whether a card has a temporary address. None without an address that reaches beyond its own network.
    fn temporary(&self, card: &str) -> Option<bool> {
        let table = std::fs::read_to_string(&self.addresses).unwrap_or_default();
        // address, card number, prefix, scope (20 is the network itself), flags (01 is temporary), card
        let flags: Vec<u32> = table.lines().map(|l| l.split_whitespace().collect::<Vec<_>>())
            .filter(|f| f.len() == 6 && f[5] == card && f[3] != "20")
            .filter_map(|f| u32::from_str_radix(f[4], 16).ok()).collect();
        (!flags.is_empty()).then(|| flags.iter().any(|f| f & 1 != 0))
    }

    /// What the network on this card says about it in its saved settings. None when it says nothing,
    /// or NetworkManager has no network there or cannot be asked.
    async fn choice(&self, card: &str) -> Option<Choice> {
        if matches!(card, "all" | "default") { return None; }
        let uuid = super::dns::connection_uuid(&self.nmcli, card).await.filter(|u| !u.is_empty())?;
        let answer = crate::command::run(&self.nmcli, &["-g", "ipv6.ip6-privacy,connection.id", "connection", "show", "uuid", &uuid]).await.ok()?;
        let text = String::from_utf8_lossy(&answer.stdout);
        // The name is last, as in dns.rs: one with a line break cannot be read as the value.
        let (value, name) = text.split_once('\n')?;
        let off = match value.trim() { "0" => true, "1" => false, _ => return None };
        Some(Choice { uuid, name: super::dns::shown(&super::dns::unescaped(name.lines().next().unwrap_or(""))), off })
    }

    /// The lines of the administrator's own files that turn them off: the file, and the card it names.
    fn other_lines(&self) -> Vec<(PathBuf, String)> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.sysctl_d).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "conf") && p.file_name().is_some_and(|n| n != OWN_FILE)).collect();
        files.sort();
        files.into_iter().flat_map(|p| {
            let cards: Vec<String> = std::fs::read_to_string(&p).unwrap_or_default().lines().filter_map(turns_off).collect();
            cards.into_iter().map(move |c| (p.clone(), c))
        }).collect()
    }

    /// The file that turns them off for the computer.
    fn other_file(&self) -> Option<PathBuf> {
        self.other_lines().into_iter().find(|(_, card)| whole(card)).map(|l| l.0)
    }

    /// The file that turns them off for this card alone, or for cards with a name like it.
    fn card_file(&self, card: &str) -> Option<PathBuf> {
        let named = |line: &str| match line.split_once('*') {
            Some((from, to)) => card.len() >= from.len() + to.len() && card.starts_with(from) && card.ends_with(to),
            None => line == card,
        };
        self.other_lines().into_iter().find(|(_, line)| !whole(line) && named(line)).map(|l| l.0)
    }

    /// Nizho's own file would win over the administrator's when the computer starts.
    fn step_back(&self) {
        match std::fs::remove_file(self.sysctl_d.join(OWN_FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => tracing::warn!("could not remove {OWN_FILE}: {e}"),
            _ => (),
        }
    }
}

/// Whether a line for this name counts for the whole computer.
fn whole(card: &str) -> bool { matches!(card, "all" | "default" | "*") }

/// The card in "net.ipv6.conf.all.use_tempaddr = 0", or 1; also written with "/".
fn turns_off(line: &str) -> Option<String> {
    let line = line.trim();
    if line.starts_with(['#', ';']) { return None; }
    let (key, value) = line.trim_start_matches('-').split_once('=')?;
    let key = key.trim().replace('/', ".");
    let card = key.strip_prefix("net.ipv6.conf.")?.strip_suffix(".use_tempaddr")?;
    (value.trim() != "2").then(|| card.to_string())
}

#[async_trait::async_trait]
impl AsyncEnforcer for Ipv6Enforcer {
    fn name(&self) -> &'static str { "ipv6" }

    async fn enforce(&self) -> Result<(), NizhodError> {
        if self.other_file().is_some() {
            self.step_back();
            return Ok(());
        }
        std::fs::create_dir_all(&self.sysctl_d)?;
        let file = self.sysctl_d.join(OWN_FILE);
        super::write_whole(&file, SYSCTL_CONTENT)?;
        crate::command::run(&self.sysctl, &["-p", &file.to_string_lossy()]).await?;
        // all/default alone do not update every existing interface.
        for entry in std::fs::read_dir(&self.kernel)? {
            let entry = entry?;
            let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
            if name == "lo" || !path.join("disable_ipv6").is_file()
                || std::fs::read_to_string(path.join("disable_ipv6"))?.trim() != "0"
                || std::fs::read_to_string(path.join("use_tempaddr"))?.trim() == "2" { continue; }
            if self.card_file(&name).is_none() && self.choice(&name).await.is_none() { std::fs::write(path.join("use_tempaddr"), "2")?; }
        }
        self.tell_by_hand();
        Ok(())
    }

    async fn update_state(&self, state: &SharedState) {
        let entry = |scope: String, label: String, in_use: &str, more: BTreeMap<&'static str, String>| Entry {
            id: "ipv6", scope, label, default: "on".into(), in_use: in_use.into(), chosen: !matches!(in_use, "on" | "none"),
            state: if matches!(in_use, "on" | "none") { Is::Right } else { Is::Changed }, more,
        };
        let (cards, other) = (self.cards(), self.other_file());
        if other.is_some() { self.step_back(); }
        let (mut found, mut wrong, mut wrong_cards) = (Vec::new(), Vec::new(), Vec::new());
        for (card, value) in cards.iter().flatten() {
            // NetworkManager is asked only about a card that is not as Nizho sets it.
            if value == "2" && self.temporary(card) != Some(false) { continue; }
            // A file is read again only when the computer or the card starts: until then the value in use counts.
            if let Some(file) = self.card_file(card).filter(|_| value != "2") {
                found.push(entry(format!("card {card}"), card.clone(), how(value == "0"), [("dev", card.clone()), ("file", super::dns::shown(&file.to_string_lossy()))].into()));
                continue;
            }
            match self.choice(card).await {
                Some(c) => {
                    // The person's own setting: when they turn it on again, a change by hand is news.
                    self.back.forget(|v| v.strip_prefix("ipv6 ") == Some(card));
                    found.push(entry(c.uuid, c.name, how(c.off), [("dev", card.clone())].into()));
                }
                None if value != "2" => { wrong.push(value == "0"); wrong_cards.push(card.clone()); }
                // Set up, but the network hands out its addresses itself, or somebody typed one in.
                None if self.net.join(card).join("device").exists() => found.push(entry(card.clone(), String::new(), "none", [("dev", card.clone())].into())),
                None => (),
            }
        }
        if let Some(file) = other.filter(|_| !wrong.is_empty()) {
            found.push(entry(String::new(), String::new(), how(wrong.contains(&true)), [("file", super::dns::shown(&file.to_string_lossy()))].into()));
            wrong.clear();
        }
        self.note_by_hand(&cards.clone().unwrap_or_default(), &wrong_cards).await;
        let right = cards.as_ref().is_some_and(|c| !c.is_empty()) && wrong.is_empty();
        if right && !found.iter().any(|e| e.scope.is_empty()) {
            let on: Vec<&str> = cards.iter().flatten().filter(|c| self.temporary(c.0) == Some(true)).map(|c| c.0.as_str()).collect();
            found.push(entry(String::new(), String::new(), "on", [("on", on.join(" "))].into()));
        }
        let mut st = state.write().await;
        st.ipv6_privacy = right;
        st.settings.retain(|e| e.id != "ipv6");
        if right { st.settings.append(&mut found); }
    }

    // check_covers_repair stays false: the check reads the values in use, not the file for the next start.

    /// enforce() sets everything the check reads: if that is wrong again, somebody else changed it.
    fn finding(&self) -> Option<String> { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A computer with one card and stand-ins for nmcli and sysctl.
    struct Computer { dir: PathBuf, state: SharedState, version: Arc<Mutex<Option<u64>>>, told: Arc<Mutex<Vec<(String, Option<String>)>>> }

    /// NetworkManager's number for the running connection on every card.
    struct Version(Arc<Mutex<Option<u64>>>);
    #[async_trait::async_trait]
    impl NmProbe for Version {
        async fn applied_dns_over_tls(&self, _: &str) -> Option<i32> { None }
        async fn device_connectivity(&self, _: &str) -> Option<(u32, u32)> { None }
        async fn connectivity(&self) -> Option<super::super::dns::NmReading> { None }
        async fn check_uri(&self) -> Option<String> { None }
        async fn applied_versions(&self, ifaces: &[&str]) -> BTreeMap<String, u64> { lock(&self.0).map(|v| ifaces.iter().map(|i| (i.to_string(), v)).collect()).unwrap_or_default() }
    }

    impl Computer {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("nizhod-ipv6-test-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("sysctl.d")).unwrap();
            let c = Self { dir, state: Arc::new(tokio::sync::RwLock::new(Default::default())), version: Arc::new(Mutex::new(Some(7))), told: Arc::default() };
            for card in ["all", "default", "eth0"] { c.card(card, "2", "0"); }
            c.addresses(true);
            c.network("-1");
            c.tool("sysctl", "exit 0");
            c
        }
        fn tool(&self, name: &str, body: &str) {
            crate::command::write_program(&self.dir.join(name), &format!("#!/bin/sh\necho \"$*\" >> '{}/{name}-calls'\n{body}\n", self.dir.display()));
        }
        /// The network on eth0, with its ip6-privacy.
        fn network(&self, privacy: &str) {
            self.tool("nmcli", &format!("case \"$2 $5\" in 'GENERAL.CON-UUID eth0') echo u1 ;; 'ipv6.ip6-privacy,connection.id uuid') printf '%s\\n' '{privacy}' 'Home\\: 5G' ;; *) echo ;; esac"));
        }
        fn card(&self, name: &str, tempaddr: &str, disabled: &str) {
            let path = self.dir.join("conf").join(name);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("disable_ipv6"), disabled).unwrap();
            std::fs::write(path.join("use_tempaddr"), tempaddr).unwrap();
        }
        fn value(&self, name: &str) -> String { std::fs::read_to_string(self.dir.join("conf").join(name).join("use_tempaddr")).unwrap() }
        fn addresses(&self, temporary: bool) {
            std::fs::write(self.dir.join("if_inet6"), format!(
                "fe800000000000000000000000000001 02 40 20 80     eth0\n20010db8000000000000000000000001 02 40 00 00     eth0\n{}",
                if temporary { "20010db800000000000000000000beef 02 40 00 01     eth0\n" } else { "" })).unwrap();
        }
        fn nizhod(&self) -> Ipv6Enforcer {
            let at = |n: &str| self.dir.join(n);
            Ipv6Enforcer { probe: Arc::new(Version(self.version.clone())), seen: Mutex::default(), by_hand: Mutex::default(),
                back: Back { record: crate::record::Store::at(&at("record.toml")), boot: "boot-1".into(), log: { let told = self.told.clone(); Arc::new(move |cat, ev, msg, say| lock(&told).push((format!("{cat}/{ev}: {msg}"), say.map(|(say, page)| format!("{say} [{page}]"))))) } },
                kernel: at("conf"), net: at("net"), addresses: at("if_inet6"), sysctl_d: at("sysctl.d"), sysctl: at("sysctl").display().to_string(), nmcli: at("nmcli").display().to_string() }
        }
        fn own_file(&self) -> bool { self.dir.join("sysctl.d").join(OWN_FILE).exists() }
        fn asked(&self) -> bool { self.dir.join("nmcli-calls").exists() }
        /// Whether it is in place, and each entry as "in_use scope label".
        async fn look(&self) -> (bool, Vec<String>) {
            self.nizhod().update_state(&self.state).await;
            let st = self.state.read().await;
            (st.ipv6_privacy, st.settings.iter().map(|e| format!("{} {} {}", e.in_use, e.scope, e.label).trim().to_string()).collect())
        }
    }

    #[tokio::test]
    async fn checks_every_card_not_only_the_default() {
        let c = Computer::new("cards");
        assert_eq!(c.look().await, (true, vec!["on".into()]));
        assert!(!c.asked(), "NetworkManager is not asked while all is as Nizho sets it");
        for wrong in ["0", "22"] {
            c.card("eth0", wrong, "0");
            assert_eq!(c.look().await, (false, vec![]));
            c.nizhod().enforce().await.unwrap();
            assert_eq!(c.value("eth0"), "2");
        }
        assert!(c.own_file());
        c.card("eth0", "0", "1");
        assert!(c.look().await.0, "a card without IPv6 does not count");
        std::fs::remove_dir_all(c.dir.join("conf")).unwrap();
        assert!(!c.look().await.0);
    }

    #[tokio::test]
    async fn turned_off_in_a_networks_settings_stays_off_there() {
        let c = Computer::new("network");
        c.card("wlan1", "0", "0");
        c.card("eth0", "0", "0");
        c.addresses(false);
        c.network("0");
        // The other card is put right, this one is not touched.
        assert!(!c.look().await.0);
        c.nizhod().enforce().await.unwrap();
        assert_eq!((c.value("eth0"), c.value("wlan1")), ("0".into(), "2".into()));
        assert_eq!(c.look().await, (true, vec!["off u1 Home: 5G".into(), "on".into()]));
        let st = c.state.read().await;
        assert_eq!((st.settings[0].chosen, st.settings[0].state, st.settings[0].more["dev"].as_str()), (true, Is::Changed, "eth0"));
        // Nothing published says which network it is.
        assert!(!format!("{:?}", st.settings[0].map()).contains("Home"));
        drop(st);
        // The kernel's value can be 2 all the same: then the missing address shows it.
        c.card("eth0", "2", "0");
        assert_eq!(c.look().await.1[0], "off u1 Home: 5G");
        c.network("1");
        c.card("eth0", "1", "0");
        assert_eq!(c.look().await, (true, vec!["not preferred u1 Home: 5G".into(), "on".into()]));
        // The network gives no temporary address and its settings say nothing: not the person's doing.
        c.network("-1");
        c.card("eth0", "2", "0");
        assert_eq!(c.look().await, (true, vec!["on".into()]), "not a card of this computer, such as a VPN's");
        std::fs::create_dir_all(c.dir.join("net/eth0/device")).unwrap();
        assert_eq!(c.look().await, (true, vec!["none eth0".into(), "on".into()]));
        let first = { let st = c.state.read().await; (st.settings[0].chosen, st.settings[0].state, st.settings[0].map()["dev"].clone()) };
        assert_eq!(first, (false, Is::Right, "eth0".into()), "nobody's choice: nothing to tell");
        // An address of the network itself only, or a temporary one again: nothing is missing.
        std::fs::write(c.dir.join("if_inet6"), "fe800000000000000000000000000001 02 40 20 80     eth0\n").unwrap();
        assert_eq!(c.look().await.1, ["on"]);
        c.addresses(true);
        assert_eq!(c.look().await.1, ["on"]);
    }

    #[tokio::test]
    async fn an_administrators_own_file_wins() {
        let c = Computer::new("file");
        c.nizhod().enforce().await.unwrap();
        let mine = c.dir.join("sysctl.d/50-mine.conf");
        for (line, wins) in [("#net.ipv6.conf.all.use_tempaddr=0", false), ("net.ipv6.conf.all.use_tempaddr = 2", false), ("net.ipv4.ip_forward=0", false),
                             ("net.ipv6.conf.all.use_tempaddr = 0", true), ("-net/ipv6/conf/default/use_tempaddr=0", true)] {
            std::fs::write(&mine, format!("{line}\n")).unwrap();
            c.nizhod().enforce().await.unwrap();
            assert_eq!(c.own_file(), !wins, "{line}");
        }
        // Not in use yet: the kernel still has Nizho's value.
        assert_eq!(c.look().await, (true, vec!["on".into()]));
        for card in ["all", "default", "eth0"] { c.card(card, "0", "0"); }
        assert_eq!(c.look().await, (true, vec!["off".into()]));
        c.nizhod().enforce().await.unwrap();
        assert_eq!(c.value("eth0"), "0");
        // Gone again: Nizho's value comes back.
        std::fs::remove_file(&mine).unwrap();
        assert!(!c.look().await.0);
        c.nizhod().enforce().await.unwrap();
        assert!(c.own_file() && c.look().await.0);
    }

    #[tokio::test]
    async fn a_file_that_names_one_card_is_for_that_card_alone() {
        for (line, cards) in [("net.ipv6.conf.wlan1.use_tempaddr=0", ["wlan1"]), ("net.ipv6.conf.wlan*.use_tempaddr = 0", ["wlan1"]), ("net/ipv6/conf/eth0.5/use_tempaddr=0", ["eth0.5"])] {
            let c = Computer::new("one-card");
            std::fs::write(c.dir.join("sysctl.d/50-mine.conf"), format!("{line}\n")).unwrap();
            for card in cards.iter().chain(&["eth0"]) { c.card(card, "0", "0"); }
            assert!(!c.look().await.0, "{line}: the other card is not in place");
            c.nizhod().enforce().await.unwrap();
            assert!(c.own_file(), "{line}: Nizho's own value for all others stays");
            assert_eq!((c.value("eth0"), c.value(cards[0])), ("2".into(), "0".into()), "{line}");
            let on = format!("off card {0} {0}", cards[0]);
            assert_eq!(c.look().await, (true, vec![on, "on".into()]), "{line}");
            assert_eq!(c.state.read().await.settings[0].more["file"], c.dir.join("sysctl.d/50-mine.conf").display().to_string());
        }
    }

    /// What nizhod does every minute: a check, and setting back when something is not in place.
    async fn minute(c: &Computer, e: &Ipv6Enforcer) -> Vec<(String, Option<String>)> {
        e.update_state(&c.state).await;
        if !c.state.read().await.ipv6_privacy {
            e.enforce().await.unwrap();
            e.update_state(&c.state).await;
            assert!(c.state.read().await.ipv6_privacy, "set back within the minute, as before");
        }
        std::mem::take(&mut *lock(&c.told))
    }

    const CARD_LINE: &str = "ipv6/put-back: The setting for temporary IPv6 addresses on the network card eth0 was changed, so Nizho set it back";
    const CARD_SAY: &str = "The setting for temporary IPv6 addresses on the network card eth0 was changed outside Settings. Nizho set it back. To turn them off for a network so that it stays, use that network's settings: Wi-Fi in Settings, More network settings. [Wi-Fi]";

    #[tokio::test]
    async fn a_value_changed_by_hand_is_set_back_and_told_once() {
        let c = Computer::new("hand");
        std::fs::create_dir_all(c.dir.join("net/eth0/device")).unwrap();
        let e = c.nizhod();
        assert_eq!(minute(&c, &e).await, []);
        // sysctl -w net.ipv6.conf.eth0.use_tempaddr=0
        c.card("eth0", "0", "0");
        assert_eq!(minute(&c, &e).await, [(CARD_LINE.into(), Some(CARD_SAY.into()))]);
        assert_eq!((c.value("eth0"), minute(&c, &e).await), ("2".into(), vec![]));
        // Again and again: only in the list, also with a nizhod that was started again.
        for value in ["1", "0", "0"] {
            c.card("eth0", value, "0");
            assert_eq!(minute(&c, &e).await, [(CARD_LINE.into(), None)]);
        }
        let e = c.nizhod();
        minute(&c, &e).await;
        c.card("eth0", "0", "0");
        assert_eq!(minute(&c, &e).await, [(CARD_LINE.into(), None)]);
        // Another value has a message of its own. Both of the computer's are one.
        c.card("all", "0", "0");
        let told = minute(&c, &e).await;
        assert_eq!((told.len(), told[0].0.as_str()), (1, "ipv6/put-back: The setting for temporary IPv6 addresses was changed, so Nizho set it back"));
        assert!(told[0].1.as_ref().unwrap().starts_with("The setting for temporary IPv6 addresses was changed outside Settings. Nizho set it back. To turn"));
        c.card("default", "0", "0");
        assert_eq!(minute(&c, &e).await[0].1, None);
        // The person turned it off for the network and on again: news again.
        c.network("0");
        c.card("eth0", "0", "0");
        assert_eq!(minute(&c, &e).await, [], "a choice in the network's settings");
        c.network("-1");
        *lock(&c.version) = Some(8);
        c.card("eth0", "2", "0");
        minute(&c, &e).await;
        c.card("eth0", "0", "0");
        assert_eq!(minute(&c, &e).await, [(CARD_LINE.into(), Some(CARD_SAY.into()))]);
        // And after the computer started again.
        let mut e = c.nizhod();
        e.back.boot = "boot-2".into();
        minute(&c, &e).await;
        c.card("eth0", "0", "0");
        assert_eq!(minute(&c, &e).await, [(CARD_LINE.into(), Some(CARD_SAY.into()))]);
    }

    #[tokio::test]
    async fn what_is_no_change_by_hand_is_not_told() {
        let c = Computer::new("not-hand");
        std::fs::create_dir_all(c.dir.join("net/eth0/device")).unwrap();
        // The computer starts, or nizhod does after an update: the first check finds the kernel's own values.
        for card in ["all", "default", "eth0"] { c.card(card, "0", "0"); }
        let e = c.nizhod();
        assert_eq!(minute(&c, &e).await, []);
        assert_eq!((c.value("all"), c.value("eth0")), ("2".into(), "2".into()), "set all the same");
        // Another network: NetworkManager sets the card as it connects.
        for version in 8..11 {
            *lock(&c.version) = Some(version);
            c.card("eth0", "0", "0");
            assert_eq!(minute(&c, &e).await, []);
        }
        // Asleep, no network yet, and connected again.
        *lock(&c.version) = None;
        c.card("eth0", "0", "0");
        assert_eq!(minute(&c, &e).await, []);
        c.card("eth0", "0", "0");
        assert_eq!(minute(&c, &e).await, [], "without a network it cannot be told");
        *lock(&c.version) = Some(11);
        c.card("eth0", "0", "0");
        assert_eq!(minute(&c, &e).await, []);
        // A card that is new.
        std::fs::create_dir_all(c.dir.join("net/wlan1/device")).unwrap();
        c.card("wlan1", "0", "0");
        assert_eq!(minute(&c, &e).await, []);
        // A VPN's own card.
        c.card("wg9", "2", "0");
        minute(&c, &e).await;
        c.card("wg9", "0", "0");
        assert_eq!(minute(&c, &e).await, []);
        // A file of an administrator: Nizho steps back.
        std::fs::write(c.dir.join("sysctl.d/50-mine.conf"), "net.ipv6.conf.all.use_tempaddr=0\n").unwrap();
        c.card("all", "0", "0");
        assert_eq!(minute(&c, &e).await, []);
        assert_eq!(c.value("all"), "0");
    }
}
