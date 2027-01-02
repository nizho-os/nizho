//! The first page of Settings: privacy on the left; updates, battery, health and
//! free space beside it; above both, what needs attention. Sizes and words are
//! those of the approved stills (25 Dec 2026). Every value is read from the
//! computer; one that cannot be read is left out, never guessed.

use crate::parts;
use crate::{activity, app_update, battery, health, more, privacy};
use gtk4::prelude::*;
use gtk4::{accessible::Property, gio, glib, pango, Align, Orientation};
use libadwaita as adw;
use nizho_dashboard::activity::{category_label, LogEvent};
use nizho_dashboard::checks::{self, clock_text, exceptions_note, now_secs, setting_rows, summary_title, Row};
use nizho_dashboard::state::{DashboardState, ReliabilityState, StateUpdate};
use nizho_shell_common::BrowserSandbox;
use nizho_update::status::{next_step_with, Failed, Left, NextStep, UpdateStatus};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::SystemTime;

/// Under this much free space the page says so (a proposal; this one constant).
pub const LITTLE_SPACE: u64 = 10_000_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Battery {
    pub percent: Option<f64>,
    /// UPower's State: 1 charging, 2 discharging, 4 full.
    pub state: u32,
    pub to_empty: i64,
    pub to_full: i64,
    /// What a full charge holds, in percent of new.
    pub capacity: Option<f64>,
    /// Where charging stops, while a limit is on.
    pub limit: Option<u32>,
}

/// What is read from the computer besides the privacy and health services.
#[derive(Clone, Default)]
pub struct Computer {
    /// None until read.
    pub updates: Option<Result<(UpdateStatus, SystemTime), String>>,
    pub failed: Option<Failed>,
    /// The version the person went back from. It is held back, so it is no update to download.
    pub left: Option<Left>,
    pub apps: Option<app_update::Record>,
    pub battery: Option<Battery>,
    /// (free, size) of the file system with the home folder.
    pub space: Option<(u64, u64)>,
}

pub trait Machine: Send + Sync {
    /// Known at once, so that the Battery part does not appear late.
    fn has_battery(&self) -> bool;
    /// Blocks.
    fn read(&self) -> Computer;
}

pub struct System;

impl Machine for System {
    fn has_battery(&self) -> bool {
        battery::sysfs_has_battery(std::path::Path::new("/sys/class/power_supply"))
    }
    fn read(&self) -> Computer {
        Computer {
            updates: Some(nizho_update::status::read_published_timed()),
            failed: nizho_update::status::read_failed(),
            left: nizho_update::status::read_left(),
            apps: app_update::read_record(),
            battery: read_battery(),
            space: read_space(),
        }
    }
}

fn read_space() -> Option<(u64, u64)> {
    let info = gio::File::for_path(std::env::var_os("HOME")?)
        .query_filesystem_info("filesystem::free,filesystem::size", gio::Cancellable::NONE)
        .ok()?;
    let has = info.has_attribute("filesystem::free") && info.has_attribute("filesystem::size");
    let (free, size) = (info.attribute_uint64("filesystem::free"), info.attribute_uint64("filesystem::size"));
    (has && size > 0 && free <= size).then_some((free, size))
}

fn read_battery() -> Option<Battery> {
    let first = battery::find_batteries().into_iter().next()?;
    let own = battery::properties(&first)?;
    // UPower's sum over all batteries, for charge and time.
    let all = battery::properties("/org/freedesktop/UPower/devices/DisplayDevice").unwrap_or_else(|| own.clone());
    let number = |m: &std::collections::HashMap<String, glib::Variant>, k: &str| m.get(k).and_then(|v| v.get::<f64>());
    let seconds = |k: &str| all.get(k).and_then(|v| v.get::<i64>()).unwrap_or(0);
    let limited = own.get("ChargeThresholdEnabled").and_then(|v| v.get::<bool>()) == Some(true);
    Some(Battery {
        percent: number(&all, "Percentage").filter(|p| (0.0..=100.0).contains(p)),
        state: all.get("State").and_then(|v| v.get::<u32>()).unwrap_or(0),
        to_empty: seconds("TimeToEmpty"),
        to_full: seconds("TimeToFull"),
        capacity: number(&own, "Capacity").filter(|c| *c > 0.0 && *c <= 100.0),
        limit: own.get("ChargeEndThreshold").and_then(|v| v.get::<u32>()).filter(|e| limited && (1..100).contains(e)),
    })
}

// ── what is shown, worked out without any widget ────────────────────────────

