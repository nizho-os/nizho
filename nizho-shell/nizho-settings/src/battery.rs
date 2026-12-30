//! Battery charge limit: reads UPower and shows what it reports; nothing else is claimed.
//! UPower 1.91 Device properties: ChargeThresholdSupported, ChargeThresholdSettingsSupported
//! (bitmask: 1 start, 2 end), ChargeStartThreshold, ChargeEndThreshold, ChargeThresholdEnabled;
//! method EnableChargeThreshold(b), guarded by polkit org.freedesktop.UPower.enable-charging-limit.

use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use std::collections::HashMap;

const DEST: &str = "org.freedesktop.UPower";
const DEVICE_IFACE: &str = "org.freedesktop.UPower.Device";

/// What UPower reports about charge limiting for one battery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChargeLimit {
    pub supported: bool,
    /// Bitmask: 1 = start threshold, 2 = end threshold.
    pub settings: u32,
    pub start: u32,
    pub end: u32,
    pub enabled: bool,
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    /// A plain row with no switch.
    Unsupported,
    Switch { active: bool, subtitle: String },
}

pub const UNSUPPORTED_TEXT: &str = "Nizho can't limit charging on this laptop.";
pub const UNREADABLE_TEXT: &str = "Couldn't read the charging state from the system.";
pub const TITLE: &str = "Limit charging";
pub const DENIED_TEXT: &str = "Couldn't change this: permission was not given.";

/// A threshold is usable when it is a percentage; UPower uses G_MAXUINT for "not set".
fn pct(v: u32) -> Option<u32> { (v <= 100).then_some(v) }

pub fn view(l: &ChargeLimit) -> View {
    if !l.supported {
        return View::Unsupported;
    }
    let end = if l.settings & 2 != 0 { pct(l.end) } else { None };
    let start = if l.settings & 1 != 0 { pct(l.start) } else { None };
    let mut s = match (end, l.enabled) {
        (Some(e), true) => format!("Stops charging at {e}%."),
        (Some(e), false) => format!("When on, stops charging at {e}%."),
        (None, _) => "The laptop's firmware chooses the limit.".to_string(),
    };
    if end.is_some() {
        if let Some(st) = start {
            s.push_str(&format!(" Starts again below {st}%."));
        }
    }
    View::Switch { active: l.enabled, subtitle: s }
}

/// Several batteries as one row. Only batteries that support limiting count. The subtitle comes from
/// the first; when the end values differ it names both. The switch is on only if every one is on.
pub fn view_many(all: &[ChargeLimit]) -> View {
    let supported: Vec<&ChargeLimit> = all.iter().filter(|l| l.supported).collect();
    let Some(first) = supported.first() else { return View::Unsupported };
    let View::Switch { subtitle, .. } = view(first) else { return View::Unsupported };
    let end_of = |l: &ChargeLimit| if l.settings & 2 != 0 { pct(l.end) } else { None };
    let active = supported.iter().all(|l| l.enabled);
    let subtitle = match (end_of(first), supported.iter().skip(1).find_map(|l| end_of(l).filter(|e| Some(*e) != end_of(first)))) {
        (Some(a), Some(b)) => if active { format!("Stops charging at {a}% and {b}%.") } else { format!("When on, stops charging at {a}% and {b}%.") },
        _ => subtitle,
    };
    View::Switch { active, subtitle }
}

/// Is there a laptop battery in sysfs? Any power_supply entry of type Battery whose scope is not
/// Device (a Device-scope battery is a wireless mouse or similar). `root` is /sys/class/power_supply.
pub fn sysfs_has_battery(root: &std::path::Path) -> bool {
    let Ok(dir) = std::fs::read_dir(root) else { return false };
    dir.flatten().any(|e| {
        let read = |f: &str| std::fs::read_to_string(e.path().join(f)).map(|t| t.trim().to_string()).ok();
        read("type").as_deref() == Some("Battery") && read("scope").as_deref() != Some("Device")
    })
}

