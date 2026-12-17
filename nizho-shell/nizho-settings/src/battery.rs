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

pub const UNSUPPORTED_TEXT: &str = "This laptop doesn't let Nizho limit charging.";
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
    if text.is_empty() { DENIED_TEXT.to_string() } else { format!("Couldn't change this: {}.", text.to_lowercase()) }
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

/// The first laptop battery: UPower Type 2, PowerSupply true. Blocking; call off the main thread.
pub fn find_battery() -> Option<String> {
    let conn = system_bus()?;
    let up = proxy(&conn, "/org/freedesktop/UPower", "org.freedesktop.UPower")?;
    let r = up.call_sync("EnumerateDevices", None, gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE).ok()?;
    let (paths,): (Vec<glib::variant::ObjectPath>,) = r.get()?;
    for p in paths {
        if let Some(m) = get_all(&conn, p.as_str()) {
            let ty = m.get("Type").and_then(|v| v.get::<u32>());
            let ps = m.get("PowerSupply").and_then(|v| v.get::<bool>());
            if ty == Some(2) && ps == Some(true) {
                return Some(p.to_string());
            }
        }
    }
    None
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

/// Call EnableChargeThreshold(on). Polkit may ask. Blocking. Err is the text to show.
pub fn set(path: &str, on: bool) -> Result<(), String> {
    let conn = system_bus().ok_or_else(|| "Couldn't change this: the system bus is not available.".to_string())?;
    let p = proxy(&conn, path, DEVICE_IFACE).ok_or_else(|| "Couldn't change this: UPower is not available.".to_string())?;
    // -1 = the default timeout; a polkit prompt can take a while.
    p.call_sync("EnableChargeThreshold", Some(&(on,).to_variant()), gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION, 120_000, gio::Cancellable::NONE)
        .map(|_| ())
        .map_err(|e| error_text(e.message()))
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
    fn polkit_refusal_gets_the_permission_text() {
        assert_eq!(error_text("GDBus.Error:org.freedesktop.UPower.GeneralError.NotAuthorized: Not authorized"), DENIED_TEXT);
        assert_eq!(error_text("GDBus.Error:org.freedesktop.DBus.Error.AccessDenied: Rejected send message"), DENIED_TEXT);
    }

    #[test]
    fn other_errors_show_their_short_text() {
        assert_eq!(error_text("GDBus.Error:org.freedesktop.UPower.GeneralError: Failed to write threshold"),
                   "Couldn't change this: failed to write threshold.");
    }
}
