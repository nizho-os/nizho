//! Asks firewalld itself, over D-Bus, what the firewall check used to start `firewall-cmd` for.
//! Each `firewall-cmd` is a Python program: a full check started twelve of them, nine at the same
//! time (measured on a laptop: about 300 MB at the peak and several seconds of processor time).
//! `firewall-cmd` asks firewalld the same questions over the same bus, so nothing else is asked
//! and nobody else answers. The answer is put into `firewall-cmd`'s own words (firewalld 2.4 and
//! 2.5, src/firewall/command.py and src/firewall-cmd.in), so the checks in enforcers/firewall.rs
//! read it as before.
//!
//! Only questions are asked here. Every change still goes through `firewall-cmd`, and so does any
//! question that is not listed in `question`, or whose answer does not have the expected shape:
//! then nothing is guessed, and `firewall-cmd` is started as before.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Duration;

use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::Connection;

use crate::firewalld_watch::Connector;

const NAME: &str = "org.fedoraproject.FirewallD1";
const PATH: &str = "/org/fedoraproject/FirewallD1";
const CONFIG_PATH: &str = "/org/fedoraproject/FirewallD1/config";
const MAIN: &str = "org.fedoraproject.FirewallD1";
const ZONE: &str = "org.fedoraproject.FirewallD1.zone";
const POLICY: &str = "org.fedoraproject.FirewallD1.policy";
const DIRECT: &str = "org.fedoraproject.FirewallD1.direct";
const CONFIG: &str = "org.fedoraproject.FirewallD1.config";
const CONFIG_ZONE: &str = "org.fedoraproject.FirewallD1.config.zone";

/// As long as `firewall-cmd` gets (command::run_patient).
pub const LIMIT: Duration = Duration::from_secs(12);

/// What became of a question.
#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    /// firewalld's answer, as `firewall-cmd` prints it.
    Answer(String),
    /// firewalld did not answer in time. `firewall-cmd` would wait for the same firewalld.
    Late,
    /// Not asked this way, or the answer could not be read: `firewall-cmd` has to be started.
    Not,
}