/// The text to show for a failed call: the permission message for a polkit refusal, else the
/// D-Bus error's own short text.
pub fn error_text(msg: &str) -> String {
    let m = msg.to_lowercase();
    if m.contains("not authorized") || m.contains("not authorised") || m.contains("authentication") || m.contains("dismissed") || m.contains("accessdenied") {
        return DENIED_TEXT.to_string();
    }
    // GDBus prefixes "GDBus.Error:org.x.Name: text"; keep only the text.
    let text = msg.rsplit_once(": ").map(|(_, t)| t).unwrap_or(msg).trim();
    let text = text.trim_end_matches('.');
    let mut chars = text.chars();
    match chars.next() {
        None => DENIED_TEXT.to_string(),
        Some(c) => format!("Couldn't change this: {}{}.", c.to_lowercase(), chars.as_str()),
    }
}

fn system_bus() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).ok()
}

fn proxy(conn: &gio::DBusConnection, path: &str, iface: &str) -> Option<gio::DBusProxy> {
    gio::DBusProxy::new_sync(
        conn, gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES | gio::DBusProxyFlags::DO_NOT_CONNECT_SIGNALS,
        None, Some(DEST), path, iface, gio::Cancellable::NONE,
    ).ok()
}

fn get_all(conn: &gio::DBusConnection, path: &str) -> Option<HashMap<String, glib::Variant>> {
    let p = proxy(conn, path, "org.freedesktop.DBus.Properties")?;
    let r = p.call_sync("GetAll", Some(&(DEVICE_IFACE,).to_variant()), gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE).ok()?;
    let (m,): (HashMap<String, glib::Variant>,) = r.get()?;
    Some(m)
}

/// Every laptop battery UPower lists: Type 2, PowerSupply true. Blocking; call off the main thread.
pub fn find_batteries() -> Vec<String> {
    let Some(conn) = system_bus() else { return vec![] };
    let Some(up) = proxy(&conn, "/org/freedesktop/UPower", "org.freedesktop.UPower") else { return vec![] };
    let Ok(r) = up.call_sync("EnumerateDevices", None, gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE) else { return vec![] };
    let Some((paths,)) = r.get::<(Vec<glib::variant::ObjectPath>,)>() else { return vec![] };
    paths.into_iter().filter(|p| {
        get_all(&conn, p.as_str()).is_some_and(|m| {
            m.get("Type").and_then(|v| v.get::<u32>()) == Some(2) && m.get("PowerSupply").and_then(|v| v.get::<bool>()) == Some(true)
        })
    }).map(|p| p.to_string()).collect()
}

/// One UPower device's properties. Blocking.
pub fn properties(path: &str) -> Option<HashMap<String, glib::Variant>> {
    get_all(&system_bus()?, path)
}

/// Read the charge-limit state from UPower. Blocking.
pub fn read(path: &str) -> Option<ChargeLimit> {
    let m = get_all(&system_bus()?, path)?;
    Some(ChargeLimit {
        supported: m.get("ChargeThresholdSupported").and_then(|v| v.get()).unwrap_or(false),
        settings: m.get("ChargeThresholdSettingsSupported").and_then(|v| v.get()).unwrap_or(0),
        start: m.get("ChargeStartThreshold").and_then(|v| v.get()).unwrap_or(u32::MAX),
        end: m.get("ChargeEndThreshold").and_then(|v| v.get()).unwrap_or(u32::MAX),
        enabled: m.get("ChargeThresholdEnabled").and_then(|v| v.get()).unwrap_or(false),
    })
}

pub const CHARGING: u32 = 1;
pub const DISCHARGING: u32 = 2;

