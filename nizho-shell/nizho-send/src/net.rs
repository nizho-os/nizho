//! The network a phone can reach this computer on: Wi-Fi if connected, otherwise the cable. Never a
//! VPN, bridge or container interface. IPv4 only.

use std::net::Ipv4Addr;
use std::path::Path;
use std::process::{Command, Stdio};

/// What the helper for home networks calls its zone.
const HOME_ZONE: &str = "nizho-home";

/// Why the helper refuses to mark a network as home, so the window does not offer it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Barred {
    /// Wi-Fi without a password.
    NoPassword,
    /// Wi-Fi with only the old WEP kind.
    Wep,
    /// One of the two: NetworkManager saves both as "none".
    NoPasswordOrWep,
    /// This computer's own hotspot, or a cable it shares its connection over.
    Shared,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    pub name: String,
    pub interface: String,
    pub address: Ipv4Addr,
    /// Marked as a home network.
    pub home: bool,
    pub barred: Option<Barred>,
    pub wired: bool,
    /// The saved connection, to mark it as home.
    pub uuid: String,
}

pub trait Network: Send + Sync {
    fn current(&self) -> Option<Reach>;
    /// Whether this computer still has that address on that saved connection. None: not known.
    fn still(&self, reach: &Reach) -> Option<bool>;
    /// Ask for the network to be marked as home, and wait for the answer: the helper's exit code.
    fn mark_home(&self, reach: &Reach) -> Option<i32>;
}

/// NetworkManager, through nmcli.
pub struct Nmcli;

fn output(command: &mut Command) -> Option<String> {
    let out = command.env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

/// Splits a line of `nmcli -t`, where ':' and '\' inside a value are escaped.
fn fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ':' => out.push(String::new()),
            '\\' => out.last_mut().into_iter().for_each(|f| f.extend(chars.next())),
            c => out.last_mut().into_iter().for_each(|f| f.push(c)),
        }
    }
    out
}

/// The connected Wi-Fi and wired devices in `nmcli -t -f DEVICE,TYPE,STATE,CON-UUID,CONNECTION
/// device status`, Wi-Fi first, as (interface, wired, uuid, name). "connected (externally)" is not
/// taken: NetworkManager did not set that one up.
pub fn candidates(status: &str) -> Vec<(String, bool, String, String)> {
    let mut found: Vec<_> = status
        .lines()
        .filter_map(|line| {
            let f = fields(line);
            let [device, kind, state, uuid, name] = <[String; 5]>::try_from(f).ok()?;
            let wired = match kind.as_str() {
                "wifi" => false,
                "ethernet" => true,
                _ => return None,
            };
            (state == "connected" && !uuid.is_empty()).then_some((device, wired, uuid, name))
        })
        .collect();
    found.sort_by_key(|c| c.1);
    found
}

/// The first usable address in `nmcli -g IP4.ADDRESS device show`.
pub fn address(text: &str) -> Option<Ipv4Addr> {
    text.split(['|', '\n'])
        .filter_map(|a| a.trim().split('/').next()?.parse::<Ipv4Addr>().ok())
        .find(|a| !a.is_link_local() && !a.is_loopback() && !a.is_unspecified())
}

/// The rule of nizho-home-network, from the saved connection's `ipv4.method` and, for Wi-Fi, its
/// `key-mgmt`. What could not be read is offered; the helper has the last word.
pub fn barred(method: Option<&str>, wired: bool, key: Option<&str>) -> Option<Barred> {
    if method == Some("shared") {
        return Some(Barred::Shared);
    }
    match key {
        None | Some("wpa-psk" | "sae" | "wpa-eap" | "wpa-eap-suite-b-192") => None,
        _ if wired => None,
        Some("ieee8021x") => Some(Barred::Wep),
        Some("none") => Some(Barred::NoPasswordOrWep),
        Some(_) => Some(Barred::NoPassword),
    }
}

/// Whether the connection counts as home now. Wi-Fi: as saved. A cable is never saved as home
/// (nizho-home-network): it is home while the firewall has it in the home zone. A firewall that does not
/// answer is not home, and the window then asks first.
pub fn home_now(saved_home: bool, wired: bool, zone: Option<&str>) -> bool {
    if wired { zone == Some(HOME_ZONE) } else { saved_home }
}

impl Network for Nmcli {
    fn current(&self) -> Option<Reach> {
        let status = output(Command::new("nmcli").args(["-t", "-f", "DEVICE,TYPE,STATE,CON-UUID,CONNECTION", "device", "status"]))?;
        candidates(&status).into_iter().find_map(|(interface, wired, uuid, name)| {
            // Only real hardware: a container's end of a virtual cable also calls itself ethernet.
            if !Path::new("/sys/class/net").join(&interface).join("device").exists() {
                return None;
            }
            let address = address(&output(Command::new("nmcli").args(["-g", "IP4.ADDRESS", "device", "show", &interface]))?)?;
            let saved = |field: &str| output(Command::new("nmcli").args(["-g", field, "connection", "show", "uuid", &uuid]));
            // A cable marked as home counts only on the router it was marked on (nizho-home-network), so the
            // firewall is asked what this connection is now.
            let zone = if wired { output(Command::new("firewall-cmd").arg(format!("--get-zone-of-interface={interface}"))) } else { None };
            let home = home_now(saved("connection.zone")? == HOME_ZONE, wired, zone.as_deref());
            let barred = if home {
                None
            } else {
                let key = if wired { None } else { saved("802-11-wireless-security.key-mgmt") };
                barred(saved("ipv4.method").as_deref(), wired, key.as_deref())
            };
            Some(Reach { name, interface, address, home, barred, wired, uuid })
        })
    }

