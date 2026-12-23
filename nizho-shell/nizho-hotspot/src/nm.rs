//! The NetworkManager calls. All of it goes over D-Bus, so the password is never a program
//! argument; errors keep NetworkManager's error NAME and drop its message.

use crate::secret::Password;
use crate::Error;
use std::collections::HashMap;
use zbus::zvariant::{Array, ObjectPath, OwnedFd, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const DEVICE_TYPE_WIFI: u32 = 2;
const CAP_AP: u32 = 0x40;
pub const PROFILE_NAME: &str = "Nizho Hotspot";

pub type Settings = HashMap<&'static str, HashMap<&'static str, Value<'static>>>;

/// The profile, exactly. WPA2 only on purpose: `key-mgmt=wpa-psk` alone lets NetworkManager add
/// WPA3 where the card can, and some phones do not join such a mixed network. `proto`, `pairwise`
/// and `group` pin RSN with CCMP; `pmf=1` (disabled) is what stops NetworkManager adding SAE.
/// 2.4 GHz (`band=bg`) because every phone sees it. IPv4 is "shared" (NetworkManager hands out
/// addresses and passes traffic on), IPv6 is off. `autoconnect=false`: never on by itself.
/// `permissions` makes the profile this user's own: NetworkManager then asks for the right to
/// change one's own connections, which the person at the computer has without a password, and no
/// other account can read the password from it. `ap-isolation` is asked for, and nothing is
/// claimed from it: devices may still reach each other through this computer.
pub fn hotspot_settings(name: &str, password: &Password, uuid: &str, user: &str) -> Settings {
    let s = |v: &str| Value::from(v.to_string());
    let list = |v: &str| Value::from(Array::from(vec![v.to_string()]));
    HashMap::from([
        ("connection", HashMap::from([
            ("id", s(PROFILE_NAME)), ("uuid", s(uuid)), ("type", s("802-11-wireless")),
            ("autoconnect", Value::from(false)), ("permissions", list(&format!("user:{user}:"))),
        ])),
        ("802-11-wireless", HashMap::from([
            ("ssid", Value::from(Array::from(name.as_bytes().to_vec()))), ("mode", s("ap")), ("band", s("bg")),
            ("ap-isolation", Value::from(1i32)),
        ])),
        ("802-11-wireless-security", HashMap::from([
            ("key-mgmt", s("wpa-psk")), ("proto", list("rsn")), ("pairwise", list("ccmp")), ("group", list("ccmp")),
            ("pmf", Value::from(1i32)), ("psk", s(password.expose())),
        ])),
        ("ipv4", HashMap::from([("method", s("shared"))])),
        ("ipv6", HashMap::from([("method", s("disabled"))])),
    ])
}

/// How the profile is added: only in NetworkManager's memory and gone when it goes down
/// ("volatile"), and tied to this program ("dbus-client"): if this program dies, NetworkManager
/// takes the hotspot down itself.
pub fn activation_options() -> HashMap<&'static str, Value<'static>> {
    HashMap::from([("persist", Value::from("volatile")), ("bind-activation", Value::from("dbus-client"))])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub path: OwnedObjectPath,
    pub interface: String,
}

fn nm_error(doing: &'static str, e: zbus::Error) -> Error {
    let name = match &e {
        zbus::Error::MethodError(name, _, _) => name.to_string(),
        zbus::Error::FDO(f) => match **f { zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_) => "not running".into(), _ => "error".into() },
        _ => "no answer".into(),
    };
    Error::NetworkManager(doing, name)
}

pub struct Nm { conn: Connection }

impl Nm {
    pub fn new(system: Connection) -> Self { Nm { conn: system } }

    async fn proxy<'a>(&self, path: &'a str, interface: &'static str) -> Result<Proxy<'a>, Error> {
        Proxy::new(&self.conn, NM, path, interface).await.map_err(|e| nm_error("asking", e))
    }

    /// The first Wi-Fi card that can be an access point.
    pub async fn wifi_device(&self) -> Result<Device, Error> {
        let manager = self.proxy(NM_PATH, NM).await?;
        let devices: Vec<OwnedObjectPath> = manager.call("GetDevices", &()).await.map_err(|e| nm_error("looking for Wi-Fi", e))?;
        let mut seen_wifi = false;
        for path in devices.into_iter().take(64) {
            let Ok(device) = self.proxy(path.as_str(), "org.freedesktop.NetworkManager.Device").await else { continue };
            if device.get_property::<u32>("DeviceType").await.ok() != Some(DEVICE_TYPE_WIFI) { continue; }
            seen_wifi = true;
            let Ok(wifi) = self.proxy(path.as_str(), "org.freedesktop.NetworkManager.Device.Wireless").await else { continue };
            if wifi.get_property::<u32>("WirelessCapabilities").await.unwrap_or(0) & CAP_AP == 0 { continue; }
            let Ok(interface) = device.get_property::<String>("Interface").await else { continue };
            return Ok(Device { path, interface });
        }
        Err(if seen_wifi { Error::CannotShare } else { Error::NoWifi })
    }