/// What UPower reports of one battery now. A number it does not know comes as 0 or -1 and is None here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub percent: Option<f64>,
    pub state: u32,
    /// Seconds, UPower's own estimates.
    pub to_empty: Option<i64>,
    pub to_full: Option<i64>,
    /// Watt hours.
    pub energy: Option<f64>,
    pub full: Option<f64>,
    pub full_new: Option<f64>,
    /// Watts.
    pub rate: Option<f64>,
    pub cycles: Option<i32>,
}

/// None for an empty battery bay.
fn reading_of(m: &HashMap<String, glib::Variant>) -> Option<Reading> {
    if m.get("IsPresent").and_then(|v| v.get::<bool>()) == Some(false) {
        return None;
    }
    let number = |key: &str| m.get(key).and_then(|v| v.get::<f64>()).filter(|v| v.is_finite() && *v > 0.0);
    let seconds = |key: &str| m.get(key).and_then(|v| v.get::<i64>()).filter(|v| *v > 0);
    Some(Reading {
        percent: m.get("Percentage").and_then(|v| v.get::<f64>()).filter(|v| (0.0..=100.0).contains(v)),
        state: m.get("State").and_then(|v| v.get()).unwrap_or(0),
        to_empty: seconds("TimeToEmpty"),
        to_full: seconds("TimeToFull"),
        energy: number("Energy"),
        full: number("EnergyFull"),
        full_new: number("EnergyFullDesign"),
        rate: number("EnergyRate"),
        cycles: m.get("ChargeCycles").and_then(|v| v.get::<i32>()).filter(|v| *v > 0),
    })
}

/// Blocking.
pub fn reading(path: &str) -> Option<Reading> {
    reading_of(&get_all(&system_bus()?, path)?)
}

/// One record of UPower's history; its state is 0 when UPower did not know it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub time: i64,
    pub value: f64,
    pub state: u32,
}

/// UPower's history of the last `span` seconds: `kind` is "charge" (per cent) or "rate" (watts). Blocking.
pub fn history(path: &str, kind: &str, span: i64) -> Option<Vec<Point>> {
    let p = proxy(&system_bus()?, path, DEVICE_IFACE)?;
    let args = (kind, u32::try_from(span).ok()?, 300u32).to_variant();
    let r = p.call_sync("GetHistory", Some(&args), gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE).ok()?;
    let (points,): (Vec<(u32, f64, u32)>,) = r.get()?;
    Some(points.into_iter().map(|(time, value, state)| Point { time: time.into(), value, state }).collect())
}

/// What is missing, which stands in view, and the lines that "About these readings" opens to.
pub fn about(readings: bool, history: bool) -> (Option<&'static str>, Vec<&'static str>) {
    if !readings {
        return (Some("No battery readings were found."), Vec::new());
    }
    let mut lines = vec![
        "The time left changes with what the computer is doing.",
        "A battery holds less as it gets older and is used.",
    ];
    if !history {
        return (Some("No battery history could be read yet, so there are no charts."), lines);
    }
    lines.push("The charts are the power service's own history, kept on this computer.");
    (None, lines)
}

fn duration(seconds: i64) -> Option<String> {
    match (seconds / 3600, seconds % 3600 / 60) {
        (0, 0) => None,
        (0, m) => Some(format!("{m} min")),
        (h, 0) => Some(format!("{h} h")),
        (h, m) => Some(format!("{h} h {m} min")),
    }
}

