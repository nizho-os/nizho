use serde::Deserialize;
use std::fs;
use tracing::warn;

const CONFIG_PATH: &str = "/etc/nizhod/nizhod.toml";

#[derive(Deserialize)]
pub struct Config {
    #[serde(default = "default_check_interval")]
    pub check_interval_secs: u64,
    #[serde(default)]
    pub dns: DnsConfig,
    #[serde(default)]
    pub hostname: HostnameConfig,
    #[serde(default)]
    pub phone_link: PhoneLinkConfig,
    #[serde(default)]
    pub remote_login: RemoteLoginConfig,
}

#[derive(Deserialize)]
pub struct RemoteLoginConfig {
    /// Holds the word "on" when the user allowed remote login (SSH) on home networks.
    #[serde(default = "default_remote_login_state")]
    pub state_path: String,
}

#[derive(Deserialize)]
pub struct PhoneLinkConfig {
    /// Holds the word "on" when the user allowed phones to find this computer.
    #[serde(default = "default_phone_link_state")]
    pub state_path: String,
}

#[derive(Deserialize)]
pub struct DnsConfig {
    #[serde(default = "default_dns_server")]
    pub server: String,
    #[serde(default = "default_dns_name")]
    pub tls_name: String,
}

#[derive(Deserialize)]
pub struct HostnameConfig {
    #[serde(default = "default_hostname")]
    pub name: String,
}

impl Config {
    pub fn load() -> Self {
        match fs::read_to_string(CONFIG_PATH) {
            Ok(contents) => Self::parse(&contents),
            Err(_) => Self::default(),
        }
    }

    /// Reads the settings from text. The values end up in a system file or on a command line, so one that
    /// is not what it should be is replaced by the default, with a warning, and never passed on.
    fn parse(contents: &str) -> Self {
        let mut cfg: Self = toml::from_str(contents).unwrap_or_else(|e| {
            warn!("config parse error: {e}, using defaults");
            Self::default()
        });
        // The address and the name in its certificate belong together: one default beside one other value
        // would fail the certificate check, and with it every lookup.
        if cfg.dns.server.parse::<std::net::IpAddr>().is_err() || !is_dns_name(&cfg.dns.tls_name) {
            warn!("dns.server is not an IP address or dns.tls_name is not a host name, using the default for both");
            cfg.dns = DnsConfig::default();
        }
        if !is_label(&cfg.hostname.name) || cfg.hostname.name.bytes().any(|b| b.is_ascii_uppercase()) {
            warn!("hostname.name is not a lower-case host name, using the default");
            cfg.hostname = HostnameConfig::default();
        }
        if !cfg.phone_link.state_path.starts_with('/') {
            warn!("phone_link.state_path is not a full path, using the default");
            cfg.phone_link = PhoneLinkConfig::default();
        }
        if !cfg.remote_login.state_path.starts_with('/') {
            warn!("remote_login.state_path is not a full path, using the default");
            cfg.remote_login = RemoteLoginConfig::default();
        }
        cfg
    }
}

/// One part of a host name: letters, digits and hyphens, with no hyphen first or last.
fn is_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !label.starts_with('-')
        && !label.ends_with('-')
}

/// A name a computer can have: one label, or several with dots, as the kernel takes it.
pub fn is_host_name(name: &str) -> bool {
    name.len() <= 64 && name.split('.').all(is_label)
}

/// A full host name such as `dns.quad9.net`.
fn is_dns_name(name: &str) -> bool {
    name.len() <= 253 && name.contains('.') && name.split('.').all(is_label)
}

impl Default for Config {
    fn default() -> Self {
        Self {
            check_interval_secs: default_check_interval(),
            dns: DnsConfig::default(),
            hostname: HostnameConfig::default(),
            phone_link: PhoneLinkConfig::default(),
            remote_login: RemoteLoginConfig::default(),
        }
    }
}

impl Default for DnsConfig {
    fn default() -> Self {
        Self {
            server: default_dns_server(),
            tls_name: default_dns_name(),
        }
    }
}

impl Default for PhoneLinkConfig {
    fn default() -> Self {
        Self {
            state_path: default_phone_link_state(),
        }
    }
}

