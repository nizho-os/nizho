use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::config::Config;
use crate::error::NizhodError;
use crate::firewalld_watch::{system_connector, Connector};
use crate::state::SharedState;
use super::AsyncEnforcer;

const NM_CONF: &str = "/etc/NetworkManager/conf.d/00-nizho-mac-random.conf";
pub(super) const NM_CONF_CONTENT: &str = "[device]\nwifi.scan-rand-mac-address=yes\n\n[connection]\nwifi.cloned-mac-address=stable-ssid\nethernet.cloned-mac-address=stable\n";

pub struct MacEnforcer {
    nmcli: String,
    conf: PathBuf,
    connect: Connector,
    seen: Mutex<Option<String>>,
}

impl MacEnforcer {
    pub fn new(_cfg: &Config) -> Self {
        Self { nmcli: "nmcli".into(), conf: NM_CONF.into(), connect: system_connector(), seen: Mutex::new(None) }
    }
}

/// The address an activated Ethernet or Wi-Fi connection shows.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shown {
    MadeUp,
    /// Not private, and the connection itself asks for that (Settings > Internet).
    RealByChoice,
    NotPrivate,
}

#[async_trait::async_trait]
impl AsyncEnforcer for MacEnforcer {
    fn name(&self) -> &'static str { "mac" }

    async fn enforce(&self) -> Result<(), NizhodError> {
        let changed = std::fs::read_to_string(&self.conf).map(|s| s != NM_CONF_CONTENT).unwrap_or(true);
        if changed {
            if let Some(dir) = self.conf.parent() { std::fs::create_dir_all(dir)?; }
            super::write_whole(&self.conf, NM_CONF_CONTENT)?;
        }
        crate::command::run(&self.nmcli, &["general", "reload"]).await?;
        // Defaults apply on the next connection. Do not disconnect a user's
        // active network to rotate its address during an ordinary health check.
        Ok(())
    }

    async fn update_state(&self, state: &SharedState) {
        let configured = std::fs::read_to_string(&self.conf).map(|c| c == NM_CONF_CONTENT).unwrap_or(false);
        // No activated Ethernet/Wi-Fi connection exposes no address, so the
        // configuration alone decides. With connections up, every one must be
        // using a private address. A D-Bus failure counts as unconfirmed.
        let shown = match self.active_addresses().await {
            Ok(shown) => Some(shown),
            Err(e) => {
                tracing::warn!("mac: could not read NetworkManager devices: {e}");
                None
            }
        };
        let all = |ok: &[Shown]| configured && shown.as_ref().is_some_and(|s| s.iter().all(|(_, a)| ok.contains(a)));
        let private = all(&[Shown::MadeUp]);
        let chosen = !private && all(&[Shown::MadeUp, Shown::RealByChoice]);
        *self.seen.lock().unwrap_or_else(|p| p.into_inner()) =
            shown.filter(|_| configured).map(|s| format!("{s:?}"));
        let mut s = state.write().await;
        s.mac_randomization = private;
        s.real_mac_chosen = chosen;
    }

    // check_covers_repair stays false: the check cannot see whether NetworkManager has read the file.
    fn finding(&self) -> Option<String> { self.seen.lock().unwrap_or_else(|p| p.into_inner()).clone() }
}

impl MacEnforcer {
    /// Every activated Ethernet/Wi-Fi device and the address it shows. The addresses themselves are
    /// never logged: the journal is kept, and people paste it into bug reports.
    async fn active_addresses(&self) -> zbus::Result<Vec<(String, Shown)>> {
        let conn = (self.connect)().await?;
        let manager = zbus::Proxy::new(&conn, "org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager", "org.freedesktop.NetworkManager").await?;
        let devices: Vec<zbus::zvariant::OwnedObjectPath> = manager.call("GetDevices", &()).await?;
        let mut found = Vec::new();
        for path in devices {
            let device = zbus::Proxy::new(&conn, "org.freedesktop.NetworkManager", path.as_str(), "org.freedesktop.NetworkManager.Device").await?;
            let kind: u32 = device.get_property("DeviceType").await?;
            let (subtype, setting) = match kind {
                1 => ("org.freedesktop.NetworkManager.Device.Wired", "802-3-ethernet"),
                2 => ("org.freedesktop.NetworkManager.Device.Wireless", "802-11-wireless"),
                _ => continue,
            };
            let status: u32 = device.get_property("State").await?;
            if status != 100 { continue; } // NM_DEVICE_STATE_ACTIVATED
            let hardware = zbus::Proxy::new(&conn, "org.freedesktop.NetworkManager", path.as_str(), subtype).await?;
            let current: String = device.get_property("HwAddress").await?;
            let permanent: String = hardware.get_property("PermHwAddress").await?;
            let iface: String = device.get_property("Interface").await.unwrap_or_default();
            let shown = if private_address(&current, &permanent) {
                Shown::MadeUp
            } else if chose_real_address(&device, setting).await {
                Shown::RealByChoice
            } else {
                tracing::info!(iface, "mac: active connection is not using a private address");
                Shown::NotPrivate
            };
            found.push((iface, shown));
        }
        Ok(found)
    }
}