/// The large number and the sentence under it. With several batteries: how full they are together.
/// `limited`: charging stops before 100 %, so UPower's time to full would not come true.
pub fn headline(all: &[Reading], limited: bool) -> Option<(String, String)> {
    let first = all.first()?;
    let percent = match all {
        [one] => one.percent?,
        _ => {
            let sum = |of: fn(&Reading) -> Option<f64>| all.iter().map(of).sum::<Option<f64>>();
            sum(|r| r.energy.or(Some(0.0)))? / sum(|r| r.full)? * 100.0
        }
    };
    let state = [CHARGING, DISCHARGING].into_iter().find(|s| all.iter().any(|r| r.state == *s)).unwrap_or(first.state);
    let mut said = match state {
        CHARGING => "Charging.",
        DISCHARGING => "On battery.",
        3 => "Empty.",
        4 if percent >= 99.5 => "Fully charged.",
        4..=6 => "Plugged in, not charging.",
        _ => "",
    }
    .to_string();
    if all.len() == 1 {
        let left = |seconds: Option<i64>| seconds.and_then(duration);
        match state {
            DISCHARGING => if let Some(t) = left(first.to_empty) {
                said.push_str(&format!(" About {t} left at the power in use now."));
            },
            CHARGING if !limited => if let Some(t) = left(first.to_full) {
                said.push_str(&format!(" About {t} until full at the charging power now."));
            },
            _ => {}
        }
    }
    Some((format!("{}%", percent.round() as i64), said))
}

/// What one battery says about itself. What it does not report has no line.
pub fn facts(r: &Reading) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    match (r.state, r.rate) {
        (DISCHARGING, Some(w)) => out.push(("Power in use now", format!("{w:.1} W"))),
        (CHARGING, Some(w)) => out.push(("Charging power now", format!("{w:.1} W"))),
        _ => {}
    }
    match (r.energy, r.full) {
        (Some(e), Some(f)) => out.push(("Charge now", format!("{e:.1} of {f:.1} Wh"))),
        (None, Some(f)) => out.push(("Full charge now", format!("{f:.1} Wh"))),
        _ => {}
    }
    if let Some(new) = r.full_new {
        out.push(("Full charge when new", format!("{new:.1} Wh")));
        if let Some(full) = r.full {
            out.push(("Holds now, against new", format!("{}%", (full / new * 100.0).round() as i64)));
        }
    }
    if let Some(n) = r.cycles {
        out.push(("Charge cycles", n.to_string()));
    }
    out
}

/// Call EnableChargeThreshold(on). Polkit may ask. Blocking. Err is the text to show.
pub fn set(path: &str, on: bool) -> Result<(), String> {
    let conn = system_bus().ok_or_else(|| "Couldn't change this: the system bus is not available.".to_string())?;
    let p = proxy(&conn, path, DEVICE_IFACE).ok_or_else(|| "Couldn't change this: UPower is not available.".to_string())?;
    // -1 = the default timeout; a polkit prompt can take a while.
    p.call_sync("EnableChargeThreshold", Some(&(on,).to_variant()), gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION, 120_000, gio::Cancellable::NONE)
        .map(|_| ())
        .map_err(|e| error_text(e.message()))
}