    /// The saved Wi-Fi network the card is on now, to go back to afterwards. None for anything else.
    pub async fn current_wifi(&self, device: &Device) -> Option<OwnedObjectPath> {
        let dev = self.proxy(device.path.as_str(), "org.freedesktop.NetworkManager.Device").await.ok()?;
        let active: OwnedObjectPath = dev.get_property("ActiveConnection").await.ok()?;
        if active.as_str() == "/" { return None; }
        let a = self.proxy(active.as_str(), "org.freedesktop.NetworkManager.Connection.Active").await.ok()?;
        if a.get_property::<String>("Type").await.ok()? != "802-11-wireless" { return None; }
        let settings: OwnedObjectPath = a.get_property("Connection").await.ok()?;
        if settings.as_str() == "/" { return None; }
        // Only an ordinary Wi-Fi network: another hotspot (Plasma's own, say) is never started by us.
        let stored = self.proxy(settings.as_str(), "org.freedesktop.NetworkManager.Settings.Connection").await.ok()?;
        let all: HashMap<String, HashMap<String, OwnedValue>> = stored.call("GetSettings", &()).await.ok()?;
        let ordinary = match all.get("802-11-wireless").and_then(|w| w.get("mode")) {
            None => true,
            Some(mode) => matches!(&**mode, Value::Str(m) if m.as_str() == "infrastructure"),
        };
        ordinary.then_some(settings)
    }

    /// Add the profile and bring it up. Returns the active connection.
    pub async fn start(&self, device: &Device, name: &str, password: &Password, uuid: &str, user: &str) -> Result<OwnedObjectPath, Error> {
        let manager = self.proxy(NM_PATH, NM).await?;
        let none = ObjectPath::from_static_str_unchecked("/");
        let body = (hotspot_settings(name, password, uuid, user), &*device.path, &none, activation_options());
        let (_profile, active, _result): (OwnedObjectPath, OwnedObjectPath, HashMap<String, OwnedValue>) =
            manager.call("AddAndActivateConnection2", &body).await.map_err(|e| nm_error("starting the hotspot", e))?;
        Ok(active)
    }

    /// 1 activating, 2 on, 3 going down, 4 down; None when it is gone.
    pub async fn state(&self, active: &OwnedObjectPath) -> Option<u32> {
        // Asked each time, not from a cache: the question is whether it is still there now.
        let props = Proxy::new(&self.conn, NM, active.as_str(), "org.freedesktop.DBus.Properties").await.ok()?;
        let v: OwnedValue = props.call("Get", &("org.freedesktop.NetworkManager.Connection.Active", "State")).await.ok()?;
        u32::try_from(v).ok()
    }

    /// Wait until the connection is really down (state 4 or no object), at most `limit`.
    pub async fn wait_gone(&self, active: &OwnedObjectPath, limit: std::time::Duration) -> bool {
        let gone = async {
            while !matches!(self.state(active).await, None | Some(4)) {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        };
        tokio::time::timeout(limit, gone).await.is_ok()
    }

    pub async fn stop(&self, active: &OwnedObjectPath) -> Result<(), Error> {
        let manager = self.proxy(NM_PATH, NM).await?;
        manager.call::<_, _, ()>("DeactivateConnection", &(&**active,)).await.map_err(|e| nm_error("stopping the hotspot", e))
    }

    /// Go back to a saved network on that card.
    pub async fn activate(&self, settings: &OwnedObjectPath, device: &Device) -> Result<(), Error> {
        let manager = self.proxy(NM_PATH, NM).await?;
        let none = ObjectPath::from_static_str_unchecked("/");
        manager.call::<_, _, OwnedObjectPath>("ActivateConnection", &(&**settings, &*device.path, &none)).await
            .map(|_| ()).map_err(|e| nm_error("going back to Wi-Fi", e))
    }
}

/// logind: hear about sleep before it happens, and hold it back for the moment it takes to
/// turn the hotspot off.
pub struct Sleep { proxy: Proxy<'static> }

impl Sleep {
    pub async fn new(system: &Connection) -> Option<Self> {
        let proxy = Proxy::new(system, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager").await.ok()?;
        Some(Sleep { proxy })
    }

    /// A stream of "going to sleep" (true) and "woke up" (false).
    pub async fn changes(&self) -> Option<zbus::proxy::SignalStream<'static>> {
        self.proxy.receive_signal("PrepareForSleep").await.ok()
    }

    /// Sleep waits (logind allows a few seconds) until the returned descriptor is closed.
    pub async fn hold(&self) -> Option<OwnedFd> {
        self.proxy.call("Inhibit", &("sleep", "Nizho Hotspot", "Turning the hotspot off before sleep", "delay")).await.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_is_in_the_settings_once_and_nowhere_in_an_error() {
        let p = Password::parse("s3cret-s3cret").unwrap();
        let s = hotspot_settings("Nizho-4821", &p, "u", "ram");
        assert_eq!(s["802-11-wireless-security"]["psk"], Value::from("s3cret-s3cret"));
        let e = nm_error("starting the hotspot", zbus::Error::Failure("psk s3cret-s3cret is too weak".into()));
        assert!(!format!("{e} {e:?}").contains("s3cret"));
    }

    #[test]
    fn every_error_text_is_fixed() {
        for e in [Error::NoUser, Error::NoWifi, Error::CannotShare, Error::BadChoice, Error::Settings("read"), Error::BlockedList,
                  Error::Random, Error::NetworkManager("starting the hotspot", "org.x.Error".into()), Error::DidNotStart, Error::Bus("the session")] {
            let text = e.to_string();
            assert!(text.ends_with('.') && text.len() < 120, "{text}");
            for word in ["secure", "private", "permanent", "banned", "protected"] { assert!(!text.to_lowercase().contains(word)); }
        }
    }
}