/// What the page knows so far.
#[derive(Default)]
pub struct Known {
    pub state: Option<DashboardState>,
    pub health: Option<ReliabilityState>,
    pub events: Option<Result<Vec<LogEvent>, String>>,
    /// The computer name and the other values of the setting rows, by key.
    pub values: Vec<(&'static str, Vec<(String, String)>)>,
    pub computer: Computer,
    pub has_battery: bool,
    /// How the last button went.
    pub said: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Open(&'static str),
    Files,
    Reapply,
    Restart,
}

/// "Home network access": each line opens the page its switch is on.
const HOME_ROWS: [(&str, &str, &str); 2] = [("k:phone", "Phone linking", "Devices/phone"), ("k:remote", "Remote login", "Advanced")];

#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    pub icon: &'static str,
    pub title: String,
    /// The shorter name, for a narrow window.
    pub short: String,
    pub sub: String,
    pub button: &'static str,
    pub act: Act,
    /// A question for the person, and nothing wrong.
    pub decide: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub key: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
    pub does: &'static str,
    /// The value in use, or what is wrong. Empty when neither can be said.
    pub value: String,
    pub in_place: bool,
    /// Said under the name when it is a choice of the person's own, or one is missing.
    pub changed: Option<&'static str>,
    pub attention: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub name: String,
    pub what: String,
    pub when: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Extra {
    None,
    /// (share filled, where the mark stands).
    Bar(f64, Option<f64>),
    Three(Vec<(&'static str, String)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: &'static str,
    pub icon: &'static str,
    pub headline: String,
    pub extra: Extra,
    /// Shown when there is room for them.
    pub facts: Vec<(&'static str, String)>,
    /// The same in one sentence, when there is not.
    pub line: String,
    /// The age of what is shown; "" when unknown.
    pub age: String,
    pub open: Act,
}

impl Part {
    /// The part read out as one sentence.
    pub fn spoken(&self) -> String {
        let mut words = vec![self.name.to_string(), self.headline.clone()];
        match &self.extra {
            Extra::Three(values) => words.extend(values.iter().map(|(n, v)| format!("{n} {v}"))),
            _ if !self.facts.is_empty() => words.extend(self.facts.iter().filter(|f| !f.1.is_empty()).map(|(n, v)| format!("{n}: {v}"))),
            _ => words.push(self.line.clone()),
        }
        words.push(self.age.clone());
        words.iter().map(|w| w.trim().trim_end_matches('.')).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ")
    }
}

#[derive(Debug, PartialEq)]
pub struct Model {
    pub alerts: Vec<Alert>,
    pub head_icon: &'static str,
    pub head: String,
    pub checked: String,
    pub settings: Vec<Setting>,
    pub changes: Vec<Change>,
    /// What is said of phone linking and of remote login.
    pub home: Option<[String; 2]>,
    pub parts: Vec<Part>,
    pub said: Option<String>,
}

fn needs_attention(row: Row) -> bool {
    matches!(row, Row::Attention | Row::Paused | Row::Blocked)
}

fn hours(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{} min", m.max(1)),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

fn capital(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn value_of<'a>(known: &'a Known, key: &str, name: impl Fn(&str) -> bool) -> Option<&'a str> {
    let values = &known.values.iter().find(|v| v.0 == key)?.1;
    values.iter().find(|v| name(&v.0)).map(|v| v.1.as_str()).filter(|v| *v != "Not read")
}

fn settings(known: &Known, rows: [Row; 6], now: u64) -> Vec<Setting> {
    let fresh = known.state.as_ref().filter(|s| s.check_is_fresh_at(now));
    privacy::SETTINGS.iter().zip(rows).map(|(&(key, name, does, _, icon), row)| {
        let mut icon = icon;
        let does = if key == "dns" { nizho_dashboard::dns::dns_does(known.state.as_ref().unwrap_or(&Default::default()), now) } else { does };
        let value = fresh.and_then(|state| match key {
            "dns" => nizho_dashboard::dns::dns_own_server(state).or_else(|| value_of(known, key, |n| n == "Server Nizho sets").map(Into::into)),
            "mac" => {
                if value_of(known, key, |n| n.starts_with("Cable, address")).is_some() && value_of(known, key, |n| n.starts_with("Wi-Fi, address")).is_none() {
                    icon = "computer-tower";
                }
                value_of(known, key, |n| n.ends_with("address in use") || n == "Address in use")
                    .map(|v| if v == "No Wi-Fi or cable connection" { "No connection".into() } else { v.into() })
            }
            "hostname" => value_of(known, key, |n| n == "Saved name").map(Into::into),
            // The cards' own lines, "Wi-Fi (wlan0)". One without a temporary address is said first.
            "ipv6" => ["No temporary address", "Temporary address present", "No IPv6 address from this network"].into_iter().find(|said| {
                known.values.iter().any(|v| v.0 == key && v.1.iter().any(|(name, value)| name.ends_with(')') && value == said))
            }).map(Into::into),
            "sandbox" => match state.browser_sandbox {
                BrowserSandbox::Persistent => Some("Keeps your profile".into()),
                BrowserSandbox::Ephemeral => Some("New profile each time".into()),
                _ => None,
            },
            // Not "rejected" about a port that was kept open: the page says which one.
            "firewall" if row == Row::Changed => None,
            "firewall" => Some(exceptions_note(state.phone_link_at_home, state.remote_login_at_home).map_or_else(|| "Incoming connections rejected".into(), capital)),
            _ => None,
        });
        let in_place = row == Row::Configured;
        let changed = matches!(row, Row::Changed | Row::Missing).then(|| match &known.state {
            Some(state) if key == "dns" && row == Row::Changed => nizho_dashboard::dns::dns_changed_words(state),
            _ => row.words(),
        });
        let value: String = if in_place || changed.is_some() { value.unwrap_or_default() } else { row.words().into() };
        // The Privacy page's sentence about this one points to Settings, which is where this page is.
        let does = match key {
            "mac" => "On Wi-Fi, a made-up hardware address for each network name.",
            // Two lines at most here: the end of the longer sentence would be cut off.
            "firewall" => "Rejects connections from other computers, except to ports that you or another program opened.",
            _ => does,
        };
        Setting { key, icon, name, does, value: parts::clean(&value), in_place, changed, attention: needs_attention(row) }
    }).collect()
}

/// Short words for the log's events; any other is shown as the log has it.
fn happened(event: &LogEvent) -> String {
    match (event.cat.as_str(), event.ev.as_str()) {
        (_, "recovered") => "Setting confirmed again",
        (_, "drift") => "Setting not confirmed",
        (_, "put-back") => "Nizho put it back",
        (_, "closed") => "Closed a port away from home",
        (_, "opened") => "Opened a port on home networks",
        (_, "paused") => "Paused for a sign-in page",
        (_, "paused-ended") => "No longer paused",
        (_, "exception") => "Unencrypted DNS allowed",
        (_, "exception-ended") => "Unencrypted DNS no longer allowed",
        ("system", "started") => "Privacy service started",
        _ => event.msg.as_str(),
    }
    .into()
}

fn changes(known: &Known, now: u64) -> Vec<Change> {
    let Some(Ok(events)) = &known.events else { return Vec::new() };
    let Ok(today) = glib::DateTime::from_unix_local(now as i64) else { return Vec::new() };
    events.iter().rev().filter_map(|e| {
        let at = glib::DateTime::from_unix_local(e.ts as i64).ok()?;
        Some(Change {
            name: parts::clean(&category_label(&e.cat)),
            what: parts::clean(&happened(e)),
            when: format!("{}, {}", activity::day_name(&at, &today), activity::time_of(e.ts)),
        })
    }).take(4).collect()
}

/// Phone linking or remote login, as `words`. After an old check: when that was, since it may have changed.
fn home_value(words: &str, firewall: Row, last_check: u64, now: u64) -> String {
    let day = |t: u64| glib::DateTime::from_unix_local(t as i64).ok();
    match (firewall, day(last_check), day(now)) {
        (Row::Stale, Some(at), Some(today)) if (1..=now).contains(&last_check) => {
            let time = activity::time_of(last_check);
            match activity::day_name(&at, &today).as_str() {
                "Today" => format!("Not checked since {time}"),
                "Yesterday" => format!("Not checked since yesterday, {time}"),
                date => format!("Not checked since {date}, {time}"),
            }
        }
        _ => words.into(),
    }
}

fn local(time: i64) -> Option<String> {
    Some(glib::DateTime::from_unix_local(time).ok()?.format("%-d %b %H:%M").ok()?.to_string())
}

/// The apps line of the Updates part, from the record of the last automatic run.
fn apps_words(record: &app_update::Record) -> Option<String> {
    use app_update::Outcome;
    let what = match record.outcome {
        Outcome::Updated | Outcome::UpdatedHeld => format!("{} updated", record.count),
        Outcome::Held => format!("{} waiting for you", record.held),
        Outcome::Nothing => "Nothing to update".into(),
        Outcome::Failed => "Failed".into(),
        Outcome::Battery | Outcome::Metered | Outcome::Offline => "Skipped".into(),
    };
    Some(format!("{what}, {}", local(record.time)?))
}

fn version(of: &nizho_update::status::Deployment) -> String {
    parts::clean(&of.version.clone().or_else(|| of.image.clone()).unwrap_or_else(|| "Unknown".into()))
}

fn updates(computer: &Computer) -> Part {
    let mut part = Part {
        name: "Updates", icon: "arrows-clockwise", headline: String::new(), extra: Extra::None,
        facts: Vec::new(), line: String::new(), age: String::new(), open: Act::Open("Updates"),
    };
    let (status, at) = match &computer.updates {
        None => {
            part.headline = "Checking…".into();
            part.facts = vec![("Installed version", String::new()), ("Previous version", String::new()), ("Apps", String::new())];
            return part;
        }
        Some(Err(_)) => {
            part.headline = "Update status not read".into();
            part.facts = computer.apps.as_ref().and_then(apps_words).map(|w| ("Apps", w)).into_iter().collect();
            return part;
        }
        Some(Ok((status, at))) => (status, at),
    };
    let step = next_step_with(status, computer.failed.as_ref(), computer.left.as_ref(), false);
    part.headline = match step {
        NextStep::Restart if status.other_starts() => nizho_update::status::other_starts_words(status),
        NextStep::Restart if status.older.is_some() => "Restart to use an older version",
        NextStep::Download if status.older.is_some() => "An older version can be downloaded",
        NextStep::Restart => "Restart to finish an update",
        NextStep::Download => "An update can be downloaded",
        // Downloaded, but it did not finish starting before: it is not offered again.
        NextStep::Check if status.restart_needed => "The last update did not finish starting",
        NextStep::Check => "No update downloaded",
    }
    .into();
    part.facts.push(("Installed version", version(&status.installed)));
    part.facts.push(match &status.staged {
        Some(staged) => ("Downloaded update", version(staged)),
        None => ("Previous version", if status.rollback_available { "Available" } else { "Not available" }.into()),
    });
    let apps = computer.apps.as_ref().and_then(apps_words);
    part.facts.extend(apps.clone().map(|w| ("Apps", w)));
    part.age = at.duration_since(std::time::UNIX_EPOCH).ok()
        .and_then(|d| glib::DateTime::from_unix_local(d.as_secs() as i64).ok())
        .map(|t| format!("As of {}.", clock_text(&t)))
        .unwrap_or_default();
    let older = status.older.clone().filter(|_| step != NextStep::Check);
    part.line = older.into_iter().chain(apps.map(|w| format!("Apps: {w}."))).collect::<Vec<_>>().join(" ");
    part
}

fn battery_part(battery: Option<&Battery>, read: bool) -> Part {
    let mut part = Part {
        name: "Battery", icon: "battery-high", headline: String::new(), extra: Extra::None,
        facts: Vec::new(), line: String::new(), age: String::new(), open: Act::Open("Battery"),
    };
    let Some(b) = battery else {
        part.headline = if read { "Battery not read" } else { "Checking…" }.into();
        return part;
    };
    part.headline = b.percent.map_or("Charge not read".into(), |p| format!("{p:.0}%"));
    part.extra = match b.percent {
        Some(p) => Extra::Bar(p / 100.0, b.limit.map(|l| f64::from(l) / 100.0)),
        None => Extra::None,
    };
    let mut line = Vec::new();
    match b.state {
        // The time is UPower's own guess, so it is always "about".
        2 => {
            line.push(match b.to_empty {
                t if t > 0 => {
                    part.facts.push(("Time left", format!("About {}", hours(t))));
                    format!("On battery, about {} left.", hours(t))
                }
                _ => "On battery.".into(),
            });
        }
        1 => {
            // With a limit on, UPower's time to full is not the time to the limit.
            if b.to_full > 0 && b.limit.is_none() {
                part.facts.push(("Charging", format!("About {} to full", hours(b.to_full))));
                line.push(format!("Charging, about {} to full.", hours(b.to_full)));
            } else {
                line.push("Charging.".into());
            }
        }
        4 => line.push("Fully charged.".into()),
        _ => {}
    }
    if let Some(limit) = b.limit {
        part.facts.push(("Charging", format!("Stops at {limit}%")));
        line.push(format!("Stops charging at {limit}%."));
    }
    if let Some(capacity) = b.capacity {
        part.facts.push(("Full charge holds", format!("{capacity:.0}% of new")));
    }
    part.line = line.join(" ");
    part
}

fn health_part(health: Option<&ReliabilityState>, now: u64) -> Part {
    let model = health::model(health, now);
    let mut part = Part {
        name: "Health", icon: "heartbeat", headline: model.title.into(), extra: Extra::None,
        facts: Vec::new(), line: String::new(), age: String::new(), open: Act::Open("Overview/health"),
    };
    match health.filter(|r| r.available) {
        Some(r) => {
            part.extra = Extra::Three(model.measured.into_iter().take(3).collect());
            if r.sampled_at > 0 && r.sampled_at <= now {
                part.age = format!("Sampled {}.", checks::ago(now - r.sampled_at));
            }
        }
        None => part.line = model.sub,
    }
    part
}

fn space_part(space: Option<(u64, u64)>, read: bool) -> Part {
    let mut part = Part {
        name: "Free space", icon: "hard-drive", headline: String::new(), extra: Extra::None,
        facts: Vec::new(), line: String::new(), age: String::new(), open: Act::Files,
    };
    let Some((free, size)) = space else {
        part.headline = if read { "Free space not read" } else { "Checking…" }.into();
        return part;
    };
    part.extra = Extra::Bar((size - free) as f64 / size as f64, None);
    let (free, used, size) = more::gigabytes(free, size);
    part.headline = format!("{free} GB free");
    part.facts = vec![("Used", format!("{used} GB")), ("Space for Nizho and your files", format!("{size} GB"))];
    part.line = format!("{used} of {size} GB used, on the disk with your files.");
    part
}

fn alerts(known: &Known, rows: [Row; 6]) -> Vec<Alert> {
    let mut out = Vec::new();
    let bad: Vec<usize> = (0..6).filter(|i| needs_attention(rows[*i])).collect();
    match bad[..] {
        [] => {}
        [i] => {
            let name = privacy::SETTINGS[i].1;
            let (sub, button, act) = match rows[i] {
                // Saved, and not open before the restart (nizhod/src/enforcers/firewall.rs).
                Row::Attention if i == 5 && known.state.as_ref().is_some_and(|s| !checks::open_ports(s).is_empty() && checks::open_ports(s).iter().all(|e| e.get("in_use").is_some_and(|v| v == "closed"))) =>
                    ("A port is set to open after the next restart, and no switch in Settings set that.", "Open", Act::Open("Privacy/firewall")),
                Row::Attention if i == 5 && known.state.as_ref().is_some_and(|s| !checks::open_ports(s).is_empty()) =>
                    ("A port is open that no switch in Settings opened.", "Open", Act::Open("Privacy/firewall")),
                Row::Attention => ("Nizho could not confirm it.", "Re-apply settings", Act::Reapply),
                Row::Paused => ("Paused on this network so its sign-in page can load.", "Open", Act::Open("Privacy/dns")),
                _ if known.state.as_ref().is_some_and(nizho_dashboard::dns::dns_own_beside_vpn) =>
                    ("A VPN is on, but this network's own DNS server is asked too.", "Open", Act::Open("Privacy/dns")),
                _ if known.state.as_ref().is_some_and(nizho_dashboard::dns::dns_unsure) =>
                    ("Nizho could not make sure that only one DNS server is asked.", "Open", Act::Open("Privacy/dns")),
                _ if known.state.as_ref().is_some_and(nizho_dashboard::dns::dns_own_silent) =>
                    ("The DNS server used on this network did not answer Nizho's last test lookup.", "Open", Act::Open("Privacy/dns")),
                _ => ("The encrypted DNS server can't be reached from this network.", "Open", Act::Open("Privacy/dns")),
            };
            out.push(Alert { icon: "shield-warning", title: format!("{name} needs attention"), short: name.into(), sub: sub.into(), button, act, decide: false });
        }
        _ => {
            let title = format!("{} privacy settings need attention", bad.len());
            out.push(Alert {
                icon: "shield-warning", short: title.clone(), title,
                sub: bad.iter().map(|i| privacy::SETTINGS[*i].1).collect::<Vec<_>>().join(", "),
                button: "Open", act: Act::Open("Privacy"), decide: false,
            });
        }
    }
    if let Some(r) = known.health.as_ref().filter(|r| r.available && matches!(r.health.as_str(), "WARN" | "CRIT")) {
        let words = parts::clean(&r.summary);
        out.push(Alert { icon: "heartbeat", short: words.clone(), title: words, sub: String::new(), button: "Open", act: Act::Open("Overview/health"), decide: false });
    }
    let missing: Vec<usize> = (0..6).filter(|i| rows[*i] == Row::Missing).collect();
    if let Some(first) = missing.first() {
        let names = missing.iter().map(|i| privacy::SETTINGS[*i].1).collect::<Vec<_>>().join(", ");
        let title = if missing.len() == 1 { "A choice of yours is missing".to_string() } else { format!("{} choices of yours are missing", missing.len()) };
        out.push(Alert {
            icon: privacy::SETTINGS[*first].4, short: title.clone(), title,
            sub: format!("{names}: Nizho's own setting is used until you decide."), button: "Open",
            act: Act::Open(if missing.len() == 1 { privacy_address(privacy::SETTINGS[*first].0) } else { "Privacy" }), decide: true,
        });
    }
    if let Some((free, size)) = known.computer.space.filter(|s| s.0 < LITTLE_SPACE) {
        let (free, _, size) = more::gigabytes(free, size);
        out.push(Alert {
            icon: "hard-drive",
            title: "Little space left on the disk with your files".into(),
            short: "Little space left".into(),
            sub: format!("{free} GB free of {size} GB. The next update needs room to download."),
            button: "Open Files",
            act: Act::Files,
            decide: false,
        });
    }
    if let Some(Ok((status, _))) = &known.computer.updates {
        if next_step_with(status, known.computer.failed.as_ref(), known.computer.left.as_ref(), false) == NextStep::Restart {
            let (title, sub) = if status.other_starts() {
                (nizho_update::status::other_starts_words(status), "You are asked first.".to_string())
            } else {
                let what = status.staged.as_ref().map(version).unwrap_or_else(|| "The update".into());
                let title = if status.older.is_some() { "An older version waits for a restart" } else { "An update waits for a restart" };
                (title, format!("{what} starts after a restart. You are asked first."))
            };
            out.push(Alert { icon: "arrows-clockwise", title: title.into(), short: title.into(), sub, button: "Restart now", act: Act::Restart, decide: false });
        }
    }
    out
}

/// Above that list: what needs attention, and what only the person can say.
fn alerts_title(attention: usize, decide: usize) -> String {
    match (attention, decide) {
        (0, 1) => "1 thing to decide".into(),
        (0, d) => format!("{d} things to decide"),
        (1, 0) => "1 thing needs attention".into(),
        (n, 0) => format!("{n} things need attention"),
        (1, d) => format!("1 thing needs attention, {d} to decide"),
        (n, d) => format!("{n} things need attention, {d} to decide"),
    }
}

fn rows(state: Option<&DashboardState>, now: u64) -> [Row; 6] {
    state.map_or([Row::Checking; 6], |s| setting_rows(s, now))
}

/// What the side bar shows of this. Nothing that was not read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AtTheSide {
    /// The lines of the attention list, without a question for the person.
    pub attention: usize,
    /// The charge, on the Battery row.
    pub battery: Option<String>,
    /// The system in use, on the last line.
    pub version: Option<String>,
}

fn at_the_side(known: &Known, now: u64) -> AtTheSide {
    let installed = known.computer.updates.as_ref().and_then(|u| u.as_ref().ok()).and_then(|(status, _)| status.installed.version.as_ref());
    AtTheSide {
        attention: alerts(known, rows(known.state.as_ref(), now)).iter().filter(|a| !a.decide).count(),
        battery: known.computer.battery.as_ref().and_then(|b| b.percent).map(|p| format!("{p:.0}%")),
        version: installed.map(|v| format!("Nizho {}", parts::clean(v))),
    }
}

pub fn model(known: &Known, now: u64) -> Model {
    let rows = rows(known.state.as_ref(), now);
    let mut parts = vec![updates(&known.computer)];
    if known.has_battery {
        parts.push(battery_part(known.computer.battery.as_ref(), known.computer.updates.is_some()));
    }
    parts.push(health_part(known.health.as_ref(), now));
    parts.push(space_part(known.computer.space, known.computer.updates.is_some()));
    Model {
        alerts: alerts(known, rows),
        // The tick is only for six settings that were just confirmed, in place or as the person set them.
        head_icon: if rows.iter().all(|r| matches!(r, Row::Configured | Row::Changed | Row::OffHere)) { "shield-check" }
            else if rows.contains(&Row::Missing) && !rows.iter().any(|r| needs_attention(*r)) { "ring" } else { "shield-warning" },
        head: summary_title(&rows),
        checked: match &known.state {
            Some(state) => checks::checked_text(state, now),
            None => "Asking the privacy service.".into(),
        },
        settings: settings(known, rows, now),
        changes: changes(known, now),
        home: known.state.as_ref().filter(|s| s.available).map(|s| [("Phone linking", s.phone_link_at_home), ("Remote login", s.remote_login_at_home)].map(|(switch, on)| home_value(checks::home_port_words(s, switch, on, checks::home_row(s, rows[5])), rows[5], s.last_check, now))),
        parts,
        said: known.said.clone(),
    }
}

/// The model without what only counts time, to tell whether the page must be built again.
fn still(mut model: Model) -> Model {
    model.checked.clear();
    for part in &mut model.parts {
        part.age.clear();
    }
    model
}

// ── the page ────────────────────────────────────────────────────────────────

/// Sizes are the stills' px; `sizes_follow_font` makes them follow the desktop's text size.
const CSS: &str = "
.ov-side { background: @bg_raised; box-shadow: inset 1px 0 0 @border_ui; }
/* A header bar reaches 1 px past each side of its place; its line would be 1 px off the column's. */
headerbar.ov-side { margin-left: 0; }
.ov-t12 { font-size: 12px; font-weight: 400; color: @text_lo; }
.ov-t13 { font-size: 13px; font-weight: 600; color: @text_lo; }
.ov-t14 { font-size: 14px; color: @text_hi; }
.ov-name { font-size: 14px; font-weight: 500; color: @text_hi; }
.ov-dim { font-size: 14px; font-weight: 400; color: @text_lo; }
.ov-warnword { font-size: 14px; font-weight: 500; color: @warn; }
.ov-group { font-size: 12px; font-weight: 600; color: @text_lo; }
.ov-value { font-size: 16px; font-weight: 500; color: @text_hi; }
.ov-h20 { font-family: 'Noto Serif', serif; font-size: 20px; font-weight: 500; color: @text_hi; }
.ov-h26 { font-family: 'Noto Serif', serif; font-size: 26px; font-weight: 500; color: @text_hi; }
.ic-ok { color: @ok; }
button.ov-row { background: none; border: none; border-radius: 0; padding: 0; min-height: 0; font-weight: normal; box-shadow: inset 0 1px 0 @border_ui; }
button.ov-row:hover { background: @row_hover; }
button.ov-row.plain { box-shadow: none; border-radius: 8px; }
button.ov-row:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; }
.ov-rule { background: @border_ui; min-height: 1px; }
.ov-line { box-shadow: inset 0 1px 0 @border_ui; }
";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Shape {
    /// The window shows the side bar or the page: one column.
    folded: bool,
    /// The window is at least 1500 px: the wider column and more in it.
    wide: bool,
    width: i32,
    height: i32,
}

impl Shape {
    fn side(self) -> i32 {
        match (self.folded, self.wide) {
            (true, _) => 0,
            (false, true) => 560,
            (false, false) => 372,
        }
    }
}

struct Inner {
    privacy: Arc<dyn privacy::Backend>,
    health: Arc<dyn health::Backend>,
    machine: Arc<dyn Machine>,
    root: gtk4::Box,
    left_bar: adw::HeaderBar,
    right_bar: adw::HeaderBar,
    scroll: gtk4::ScrolledWindow,
    left: gtk4::Box,
    right: gtk4::Box,
    /// Holds the right column at its width, whatever its words would like.
    side: adw::Clamp,
    known: RefCell<Known>,
    shown_as: RefCell<Option<(Model, Shape)>>,
    /// The labels that count time, updated without building the page again.
    ages: RefCell<Vec<(usize, gtk4::Label)>>,
    sender: RefCell<Option<mpsc::Sender<StateUpdate>>>,
    shown: Cell<u32>,
    queued: Cell<bool>,
}

#[derive(Clone)]
pub struct Overview {
    inner: Rc<Inner>,
}

impl Overview {
    pub fn new(privacy: Arc<dyn privacy::Backend>, health: Arc<dyn health::Backend>, machine: Arc<dyn Machine>) -> Overview {
        if let Some(display) = gtk4::gdk::Display::default() {
            let provider = gtk4::CssProvider::new();
            provider.load_from_string(&nizho_shell_common::theme::sizes_follow_font(CSS));
            gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
        let heading = parts::list_title("Overview", None);
        heading.set_margin_start(12);
        // The stills' strip is 80 px: this and the header bar's own 6 px above and below.
        heading.set_height_request(68);
        let left_bar = adw::HeaderBar::new();
        left_bar.add_css_class("flat");
        left_bar.add_css_class("tall");
        left_bar.set_show_title(false);
        left_bar.pack_start(&heading);
        left_bar.set_hexpand(true);
        let right_bar = adw::HeaderBar::new();
        right_bar.add_css_class("flat");
        right_bar.add_css_class("tall");
        right_bar.add_css_class("ov-side");
        right_bar.set_show_title(false);
        right_bar.set_show_back_button(false);
        let top = gtk4::Box::new(Orientation::Horizontal, 0);
        top.append(&left_bar);
        top.append(&right_bar);

        let left = gtk4::Box::new(Orientation::Vertical, 0);
        left.set_hexpand(true);
        let right = gtk4::Box::new(Orientation::Vertical, 0);
        right.set_hexpand(false);
        let columns = gtk4::Box::new(Orientation::Horizontal, 0);
        columns.append(&left);
        let held = adw::Clamp::builder().child(&right).hexpand(false).build();
        columns.append(&held);
        // The head and the column are one grey field: what needs more room widens both.
        let grey = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
        grey.add_widget(&right_bar);
        grey.add_widget(&held);
        let scroll = gtk4::ScrolledWindow::builder()
            .vexpand(true)
            .hexpand(true)
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&columns)
            .build();
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        root.add_css_class("b-page");
        root.append(&top);
        root.append(&scroll);

        let has_battery = machine.has_battery();
        let page = Overview {
            inner: Rc::new(Inner {
                privacy, health, machine, root, left_bar, right_bar, scroll, left, right, side: held,
                known: RefCell::new(Known { has_battery, ..Known::default() }),
                shown_as: RefCell::new(None),
                ages: RefCell::new(Vec::new()),
                sender: RefCell::new(None),
                shown: Cell::new(0),
                queued: Cell::new(false),
            }),
        };
        // The layout follows the room there is.
        for adjustment in [page.inner.scroll.hadjustment(), page.inner.scroll.vadjustment()] {
            let weak = Rc::downgrade(&page.inner);
            adjustment.connect_page_size_notify(move |_| {
                let Some(inner) = weak.upgrade() else { return };
                if !inner.queued.replace(true) {
                    let weak = Rc::downgrade(&inner);
                    glib::idle_add_local_once(move || {
                        if let Some(inner) = weak.upgrade() {
                            inner.queued.set(false);
                            Overview { inner }.render();
                        }
                    });
                }
            });
        }
        page.render();
        // The services are asked only while the page is on the screen.
        let weak = Rc::downgrade(&page.inner);
        page.inner.root.connect_map(move |_| {
            if let Some(inner) = weak.upgrade() {
                Overview { inner }.listen();
            }
        });
        page
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.inner.root
    }

    fn listen(&self) {
        let (to, privacy) = mpsc::channel();
        self.inner.sender.replace(Some(to.clone()));
        self.inner.privacy.watch(to);
        let (to, health) = mpsc::channel();
        self.inner.health.watch(to);
        let shown = self.inner.shown.get() + 1;
        self.inner.shown.set(shown);
        self.load();
        let weak = Rc::downgrade(&self.inner);
        let ticks = Cell::new(0u32);
        glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            // Returning drops the receivers, which ends the services' workers.
            let Some(inner) = weak.upgrade() else { return glib::ControlFlow::Break };
            if inner.shown.get() != shown || !inner.root.is_mapped() {
                return glib::ControlFlow::Break;
            }
            // A window nobody sees: nothing is read or drawn. The first tick after it reads everything again.
            if !nizho_dashboard::dbus::is_seen() {
                ticks.set(119);
                return glib::ControlFlow::Continue;
            }
            let page = Overview { inner };
            let mut changed = false;
            while let Ok(update) = privacy.try_recv() {
                let mut known = page.inner.known.borrow_mut();
                match update {
                    StateUpdate::Full(state) => known.state = Some(*state),
                    StateUpdate::EnforceResult(result) => {
                        known.said = Some(match result {
                            Ok(()) => "Settings re-applied. Statuses update after the next check.".into(),
                            Err(e) => format!("Couldn't re-apply settings: {e}"),
                        });
                    }
                    StateUpdate::Updates(_) => continue,
                }
                changed = true;
            }
            while let Ok(update) = health.try_recv() {
                if let StateUpdate::Full(state) = update {
                    page.inner.known.borrow_mut().health = Some(state.reliability.clone());
                    changed = true;
                }
            }
            ticks.set(ticks.get() + 1);
            if ticks.get() % 120 == 0 {
                page.load();
            }
            if changed || ticks.get() % 4 == 0 {
                page.render();
            }
            glib::ControlFlow::Continue
        });
    }