/// One of the questions the firewall check asks.
#[derive(Debug, PartialEq, Eq)]
enum Question<'a> {
    ActiveZones,
    DefaultZone,
    /// `--zone=Z --list-all`, the rules in use.
    All(&'a str),
    /// `[--permanent] --zone=Z --list-services`, `--list-ports`, `--list-rich-rules`.
    Services(&'a str, bool),
    Ports(&'a str, bool),
    RichRules(&'a str, bool),
    DirectRules,
    Passthroughs,
    Policies,
    Service(&'a str),
}

/// The question behind `firewall-cmd`'s arguments, when it is one that can be asked here.
/// The saved `--list-all` is not: `firewall-cmd` adds what NetworkManager says to it.
fn question<'a>(args: &[&'a str]) -> Option<Question<'a>> {
    let (permanent, rest) = match args { ["--permanent", rest @ ..] => (true, rest), rest => (false, rest) };
    Some(match rest {
        ["--get-active-zones"] if !permanent => Question::ActiveZones,
        ["--get-default-zone"] if !permanent => Question::DefaultZone,
        ["--direct", "--get-all-rules"] if !permanent => Question::DirectRules,
        ["--direct", "--get-all-passthroughs"] if !permanent => Question::Passthroughs,
        ["--list-all-policies"] if !permanent => Question::Policies,
        [one] if !permanent => Question::Service(one.strip_prefix("--info-service=").filter(|s| !s.is_empty())?),
        [zone, what] => {
            let zone = zone.strip_prefix("--zone=").filter(|z| !z.is_empty())?;
            match *what {
                "--list-all" if !permanent => Question::All(zone),
                "--list-services" => Question::Services(zone, permanent),
                "--list-ports" => Question::Ports(zone, permanent),
                "--list-rich-rules" => Question::RichRules(zone, permanent),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// A set of settings as firewalld sends it: names and values of any kind. A list that is empty is left out.
type Settings = HashMap<String, OwnedValue>;
/// Zone or policy, then "interfaces" and "sources" (or the zones of a policy).
type Active = BTreeMap<String, BTreeMap<String, Vec<String>>>;

/// Why an answer could not be put into words.
type Unread = String;

fn inner<'a>(v: &'a Value<'a>) -> &'a Value<'a> {
    let mut v = v;
    while let Value::Value(boxed) = v { v = boxed; }
    v
}

/// Every name firewalld 2.4 and 2.5 can send for a zone, a policy and a service (IMPORT_EXPORT_STRUCTURE in
/// src/firewall/core/io). A list that is empty is not sent, so a list under a new name would look empty.
const ZONE_NAMES: &[&str] = &["version", "short", "description", "target", "services", "ports", "icmp_blocks", "masquerade", "forward_ports",
    "interfaces", "sources", "rules_str", "protocols", "source_ports", "icmp_block_inversion", "forward", "ingress_priority", "egress_priority"];
const POLICY_NAMES: &[&str] = &["version", "short", "description", "target", "services", "ports", "icmp_blocks", "masquerade", "forward_ports",
    "rich_rules", "protocols", "source_ports", "priority", "ingress_zones", "egress_zones", "disable"];
const SERVICE_NAMES: &[&str] = &["version", "short", "description", "ports", "modules", "destination", "protocols", "source_ports", "includes", "helpers"];

/// A name that is not on the list: this answer means something nizhod does not know.
fn known(s: &Settings, names: &[&str]) -> Result<(), Unread> {
    match s.keys().filter(|k| !names.contains(&k.as_str())).min() {
        None => Ok(()),
        Some(new) => Err(format!("{new}: a name that is not known")),
    }
}

/// What is always sent, also when it is no or 0.
fn sent<'a>(s: &'a Settings, name: &str) -> Result<&'a Value<'a>, Unread> { s.get(name).map(|v| inner(v)).ok_or_else(|| format!("{name} is missing")) }

fn word(v: &Value<'_>) -> Result<String, Unread> {
    match inner(v) { Value::Str(s) => Ok(s.to_string()), other => Err(format!("a word was expected, not {}", other.value_signature())) }
}

/// A list of words. A missing name is an empty list.
fn words(s: &Settings, name: &str) -> Result<Vec<String>, Unread> {
    match s.get(name).map(|v| inner(v)) {
        None => Ok(Vec::new()),
        Some(Value::Array(list)) => list.iter().map(word).collect(),
        Some(other) => Err(format!("{name}: a list was expected, not {}", other.value_signature())),
    }
}

/// A list of rows of words, such as ports ("22", "tcp"). firewalld sends a row as a structure or as a list.
fn rows(s: &Settings, name: &str, width: usize) -> Result<Vec<Vec<String>>, Unread> {
    let list = match s.get(name).map(|v| inner(v)) {
        None => return Ok(Vec::new()),
        Some(Value::Array(list)) => list,
        Some(other) => return Err(format!("{name}: a list was expected, not {}", other.value_signature())),
    };
    list.iter().map(|row| {
        let row: Vec<String> = match inner(row) {
            Value::Structure(fields) => fields.fields().iter().map(word).collect::<Result<_, _>>()?,
            Value::Array(fields) => fields.iter().map(word).collect::<Result<_, _>>()?,
            other => return Err(format!("{name}: a row was expected, not {}", other.value_signature())),
        };
        if row.len() == width { Ok(row) } else { Err(format!("{name}: a row of {} where {width} were expected", row.len())) }
    }).collect()
}

fn yes(s: &Settings, name: &str) -> Result<&'static str, Unread> {
    match sent(s, name)? {
        Value::Bool(false) => Ok("no"),
        Value::Bool(true) => Ok("yes"),
        other => Err(format!("{name}: yes or no was expected, not {}", other.value_signature())),
    }
}

fn number(s: &Settings, name: &str) -> Result<i64, Unread> {
    match sent(s, name)? {
        Value::I32(n) => Ok(i64::from(*n)),
        Value::I64(n) => Ok(*n),
        Value::I16(n) => Ok(i64::from(*n)),
        Value::U32(n) => Ok(i64::from(*n)),
        other => Err(format!("{name}: a number was expected, not {}", other.value_signature())),
    }
}

fn text(s: &Settings, name: &str) -> Result<String, Unread> { word(sent(s, name)?).map_err(|e| format!("{name}: {e}")) }

/// "ipv4" -> address, in the order of the names.
fn pairs(s: &Settings, name: &str) -> Result<BTreeMap<String, String>, Unread> {
    match s.get(name).map(|v| inner(v)) {
        None => Ok(BTreeMap::new()),
        Some(Value::Dict(d)) => d.iter().map(|(k, v)| Ok((word(k)?, word(v)?))).collect(),
        Some(other) => Err(format!("{name}: names with values were expected, not {}", other.value_signature())),
    }
}

fn sorted(mut list: Vec<String>) -> Vec<String> { list.sort(); list }

fn ports(rows: &[Vec<String>]) -> String {
    rows.iter().map(|p| format!("{}/{}", p[0], p[1])).collect::<Vec<_>>().join(" ")
}

/// firewall-cmd sorts rich rules by the number after "priority=", and leaves the rest in firewalld's order.
fn by_priority(mut rules: Vec<String>) -> Result<Vec<String>, Unread> {
    let priority = |rule: &str| -> Result<i64, Unread> {
        let Some(at) = rule.find("priority=") else { return Ok(0) };
        let rest = &rule[at + "priority=".len()..];
        let end = rest.find(' ').ok_or("a rich rule ends in its priority")?;
        rest[..end].replace('"', "").parse().map_err(|_| "a rich rule has a priority that is no number".to_string())
    };
    let mut keyed = Vec::with_capacity(rules.len());
    for rule in rules.drain(..) { keyed.push((priority(&rule)?, rule)); }
    keyed.sort_by_key(|(p, _)| *p);
    Ok(keyed.into_iter().map(|(_, rule)| rule).collect())
}

/// The lines every zone and policy ends with, from "services" on (print_zone_policy_info).
fn shared_lines(out: &mut String, s: &Settings, rules: &str, forward: Option<&'static str>) -> Result<(), Unread> {
    let line = |out: &mut String, name: &str, value: &str| { out.push_str("  "); out.push_str(name); out.push_str(": "); out.push_str(value); out.push('\n'); };
    line(out, "services", &sorted(words(s, "services")?).join(" "));
    line(out, "ports", &ports(&rows(s, "ports", 2)?));
    line(out, "protocols", &sorted(words(s, "protocols")?).join(" "));
    if let Some(forward) = forward { line(out, "forward", forward); }
    line(out, "masquerade", yes(s, "masquerade")?);
    let forwards: String = rows(s, "forward_ports", 4)?.iter()
        .map(|f| format!("\n\tport={}:proto={}:toport={}:toaddr={}", f[0], f[1], f[2], f[3])).collect();
    line(out, "forward-ports", &forwards);
    line(out, "source-ports", &ports(&rows(s, "source_ports", 2)?));
    line(out, "icmp-blocks", &words(s, "icmp_blocks")?.join(" "));
    let rules: String = by_priority(words(s, rules)?)?.iter().map(|r| format!("\n\t{r}")).collect();
    line(out, "rich rules", &rules);
    Ok(())
}

/// `firewall-cmd --get-active-zones`.
fn say_active_zones(zones: &Active, default: &str) -> String {
    let mut out = String::new();
    for (zone, of) in zones {
        out.push_str(zone);
        if zone == default { out.push_str(" (default)"); }
        out.push('\n');
        for kind in ["interfaces", "sources"] {
            if let Some(list) = of.get(kind).filter(|l| !l.is_empty()) { out.push_str(&format!("  {kind}: {}\n", list.join(" "))); }
        }
    }
    out
}

/// `firewall-cmd --zone=Z --list-all`, the rules in use.
fn say_zone(zone: &str, s: &Settings, default: &str, active: &Active) -> Result<String, Unread> {
    known(s, ZONE_NAMES)?;
    let mut marks = Vec::new();
    if zone == default { marks.push("default"); }
    if active.contains_key(zone) { marks.push("active"); }
    let mut out = if marks.is_empty() { format!("{zone}\n") } else { format!("{zone} ({})\n", marks.join(", ")) };
    let target = text(s, "target")?;
    out.push_str(&format!("  target: {}\n", if target == "{chain}_{zone}" { "default" } else { &target }));
    out.push_str(&format!("  ingress-priority: {}\n", number(s, "ingress_priority")?));
    out.push_str(&format!("  egress-priority: {}\n", number(s, "egress_priority")?));
    out.push_str(&format!("  icmp-block-inversion: {}\n", yes(s, "icmp_block_inversion")?));
    let mut interfaces = sorted(words(s, "interfaces")?);
    interfaces.dedup();
    out.push_str(&format!("  interfaces: {}\n", interfaces.join(" ")));
    out.push_str(&format!("  sources: {}\n", words(s, "sources")?.join(" ")));
    shared_lines(&mut out, s, "rules_str", Some(yes(s, "forward")?))?;
    Ok(out)
}

/// One policy of `firewall-cmd --list-all-policies`, with the empty line that follows it.
fn say_policy(policy: &str, s: &Settings, active: &Active) -> Result<String, Unread> {
    known(s, POLICY_NAMES)?;
    let disabled = yes(s, "disable")?;
    let mut marks = Vec::new();
    if active.contains_key(policy) { marks.push("active"); }
    if disabled == "yes" { marks.push("disabled"); }
    let mut out = if marks.is_empty() { format!("{policy}\n") } else { format!("{policy} ({})\n", marks.join(", ")) };
    out.push_str(&format!("  disable: {disabled}\n"));
    out.push_str(&format!("  priority: {}\n", number(s, "priority")?));
    out.push_str(&format!("  target: {}\n", text(s, "target")?));
    out.push_str(&format!("  ingress-zones: {}\n", words(s, "ingress_zones")?.join(" ")));
    out.push_str(&format!("  egress-zones: {}\n", words(s, "egress_zones")?.join(" ")));
    shared_lines(&mut out, s, "rich_rules", None)?;
    out.push('\n');
    Ok(out)
}

/// `firewall-cmd --info-service=S`.
fn say_service(service: &str, s: &Settings) -> Result<String, Unread> {
    known(s, SERVICE_NAMES)?;
    let to: Vec<String> = pairs(s, "destination")?.iter().map(|(kind, address)| format!("{kind}:{address}")).collect();
    Ok(format!("{service}\n  ports: {}\n  protocols: {}\n  source-ports: {}\n  modules: {}\n  destination: {}\n  includes: {}\n  helpers: {}\n",
        ports(&rows(s, "ports", 2)?), words(s, "protocols")?.join(" "), ports(&rows(s, "source_ports", 2)?), words(s, "modules")?.join(" "),
        to.join(" "), sorted(words(s, "includes")?).join(" "), sorted(words(s, "helpers")?).join(" ")))
}

/// `--list-ports`: by kind, then by the first number. A port given by a name is left to firewall-cmd.
fn say_ports(mut rows: Vec<Vec<String>>) -> Result<String, Unread> {
    let first = |port: &str| port.split('-').next().unwrap_or("").parse::<u32>().map_err(|_| format!("the port {port} is no number"));
    let mut keyed = Vec::with_capacity(rows.len());
    for row in rows.drain(..) { keyed.push((first(&row[0])?, row)); }
    keyed.sort_by(|a, b| (&a.1[1], a.0).cmp(&(&b.1[1], b.0)));
    Ok(one_line(&ports(&keyed.into_iter().map(|(_, row)| row).collect::<Vec<_>>())))
}

/// A list on one line. firewall-cmd prints nothing at all for an empty one.
fn one_line(list: &str) -> String { if list.is_empty() { String::new() } else { format!("{list}\n") } }

/// A connection to the bus firewalld is on, kept between questions.
pub struct Firewalld {
    connect: Connector,
    conn: tokio::sync::Mutex<Option<Connection>>,
    limit: Duration,
    /// What was written to the journal already: each reason once.
    said: Mutex<Vec<String>>,
}

impl Firewalld {
    pub fn new(connect: Connector) -> Self {
        Self { connect, conn: tokio::sync::Mutex::new(None), limit: LIMIT, said: Mutex::new(Vec::new()) }
    }

    #[cfg(test)]
    pub fn within(connect: Connector, limit: Duration) -> Self { Self { limit, ..Self::new(connect) } }

    /// firewalld's answer to what `firewall-cmd` would be asked with these arguments.
    pub async fn answer(&self, args: &[&str]) -> Asked {
        let Some(question) = question(args) else { return Asked::Not };
        match tokio::time::timeout(self.limit, self.ask(&question)).await {
            Err(_) => {
                // The call may still be answered later, into a connection nobody reads any more.
                *self.conn.lock().await = None;
                Asked::Late
            }
            Ok(Ok(text)) => {
                self.say_once("asked", || tracing::info!("firewall: firewalld is asked over D-Bus, without firewall-cmd"));
                Asked::Answer(text)
            }
            Ok(Err(why)) => {
                self.say_once(&why, || tracing::warn!("firewall: firewalld could not be asked over D-Bus ({why}); firewall-cmd is started instead"));
                Asked::Not
            }
        }
    }

    fn say_once(&self, what: &str, say: impl FnOnce()) {
        let mut said = self.said.lock().unwrap_or_else(|e| e.into_inner());
        if said.iter().any(|s| s == what) { return; }
        // A reason can name a zone or a service; there are few of them, and the list must not grow without end.
        if said.len() < 32 { said.push(what.to_string()); }
        say();
    }

    async fn connection(&self) -> Result<Connection, Unread> {
        let mut kept = self.conn.lock().await;
        if let Some(conn) = kept.as_ref() { return Ok(conn.clone()); }
        let conn = (self.connect)().await.map_err(|e| format!("no connection to the bus: {e}"))?;
        *kept = Some(conn.clone());
        Ok(conn)
    }

    /// One call. After an error that is not firewalld's own answer the connection is opened anew next time.
    async fn call<B, R>(&self, path: &str, interface: &str, method: &str, body: &B) -> Result<R, Unread>
    where B: serde::ser::Serialize + zbus::zvariant::DynamicType + Sync, R: for<'d> zbus::zvariant::DynamicDeserialize<'d> {
        let conn = self.connection().await?;
        let reply = match conn.call_method(Some(NAME), path, Some(interface), method, body).await {
            Ok(reply) => reply,
            Err(e) => {
                if !matches!(e, zbus::Error::MethodError(..)) { *self.conn.lock().await = None; }
                return Err(format!("{method}: {e}"));
            }
        };
        let body = reply.body();
        body.deserialize::<R>().map_err(|e| format!("{method}: the answer has another shape: {e}"))
    }

    async fn default_zone(&self) -> Result<String, Unread> { self.call(PATH, MAIN, "getDefaultZone", &()).await }
    async fn active_zones(&self) -> Result<Active, Unread> { self.call(PATH, ZONE, "getActiveZones", &()).await }

    /// The saved settings of a zone.
    async fn saved(&self, zone: &str) -> Result<Settings, Unread> {
        let path: OwnedObjectPath = self.call(CONFIG_PATH, CONFIG, "getZoneByName", &(zone,)).await?;
        let settings = self.call(path.as_str(), CONFIG_ZONE, "getSettings2", &()).await?;
        known(&settings, ZONE_NAMES)?;
        Ok(settings)
    }

    async fn ask(&self, question: &Question<'_>) -> Result<String, Unread> {
        Ok(match *question {
            Question::DefaultZone => format!("{}\n", self.default_zone().await?),
            Question::ActiveZones => {
                let (zones, default) = tokio::try_join!(self.active_zones(), self.default_zone())?;
                say_active_zones(&zones, &default)
            }
            Question::All(zone) => {
                let of = (zone,);
                let (settings, default, active) = tokio::try_join!(
                    self.call::<_, Settings>(PATH, ZONE, "getZoneSettings2", &of), self.default_zone(), self.active_zones())?;
                say_zone(zone, &settings, &default, &active)?
            }
            Question::Services(zone, false) => one_line(&sorted(self.call::<_, Vec<String>>(PATH, ZONE, "getServices", &(zone,)).await?).join(" ")),
            Question::Services(zone, true) => one_line(&sorted(words(&self.saved(zone).await?, "services")?).join(" ")),
            Question::Ports(zone, false) => {
                let rows: Vec<Vec<String>> = self.call(PATH, ZONE, "getPorts", &(zone,)).await?;
                if rows.iter().any(|r| r.len() != 2) { return Err("getPorts: a port without its kind".into()); }
                say_ports(rows)?
            }
            Question::Ports(zone, true) => say_ports(rows(&self.saved(zone).await?, "ports", 2)?)?,
            Question::RichRules(zone, false) => one_line(&self.call::<_, Vec<String>>(PATH, ZONE, "getRichRules", &(zone,)).await?.join("\n")),
            Question::RichRules(zone, true) => one_line(&words(&self.saved(zone).await?, "rules_str")?.join("\n")),
            // Only whether there is one at all is judged, so the words of a rule are not put in quotes as firewall-cmd does.
            Question::DirectRules => {
                let rules: Vec<(String, String, String, i32, Vec<String>)> = self.call(PATH, DIRECT, "getAllRules", &()).await?;
                rules.iter().map(|(ipv, table, chain, priority, rule)| format!("{ipv} {table} {chain} {priority} {}\n", rule.join(" "))).collect()
            }
            Question::Passthroughs => {
                let rules: Vec<(String, Vec<String>)> = self.call(PATH, DIRECT, "getAllPassthroughs", &()).await?;
                rules.iter().map(|(ipv, rule)| format!("{ipv} {}\n", rule.join(" "))).collect()
            }
            Question::Policies => {
                let (active, names) = tokio::try_join!(
                    self.call::<_, Active>(PATH, POLICY, "getActivePolicies", &()), self.call::<_, Vec<String>>(PATH, POLICY, "getPolicies", &()))?;
                let mut out = String::new();
                for policy in &names {
                    let settings: Settings = self.call(PATH, POLICY, "getPolicySettings", &(policy.as_str(),)).await?;
                    out.push_str(&say_policy(policy, &settings, &active)?);
                }
                out
            }
            Question::Service(service) => say_service(service, &self.call::<_, Settings>(PATH, MAIN, "getServiceSettings2", &(service,)).await?)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a, T: Into<Value<'a>>>(v: T) -> OwnedValue { v.into().try_to_owned().unwrap() }
    fn list(words: &[&str]) -> OwnedValue { value(words.iter().map(|w| w.to_string()).collect::<Vec<String>>()) }
    fn settings(of: Vec<(&str, OwnedValue)>) -> Settings { of.into_iter().map(|(k, v)| (k.to_string(), v)).collect() }
    /// What firewalld always sends for a zone and for a policy, and these.
    fn zone(of: Vec<(&str, OwnedValue)>) -> Settings {
        let mut s = settings(vec![("target", value("default")), ("masquerade", value(false)), ("forward", value(false)), ("icmp_block_inversion", value(false)),
                                  ("ingress_priority", value(0i32)), ("egress_priority", value(0i32))]);
        s.extend(settings(of));
        s
    }
    fn policy(of: Vec<(&str, OwnedValue)>) -> Settings {
        let mut s = settings(vec![("target", value("CONTINUE")), ("masquerade", value(false)), ("disable", value(false)), ("priority", value(-1i32))]);
        s.extend(settings(of));
        s
    }

    #[test]
    fn only_the_questions_of_the_check_are_asked_here_and_no_change_ever() {
        for asked in [&["--get-active-zones"][..], &["--get-default-zone"], &["--zone=nizho", "--list-all"], &["--direct", "--get-all-rules"],
                      &["--direct", "--get-all-passthroughs"], &["--list-all-policies"], &["--info-service=mdns"],
                      &["--zone=nizho-home", "--list-services"], &["--permanent", "--zone=nizho", "--list-services"],
                      &["--permanent", "--zone=nizho", "--list-ports"], &["--zone=nm-shared", "--list-rich-rules"]] {
            assert!(question(asked).is_some(), "{asked:?}");
        }
        for left in [&["--reload"][..], &["--set-default-zone", "nizho"], &["--zone=nizho", "--remove-service=ssh"],
                     &["--permanent", "--zone=nizho", "--remove-port=22/tcp"], &["--zone=nizho-home", "--add-service=mdns"],
                     &["--permanent", "--zone=nizho-home", "--set-description=x"], &["--zone=nizho", "--remove-rich-rule=rule"],
                     // firewall-cmd asks NetworkManager too for this one.
                     &["--permanent", "--zone=nm-shared", "--list-all"],
                     &["--permanent", "--get-default-zone"], &["--zone=", "--list-all"], &["--info-service="], &["--list-all"], &[]] {
            assert_eq!(question(left), None, "{left:?}");
        }
        assert_eq!(question(&["--permanent", "--zone=nizho-home", "--list-ports"]), Some(Question::Ports("nizho-home", true)));
    }

    #[test]
    fn a_zone_is_said_in_the_words_of_firewall_cmd() {
        let active: Active = [("nizho".to_string(), [("interfaces".to_string(), vec!["wlp2s0".to_string()])].into())].into();
        // As firewalld sends it: what is empty is not there.
        let closed = settings(vec![("target", value("%%REJECT%%")), ("services", list(&["dhcpv6-client"])), ("interfaces", list(&["wlp2s0"])),
                                   ("masquerade", value(false)), ("forward", value(true)), ("icmp_block_inversion", value(false)),
                                   ("ingress_priority", value(0i32)), ("egress_priority", value(0i32)), ("short", value("Nizho")), ("description", value("x"))]);
        assert_eq!(say_zone("nizho", &closed, "nizho", &active).unwrap(),
            "nizho (default, active)\n  target: %%REJECT%%\n  ingress-priority: 0\n  egress-priority: 0\n  icmp-block-inversion: no\n  interfaces: wlp2s0\n  sources: \n  services: dhcpv6-client\n  ports: \n  protocols: \n  forward: yes\n  masquerade: no\n  forward-ports: \n  source-ports: \n  icmp-blocks: \n  rich rules: \n");
        let open = zone(vec![
            ("services", list(&["ssh", "dhcpv6-client"])),
            ("ports", value(vec![("8080".to_string(), "tcp".to_string()), ("1714-1764".to_string(), "udp".to_string())])),
            ("source_ports", value(vec![vec!["53".to_string(), "udp".to_string()]])),
            ("forward_ports", value(vec![("80".to_string(), "tcp".to_string(), "8080".to_string(), String::new())])),
            ("protocols", list(&["tcp", "icmp"])),
            ("rules_str", list(&["rule priority=\"32767\" reject", "rule family=\"ipv4\" accept", "rule priority=\"-5\" family=\"ipv4\" drop"])),
        ]);
        assert_eq!(say_zone("nizho-home", &open, "nizho", &active).unwrap(),
            "nizho-home\n  target: default\n  ingress-priority: 0\n  egress-priority: 0\n  icmp-block-inversion: no\n  interfaces: \n  sources: \n  services: dhcpv6-client ssh\n  ports: 8080/tcp 1714-1764/udp\n  protocols: icmp tcp\n  forward: no\n  masquerade: no\n  forward-ports: \n\tport=80:proto=tcp:toport=8080:toaddr=\n  source-ports: 53/udp\n  icmp-blocks: \n  rich rules: \n\trule priority=\"-5\" family=\"ipv4\" drop\n\trule family=\"ipv4\" accept\n\trule priority=\"32767\" reject\n");
    }

    #[test]
    fn an_answer_of_another_shape_is_not_put_into_words() {
        let active = Active::new();
        for odd in [("services", value("ssh")), ("ports", list(&["22/tcp"])), ("ports", value(vec![("22".to_string(),)])), ("masquerade", value("no")),
                    ("target", value(1i32)), ("rules_str", value(vec![1i32])), ("rules_str", list(&["rule priority=\"x\" accept"])),
                    ("rules_str", list(&["rule priority=\"1\""])), ("ingress_priority", value("0")), ("forward_ports", value(vec![("80".to_string(), "tcp".to_string())]))] {
            let name = odd.0;
            assert!(say_zone("nizho", &zone(vec![odd]), "nizho", &active).is_err(), "{name}");
        }
        assert!(say_service("x", &settings(vec![("destination", list(&["ipv4"]))])).is_err());
        assert!(say_ports(vec![vec!["http".to_string(), "tcp".to_string()]]).is_err(), "a port by its name is firewall-cmd's to print");
    }

    #[test]
    fn a_name_that_is_new_or_gone_is_not_read_as_empty() {
        let active = Active::new();
        assert!(say_zone("nizho", &zone(vec![]), "nizho", &active).is_ok(), "what is empty is not sent");
        assert!(say_service("x", &settings(vec![])).is_ok());
        let new = || ("port_list", value(vec![("22".to_string(), "tcp".to_string())]));
        assert_eq!(say_zone("nizho", &zone(vec![new()]), "nizho", &active).unwrap_err(), "port_list: a name that is not known");
        assert!(say_policy("p", &policy(vec![new()]), &active).is_err());
        assert!(say_service("x", &settings(vec![new()])).is_err());
        assert!(known(&zone(vec![new()]), ZONE_NAMES).is_err());
        // firewalld always sends these, also when they are no or 0.
        for name in ["target", "masquerade", "forward", "icmp_block_inversion", "ingress_priority", "egress_priority"] {
            let mut s = zone(vec![]);
            s.remove(name);
            assert!(say_zone("nizho", &s, "nizho", &active).is_err(), "{name}");
        }
        for name in ["target", "masquerade", "disable", "priority"] {
            let mut s = policy(vec![]);
            s.remove(name);
            assert!(say_policy("p", &s, &active).is_err(), "{name}");
        }
    }

    #[test]
    fn the_lists_and_a_service_are_said_in_the_words_of_firewall_cmd() {
        let zones: Active = [("nizho".to_string(), [("interfaces".to_string(), vec!["wlp2s0".to_string(), "enp1s0".to_string()]), ("sources".to_string(), vec![])].into()),
                             ("nm-shared".to_string(), [("interfaces".to_string(), vec!["wlan1".to_string()])].into())].into();
        assert_eq!(say_active_zones(&zones, "nizho"), "nizho (default)\n  interfaces: wlp2s0 enp1s0\nnm-shared\n  interfaces: wlan1\n");
        assert_eq!(say_active_zones(&Active::new(), "nizho"), "");
        let row = |p: &str, k: &str| vec![p.to_string(), k.to_string()];
        assert_eq!(say_ports(vec![row("8080", "udp"), row("1714-1764", "tcp"), row("22", "tcp")]).unwrap(), "22/tcp 1714-1764/tcp 8080/udp\n");
        assert_eq!(say_ports(Vec::new()).unwrap(), "");
        let mdns = settings(vec![("ports", value(vec![("5353".to_string(), "udp".to_string())])),
                                 ("destination", value(HashMap::from([("ipv6".to_string(), "ff02::fb".to_string()), ("ipv4".to_string(), "224.0.0.251".to_string())])))]);
        assert_eq!(say_service("mdns", &mdns).unwrap(),
            "mdns\n  ports: 5353/udp\n  protocols: \n  source-ports: \n  modules: \n  destination: ipv4:224.0.0.251 ipv6:ff02::fb\n  includes: \n  helpers: \n");
    }

    /// What `firewall-cmd --list-all-policies` printed in a Nizho VM, read back into the settings firewalld
    /// sends, has to come out as the same text.
    #[test]
    fn the_policies_of_fedora_44_come_out_as_firewall_cmd_printed_them() {
        let printed = include_str!("enforcers/testdata/fedora44-list-all-policies.txt");
        let (mut active, mut out) = (Active::new(), String::new());
        let mut blocks: Vec<Vec<&str>> = Vec::new();
        for line in printed.lines().filter(|l| !l.is_empty()) {
            if line.starts_with(' ') || line.starts_with('\t') { blocks.last_mut().unwrap().push(line); } else { blocks.push(vec![line]); }
        }
        assert!(blocks.len() > 3);
        for block in blocks {
            let name = block[0].split(' ').next().unwrap();
            if block[0].contains("active") { active.insert(name.to_string(), BTreeMap::new()); }
            let field = |key: &str| block.iter().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix(':')).map(str::trim).unwrap_or_else(|| panic!("{name}: {key}"));
            let some = |key: &str| field(key).split_whitespace().collect::<Vec<_>>();
            let mut s = vec![("masquerade", value(field("masquerade") == "yes")), ("disable", value(field("disable") == "yes")), ("priority", value(field("priority").parse::<i32>().unwrap())), ("target", value(field("target")))];
            for (key, name) in [("ingress-zones", "ingress_zones"), ("egress-zones", "egress_zones"), ("services", "services"), ("protocols", "protocols")] {
                if !some(key).is_empty() { s.push((name, list(&some(key)))); }
            }
            let rules: Vec<&str> = block.iter().filter(|l| l.starts_with('\t')).map(|l| l.trim()).collect();
            if !rules.is_empty() { s.push(("rich_rules", list(&rules))); }
            assert!(some("ports").is_empty() && some("forward-ports").is_empty() && some("source-ports").is_empty() && field("masquerade") == "no");
            out.push_str(&say_policy(name, &settings(s), &active).unwrap());
        }
        assert_eq!(out, printed);
    }
}
