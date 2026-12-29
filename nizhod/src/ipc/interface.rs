use std::sync::Arc;
use zbus::interface;

use crate::enforcers::AsyncEnforcer;
use crate::state::SharedState;
use crate::reconcile;

pub struct NizhodIface {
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
        // The periodic enforcement mutex is not held while somebody is entering their password, and
        // authorization::check lets each account have one question open at a time.
        super::authorization::check(conn, &header, super::authorization::ENFORCE, None).await?;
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
        self.set(id, conn, &header, true).await
    }

    /// Makes the choice again that is missing after going back a version (record.rs): the computer
    /// name. The value is nizhod's, the caller does not say it.
    async fn use_again(
        &self,
        id: &str,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<()> {
        self.set(id, conn, &header, false).await
    }

    /// Leaves open ports open without asking again. `ports` names them as `Settings` has them; anything
    /// else is refused. Nothing is opened by this.
    async fn keep_open(
        &self,
        ports: Vec<String>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<()> {
        let shown = |p: &String, st: &crate::state::NizhodState| st.settings.iter().any(|e| e.id == "firewall" && !e.more.contains_key("for") && e.scope == *p);
        let e = self.enforcers.iter().find(|e| e.name() == "firewall");
        let known = { let st = self.state.read().await; !ports.is_empty() && ports.iter().all(|p| shown(p, &st)) };
        let e = e.filter(|_| known).ok_or_else(|| zbus::fdo::Error::InvalidArgs("Not an open port that is asked about".into()))?;
        let message = {
            let st = self.state.read().await;
            let names: Vec<&str> = st.settings.iter().filter(|e| e.id == "firewall" && ports.contains(&e.scope))
                .map(|e| e.more.get("ports").map_or_else(|| e.scope.split(' ').next().unwrap_or_default(), String::as_str)).collect();
            super::authorization::keep_message(&names)
        };
        super::authorization::check(conn, &header, super::authorization::PORTS, message).await?;
        let _guard = self.enforcement_lock.lock().await;
        e.keep_open(&ports).await.map_err(|_| zbus::fdo::Error::Failed("The port is no longer open the same way".into()))?;
        reconcile::reconcile_only(&self.enforcers, &self.state, false, Some(e.name())).await;
        Ok(())
    }

    /// Closes the ports of Phone linking and Remote login on networks that are not marked as home. Nothing
    /// is taken from the caller.
    async fn close_ports(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<()> {
        self.ports(conn, &header, false).await
    }

    /// Opens the ports of Phone linking and Remote login on home networks again, where somebody closed them
    /// while their switch is on. Nothing is taken from the caller, and no other port is opened.
    async fn open_ports(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<()> {
        self.ports(conn, &header, true).await
    }

    /// The person does not want a missing choice again. `dev` is the card of the network it is for,
    /// empty for one about the whole computer. No setting changes. It is for the person at the computer;
    /// the computer name was an administrator's choice, so there an administrator answers.
    async fn forget(
        &self,
        id: &str,
        dev: &str,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<()> {
        super::authorization::check(conn, &header, if id == "hostname" { super::authorization::PUT_BACK } else { super::authorization::FORGET }, None).await?;
        let mut st = self.state.write().await;
        for e in st.settings.iter_mut().filter(|e| e.id == id && e.more.get("dev").map(String::as_str).unwrap_or_default() == dev) {
            if e.more.remove("missing").is_some() { crate::record::store().forget(e.id, &e.scope); }
        }
        Ok(())
    }
}

impl NizhodIface {
    /// For `ClosePorts` and `OpenPorts`.
    async fn ports(&self, conn: &zbus::Connection, header: &zbus::message::Header<'_>, open: bool) -> zbus::fdo::Result<()> {
        let e = self.enforcers.iter().find(|e| e.name() == "firewall")
            .ok_or_else(|| zbus::fdo::Error::Failed("The firewall is not looked after here".into()))?;
        let (phone, remote) = (super::authorization::port_list(crate::enforcers::firewall::KDECONNECT_PORTS.iter().copied()),
                               super::authorization::port_list(crate::enforcers::firewall::SSH_PORTS.iter().copied()));
        let message = if open {
            format!("Administrator authentication is required to open the ports of Phone linking ({phone}) and Remote login ({remote}) on home networks again, where their switch is on.")
        } else {
            format!("Administrator authentication is required to close the ports of Phone linking ({phone}) and Remote login ({remote}) on networks that are not marked as home.")
        };
        super::authorization::check(conn, header, super::authorization::PORTS, Some(message)).await?;
        let _guard = self.enforcement_lock.lock().await;
        let done = tokio::time::timeout(std::time::Duration::from_secs(15), async { if open { e.open_ports().await } else { e.close_ports().await } }).await;
        // Something else can still be open: that is not about this.
        reconcile::reconcile_only(&self.enforcers, &self.state, false, Some(e.name())).await;
        match done {
            Ok(Ok(())) => Ok(()),
            _ if open => Err(zbus::fdo::Error::Failed("Not every port could be opened".into())),
            _ => Err(zbus::fdo::Error::Failed("Not every port could be closed".into())),
        }
    }

    /// For `PutBack` and `UseAgain`: asks for permission, changes the setting and checks it.
    async fn set(&self, id: &str, conn: &zbus::Connection, header: &zbus::message::Header<'_>, back: bool) -> zbus::fdo::Result<()> {
        let e = self.enforcers.iter().find(|e| id == "hostname" && e.name() == id)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs("Not a setting that can be changed here".into()))?;
        super::authorization::check(conn, header, super::authorization::PUT_BACK, None).await?;
        let _guard = self.enforcement_lock.lock().await;
        let done = tokio::time::timeout(std::time::Duration::from_secs(15), if back { e.put_back() } else { e.use_again() }).await;
        let failed = reconcile::reconcile_only(&self.enforcers, &self.state, false, Some(e.name())).await;
        match done {
            Ok(Ok(())) if failed.is_empty() => Ok(()),
            _ => Err(zbus::fdo::Error::Failed("The setting could not be changed".into())),
        }
    }
}
