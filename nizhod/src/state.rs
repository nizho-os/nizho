use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tokio::time::Instant;
use nizho_shell_common::{BrowserSandbox, DnsStatus, SandboxStatus};

pub type SharedState = Arc<RwLock<NizhodState>>;

impl NizhodState {
    pub fn control_healthy(&self, name: &str) -> bool {
        match name {
            // A network where the user chose the real address (Settings > Internet): there is
            // nothing to put right, and MacRandomization still says it is not private.
            "mac" => self.mac_randomization || self.real_mac_chosen,
            // A per-network exception the user chose isn't a failure: there is
            // nothing to re-apply, and retrying would log a "drift" every cycle.
            // The dashboard and tray still show DNS as unencrypted there. The same
            // holds while encrypted DNS is paused for a sign-in page: the pause
            // ends by itself (or is lifted), and re-applying cannot help. A server
            // that can't be reached, or no internet at all, is the network's doing:
            // the resolver is configured, and restarting it would only loop. A VPN
            // that brings its own DNS is the user's choice too.
            "dns" => self.dns_status.is_encrypted()
                || matches!(self.dns_status, DnsStatus::ForcedPlaintext | DnsStatus::PausedForSignIn
                    | DnsStatus::VpnDns | DnsStatus::ServerUnreachable | DnsStatus::Offline),
            "hostname" => self.hostname_privacy,
            "ipv6" => self.ipv6_privacy,
            "firewall" => self.firewall,
            "sandbox" => self.sandbox_status.is_active() && self.browser_sandbox.is_isolated(),
            _ => false,
        }
    }

    pub fn invalidate(&mut self, name: &str) {
        match name {
            "mac" => {
                self.mac_randomization = false;
                self.real_mac_chosen = false;
            }
            "dns" => {
                self.dns_status = DnsStatus::Error;
                self.settings.retain(|e| !matches!(e.id, "dns" | "dns-vpn"));
            }
            "hostname" => {
                self.hostname_privacy = false;
                self.settings.retain(|e| e.id != "hostname");
            }
            "ipv6" => {
                self.ipv6_privacy = false;
                self.settings.retain(|e| e.id != "ipv6");
            }
            "firewall" => {
                self.firewall = false;
                self.phone_link_at_home = false;
                self.remote_login_at_home = false;
            }
            "sandbox" => {
                self.sandbox_status = SandboxStatus::Inactive;
                self.browser_sandbox = BrowserSandbox::None;
            }
            _ => (),
        }
    }
}

/// A repair that did not help: when it ended, and what the check found right after it.
#[derive(Debug, Clone)]
pub struct Held {
    pub at: Instant,
    pub finding: String,
}

#[derive(Debug, Clone)]
pub struct NizhodState {
    /// Repairs that are not repeated for now, by control (reconcile.rs). Not published.
    pub held: HashMap<&'static str, Held>,
    /// Unix seconds of the last completed reconcile; zero until one completes.
    pub last_check: u64,
    pub privacy_score: u8,
    pub mac_randomization: bool,
    /// The real hardware address is in use, and only where the user chose it. Not published.
    pub real_mac_chosen: bool,
    pub dns_status: DnsStatus,
    pub hostname_privacy: bool,
    pub ipv6_privacy: bool,
    /// Incoming connections rejected by the Nizho firewall zone.
    pub firewall: bool,
    /// Phone linking is allowed on home networks (and the firewall is confirmed).
    pub phone_link_at_home: bool,
    /// Remote login (SSH) is allowed on home networks (and the firewall is confirmed).
    pub remote_login_at_home: bool,
    pub sandbox_status: SandboxStatus,
    pub browser_sandbox: BrowserSandbox,
    /// What each setting's value is and whether somebody chose it (record.rs).
    pub settings: Vec<crate::record::Entry>,
}

impl Default for NizhodState {
    fn default() -> Self {
        Self {
            held: HashMap::new(),
            last_check: 0,
            privacy_score: 0,
            mac_randomization: false,
            real_mac_chosen: false,
            dns_status: DnsStatus::Unknown("Initializing".into()),
            hostname_privacy: false,
            ipv6_privacy: false,
            firewall: false,
            phone_link_at_home: false,
            remote_login_at_home: false,
            sandbox_status: SandboxStatus::Unknown("Initializing".into()),
            browser_sandbox: BrowserSandbox::Unknown("Initializing".into()),
            settings: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_chosen_real_address_needs_no_repair_and_is_not_private() {
        let mut s = NizhodState { real_mac_chosen: true, ..NizhodState::default() };
        assert!(s.control_healthy("mac"));
        assert!(!s.mac_randomization);
        assert_eq!(crate::score::compute(&s), 0);
        s.invalidate("mac");
        assert!(!s.control_healthy("mac"));
    }
    #[test]
    fn a_user_dns_exception_needs_no_retry_but_other_plaintext_does() {
        let mut s = NizhodState::default();
        s.dns_status = DnsStatus::ForcedPlaintext;
        assert!(s.control_healthy("dns"));
        s.dns_status = DnsStatus::PausedForSignIn;
        assert!(s.control_healthy("dns"));
        for d in [DnsStatus::VpnDns, DnsStatus::ServerUnreachable, DnsStatus::Offline] {
            s.dns_status = d;
            assert!(s.control_healthy("dns"));
        }
        for d in [DnsStatus::Plaintext, DnsStatus::Degraded, DnsStatus::Error] {
            s.dns_status = d;
            assert!(!s.control_healthy("dns"));
        }
    }
}
