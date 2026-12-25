use std::sync::Mutex;

use crate::config::Config;
use crate::error::NizhodError;
use crate::state::SharedState;
use super::AsyncEnforcer;

const NM_CONF: &str = "/etc/NetworkManager/conf.d/00-nizho-mac-random.conf";
const NM_CONF_CONTENT: &str = "[device]\nwifi.scan-rand-mac-address=yes\n\n[connection]\nwifi.cloned-mac-address=stable-ssid\nethernet.cloned-mac-address=stable\n";

pub struct MacEnforcer {
    seen: Mutex<Option<String>>,
}

impl MacEnforcer {
    pub fn new(_cfg: &Config) -> Self { Self { seen: Mutex::new(None) } }
}

#[async_trait::async_trait]
impl AsyncEnforcer for MacEnforcer {
    fn name(&self) -> &'static str { "mac" }

    async fn enforce(&self) -> Result<(), NizhodError> {
        let changed = std::fs::read_to_string(NM_CONF).map(|s| s != NM_CONF_CONTENT).unwrap_or(true);
        if changed {
            std::fs::create_dir_all("/etc/NetworkManager/conf.d")?;
            std::fs::write(NM_CONF, NM_CONF_CONTENT)?;
        }
        crate::command::run("nmcli", &["general", "reload"]).await?;
        // Defaults apply on the next connection. Do not disconnect a user's
        // active network to rotate its address during an ordinary health check.
        Ok(())
    }

    async fn update_state(&self, state: &SharedState) {
        let configured = std::fs::read_to_string(NM_CONF).map(|c| c == NM_CONF_CONTENT).unwrap_or(false);
        // No activated Ethernet/Wi-Fi connection exposes no address, so the
        // configuration alone decides. With connections up, every one must be
        // using a private address. A D-Bus failure counts as unconfirmed.
        let found = active_addresses_randomized().await;
        let active = match &found {
            Ok(v) => v.unwrap_or(true),
            Err(e) => {
                tracing::warn!("mac: could not read NetworkManager devices: {e}");
                false
            }
        };
        *self.seen.lock().unwrap_or_else(|p| p.into_inner()) =
            configured.then(|| format!("{:?}", found.ok()));
        state.write().await.mac_randomization = configured && active;
    }

    fn finding(&self) -> Option<String> { self.seen.lock().unwrap_or_else(|p| p.into_inner()).clone() }
}

/// A connection where the user chose the real address (Settings > Internet) reads as not private,
/// which is what it is; the defaults checked above stay in place for every other connection.
///
/// Some(true) if every activated Ethernet/Wi-Fi device uses a private address,
/// Some(false) if one does not, None if none is activated.
async fn active_addresses_randomized() -> zbus::Result<Option<bool>> {
    let conn = zbus::Connection::system().await?;
    let manager = zbus::Proxy::new(&conn, "org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager", "org.freedesktop.NetworkManager").await?;
    let devices: Vec<zbus::zvariant::OwnedObjectPath> = manager.call("GetDevices", &()).await?;
    let mut seen = false;
    for path in devices {
        let device = zbus::Proxy::new(&conn, "org.freedesktop.NetworkManager", path.as_str(), "org.freedesktop.NetworkManager.Device").await?;
        let kind: u32 = device.get_property("DeviceType").await?;
        let subtype = match kind {
            1 => "org.freedesktop.NetworkManager.Device.Wired",
            2 => "org.freedesktop.NetworkManager.Device.Wireless",
            _ => continue,
        };
        let status: u32 = device.get_property("State").await?;
        if status != 100 { continue; } // NM_DEVICE_STATE_ACTIVATED
        seen = true;
        let hardware = zbus::Proxy::new(&conn, "org.freedesktop.NetworkManager", path.as_str(), subtype).await?;
        let current: String = device.get_property("HwAddress").await?;
        let permanent: String = hardware.get_property("PermHwAddress").await?;
        if !private_address(&current, &permanent) {
            let iface: String = device.get_property("Interface").await.unwrap_or_default();
            tracing::info!(iface, current, permanent, "mac: active connection is not using a private address");
            return Ok(Some(false));
        }
    }
    Ok(seen.then_some(true))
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