/// Call EnableChargeThreshold(on) on every battery given; all are tried, the first error is returned.
pub fn set_all(paths: &[String], on: bool) -> Result<(), String> {
    let mut first_err = None;
    for p in paths {
        if let Err(e) = set(p, on) { first_err.get_or_insert(e); }
    }
    first_err.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(supported: bool, settings: u32, start: u32, end: u32, enabled: bool) -> ChargeLimit {
        ChargeLimit { supported, settings, start, end, enabled }
    }
    fn sw(active: bool, s: &str) -> View { View::Switch { active, subtitle: s.into() } }

    #[test]
    fn not_supported_has_no_switch() {
        assert_eq!(view(&l(false, 3, 75, 80, true)), View::Unsupported);
        assert_eq!(view(&l(false, 0, 0, 0, false)), View::Unsupported);
    }

    fn props(list: &[(&str, glib::Variant)]) -> HashMap<String, glib::Variant> {
        list.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn laptop() -> Reading {
        reading_of(&props(&[("Percentage", 46.0f64.to_variant()), ("State", 2u32.to_variant()), ("TimeToEmpty", 10_340i64.to_variant()), ("TimeToFull", 0i64.to_variant()),
            ("Energy", 24.7f64.to_variant()), ("EnergyFull", 53.8f64.to_variant()), ("EnergyFullDesign", 58.0f64.to_variant()),
            ("EnergyRate", 8.6f64.to_variant()), ("ChargeCycles", 142i32.to_variant())])).unwrap()
    }

    #[test]
    fn a_reading_becomes_the_sentence_and_the_lines() {
        let r = laptop();
        assert_eq!(headline(std::slice::from_ref(&r), true).unwrap(), ("46%".into(), "On battery. About 2 h 52 min left at the power in use now.".into()));
        assert_eq!(facts(&r), [("Power in use now", "8.6 W".to_string()), ("Charge now", "24.7 of 53.8 Wh".into()), ("Full charge when new", "58.0 Wh".into()),
                               ("Holds now, against new", "93%".into()), ("Charge cycles", "142".into())]);
    }

    #[test]
    fn what_a_battery_does_not_report_is_left_out() {
        let r = reading_of(&props(&[("Percentage", 46.0f64.to_variant()), ("State", 2u32.to_variant()), ("TimeToEmpty", 0i64.to_variant()), ("Energy", 0.0f64.to_variant()),
            ("EnergyRate", 0.0f64.to_variant()), ("ChargeCycles", (-1i32).to_variant())])).unwrap();
        assert!(facts(&r).is_empty(), "{:?}", facts(&r));
        assert_eq!(headline(&[r], false).unwrap().1, "On battery.");
        assert_eq!(headline(&[Reading::default()], false), None);
        assert_eq!(headline(&[], false), None);
        assert_eq!(reading_of(&props(&[("IsPresent", false.to_variant())])), None);
    }

    #[test]
    fn time_to_full_is_not_told_when_charging_stops_earlier() {
        let r = Reading { state: CHARGING, to_full: Some(3600), to_empty: None, ..laptop() };
        assert_eq!(headline(std::slice::from_ref(&r), true).unwrap().1, "Charging.");
        assert_eq!(headline(&[r], false).unwrap().1, "Charging. About 1 h until full at the charging power now.");
        let held = |percent| headline(&[Reading { state: 4, percent: Some(percent), ..laptop() }], true).unwrap().1;
        assert_eq!((held(80.0).as_str(), held(100.0).as_str()), ("Plugged in, not charging.", "Fully charged."));
    }

    #[test]
    fn two_batteries_are_counted_together() {
        let r = laptop();
        let second = Reading { state: 4, energy: Some(20.0), full: Some(20.0), ..r.clone() };
        assert_eq!(headline(&[r.clone(), second], false).unwrap(), ("61%".into(), "On battery.".into()));
        assert_eq!(headline(&[r, Reading::default()], false), None);
    }

    #[test]
    fn end_only() {
        assert_eq!(view(&l(true, 2, u32::MAX, 80, true)), sw(true, "Stops charging at 80%."));
    }

    #[test]
    fn start_and_end() {
        assert_eq!(view(&l(true, 3, 75, 80, true)), sw(true, "Stops charging at 80%. Starts again below 75%."));
    }

    #[test]
    fn start_bit_clear_hides_start_even_if_a_value_is_there() {
        assert_eq!(view(&l(true, 2, 40, 80, true)), sw(true, "Stops charging at 80%."));
    }

    #[test]
    fn disabled_does_not_claim_charging_stops() {
        assert_eq!(view(&l(true, 3, 75, 80, false)), sw(false, "When on, stops charging at 80%. Starts again below 75%."));
    }

    #[test]
    fn settings_not_supported_leaves_the_limit_to_firmware() {
        assert_eq!(view(&l(true, 0, 0, 0, false)), sw(false, "The laptop's firmware chooses the limit."));
        assert_eq!(view(&l(true, 0, 75, 80, true)), sw(true, "The laptop's firmware chooses the limit."));
    }

    #[test]
    fn unset_threshold_is_not_shown_as_a_percentage() {
        assert_eq!(view(&l(true, 2, u32::MAX, u32::MAX, true)), sw(true, "The laptop's firmware chooses the limit."));
    }

    #[test]
    fn two_batteries_with_the_same_limit_read_like_one() {
        let a = l(true, 3, 75, 80, true);
        assert_eq!(view_many(&[a, a]), sw(true, "Stops charging at 80%. Starts again below 75%."));
    }

    #[test]
    fn two_batteries_with_different_ends_name_both() {
        assert_eq!(view_many(&[l(true, 2, 0, 80, true), l(true, 2, 0, 60, true)]), sw(true, "Stops charging at 80% and 60%."));
        assert_eq!(view_many(&[l(true, 2, 0, 80, false), l(true, 2, 0, 60, false)]), sw(false, "When on, stops charging at 80% and 60%."));
    }

    #[test]
    fn the_switch_is_on_only_when_every_supported_battery_is_on() {
        let on = l(true, 2, 0, 80, true);
        let off = l(true, 2, 0, 80, false);
        assert!(matches!(view_many(&[on, off]), View::Switch { active: false, .. }));
        assert!(matches!(view_many(&[on, on]), View::Switch { active: true, .. }));
    }

    #[test]
    fn missing_history_is_said_and_no_charts_are_promised() {
        let (missing, with) = about(true, true);
        assert!(missing.is_none() && with.last().unwrap().starts_with("The charts are"));
        // What is missing is in view, not folded away.
        let (missing, without) = about(true, false);
        assert!(missing.unwrap().contains("No battery history could be read yet") && !without.iter().any(|t| t.contains("charts")), "{without:?}");
        assert_eq!(about(false, false), (Some("No battery readings were found."), vec![]));
    }

    #[test]
    fn a_battery_that_cannot_limit_is_ignored_next_to_one_that_can() {
        let no = l(false, 0, 0, 0, false);
        let yes = l(true, 2, 0, 80, true);
        assert_eq!(view_many(&[no, yes]), sw(true, "Stops charging at 80%."));
        assert_eq!(view_many(&[yes, no]), sw(true, "Stops charging at 80%."));
        assert_eq!(view_many(&[no, no]), View::Unsupported);
        assert_eq!(view_many(&[]), View::Unsupported);
    }

    #[test]
    fn sysfs_lists_the_page_for_a_battery_and_not_for_a_mouse_or_mains() {
        let root = std::env::temp_dir().join(format!("nizho-ps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mk = |name: &str, ty: &str, scope: Option<&str>| {
            let d = root.join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("type"), format!("{ty}\n")).unwrap();
            if let Some(sc) = scope { std::fs::write(d.join("scope"), format!("{sc}\n")).unwrap(); }
        };
        assert!(!sysfs_has_battery(&root), "no directory at all");
        mk("AC", "Mains", None);
        mk("hidpp_battery_0", "Battery", Some("Device"));
        assert!(!sysfs_has_battery(&root));
        mk("BAT0", "Battery", None);
        assert!(sysfs_has_battery(&root));
        let _ = std::fs::remove_dir_all(&root);
        mk("BAT1", "Battery", Some("System"));
        assert!(sysfs_has_battery(&root));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn polkit_refusal_gets_the_permission_text() {
        assert_eq!(error_text("GDBus.Error:org.freedesktop.UPower.GeneralError.NotAuthorized: Not authorized"), DENIED_TEXT);
        assert_eq!(error_text("GDBus.Error:org.freedesktop.DBus.Error.AccessDenied: Rejected send message"), DENIED_TEXT);
    }

    #[test]
    fn only_the_first_letter_is_lowercased() {
        assert_eq!(error_text("GDBus.Error:org.x.Err: Failed to write BAT0"), "Couldn't change this: failed to write BAT0.");
    }

    #[test]
    fn other_errors_show_their_short_text() {
        assert_eq!(error_text("GDBus.Error:org.freedesktop.UPower.GeneralError: Failed to write threshold"),
                   "Couldn't change this: failed to write threshold.");
    }
}
