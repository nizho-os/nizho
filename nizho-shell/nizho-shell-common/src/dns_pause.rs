//! Encrypted DNS switched off on one running connection, after the person asked for it. Used by
//! the privacy tray and by the first-apps window. nizhod turns it back on (`enforcers/dns.rs`).

use std::process::Command;
use std::time::{Duration, Instant};

/// The window owns this name on the session bus while it asks on its Wi-Fi page; the tray does
/// not ask while the name has an owner.
pub const ASKING_NAME: &str = "org.nizho.FirstApps.Wifi";

/// The time since the computer started, sleep included: a pause goes on while the computer sleeps, and `Instant` stands
/// still then. Where /proc cannot be read it counts from the first call, without sleep.
pub fn since_boot() -> Duration {
    static FIRST: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    std::fs::read_to_string("/proc/uptime").ok()
        .and_then(|text| Duration::try_from_secs_f64(text.split_whitespace().next()?.parse().ok()?).ok())
        .unwrap_or_else(|| FIRST.get_or_init(Instant::now).elapsed())
}

/// Arguments for `nmcli` that switch encrypted DNS off on the running
/// connection only. The saved profile is not touched, and the setting ends when
/// the link goes down. (resolvectl is not used: NetworkManager overwrites it.)
/// nizhod sends every name to the encrypted server alone (the "~." routing
/// domain), so the paused connection gets "~." too, or the sign-in page's name
/// would still go only to a server the network blocks. NetworkManager refuses the
/// whole change for a family whose method takes no search domain (IPv6 disabled),
/// so `methods` is what `methods_args` printed: the IPv4 method, then the IPv6 one.
/// When it could not be read, only IPv4 gets the domain.
pub fn pause_args(iface: &str, methods: Option<&str>) -> Vec<String> {
    let mut lines = methods.unwrap_or("auto").lines().map(str::trim);
    let (ipv4, ipv6) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""));
    let mut args = vec!["device", "modify", iface, "connection.dns-over-tls", "no"];
    if matches!(ipv4, "auto" | "manual") { args.extend(["+ipv4.dns-search", "~."]); }
    if matches!(ipv6, "auto" | "dhcp" | "manual") { args.extend(["+ipv6.dns-search", "~."]); }
    args.into_iter().map(String::from).collect()
}

/// Arguments for `nmcli` that print the UUID of the connection on an interface.
pub fn uuid_args(iface: &str) -> Vec<String> {
    ["-g", "GENERAL.CON-UUID", "device", "show", iface].map(String::from).to_vec()
}

/// Arguments for `nmcli` that print a connection's IPv4 and IPv6 methods, one per line.
pub fn methods_args(uuid: &str) -> Vec<String> {
    ["-g", "ipv4.method,ipv6.method", "connection", "show", "uuid", uuid].map(String::from).to_vec()
}

/// Runs the pause on `iface`. Blocks. False when NetworkManager did not take the change.
pub fn pause(iface: &str) -> bool {
    pause_with("nmcli", iface)
}

fn pause_with(nmcli: &str, iface: &str) -> bool {
    let run = |args: Vec<String>| {
        Command::new(nmcli).args(["--wait", "10"]).args(args).env("LC_ALL", "C").output().ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let methods = run(uuid_args(iface)).filter(|uuid| !uuid.is_empty()).and_then(|uuid| run(methods_args(&uuid)));
    run(pause_args(iface, methods.as_deref())).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_since_the_start_counts_sleep() {
        // The first number of /proc/uptime includes sleep (proc_uptime(5)); Instant does not.
        let kernel: f64 = std::fs::read_to_string("/proc/uptime").unwrap().split(' ').next().unwrap().parse().unwrap();
        assert!((since_boot().as_secs_f64() - kernel).abs() < 5.0);
    }

    /// Only the interface that was named is changed, and a saved profile never is.
    #[test]
    fn the_pause_modifies_one_device_and_no_saved_profile() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nizho-pause-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tool, log) = (dir.join("nmcli"), dir.join("calls"));
        let script = format!("#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in *CON-UUID*) echo u1 ;; *method*) printf 'auto\\nauto\\n' ;; esac\n", log.display());
        std::fs::write(&tool, script).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(pause_with(tool.to_str().unwrap(), "wlan0"));
        let calls = std::fs::read_to_string(&log).unwrap();
        assert_eq!(calls.lines().collect::<Vec<_>>(), [
            "--wait 10 -g GENERAL.CON-UUID device show wlan0",
            "--wait 10 -g ipv4.method,ipv6.method connection show uuid u1",
            "--wait 10 device modify wlan0 connection.dns-over-tls no +ipv4.dns-search ~. +ipv6.dns-search ~.",
        ]);
        assert!(!pause_with("/nonexistent/nmcli", "wlan0"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
