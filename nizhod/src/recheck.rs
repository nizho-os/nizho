//! Checks the settings that belong to a network soon after a network came up or went, instead of at the next check of all
//! settings (up to 60 seconds later). NetworkManager's dispatcher asks for it over D-Bus
//! (`Recheck`, system/NetworkManager/70-nizho-recheck). Until the check has run, a network that
//! is allowed to use its own DNS server is asked beside the usual server, not instead of it.

use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

use crate::enforcers::AsyncEnforcer;
use crate::state::SharedState;

/// The pauses before the three checks that follow a request. The first is made at once: after a
/// network that was allowed its own server has gone, the resolver file has no "~." until a check
/// puts it back, and the next network's server could be asked meanwhile. NetworkManager says
/// "up" and tells the resolver about the network's servers at about the same time, so the second
/// check comes a moment later, and the third one catches what came later still, such as servers
/// announced over IPv6.
const WAITS: [Duration; 3] = [Duration::ZERO, Duration::from_millis(500), Duration::from_secs(3)];

/// Waits for requests and checks DNS for each. Like the periodic check, it repairs only what
/// the check finds wrong. Requests that come in meanwhile count as one, so however often it is
/// asked, there are at most three checks in 3.5 seconds. With the last one come the other two settings
/// that a network decides, its MAC address and temporary IPv6 addresses.
pub async fn run(request: Arc<Notify>, enforcers: Arc<Vec<Box<dyn AsyncEnforcer>>>, state: SharedState,
                 lock: Arc<tokio::sync::Mutex<()>>) {
    loop {
        request.notified().await;
        for (i, wait) in WAITS.into_iter().enumerate() {
            tokio::time::sleep(wait).await;
            let _guard = lock.lock().await;
            crate::reconcile::reconcile_only(&enforcers, &state, false, Some("dns")).await;
            if i + 1 < WAITS.len() { continue; }
            // What the screen says of the address and of IPv6 is about this network from now on, not about
            // the one before. After sleep nothing was looked at for long, so everything is.
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
            if crate::reconcile::fresh(state.read().await.last_check, now) {
                for name in ["mac", "ipv6"] {
                    crate::reconcile::reconcile_only(&enforcers, &state, false, Some(name)).await;
                }
            } else {
                crate::reconcile::reconcile(&enforcers, &state, false).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use crate::{error::NizhodError, state::NizhodState};
    use nizho_shell_common::DnsStatus;

    #[derive(Clone, Default)]
    struct Counted { name: &'static str, wrong: Arc<AtomicBool>, checks: Arc<AtomicUsize>, repairs: Arc<AtomicUsize> }
    #[async_trait::async_trait]
    impl AsyncEnforcer for Counted {
        fn name(&self) -> &'static str { self.name }
        async fn enforce(&self) -> Result<(), NizhodError> { self.repairs.fetch_add(1, SeqCst); Ok(()) }
        async fn update_state(&self, s: &SharedState) {
            self.checks.fetch_add(1, SeqCst);
            if self.name == "dns" {
                s.write().await.dns_status = if self.wrong.load(SeqCst) { DnsStatus::Degraded } else { DnsStatus::Encrypted };
            } else {
                let mut s = s.write().await;
                (s.mac_randomization, s.ipv6_privacy, s.hostname_privacy) = (true, true, true);
            }
        }
    }

    fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() }

    /// The computer slept: the network is up again, and nothing was looked at for an hour.
    #[tokio::test(start_paused = true)]
    async fn after_sleep_a_look_at_dns_does_not_make_the_rest_fresh() {
        let counted = |name| Counted { name, ..Default::default() };
        let (dns, mac, name) = (counted("dns"), counted("mac"), counted("hostname"));
        let es: Arc<Vec<Box<dyn AsyncEnforcer>>> = Arc::new(vec![Box::new(mac.clone()), Box::new(dns.clone()), Box::new(name.clone())]);
        let slept = now() - 3600;
        let state: SharedState = Arc::new(tokio::sync::RwLock::new(NizhodState { last_check: slept, ..NizhodState::default() }));
        let request = Arc::new(Notify::new());
        let task = tokio::spawn(run(request.clone(), es, state.clone(), Arc::default()));
        request.notify_one();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(dns.checks.load(SeqCst), 2);
        assert_eq!(state.read().await.last_check, slept, "only DNS was looked at");
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(mac.checks.load(SeqCst) > 0 && name.checks.load(SeqCst) > 0, "then everything");
        assert!(state.read().await.last_check >= slept + 3600);
        // A new network a moment later: its address is looked at, the computer's name is not.
        let (m, n) = (mac.checks.load(SeqCst), name.checks.load(SeqCst));
        request.notify_one();
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(mac.checks.load(SeqCst) > m);
        assert_eq!(name.checks.load(SeqCst), n);
        task.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn recheck_checks_without_forcing_a_repair() {
        let (dns, other) = (Counted { name: "dns", ..Default::default() }, Counted { name: "ipv6", ..Default::default() });
        let es: Arc<Vec<Box<dyn AsyncEnforcer>>> = Arc::new(vec![Box::new(dns.clone()), Box::new(other.clone())]);
        let state: SharedState = Arc::new(tokio::sync::RwLock::new(NizhodState { last_check: now(), ..NizhodState::default() }));
        let (request, lock) = (Arc::new(Notify::new()), Arc::new(tokio::sync::Mutex::new(())));
        let task = tokio::spawn(run(request.clone(), es, state, lock.clone()));
        let second = Duration::from_secs(1);
        tokio::time::sleep(10 * second).await;
        assert_eq!(dns.checks.load(SeqCst), 0, "nobody asked");
        request.notify_one();
        tokio::time::sleep(second / 100).await;
        assert_eq!(dns.checks.load(SeqCst), 1, "at once: a network that went leaves the resolver file open until then");
        tokio::time::sleep(second).await;
        assert_eq!(dns.checks.load(SeqCst), 2, "within a second");
        tokio::time::sleep(10 * second).await;
        assert_eq!((dns.checks.load(SeqCst), dns.repairs.load(SeqCst)), (3, 0), "a good setting is not applied again");
        assert_eq!(other.checks.load(SeqCst), 1, "the other settings of a network once");
        // Asked a thousand times in ten seconds: no more than three checks in 3.5 seconds.
        for _ in 0..1000 { request.notify_one(); tokio::time::sleep(second / 100).await; }
        tokio::time::sleep(10 * second).await;
        let checks = dns.checks.load(SeqCst) - 3;
        assert!((6..=12).contains(&checks), "{checks}");
        // The full check is running: this one waits for it.
        let before = dns.checks.load(SeqCst);
        let guard = lock.lock().await;
        request.notify_one();
        tokio::time::sleep(5 * second).await;
        assert_eq!(dns.checks.load(SeqCst), before);
        drop(guard);
        tokio::time::sleep(5 * second).await;
        assert_eq!(dns.checks.load(SeqCst), before + 3);
        // What the check finds wrong is repaired, once: the second look does not repeat it.
        dns.wrong.store(true, SeqCst);
        request.notify_one();
        tokio::time::sleep(5 * second).await;
        assert_eq!(dns.repairs.load(SeqCst), 1);
        task.abort();
    }
}
