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
    /// What the last check saw, as text that only changes when the situation does: a repair that did
    /// not help is held back while it stays the same. None when the check got no answer, or still
    /// sees something that enforce() puts right by itself, so somebody else undid it: then the repair
    /// is never held back.
    fn finding(&self) -> Option<String> { Some(String::new()) }
    /// Whether a good check proves everything enforce() sets. If not, enforce() also runs when
    /// nizhod starts and the check is good.
    fn check_covers_repair(&self) -> bool { false }
}
