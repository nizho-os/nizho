use std::sync::Arc;
use zbus::interface;

use crate::enforcers::AsyncEnforcer;
use crate::state::SharedState;
use crate::reconcile;

pub struct NizhodIface {
    pub authorization_lock: tokio::sync::Mutex<()>,
    pub enforcement_lock: Arc<tokio::sync::Mutex<()>>,
    pub state:     SharedState,
    pub enforcers: Arc<Vec<Box<dyn AsyncEnforcer>>>,
    /// Wakes the DNS check in recheck.rs.
    pub recheck:   Arc<tokio::sync::Notify>,
}

#[interface(name = "org.nizho.nizhod")]
impl NizhodIface {
    // — Properties —

    #[zbus(property(emits_changed_signal = "false"))]
    async fn last_check(&self) -> u64 {
        self.state.read().await.last_check
    }

    #[zbus(property)]
    async fn privacy_score(&self) -> u8 {
        self.state.read().await.privacy_score
    }

    #[zbus(property)]
    async fn mac_randomization(&self) -> bool {
        self.state.read().await.mac_randomization
    }

    #[zbus(property)]
    async fn dns_status(&self) -> String {
        self.state.read().await.dns_status.as_str().to_owned()
    }

    #[zbus(property)]
    async fn hostname_privacy(&self) -> bool {
        self.state.read().await.hostname_privacy
    }

    #[zbus(property)]
    async fn ipv6_privacy(&self) -> bool {
        self.state.read().await.ipv6_privacy
    }

    #[zbus(property)]
    async fn firewall(&self) -> bool {
        self.state.read().await.firewall
    }

    /// True while phones may find this computer on networks marked as home.
    /// The firewall still counts as in place: the exception is scoped, and
    /// the dashboard names it next to the count.
    #[zbus(property)]
    async fn phone_link_at_home(&self) -> bool {
        self.state.read().await.phone_link_at_home
    }

    /// True while remote login (SSH) is allowed on networks marked as home.
    #[zbus(property)]
    async fn remote_login_at_home(&self) -> bool {
        self.state.read().await.remote_login_at_home
    }

    #[zbus(property)]
    async fn sandbox_status(&self) -> String {
        self.state.read().await.sandbox_status.as_str().to_owned()
    }

    #[zbus(property)]
    async fn browser_sandbox(&self) -> String {
        self.state.read().await.browser_sandbox.as_str().to_owned()
    }

    /// What each setting's value is and whether somebody chose it, one map for each setting and
    /// place (record.rs). Network names are in it, as in the event log.
    #[zbus(property(emits_changed_signal = "false"))]
    async fn settings(&self) -> Vec<std::collections::HashMap<String, String>> {
        self.state.read().await.settings.iter().map(crate::record::Entry::map).collect()
    }

    // — Methods —

    /// A network came up: check the DNS setting now. For root only (the bus policy refuses
    /// everybody else, and so does this). It takes nothing from the caller and returns at once;
    /// how often the check then runs is bounded in recheck.rs.
    async fn recheck(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<()> {
        super::authorization::root_only(conn, &header).await?;
        self.recheck.notify_one();
        Ok(())
    }

    async fn enforce_all(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<()> {
        // Bound pending authentication prompts without holding the periodic
        // enforcement mutex while somebody is entering their password.
        let auth_guard = self.authorization_lock.try_lock()
            .map_err(|_| zbus::fdo::Error::Failed("Another authorization request is pending".into()))?;
        super::authorization::check(conn, &header, super::authorization::ENFORCE).await?;
        drop(auth_guard);
        let _guard = self.enforcement_lock.try_lock()
            .map_err(|_| zbus::fdo::Error::Failed("Enforcement is already running; try again shortly".into()))?;
        let failed = reconcile::reconcile(&self.enforcers, &self.state, true).await;
        if failed.is_empty() {
            Ok(())
        } else {
            Err(zbus::fdo::Error::Failed(format!("Not confirmed: {}", failed.join(", "))))
        }
    }

    /// Undoes a choice the person made, for the setting named `id`: the computer name goes back to
    /// the one chosen in setup, else "nizho". Nothing else can be put back this way, and the caller
    /// does not say what to set.
    async fn put_back(
        &self,
        id: &str,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<()> {
        let e = self.enforcers.iter().find(|e| id == "hostname" && e.name() == id)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs("Not a setting that can be put back here".into()))?;
        let auth_guard = self.authorization_lock.try_lock()
            .map_err(|_| zbus::fdo::Error::Failed("Another authorization request is pending".into()))?;
        super::authorization::check(conn, &header, super::authorization::PUT_BACK).await?;
        drop(auth_guard);
        let _guard = self.enforcement_lock.lock().await;
        let done = tokio::time::timeout(std::time::Duration::from_secs(15), e.put_back()).await;
        let failed = reconcile::reconcile_only(&self.enforcers, &self.state, false, Some(e.name())).await;
        match done {
            Ok(Ok(())) if failed.is_empty() => Ok(()),
            _ => Err(zbus::fdo::Error::Failed("The setting could not be put back".into())),
        }
    }
}
