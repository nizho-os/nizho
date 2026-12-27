pub mod dns;
pub mod hostname;
pub mod ipv6;
pub mod firewall;
pub mod mac;
pub mod sandbox;

use crate::error::NizhodError;
use crate::state::SharedState;

#[async_trait::async_trait]
pub trait AsyncEnforcer: Send + Sync {
    fn name(&self) -> &'static str;
    async fn enforce(&self) -> Result<(), NizhodError>;
    async fn update_state(&self, state: &SharedState);
    /// Undoes a choice the person made here, because they asked for it. Refused where there is none
    /// that is undone this way.
    async fn put_back(&self) -> Result<(), NizhodError> {
        Err(NizhodError::Enforce("nothing to put back".into()))
    }
    /// Makes a choice again that is missing after going back a version (record.rs), because the person
    /// asked for it. For a network's choice Settings asks NetworkManager.
    async fn use_again(&self) -> Result<(), NizhodError> {
        Err(NizhodError::Enforce("nothing to use again".into()))
    }
    /// Closes the ports this setting shows as open, because the person asked for it.
    async fn close_ports(&self) -> Result<(), NizhodError> {
        Err(NizhodError::Enforce("no ports here".into()))
    }
    /// Opens the ports whose switch is on where somebody closed them, because the person asked for it.
    async fn open_ports(&self) -> Result<(), NizhodError> {
        Err(NizhodError::Enforce("no ports here".into()))
    }
    /// Leaves these open ports, as published, open without asking again, because the person said so.
    async fn keep_open(&self, _ports: &[String]) -> Result<(), NizhodError> {
        Err(NizhodError::Enforce("no ports here".into()))
    }
    /// What the last check saw, as text that only changes when the situation does: a repair that did
    /// not help is held back while it stays the same. None when the check got no answer, or still
    /// sees something that enforce() puts right by itself, so somebody else undid it: then the repair
    /// is never held back.
    fn finding(&self) -> Option<String> { Some(String::new()) }
    /// Whether a good check proves everything enforce() sets. If not, enforce() also runs when
    /// nizhod starts and the check is good.
    fn check_covers_repair(&self) -> bool { false }
}