/// A connection's settings on D-Bus: section, name, value.
type Settings = HashMap<String, HashMap<String, zbus::zvariant::OwnedValue>>;

/// Whether the connection running on this device has cloned-mac-address "permanent" in its own
/// settings, which is what Settings > Internet writes. NetworkManager calls the property
/// "assigned-mac-address" on D-Bus. Anything that cannot be read is not a choice.
async fn chose_real_address(device: &zbus::Proxy<'_>, setting: &str) -> bool {
    let applied: zbus::Result<(Settings, u64)> =
        device.call("GetAppliedConnection", &(0u32,)).await;
    applied.is_ok_and(|(settings, _version)| settings.get(setting)
        .and_then(|s| s.get("assigned-mac-address"))
        .and_then(|v| <&str>::try_from(v).ok()) == Some("permanent"))
}

fn private_address(current: &str, permanent: &str) -> bool {
    fn parse(s: &str) -> Option<Vec<u8>> {
        let bytes: Option<Vec<_>> = s.split(':').map(|v| {
            if v.len() != 2 { None } else { u8::from_str_radix(v, 16).ok() }
        }).collect();
        bytes.filter(|v| v.len() == 6 && v.iter().any(|b| *b != 0))
    }
    match (parse(current), parse(permanent)) {
        (Some(c), Some(p)) => c != p && c[0] & 3 == 2,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const REAL: &str = "3C:52:82:11:22:33";

    /// NetworkManager with one connected Wi-Fi device, on a bus of the test's own.
    struct Manager;
    #[zbus::interface(name = "org.freedesktop.NetworkManager")]
    impl Manager {
        fn get_devices(&self) -> Vec<zbus::zvariant::OwnedObjectPath> {
            vec![zbus::zvariant::ObjectPath::try_from("/org/freedesktop/NetworkManager/Devices/1").unwrap().into()]
        }
    }
    struct Device { address: Arc<Mutex<&'static str>>, assigned: Arc<Mutex<Option<&'static str>>> }
    #[zbus::interface(name = "org.freedesktop.NetworkManager.Device")]
    impl Device {
        #[zbus(property)] fn device_type(&self) -> u32 { 2 }
        #[zbus(property)] fn state(&self) -> u32 { 100 }
        #[zbus(property)] fn hw_address(&self) -> String { self.address.lock().unwrap().to_string() }
        #[zbus(property)] fn interface(&self) -> String { "wlan0".into() }
        fn get_applied_connection(&self, _flags: u32) -> (Settings, u64) {
            let wifi = self.assigned.lock().unwrap().iter()
                .map(|v| ("assigned-mac-address".to_string(), zbus::zvariant::Value::from(*v).try_into().unwrap())).collect();
            (HashMap::from([("802-11-wireless".to_string(), wifi)]), 1)
        }
    }
    struct Wireless;
    #[zbus::interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
    impl Wireless {
        #[zbus(property)] fn perm_hw_address(&self) -> String { REAL.into() }
    }

    struct Bus(std::process::Child);
    impl Drop for Bus { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }

    #[derive(Clone, Default)]
    struct Journal(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Journal {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.0.lock().unwrap().extend_from_slice(b); Ok(b.len()) }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }

    #[tokio::test]
    async fn a_chosen_real_address_is_shown_as_not_private_without_repairs_or_addresses_in_the_log() {
        let dir = std::env::temp_dir().join(format!("nizhod-mac-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("bus");
        let _daemon = Bus(std::process::Command::new("dbus-daemon")
            .args(["--session", "--nofork", &format!("--address=unix:path={}", sock.display())])
            .stdout(std::process::Stdio::null()).spawn().expect("dbus-daemon"));
        while !sock.exists() { std::thread::sleep(std::time::Duration::from_millis(20)); }
        let addr = format!("unix:path={}", sock.display());
        let (address, assigned) = (Arc::new(Mutex::new(REAL)), Arc::new(Mutex::new(Some("permanent"))));
        let device = "/org/freedesktop/NetworkManager/Devices/1";
        let _nm = zbus::connection::Builder::address(addr.as_str()).unwrap()
            .name("org.freedesktop.NetworkManager").unwrap()
            .serve_at("/org/freedesktop/NetworkManager", Manager).unwrap()
            .serve_at(device, Device { address: address.clone(), assigned: assigned.clone() }).unwrap()
            .serve_at(device, Wireless).unwrap()
            .build().await.unwrap();

        // The stand-in for nmcli is a file that cannot run: a reload would be a failed repair.
        let conf = dir.join("mac.conf");
        std::fs::write(&conf, NM_CONF_CONTENT).unwrap();
        let mac = MacEnforcer {
            nmcli: dir.join("no-nmcli").to_str().unwrap().into(), conf: conf.clone(), seen: Mutex::new(None),
            connect: Arc::new(move || { let a = addr.clone(); Box::pin(async move { zbus::connection::Builder::address(a.as_str())?.build().await }) }),
        };
        let journal = Journal::default();
        let sink = journal.clone();
        let _log = tracing::subscriber::set_default(tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE).with_writer(move || sink.clone()).finish());
        let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(mac)];
        let state: SharedState = Default::default();
        for _ in 0..3 {
            assert!(crate::reconcile::reconcile(&es, &state, false).await.is_empty(), "a choice is not a failure");
            assert!(!state.read().await.mac_randomization, "and it is not private");
        }

        // The same address without the choice: unconfirmed, with a line that names the device only.
        for other in [None, Some("stable-ssid"), Some(REAL)] {
            *assigned.lock().unwrap() = other;
            assert_eq!(crate::reconcile::reconcile(&es, &state, false).await, ["mac"], "{other:?}");
            assert!(!state.read().await.mac_randomization);
        }
        *address.lock().unwrap() = "02:11:22:33:44:55";
        assert!(crate::reconcile::reconcile(&es, &state, false).await.is_empty());
        assert!(state.read().await.mac_randomization && !state.read().await.real_mac_chosen);

        // Without an answer from NetworkManager nothing is held back (a check of its own, no bus).
        let deaf = MacEnforcer {
            nmcli: String::new(), conf: conf.clone(), seen: Mutex::new(Some("older".into())),
            connect: Arc::new(|| Box::pin(async { Err(zbus::Error::InvalidReply) })),
        };
        deaf.update_state(&Default::default()).await;
        assert_eq!(deaf.finding(), None);

        // The choice does not cover a settings file that is wrong: that is repaired.
        (*address.lock().unwrap(), *assigned.lock().unwrap()) = (REAL, Some("permanent"));
        std::fs::write(&conf, "").unwrap();
        crate::reconcile::reconcile(&es, &state, false).await;
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), NM_CONF_CONTENT);

        let text = String::from_utf8_lossy(&journal.0.lock().unwrap()).into_owned();
        assert!(text.contains("not using a private address") && text.contains("wlan0"), "{text}");
        for address in [REAL, "02:11:22:33:44:55"] {
            assert!(!text.to_uppercase().contains(address), "an address in the log: {text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn requires_a_changed_locally_administered_unicast_address() {
        assert!(private_address("02:11:22:33:44:55", "00:11:22:33:44:55"));
        assert!(!private_address("02:11:22:33:44:55", "02:11:22:33:44:55"));
        assert!(!private_address("01:11:22:33:44:55", "00:11:22:33:44:55"));
        assert!(!private_address("02:11:22:33:44:55", ""));
        assert!(!private_address("random", "permanent"));
    }

    #[test]
    fn wifi_is_stable_per_network_and_ethernet_per_connection() {
        assert!(NM_CONF_CONTENT.contains("wifi.cloned-mac-address=stable-ssid\n"));
        assert!(NM_CONF_CONTENT.contains("ethernet.cloned-mac-address=stable\n"));
        assert!(NM_CONF_CONTENT.contains("wifi.scan-rand-mac-address=yes\n"));
        assert!(!NM_CONF_CONTENT.contains("wifi.cloned-mac-address=random"));
        assert!(!NM_CONF_CONTENT.contains("ethernet.cloned-mac-address=random"));
    }

    /// The image writes the same file; if the two ever differ, nizhod rewrites it at every start.
    #[test]
    fn the_image_writes_the_file_nizhod_expects() {
        let containerfile = include_str!("../../../Containerfile");
        let written = NM_CONF_CONTENT.replace('\n', "\\n");
        assert!(containerfile.contains(&format!("printf '{written}'")));
    }

    #[test]
    fn a_cable_address_kept_for_the_connection_counts_as_private() {
        // NetworkManager's "stable" addresses are locally administered unicast, like the random ones.
        assert!(private_address("06:5A:1C:90:22:7E", "3C:52:82:11:22:33"));
        assert!(!private_address("3C:52:82:11:22:33", "3C:52:82:11:22:33"));
    }

    #[test]
    fn old_random_cable_config_counts_as_drift() {
        let old = "[device]\nwifi.scan-rand-mac-address=yes\n\n[connection]\nwifi.cloned-mac-address=stable-ssid\nethernet.cloned-mac-address=random\n";
        assert_ne!(old, NM_CONF_CONTENT);
    }

    #[test]
    fn old_random_wifi_config_counts_as_drift() {
        let old = "[device]\nwifi.scan-rand-mac-address=yes\n\n[connection]\nwifi.cloned-mac-address=random\nethernet.cloned-mac-address=random\n";
        assert_ne!(old, NM_CONF_CONTENT);
    }
}