    /// Reads the log, the setting values and the rest, off the main thread.
    fn load(&self) {
        let (inner, privacy, machine) = (self.inner.clone(), self.inner.privacy.clone(), self.inner.machine.clone());
        glib::spawn_future_local(async move {
            let read = move || {
                let values: Vec<_> = ["dns", "mac", "hostname", "ipv6"].into_iter().map(|k| (k, privacy.values(k))).collect();
                (privacy.events(), values, machine.read())
            };
            if let Ok((events, values, computer)) = gio::spawn_blocking(read).await {
                {
                    let mut known = inner.known.borrow_mut();
                    known.events = Some(events);
                    known.values = values;
                    known.computer = computer;
                }
                Overview { inner }.render();
            }
        });
    }

    fn act(&self, act: Act) {
        let root = &self.inner.root;
        match act {
            Act::Open(address) => {
                let _ = root.activate_action("app.show-page", Some(&address.to_variant()));
            }
            Act::Files => {
                let home = gio::File::for_path(glib::home_dir()).uri();
                if gio::AppInfo::launch_default_for_uri(&home, gio::AppLaunchContext::NONE).is_err() {
                    self.say("Files did not open.");
                }
            }
            Act::Reapply => {
                let Some(to) = self.inner.sender.borrow().clone() else { return };
                self.inner.privacy.reapply(to);
                self.say("Re-applying settings.");
            }
            Act::Restart => {
                let weak = Rc::downgrade(&self.inner);
                nizho_update::restart::ask(root.root().and_downcast::<gtk4::Window>(), move |why| {
                    if let Some(inner) = weak.upgrade() {
                        Overview { inner }.say(why);
                    }
                });
            }
        }
    }