impl Default for RemoteLoginConfig {
    fn default() -> Self {
        Self {
            state_path: default_remote_login_state(),
        }
    }
}

impl Default for HostnameConfig {
    fn default() -> Self {
        Self {
            name: default_hostname(),
        }
    }
}

fn default_check_interval() -> u64 { 60 }
fn default_dns_server() -> String { "9.9.9.9".into() }
fn default_dns_name() -> String { "dns.quad9.net".into() }
fn default_hostname() -> String { "nizho".into() }
fn default_phone_link_state() -> String { "/etc/nizho/phone-link".into() }
fn default_remote_login_state() -> String { "/etc/nizho/remote-login".into() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_link_state_path_defaults_and_can_be_set() {
        assert_eq!(Config::default().phone_link.state_path, "/etc/nizho/phone-link");
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.phone_link.state_path, "/etc/nizho/phone-link");
        let c: Config = toml::from_str("[phone_link]\nstate_path = \"/tmp/x\"").unwrap();
        assert_eq!(c.phone_link.state_path, "/tmp/x");
    }

    #[test]
    fn remote_login_state_path_defaults_and_can_be_set() {
        assert_eq!(Config::default().remote_login.state_path, "/etc/nizho/remote-login");
        let c: Config = toml::from_str("[remote_login]\nstate_path = \"/tmp/y\"").unwrap();
        assert_eq!(c.remote_login.state_path, "/tmp/y");
    }

    fn dns(server: &str, tls_name: &str) -> (String, String) {
        let c = Config::parse(&format!("[dns]\nserver = {server:?}\ntls_name = {tls_name:?}\n"));
        (c.dns.server, c.dns.tls_name)
    }

    #[test]
    fn good_values_are_kept() {
        assert_eq!(dns("2620:fe::fe", "dns.quad9.net"), ("2620:fe::fe".into(), "dns.quad9.net".into()));
        assert_eq!(dns("9.9.9.11", "dns11.quad9.net").0, "9.9.9.11");
        for name in ["nizho", "ram-pc", "a", "laptop2"] {
            assert_eq!(Config::parse(&format!("[hostname]\nname = \"{name}\"\n")).hostname.name, name);
        }
        let shipped = Config::parse(include_str!("../nizhod.toml"));
        assert_eq!((shipped.check_interval_secs, shipped.dns.server.as_str(), shipped.hostname.name.as_str()), (60, "9.9.9.9", "nizho"));
    }

    #[test]
    fn a_value_that_could_add_a_line_or_an_option_is_replaced() {
        let good = ("9.9.9.9".to_string(), "dns.quad9.net".to_string());
        // A new line would add a setting to the resolver's file. The pair is replaced together.
        for (server, name) in [("9.9.9.9\nDNSOverTLS=no", "dns.quad9.net"), ("9.9.9.11", "x.y\nFallbackDNS=1.1.1.1"),
                               ("dns.example", "dns.example"), ("", "dns.quad9.net"), ("9.9.9.11", "quad9"),
                               ("9.9.9.11", "dns..net"), ("9.9.9.11", "dns.quad9.net#x"), ("9.9.9.11", "dns.quad9.net ")] {
            assert_eq!(dns(server, name), good, "{server:?} {name:?}");
        }
        // A leading hyphen would be read as an option by hostnamectl.
        for name in ["--transient", "", "Nizho", "a b", "a.b", "a-", "a\nb", &"a".repeat(64)] {
            assert_eq!(Config::parse(&format!("[hostname]\nname = {name:?}\n")).hostname.name, "nizho", "{name:?}");
        }
        let c = Config::parse("[phone_link]\nstate_path = \"phone\"\n[remote_login]\nstate_path = \"\"\n");
        assert_eq!((c.phone_link.state_path.as_str(), c.remote_login.state_path.as_str()), ("/etc/nizho/phone-link", "/etc/nizho/remote-login"));
    }

    #[test]
    fn text_that_is_not_toml_gives_the_defaults() {
        assert_eq!(Config::parse("this is not toml [").hostname.name, "nizho");
    }
}