    fn still(&self, reach: &Reach) -> Option<bool> {
        let said = output(Command::new("nmcli").args(["-t", "-f", "DEVICE,CON-UUID", "device", "status"]))?;
        let same = said.lines().any(|line| fields(line) == [reach.interface.as_str(), reach.uuid.as_str()]);
        if !same {
            return Some(false);
        }
        let addresses = output(Command::new("nmcli").args(["-g", "IP4.ADDRESS", "device", "show", &reach.interface]))?;
        Some(address(&addresses) == Some(reach.address))
    }

    fn mark_home(&self, reach: &Reach) -> Option<i32> {
        let mut helper = Command::new("pkexec");
        helper.args(["/usr/libexec/nizho-home-network", "set", &reach.uuid, "on"]);
        helper.stdin(Stdio::null()).stdout(Stdio::null()).status().ok()?.code()
    }
}

/// Debug builds only: the network is a line in a file, `name|interface|address|home, away,
/// open, wep, open-or-wep or shared[|wired]`, or `offline`. Marking it home rewrites the file, or does what a `mark` file beside it says:
/// the helper's exit code and how many milliseconds it takes.
#[cfg(debug_assertions)]
pub struct Fake(pub std::path::PathBuf);

#[cfg(debug_assertions)]
impl Network for Fake {
    fn current(&self) -> Option<Reach> {
        let text = std::fs::read_to_string(&self.0).ok()?;
        let f: Vec<&str> = text.trim().split('|').collect();
        Some(Reach {
            name: f.first()?.to_string(),
            interface: f.get(1)?.to_string(),
            address: f.get(2)?.parse().ok()?,
            home: *f.get(3)? == "home",
            barred: match *f.get(3)? {
                "open" => Some(Barred::NoPassword),
                "wep" => Some(Barred::Wep),
                "open-or-wep" => Some(Barred::NoPasswordOrWep),
                "shared" => Some(Barred::Shared),
                _ => None,
            },
            wired: f.get(4) == Some(&"wired"),
            uuid: "test".into(),
        })
    }

    fn still(&self, reach: &Reach) -> Option<bool> {
        Some(self.current().is_some_and(|now| (&now.name, now.address) == (&reach.name, reach.address)))
    }

    fn mark_home(&self, _: &Reach) -> Option<i32> {
        let said = std::fs::read_to_string(self.0.with_file_name("mark")).unwrap_or_default();
        let mut said = said.split_whitespace().map(|n| n.parse::<u64>().unwrap_or(0));
        let code = said.next().unwrap_or(0) as i32;
        std::thread::sleep(std::time::Duration::from_millis(said.next().unwrap_or(0)));
        if code == 0 {
            if let Ok(text) = std::fs::read_to_string(&self.0) {
                let _ = std::fs::write(&self.0, text.replace("|away", "|home"));
            }
        }
        Some(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_before_cable_and_nothing_else() {
        let status = "tun0:tun:connected:u1:vpn\nvirbr0:bridge:connected:u2:virbr0\n\
                      enp3s0:ethernet:connected:u3:Wired connection 1\nveth1:ethernet:connected (externally):u4:veth1\n\
                      wlp2s0:wifi:connected:u5:Home\\:5G \\\\ x\nwlp4s0:wifi:disconnected::\nlo:loopback:connected:u6:lo";
        let c = candidates(status);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0], ("wlp2s0".into(), false, "u5".into(), "Home:5G \\ x".into()));
        assert_eq!(c[1].0, "enp3s0");
    }

    #[test]
    fn what_the_home_helper_refuses_is_not_offered() {
        for key in ["wpa-psk", "sae", "wpa-eap", "wpa-eap-suite-b-192"] {
            assert_eq!(barred(Some("auto"), false, Some(key)), None, "{key}");
        }
        for (key, why) in [("", Barred::NoPassword), ("owe", Barred::NoPassword), ("none", Barred::NoPasswordOrWep), ("ieee8021x", Barred::Wep)] {
            assert_eq!(barred(Some("auto"), false, Some(key)), Some(why), "{key}");
        }
        assert_eq!(barred(Some("shared"), false, Some("wpa-psk")), Some(Barred::Shared));
        assert_eq!(barred(Some("shared"), true, None), Some(Barred::Shared));
        assert_eq!(barred(Some("auto"), true, None), None);
        assert_eq!(barred(None, false, None), None, "not readable: the helper decides");
        // The same list as the helper's, so a change there is noticed here.
        assert!(include_str!("../../../system/nizho-home-network").contains("wpa-psk|sae|wpa-eap|wpa-eap-suite-b-192) return 0"));
    }

    #[test]
    fn a_cable_is_home_only_where_the_firewall_has_it_as_home() {
        assert!(home_now(true, false, None), "Wi-Fi has its name and password");
        assert!(home_now(false, true, Some("nizho-home")), "a cable has no saved zone");
        assert!(!home_now(true, true, Some("nizho")), "the same cable on another router");
        assert!(!home_now(true, true, None), "the firewall did not answer");
        assert!(!home_now(false, false, None));
        // The helper is what puts a cable there.
        assert!(include_str!("../../../system/nizho-home-network").contains("--change-interface="));
    }

    #[test]
    fn addresses() {
        assert_eq!(address("192.168.1.20/24"), Some(Ipv4Addr::new(192, 168, 1, 20)));
        assert_eq!(address("169.254.3.4/16 | 10.0.0.5/8"), Some(Ipv4Addr::new(10, 0, 0, 5)));
        assert_eq!(address(""), None);
    }
}