    fn say(&self, words: &str) {
        self.inner.known.borrow_mut().said = Some(words.into());
        nizho_shell_common::announce(&self.inner.root, words);
        self.render();
    }

    fn shape(&self) -> Shape {
        // Before the first layout the window has no width yet; the size it opens at stands in.
        let window = self.inner.root.root().map_or(0, |r| match r.width() {
            0 => r.downcast_ref::<gtk4::Window>().map_or(0, |w| w.default_width()),
            width => width,
        });
        let height = self.inner.scroll.vadjustment().page_size() as i32;
        let width = self.inner.scroll.hadjustment().page_size() as i32;
        Shape { folded: window > 0 && window < crate::split::folds_below(), wide: window >= 1500, width, height }
    }

    pub fn render(&self) {
        let inner = &self.inner;
        let shape = self.shape();
        let now = now_secs();
        let full = model(&inner.known.borrow(), now);
        let checked = full.checked.clone();
        let ages: Vec<String> = full.parts.iter().map(|p| p.age.clone()).collect();
        let same = inner.shown_as.borrow().as_ref().is_some_and(|(m, s)| *s == shape && *m == still(model(&inner.known.borrow(), now)));
        if !same {
            let focus = parts::focused_name(&inner.root);
            inner.ages.borrow_mut().clear();
            self.build(&full, shape);
            inner.shown_as.replace(Some((still(model(&inner.known.borrow(), now)), shape)));
            if let Some(name) = focus {
                parts::focus_named(inner.root.upcast_ref(), &name);
            }
        }
        for (which, label) in inner.ages.borrow().iter() {
            let text = if *which == usize::MAX { &checked } else { &ages[*which] };
            if label.text() != *text {
                label.set_text(text);
            }
        }
    }

    fn build(&self, model: &Model, shape: Shape) {
        let inner = &self.inner;
        for column in [&inner.left, &inner.right] {
            while let Some(child) = column.first_child() {
                column.remove(&child);
            }
        }
        let side = shape.side();
        inner.left_bar.set_show_end_title_buttons(shape.folded);
        inner.right_bar.set_visible(!shape.folded);
        inner.right_bar.set_width_request(side);
        inner.side.set_visible(!shape.folded);
        inner.side.set_maximum_size(side.max(1));
        inner.side.set_tightening_threshold(side.max(1));
        inner.side.set_width_request(side);
        inner.right.set_width_request(side);
        if side > 0 { inner.side.add_css_class("ov-side") } else { inner.side.remove_css_class("ov-side") }

        let left = &inner.left;
        left.set_margin_start(24);
        left.set_margin_end(24);
        left.set_margin_bottom(24);
        let width = (shape.width - side - 48).max(312);
        let narrow = width < 500;
        left.set_margin_top(if model.alerts.is_empty() { 8 } else { 16 });
        if !model.alerts.is_empty() {
            self.build_alerts(model, shape, narrow);
        }
        left.append(&self.head(model, shape));
        for s in &model.settings {
            left.append(&self.setting(s, shape, width));
        }
        left.append(&rule());
        let alerting = !model.alerts.is_empty();
        let shown = if alerting { if shape.wide { 2 } else { 0 } } else if shape.wide { 4 } else { 3 };
        let gap = if shape.wide { 32 } else { 26 };
        let height = if shape.wide { 48 } else { 42 };
        // A narrow window leaves out what the still of it leaves out.
        if !shape.folded && shown > 0 && !model.changes.is_empty() {
            left.append(&group("Latest changes", gap));
            for (n, c) in model.changes.iter().take(shown).enumerate() {
                let line = gtk4::Box::new(Orientation::Horizontal, 12);
                let name = text(&c.name, "ov-name");
                name.set_size_request((f64::from(width) * if width < 700 { 0.42 } else { 0.52 }) as i32 - 12, -1);
                let what = text(&c.what, "ov-dim");
                what.set_hexpand(true);
                let when = text(&c.when, "ov-dim");
                when.set_xalign(1.0);
                line.append(&name);
                line.append(&what);
                line.append(&when);
                left.append(&self.row(&line, height, &format!("k:change{n}"), &format!("{}, {}, {}", c.name, c.what, c.when), Act::Open("Privacy/activity")));
            }
            left.append(&rule());
        }
        if let Some([phone, remote]) = model.home.as_ref().filter(|_| !shape.folded && !alerting) {
            left.append(&group("Home network access", gap));
            for ((key, name, address), value) in HOME_ROWS.into_iter().zip([phone, remote]) {
                let line = gtk4::Box::new(Orientation::Horizontal, 12);
                let label = text(name, "ov-name");
                label.set_hexpand(true);
                line.append(&label);
                line.append(&text(value, "ov-dim"));
                left.append(&self.row(&line, height, key, &format!("{name}, {value}"), Act::Open(address)));
            }
            left.append(&rule());
        }

        if shape.folded {
            let column = gtk4::Box::new(Orientation::Vertical, 0);
            column.set_margin_top(28);
            for (n, part) in model.parts.iter().enumerate() {
                if n > 0 {
                    column.append(&spacer(48));
                }
                column.append(&self.part(n, part, None, false));
            }
            left.append(&column);
        } else {
            inner.right.append(&self.side_column(model, shape));
        }
    }

    /// The right column with the tallest lines that leave room between the parts;
    /// without that room the lines fold into one sentence each.
    fn side_column(&self, model: &Model, shape: Shape) -> gtk4::Box {
        let room = shape.height - 10 - 16;
        let width = shape.side() - 56;
        let more = shape.wide || !self.inner.known.borrow().has_battery;
        let mut chosen = None;
        for fact_height in [Some(48), Some(44), Some(40), Some(36), None] {
            self.inner.ages.borrow_mut().retain(|a| a.0 == usize::MAX);
            let parts: Vec<gtk4::Widget> = model.parts.iter().enumerate().map(|(n, p)| self.part(n, p, fact_height, more)).collect();
            let needed: i32 = parts.iter().map(|w| w.measure(Orientation::Vertical, width).1).sum();
            let gaps = parts.len().saturating_sub(1).max(1) as i32;
            let fits = needed + 48 * gaps <= room;
            if fits || fact_height.is_none() {
                chosen = Some((parts, ((room - needed) / gaps).clamp(32, 80) / 2 * 2));
                break;
            }
        }
        let (parts, gap) = chosen.expect("the folded column is always chosen");
        let column = gtk4::Box::new(Orientation::Vertical, 0);
        column.set_margin_start(28);
        column.set_margin_end(28);
        column.set_margin_top(10);
        column.set_margin_bottom(16);
        for (n, part) in parts.iter().enumerate() {
            if n > 0 {
                column.append(&spacer(gap));
            }
            column.append(part);
        }
        column
    }

    fn build_alerts(&self, model: &Model, shape: Shape, narrow: bool) {
        let left = &self.inner.left;
        let head = gtk4::Box::new(Orientation::Horizontal, 16);
        let decide = model.alerts.iter().filter(|a| a.decide).count();
        head.append(&if decide == model.alerts.len() { parts::icon("ring", 28, "ic") } else { parts::icon("warning-circle", 28, "ic-warn") });
        let title = heading(&alerts_title(model.alerts.len() - decide, decide), "ov-h26");
        head.append(&title);
        head.set_margin_bottom(16);
        left.append(&head);
        let height = if narrow { 88 } else if shape.wide { 72 } else { 64 };
        for (i, a) in model.alerts.iter().enumerate() {
            let line = gtk4::Box::new(Orientation::Horizontal, 16);
            line.add_css_class("ov-line");
            line.set_height_request(height);
            line.append(&parts::icon(a.icon, 20, "ic"));
            let words = gtk4::Box::new(Orientation::Vertical, 2);
            words.set_valign(Align::Center);
            words.set_hexpand(true);
            words.set_margin_start(8);
            words.set_margin_top(8);
            words.set_margin_bottom(8);
            words.append(&wrapping(if narrow { &a.short } else { &a.title }, "ov-name"));
            if !a.sub.is_empty() {
                words.append(&wrapping(&a.sub, "ov-t12"));
            }
            line.append(&words);
            let button = parts::button(a.button, if i == 0 { parts::Kind::Ink } else { parts::Kind::Quiet }, None);
            button.set_widget_name(&format!("k:alert{i}"));
            button.update_property(&[Property::Description(&format!("{}. {}", a.title, a.sub))]);
            let (weak, act) = (Rc::downgrade(&self.inner), a.act);
            button.connect_clicked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    Overview { inner }.act(act);
                }
            });
            line.append(&button);
            left.append(&line);
        }
        left.append(&rule());
        if let Some(said) = &model.said {
            let said = wrapping(said, "ov-t12");
            said.set_margin_top(8);
            left.append(&said);
        }
        left.append(&spacer_plain(if shape.wide { 32 } else { 24 }));
    }

    fn head(&self, model: &Model, shape: Shape) -> gtk4::Button {
        let line = gtk4::Box::new(Orientation::Horizontal, 16);
        line.append(&parts::icon(model.head_icon, 28, "ic-hi"));
        let words = gtk4::Box::new(Orientation::Vertical, 0);
        words.set_hexpand(true);
        words.set_valign(Align::Center);
        words.append(&text("Privacy", "ov-t13"));
        let small = !model.alerts.is_empty() && !shape.wide;
        words.append(&wrapping(&model.head, if small { "ov-h20" } else { "ov-h26" }));
        let checked = wrapping(&model.checked, "ov-t12");
        self.inner.ages.borrow_mut().push((usize::MAX, checked.clone()));
        words.append(&checked);
        line.append(&words);
        line.append(&parts::icon("caret-right", 18, "ic"));
        let height = if model.alerts.is_empty() || shape.wide { 90 } else { 76 };
        let button = self.row(&line, height, "k:privacy", &format!("Privacy, {}. {}", model.head, model.checked), Act::Open("Privacy"));
        button.add_css_class("plain");
        button
    }

    fn setting(&self, s: &Setting, shape: Shape, width: i32) -> gtk4::Button {
        let line = gtk4::Box::new(Orientation::Horizontal, 24);
        line.append(&parts::icon(s.icon, 20, "ic"));
        let words = gtk4::Box::new(Orientation::Vertical, 1);
        words.set_valign(Align::Center);
        words.set_hexpand(true);
        words.set_margin_top(4);
        words.set_margin_bottom(4);
        let name = wrapping(s.name, "ov-name");
        words.append(&name);
        if shape.wide || s.changed.is_some() {
            let does = wrapping(s.changed.unwrap_or(s.does), "ov-t12");
            does.set_lines(2);
            does.set_ellipsize(pango::EllipsizeMode::End);
            words.append(&does);
        }
        line.append(&words);
        let end = gtk4::Box::new(Orientation::Horizontal, 16);
        let value = text(&s.value, if s.attention { "ov-warnword" } else { "ov-dim" });
        value.set_ellipsize(pango::EllipsizeMode::None);
        // A value that would come closer than 24 px to the name is left out.
        let space = width - 44 - 34 - 24;
        let measure = |words: &str| self.inner.root.create_pango_layout(Some(words)).pixel_size().0;
        // The names are set a little heavier than the text they are measured with.
        let needs = measure(s.name) * 21 / 20 + measure(&s.value);
        if !s.value.is_empty() && (needs <= space || s.attention) {
            end.append(&value);
        }
        // The tick and the warning are said in the row's own name.
        let mark = if s.attention { Some(("warning-circle", "ic-warn")) } else if s.changed.is_some() { Some(("ring", "ic")) } else if s.in_place { Some(("check", "ic-ok")) } else { None };
        if let Some((icon, class)) = mark {
            end.append(&parts::icon(icon, 18, class));
        }
        line.append(&end);
        let state = if s.in_place { "Configured" } else { s.changed.unwrap_or_default() };
        let spoken: Vec<&str> = [s.name, s.value.as_str(), state].into_iter().filter(|w| !w.is_empty()).collect();
        let height = if shape.wide { 74 } else if s.changed.is_some() { 56 } else { 46 };
        self.row(&line, height, &format!("k:{}", s.key), &spoken.join(", "), Act::Open(privacy_address(s.key)))
    }

    /// One row of the left column: the whole of it opens something.
    fn row(&self, line: &gtk4::Box, height: i32, name: &str, spoken: &str, act: Act) -> gtk4::Button {
        line.set_height_request(height);
        let button = gtk4::Button::builder().child(line).build();
        button.add_css_class("ov-row");
        button.set_widget_name(name);
        button.update_property(&[Property::Label(spoken)]);
        let weak = Rc::downgrade(&self.inner);
        button.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Overview { inner }.act(act);
            }
        });
        button
    }

    /// One part of the right column. `facts` is the height of a fact line; None folds them.
    fn part(&self, n: usize, part: &Part, facts: Option<i32>, more: bool) -> gtk4::Widget {
        // The longer lists are for a wide window, or where there is no Battery part.
        let listed: Vec<&(&'static str, String)> = part.facts.iter()
            .filter(|f| more || !(part.name == "Free space" || f.0 == "Full charge holds"))
            .collect();
        let column = gtk4::Box::new(Orientation::Vertical, 0);
        let top = gtk4::Box::new(Orientation::Horizontal, 10);
        top.append(&parts::icon(part.icon, 20, "ic"));
        let name = text(part.name, "ov-t13");
        name.set_hexpand(true);
        top.append(&name);
        // Folded, only Health has room for its age beside the name.
        if part.name == "Health" || facts.is_some() {
            let age = text(&part.age, "ov-t12");
            self.inner.ages.borrow_mut().push((n, age.clone()));
            top.append(&age);
        }
        top.append(&parts::icon(if part.open == Act::Files { "arrow-square-out" } else { "caret-right" }, 18, "ic"));
        column.append(&top);
        let big = matches!(part.name, "Battery" | "Free space");
        let headline = wrapping(&part.headline, if big { "ov-h26" } else { "ov-h20" });
        headline.set_margin_top(2);
        headline.set_margin_bottom(2);
        column.append(&headline);
        match &part.extra {
            Extra::None => {}
            Extra::Bar(share, mark) => column.append(&bar(*share, *mark)),
            Extra::Three(values) => {
                let three = gtk4::Box::new(Orientation::Horizontal, 8);
                three.set_homogeneous(true);
                for (name, value) in values {
                    let one = gtk4::Box::new(Orientation::Vertical, 0);
                    let value = wrapping(value, "ov-value");
                    // "No sensor reading" may break anywhere: kept together, its end is wider than a third of the column.
                    value.set_attributes(None);
                    one.append(&value);
                    one.append(&text(name, "ov-t12"));
                    three.append(&one);
                }
                three.set_margin_top(4);
                column.append(&three);
            }
        }
        match facts.filter(|_| !listed.is_empty()) {
            Some(height) => {
                let list = gtk4::Box::new(Orientation::Vertical, 0);
                list.set_margin_top(6);
                for (name, value) in listed {
                    let line = gtk4::Box::new(Orientation::Horizontal, 12);
                    line.add_css_class("ov-line");
                    line.set_height_request(height);
                    let key = wrapping(name, "ov-name");
                    key.set_hexpand(true);
                    line.append(&key);
                    let value = wrapping(value, "ov-dim");
                    value.set_xalign(1.0);
                    value.set_justify(gtk4::Justification::Right);
                    let chars = value.text().chars().count().min(22) as i32;
                    value.set_width_chars(chars);
                    value.set_max_width_chars(chars);
                    value.set_hexpand(false);
                    line.append(&value);
                    list.append(&line);
                }
                column.append(&list);
            }
            None => {
                // Folded, the age of the update status moves into its sentence.
                let words = match part.name {
                    "Updates" if facts.is_none() => format!("{} {}", part.age, part.line).trim().to_string(),
                    _ => part.line.clone(),
                };
                if !words.is_empty() {
                    let line = wrapping(&words, "ov-t12");
                    line.set_margin_top(4);
                    column.append(&line);
                }
            }
        }
        let button = gtk4::Button::builder().child(&column).build();
        button.add_css_class("ov-row");
        button.add_css_class("plain");
        button.set_widget_name(&format!("k:part-{}", part.name));
        button.update_property(&[Property::Label(&part.spoken())]);
        let (weak, act) = (Rc::downgrade(&self.inner), part.open);
        button.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Overview { inner }.act(act);
            }
        });
        button.upcast()
    }
}

fn privacy_address(key: &str) -> &'static str {
    match key {
        "dns" => "Privacy/dns",
        "mac" => "Privacy/mac",
        "hostname" => "Privacy/hostname",
        "ipv6" => "Privacy/ipv6",
        "sandbox" => "Privacy/sandbox",
        _ => "Privacy/firewall",
    }
}

fn text(words: &str, class: &str) -> gtk4::Label {
    let label = parts::label(words, class);
    label.set_valign(Align::Center);
    label
}

fn wrapping(words: &str, class: &str) -> gtk4::Label {
    let label = parts::paragraph(words, class);
    // It takes the width it is given instead of asking for its one-line length.
    label.set_max_width_chars(1);
    label.set_hexpand(true);
    label
}

fn heading(words: &str, class: &str) -> gtk4::Label {
    let label = gtk4::Label::builder().label(words).xalign(0.0).wrap(true).accessible_role(gtk4::AccessibleRole::Heading).build();
    label.add_css_class(class);
    label
}

fn group(words: &str, above: i32) -> gtk4::Label {
    let label = heading(words, "ov-group");
    label.set_margin_top(above);
    label.set_margin_bottom(10);
    label
}

fn rule() -> gtk4::Box {
    let line = gtk4::Box::new(Orientation::Horizontal, 0);
    line.add_css_class("ov-rule");
    line
}

fn spacer_plain(height: i32) -> gtk4::Box {
    let space = gtk4::Box::new(Orientation::Vertical, 0);
    space.set_height_request(height);
    // The line inside asks to fill; the space itself must not.
    space.set_vexpand(false);
    space
}

/// Room between two parts, with a line in the middle.
fn spacer(height: i32) -> gtk4::Box {
    let space = spacer_plain(height);
    let line = rule();
    line.set_vexpand(true);
    line.set_valign(Align::Center);
    space.append(&line);
    space
}

/// A level: the share filled, and a mark where charging stops.
fn bar(share: f64, mark: Option<f64>) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::builder().content_height(14).hexpand(true).accessible_role(gtk4::AccessibleRole::Presentation).build();
    area.set_draw_func(move |area, cairo, width, _| {
        let paint = |name: &str, x: f64, y: f64, w: f64, h: f64, radius: f64| {
            #[allow(deprecated)]
            let Some(colour) = area.style_context().lookup_color(name) else { return };
            cairo.set_source_rgba(colour.red().into(), colour.green().into(), colour.blue().into(), colour.alpha().into());
            let r = radius.min(w / 2.0);
            let quarter = std::f64::consts::FRAC_PI_2;
            cairo.new_sub_path();
            cairo.arc(x + w - r, y + r, r, -quarter, 0.0);
            cairo.arc(x + w - r, y + h - r, r, 0.0, quarter);
            cairo.arc(x + r, y + h - r, r, quarter, 2.0 * quarter);
            cairo.arc(x + r, y + r, r, 2.0 * quarter, 3.0 * quarter);
            let _ = cairo.fill();
        };
        let width = f64::from(width);
        paint("border_emph", 0.0, 4.0, width, 6.0, 3.0);
        paint("text_lo", 0.0, 4.0, (width * share.clamp(0.0, 1.0)).round().max(6.0), 6.0, 3.0);
        if let Some(mark) = mark {
            paint("text_hi", (width * mark).round(), 0.0, 2.0, 14.0, 0.0);
        }
    });
    area
}

/// Reads for the side bar: right before the page is first shown, and while it is not shown.
/// `tell` is called only when something changed. The window says through the function that comes back
/// whether a person can see it: nothing is read before it says yes or while it says no, and when it
/// says yes again everything is read at once.
pub fn watch_side(privacy: Arc<dyn privacy::Backend>, machine: Arc<dyn Machine>, tell: impl Fn(&AtTheSide) + 'static) -> impl Fn(bool) {
    let (to, from) = mpsc::channel();
    privacy.watch(to);
    let known = Rc::new(RefCell::new(Known::default()));
    let told = RefCell::new(AtTheSide::default());
    let show = {
        let known = known.clone();
        Rc::new(move || {
            let now = at_the_side(&known.borrow(), now_secs());
            if *told.borrow() != now {
                tell(&now);
                told.replace(now);
            }
        })
    };
    let read = {
        let (known, show) = (known.clone(), show.clone());
        move || {
            let (known, machine, show) = (known.clone(), machine.clone(), show.clone());
            glib::spawn_future_local(async move {
                if let Ok(computer) = gio::spawn_blocking(move || machine.read()).await {
                    known.borrow_mut().computer = computer;
                    show();
                }
            });
        }
    };
    let take = Rc::new(move || {
        while let Ok(update) = from.try_recv() {
            if let StateUpdate::Full(state) = update {
                let mut known = known.borrow_mut();
                known.health = Some(state.reliability.clone());
                known.state = Some(*state);
            }
        }
        show();
    });
    let clock: RefCell<Option<glib::SourceId>> = RefCell::new(None);
    move |seen| {
        nizho_dashboard::dbus::set_seen(seen);
        match (seen, clock.take()) {
            (true, None) => {
                read();
                // The privacy service's answer comes in a moment: not a second later.
                glib::timeout_add_local_once(std::time::Duration::from_millis(250), { let take = take.clone(); move || take() });
                let (read, take, ticks) = (read.clone(), take.clone(), Cell::new(0u32));
                clock.replace(Some(glib::timeout_add_seconds_local(1, move || {
                    ticks.set(ticks.get() + 1);
                    if ticks.get() % 30 == 0 {
                        read();
                    }
                    take();
                    glib::ControlFlow::Continue
                })));
            }
            (false, Some(running)) => running.remove(),
            (_, as_it_was) => { clock.replace(as_it_was); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nizho_shell_common::{DnsStatus, SandboxStatus};
    use nizho_update::status::Deployment;

    const NOW: u64 = 1_800_000_000;

    /// Counts how often the computer is read, and gives the charge a test has set.
    #[derive(Default)]
    struct Counted {
        reads: std::sync::atomic::AtomicU32,
        percent: std::sync::atomic::AtomicU32,
    }

    impl Machine for Counted {
        fn has_battery(&self) -> bool {
            true
        }
        fn read(&self) -> Computer {
            use std::sync::atomic::Ordering::SeqCst;
            self.reads.fetch_add(1, SeqCst);
            Computer { battery: Some(Battery { percent: Some(self.percent.load(SeqCst).into()), ..Default::default() }), ..Default::default() }
        }
    }

    /// A privacy service that says nothing.
    struct Silent;

    impl privacy::Backend for Silent {
        fn watch(&self, _: mpsc::Sender<StateUpdate>) {}
        fn reapply(&self, _: mpsc::Sender<StateUpdate>) {}
        fn networks(&self) -> nizho_dashboard::dns::Nets { unimplemented!() }
        fn choose_dns(&self, _: nizho_dashboard::dns::DnsMode, _: &nizho_dashboard::dns::Net) -> Result<(), String> { unimplemented!() }
        fn use_default_name(&self) -> Result<(), String> { unimplemented!() }
        fn choose_again(&self, _: &str, _: Option<&nizho_dashboard::dns::Net>) -> Result<(), String> { unimplemented!() }
        fn forget_choice(&self, _: &str, _: &str) -> Result<(), String> { unimplemented!() }
        fn use_temporary_addresses(&self, _: &nizho_dashboard::dns::Net) -> Result<(), String> { unimplemented!() }
        fn close_ports(&self) -> Result<(), String> { unimplemented!() }
        fn open_ports(&self) -> Result<(), String> { unimplemented!() }
        fn keep_open(&self, _: &[String]) -> Result<(), String> { unimplemented!() }
        fn events(&self) -> Result<Vec<LogEvent>, String> { unimplemented!() }
        fn values(&self, _: &str) -> Vec<(String, String)> { unimplemented!() }
        fn apps(&self) -> Arc<dyn crate::permissions::Backend> { unimplemented!() }
    }

    #[test]
    fn the_side_bar_is_read_only_while_the_window_is_seen_and_at_once_when_it_comes_back() {
        use std::sync::atomic::Ordering::SeqCst;
        use std::time::{Duration, Instant};
        let context = glib::MainContext::default();
        let _mine = context.acquire().expect("no other test uses the main loop");
        // Runs the main loop for this long and counts what it had to do.
        let spin = |for_ms: u64| {
            let (end, mut done) = (Instant::now() + Duration::from_millis(for_ms), 0);
            while Instant::now() < end {
                if context.iteration(false) { done += 1 } else { std::thread::sleep(Duration::from_millis(5)) }
            }
            done
        };
        let machine = Arc::new(Counted::default());
        machine.percent.store(80, SeqCst);
        let told = Rc::new(RefCell::new(Vec::new()));
        let seen = watch_side(Arc::new(Silent), machine.clone(), { let told = told.clone(); move |now| told.borrow_mut().push(now.battery.clone()) });

        // A window that nobody sees yet: nothing is read, and no clock runs.
        seen(false);
        assert_eq!(spin(2300), 0, "the main loop had work although the window is not seen");
        assert_eq!(machine.reads.load(SeqCst), 0);
        assert!(told.borrow().is_empty());

        // Seen: read at once, and again every thirty seconds (not waited for here).
        seen(true);
        spin(400);
        assert_eq!(machine.reads.load(SeqCst), 1);
        assert_eq!(told.borrow().last(), Some(&Some("80%".to_string())));
        seen(true);
        spin(100);
        assert_eq!(machine.reads.load(SeqCst), 1, "saying it twice read twice");
        // GLib may let a clock of whole seconds start up to a second late.
        assert!((0..8).any(|_| spin(500) > 0), "the clock runs while the window is seen");

        // Hidden while the value changes: nothing is done; back: the new value at once.
        seen(false);
        spin(300);
        machine.percent.store(41, SeqCst);
        assert_eq!(spin(2300), 0, "the main loop had work while the window was hidden");
        assert_eq!(machine.reads.load(SeqCst), 1);
        assert_eq!(told.borrow().len(), 1);
        seen(true);
        spin(400);
        assert_eq!(machine.reads.load(SeqCst), 2);
        assert_eq!(told.borrow().last(), Some(&Some("41%".to_string())));
        seen(false);
        nizho_dashboard::dbus::set_seen(true);      // as other tests of this program expect it
    }

    fn state() -> DashboardState {
        DashboardState {
            available: true,
            dns_status: DnsStatus::Encrypted,
            mac_randomization: true,
            hostname_privacy: true,
            ipv6_privacy: true,
            firewall: true,
            sandbox_status: SandboxStatus::Active,
            browser_sandbox: BrowserSandbox::Persistent,
            last_check: NOW - 12,
            ..Default::default()
        }
    }

    fn status() -> UpdateStatus {
        let d = Deployment { version: Some("44.1".into()), image: None, download_only: false };
        UpdateStatus { installed: d, staged: None, restart_needed: false, rollback_available: true, rollback_queued: false, read_only: false, available: None, next_digest: None, previous_digest: None, newest_built: None, running_digest: None, running_built: None, previous_built: None, waiting_built: None, older: None }
    }

    fn known(free: u64) -> Known {
        Known {
            state: Some(state()),
            computer: Computer { updates: Some(Ok((status(), SystemTime::UNIX_EPOCH))), space: Some((free, 476_000_000_000)), ..Default::default() },
            ..Default::default()
        }
    }

    #[test]
    fn an_older_version_is_not_called_an_update() {
        let words = "An older version is offered: 44.0. This can happen when an update was taken back.";
        let mut u = status();
        u.older = Some(words.into());
        u.available = Some("sha256:0".into());
        let mut k = known(148_200_000_000);
        k.computer.updates = Some(Ok((u.clone(), SystemTime::UNIX_EPOCH)));
        let m = model(&k, NOW);
        assert_eq!((m.parts[0].headline.as_str(), m.parts[0].line.as_str()), ("An older version can be downloaded", words));
        (u.restart_needed, u.available) = (true, None);
        k.computer.updates = Some(Ok((u, SystemTime::UNIX_EPOCH)));
        let m = model(&k, NOW);
        assert_eq!((m.parts[0].headline.as_str(), m.parts[0].line.as_str()), ("Restart to use an older version", words));
        assert!(m.alerts.iter().any(|a| a.title == "An older version waits for a restart"));
        assert!(m.alerts.iter().all(|a| !a.title.contains("update")));
    }
    #[test]
    fn a_day_with_nothing_wrong() {
        let m = model(&known(148_200_000_000), NOW);
        assert!(m.alerts.is_empty());
        assert_eq!((m.head_icon, m.head.as_str(), m.checked.as_str()), ("shield-check", "6 of 6 settings in place", "Checked 12 s ago."));
        assert_eq!(m.settings[5].value, "Incoming connections rejected");
        let updates = &m.parts[0];
        assert_eq!(updates.headline, "No update downloaded");
        assert!(!format!("{m:?}").contains("up to date"));
        let space = m.parts.last().unwrap();
        assert_eq!((space.headline.as_str(), space.line.as_str()), ("148 GB free", "328 of 476 GB used, on the disk with your files."));
        assert!(m.parts.iter().all(|p| p.name != "Battery"), "no battery, no part");
    }

    #[test]
    fn the_version_someone_went_back_from_is_not_offered_as_an_update() {
        let mut k = known(148_200_000_000);
        k.computer.updates = Some(Ok((UpdateStatus { available: Some("sha256:2".into()), ..status() }, SystemTime::UNIX_EPOCH)));
        assert_eq!(model(&k, NOW).parts[0].headline, "An update can be downloaded");
        k.computer.left = nizho_update::status::parse_left(r#"{"left":{"digest":"sha256:2"}}"#);
        assert_eq!(model(&k, NOW).parts[0].headline, "No update downloaded");
    }

    /// The disk of the laptop where General said 34 GB and this page 33.
    #[test]
    fn the_disk_is_as_large_as_general_says_and_the_numbers_add_up() {
        let (free, size) = (20_400_000_000, 33_750_000_000);
        let part = space_part(Some((free, size)), true);
        assert_eq!(part.headline, "20 GB free");
        assert_eq!(part.facts, [("Used", "14 GB".to_string()), ("Space for Nizho and your files", "34 GB".into())]);
        assert_eq!(part.line, "14 of 34 GB used, on the disk with your files.");
        for (free, size) in [(0, 1), (400_000_000, 499_999_999), (33_749_999_999, 33_750_000_000), (999_999_999, 256_060_514_304)] {
            let (f, used, s) = more::gigabytes(free, size);
            assert_eq!(f + used, s, "{free} of {size}");
        }
    }

    #[test]
    fn the_ipv6_line_is_about_the_cards_and_not_the_default() {
        let line = |cards: &[(&str, &str)]| {
            let mut k = known(148_000_000_000);
            k.values.retain(|v| v.0 != "ipv6");
            let all = [&[("Default for new connections", "Temporary address preferred")], cards].concat();
            k.values.push(("ipv6", all.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect()));
            model(&k, NOW).settings.into_iter().find(|s| s.key == "ipv6").unwrap().value
        };
        assert_eq!(line(&[("Wi-Fi (wlan0)", "Temporary address present")]), "Temporary address present");
        // One card without is not hidden behind another.
        assert_eq!(line(&[("Wi-Fi (wlan0)", "Temporary address present"), ("Cable (eth0)", "No temporary address")]), "No temporary address");
        assert_eq!(line(&[("Cable (eth0)", "No IPv6 address from this network"), ("Wi-Fi (wlan0)", "Temporary address present")]), "Temporary address present");
        assert_eq!(line(&[("Wi-Fi (wlan0)", "Not read")]), "");
        assert_eq!(line(&[]), "");
    }

    #[test]
    fn the_firewall_line_fits_and_names_what_can_be_open() {
        let m = model(&known(148_000_000_000), NOW);
        let does = m.settings.iter().find(|s| s.key == "firewall").unwrap().does;
        assert_eq!(does, "Rejects connections from other computers, except to ports that you or another program opened.");
    }

    #[test]
    fn under_ten_gigabytes_is_little_space() {
        assert!(model(&known(LITTLE_SPACE), NOW).alerts.is_empty());
        let m = model(&known(LITTLE_SPACE - 1), NOW);
        assert_eq!(m.alerts[0].short, "Little space left");
        assert!(m.alerts[0].sub.starts_with("9 GB free of 476 GB."));
    }

    #[test]
    fn what_cannot_be_read_is_left_out_not_guessed() {
        let m = model(&Known { has_battery: true, computer: Computer { updates: Some(Err("x".into())), ..Default::default() }, ..Default::default() }, NOW);
        assert_eq!(m.head, "Checking…");
        assert_eq!(m.head_icon, "shield-warning");
        assert!(m.alerts.is_empty() && m.changes.is_empty() && m.home.is_none());
        let words: Vec<&str> = m.parts.iter().map(|p| p.headline.as_str()).collect();
        assert_eq!(words, ["Update status not read", "Battery not read", "Checking system health…", "Free space not read"]);
        assert!(m.parts[1].facts.is_empty() && m.parts[1].line.is_empty());
        // A battery that says nothing about time or wear gets no such lines.
        let part = battery_part(Some(&Battery { percent: Some(72.0), state: 2, ..Default::default() }), true);
        assert_eq!((part.headline.as_str(), part.line.as_str(), part.facts.len()), ("72%", "On battery.", 0));
    }

    #[test]
    fn an_old_check_shows_no_value_and_no_tick() {
        let mut k = known(148_000_000_000);
        k.state.as_mut().unwrap().last_check = NOW - 600;
        k.values = vec![("hostname", vec![("Saved name".into(), "nizho".into())])];
        let m = model(&k, NOW);
        assert!(m.settings.iter().all(|s| !s.in_place && s.value == "Not recently checked"), "{:?}", m.settings);
        assert_eq!(m.head_icon, "shield-warning");
    }

    /// Off is said only after a check that was just made: the answers are those of the last check.
    #[test]
    fn home_access_opens_the_page_with_its_switch() {
        // the page's code that makes the group with the switch
        let main = include_str!("main.rs");
        let body = |name: &str| main.split(&format!("\nfn {name}(")).nth(1).unwrap().split("\n}\n").next().unwrap();
        for ((_, name, address), (page, group)) in HOME_ROWS.into_iter().zip([("page_devices", "phone_group("), ("page_advanced", "remote_login_group(")]) {
            let (there, _) = crate::address::resolve(address);
            assert_eq!(page, format!("page_{}", there.to_lowercase()), "{name}");
            assert!(body(page).contains(group), "{name} is not on {there}");
        }
    }

    #[test]
    fn an_old_check_does_not_say_that_home_access_is_off() {
        let home = |age: i64, phone: bool| {
            let mut k = known(148_000_000_000);
            let s = k.state.as_mut().unwrap();
            (s.phone_link_at_home, s.remote_login_at_home) = (phone, false);
            s.last_check = NOW.checked_add_signed(-age).unwrap();
            model(&k, NOW).home.unwrap()
        };
        assert_eq!(home(12, true), ["On", "Off"]);
        let at = |age: u64| activity::time_of(NOW - age);
        assert_eq!(home(600, true), [format!("Not checked since {}", at(600)), format!("Not checked since {}", at(600))]);
        assert_eq!(home(86_400, false)[1], format!("Not checked since yesterday, {}", at(86_400)));
        assert!(home(3 * 86_400, false)[1].contains(" January 2027, "), "{:?}", home(3 * 86_400, false));
        // A clock that was set back tells no time.
        assert_eq!(home(-600, false)[1], "Not confirmed");
        // On, and somebody closed its port.
        let mut k = known(148_000_000_000);
        let s = k.state.as_mut().unwrap();
        (s.firewall, s.last_check) = (true, NOW - 12);
        s.settings = vec![[("id", "firewall"), ("for", "Remote login"), ("zones", "home"), ("in_use", "closed"), ("chosen", "yes")].map(|(k, v)| (k.to_string(), v.to_string())).into()];
        let m = model(&k, NOW);
        assert_eq!((m.home.unwrap()[1].as_str(), m.alerts.iter().any(|a| a.title.contains("Firewall"))), ("On, port closed", false));
        assert_eq!(m.settings.iter().find(|s| s.key == "firewall").and_then(|s| s.changed), Some("Changed from default"));
    }

    #[test]
    fn the_battery_reads_in_words() {
        let b = Battery { percent: Some(72.4), state: 2, to_empty: 11_400, to_full: 0, capacity: Some(91.2), limit: Some(80) };
        let part = battery_part(Some(&b), true);
        assert_eq!(part.line, "On battery, about 3 h 10 min left. Stops charging at 80%.");
        assert_eq!(part.facts, [("Time left", "About 3 h 10 min".to_string()), ("Charging", "Stops at 80%".into()), ("Full charge holds", "91% of new".into())]);
        let charging = battery_part(Some(&Battery { state: 1, to_full: 2400, limit: None, ..b }), true);
        assert_eq!(charging.facts[0], ("Charging", "About 40 min to full".to_string()));
    }

    #[test]
    fn the_attention_list_keeps_its_order() {
        let mut k = known(6_000_000_000);
        k.state.as_mut().unwrap().mac_randomization = false;
        k.health = Some(ReliabilityState { available: true, health: "WARN".into(), summary: "Memory use is high.".into(), ..Default::default() });
        let mut s = status();
        s.restart_needed = true;
        s.staged = Some(Deployment { version: Some("44.2".into()), image: None, download_only: false });
        k.computer.updates = Some(Ok((s, SystemTime::UNIX_EPOCH)));
        let m = model(&k, NOW);
        let acts: Vec<Act> = m.alerts.iter().map(|a| a.act).collect();
        assert_eq!(acts, [Act::Reapply, Act::Open("Overview/health"), Act::Files, Act::Restart]);
        assert_eq!(m.alerts[0].title, "Private network address needs attention");
        assert!(m.alerts[3].sub.starts_with("44.2 starts after a restart."));
        assert_eq!(m.parts[0].headline, "Restart to finish an update");
        // The side bar's number is the number of lines in that list.
        assert_eq!(at_the_side(&k, NOW).attention, 4);
    }

    #[test]
    fn the_side_bar_says_only_what_was_read() {
        assert_eq!(at_the_side(&Known::default(), NOW), AtTheSide::default());
        let mut k = known(200_000_000_000);
        k.computer.battery = Some(Battery { percent: Some(72.4), state: 2, ..Default::default() });
        let mut s = status();
        s.installed = Deployment { version: Some("44.20261222.0".into()), image: None, download_only: false };
        k.computer.updates = Some(Ok((s.clone(), SystemTime::UNIX_EPOCH)));
        assert_eq!(at_the_side(&k, NOW), AtTheSide { attention: 0, battery: Some("72%".into()), version: Some("Nizho 44.20261222.0".into()) });
        // A version that is not known is not replaced by the image's address, and no charge by 0%.
        s.installed = Deployment { version: None, image: Some("example.invalid/nizho".into()), download_only: false };
        k.computer.updates = Some(Ok((s, SystemTime::UNIX_EPOCH)));
        k.computer.battery = Some(Battery { percent: None, state: 0, ..Default::default() });
        assert_eq!(at_the_side(&k, NOW), AtTheSide::default());
    }

    #[test]
    fn unencrypted_dns_that_was_allowed_is_no_alert_until_its_server_is_silent() {
        let mut k = known(148_000_000_000);
        k.state.as_mut().unwrap().dns_status = nizho_shell_common::DnsStatus::ForcedPlaintext;
        let m = model(&k, NOW);
        assert!(m.alerts.is_empty() && at_the_side(&k, NOW).attention == 0, "{:?}", m.alerts.iter().map(|a| &a.title).collect::<Vec<_>>());
        assert_eq!((m.head_icon, m.head.as_str()), ("shield-check", "5 of 6 in place, 1 changed"));
        assert_eq!((m.settings[0].value.as_str(), m.settings[0].in_place, m.settings[0].attention), ("Off on this network", false, false));
        k.state.as_mut().unwrap().settings = vec![[("id", "dns"), ("here", "allowed"), ("here_own", "10.0.2.53"), ("test", "failed")].map(|(k, v)| (k.to_string(), v.to_string())).into()];
        let m = model(&k, NOW);
        assert!(at_the_side(&k, NOW).attention == 1 && m.settings[0].attention);
        assert_eq!((m.alerts[0].title.as_str(), m.alerts[0].sub.as_str(), m.alerts[0].act), ("Encrypted DNS needs attention", "The DNS server used on this network did not answer Nizho's last test lookup.", Act::Open("Privacy/dns")));
        k.state.as_mut().unwrap().settings[0].insert("beside_vpn".into(), "yes".into());
        assert_eq!(model(&k, NOW).alerts[0].sub, "A VPN is on, but this network's own DNS server is asked too.");
        let first = &mut k.state.as_mut().unwrap().settings[0];
        first.remove("beside_vpn");
        first.insert("beside_network".into(), "yes".into());
        assert_eq!(model(&k, NOW).alerts[0].sub, "Nizho could not make sure that only one DNS server is asked.");
    }

    #[test]
    fn a_port_that_was_kept_is_a_change_and_one_that_was_not_is_an_alert() {
        let mut k = known(148_000_000_000);
        let port = |kept: &str| -> Vec<std::collections::HashMap<String, String>> { vec![[("id", "firewall"), ("in_use", "open"), ("port", "8080/tcp away"), ("ports", "8080/tcp"), ("chosen", kept), ("rest", "closed")].map(|(k, v)| (k.to_string(), v.to_string())).into()] };
        (k.state.as_mut().unwrap().firewall, k.state.as_mut().unwrap().settings) = (false, port("no"));
        let m = model(&k, NOW);
        assert_eq!((m.alerts[0].title.as_str(), m.alerts[0].sub.as_str(), m.alerts[0].act), ("Firewall needs attention", "A port is open that no switch in Settings opened.", Act::Open("Privacy/firewall")));
        assert_eq!(m.home.unwrap()[1], "Off");
        // Saved, and not open before the restart.
        let mut waits = port("no");
        waits[0].insert("in_use".into(), "closed".into());
        k.state.as_mut().unwrap().settings = waits;
        assert_eq!(model(&k, NOW).alerts[0].sub, "A port is set to open after the next restart, and no switch in Settings set that.");
        (k.state.as_mut().unwrap().firewall, k.state.as_mut().unwrap().settings) = (true, port("yes"));
        let m = model(&k, NOW);
        assert!(m.alerts.is_empty() && m.settings[5].value.is_empty());
        assert_eq!((m.head.as_str(), m.settings[5].changed), ("5 of 6 in place, 1 changed", Some("Changed from default")));
    }

    #[test]
    fn a_missing_choice_is_a_question_and_no_alarm() {
        let mut k = known(148_000_000_000);
        k.state.as_mut().unwrap().settings = vec![[("id", "hostname"), ("in_use", "nizho"), ("missing", "asha-laptop")].map(|(k, v)| (k.to_string(), v.to_string())).into()];
        let m = model(&k, NOW);
        assert_eq!((m.head_icon, m.head.as_str(), m.alerts.len(), at_the_side(&k, NOW).attention), ("ring", "5 of 6 in place, 1 to decide", 1, 0));
        let a = &m.alerts[0];
        assert_eq!((a.title.as_str(), a.sub.as_str(), a.button, a.act, a.decide), ("A choice of yours is missing", "Computer name: Nizho's own setting is used until you decide.", "Open", Act::Open("Privacy/hostname"), true));
        assert_eq!((m.settings[2].changed, m.settings[2].in_place, m.settings[2].attention), (Some("Your choice is missing"), false, false));
        // Not confirmed as well: one alert, about that.
        k.state.as_mut().unwrap().hostname_privacy = false;
        let m = model(&k, NOW);
        assert_eq!((m.head_icon, m.head.as_str(), m.alerts.len(), m.alerts[0].decide), ("shield-warning", "5 of 6 in place, 1 needs attention", 1, false));
        assert_eq!([(0, 1), (0, 2), (1, 0), (3, 0), (1, 1), (2, 1)].map(|(n, d)| alerts_title(n, d)),
            ["1 thing to decide", "2 things to decide", "1 thing needs attention", "3 things need attention", "1 thing needs attention, 1 to decide", "2 things need attention, 1 to decide"]);
    }

    #[test]
    fn the_log_is_said_in_short_words() {
        let event = |cat: &str, ev: &str| LogEvent { ts: NOW - 60, cat: cat.into(), ev: ev.into(), msg: "as logged".into() };
        assert_eq!(happened(&event("mac", "recovered")), "Setting confirmed again");
        assert_eq!(happened(&event("firewall", "put-back")), "Nizho put it back");
        assert_eq!(happened(&event("system", "started")), "Privacy service started");
        assert_eq!(happened(&event("system", "ready")), "as logged");
    }

    #[test]
    fn every_icon_this_page_names_is_shipped() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/hicolor/scalable/actions");
        for n in ["house", "heartbeat", "hard-drive", "shield-warning", "arrow-square-out", "shield-check", "battery-high", "ring"] {
            assert!(dir.join(format!("nizho-{n}-symbolic.svg")).is_file(), "{n}");
        }
    }
}
