use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::Instant;

use crate::{enforcers::AsyncEnforcer, score, state::{Held, SharedState}};

/// A repair that ran without an error and did not help is repeated this often at most, unless the check finds something
/// else than it did right after that repair, or the user asks for it.
pub const RETRY_EVERY: Duration = Duration::from_secs(600);

/// Whether a check of everything at `last` still counts. The dashboard and the bar draw the same line.
pub fn fresh(last: u64, now: u64) -> bool { last > 0 && now.checked_sub(last).is_some_and(|age| age < 90) }

/// Checks one control and returns what was found (see `AsyncEnforcer::finding`).
async fn observe(e: &dyn AsyncEnforcer, state: &SharedState) -> Option<String> {
    if tokio::time::timeout(Duration::from_secs(15), e.update_state(state)).await.is_err() {
        state.write().await.invalidate(e.name());
        return None;
    }
    e.finding()
}

/// Controls that logged a drift and have not been confirmed since. Lets the
/// log say "confirmed again" even when the setting came back without nizhod
/// applying it (for example firewalld restarted by hand), so the event list
/// never shows a drift as unresolved after it is fixed.
fn drifted() -> &'static Mutex<HashSet<&'static str>> {
    static SET: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Locks a mutex even when another thread panicked while holding it. Rust
/// marks such a mutex poisoned and `lock().unwrap()` would then panic on every
/// later use, which here would stop the reconcile loop for good. Only use this
/// where the guarded value is valid after any interrupted operation. That holds
/// for the drift set: an insert or remove either happened or did not.
fn lock_recovering<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        tracing::warn!("a thread panicked while holding a nizhod lock; continuing with its last contents");
        mutex.clear_poison();
        poisoned.into_inner()
    })
}

/// Called under one shared mutex by the periodic loop and the D-Bus method.
/// Every failed control is repaired, regardless of the aggregate score. When that ran without
/// an error and did not help, it stays reported as failed and the same repair waits (`RETRY_EVERY`). The finding it is compared
/// with was made after our own repair, so the change signal that repair causes repeats nothing.
pub async fn reconcile(enforcers: &[Box<dyn AsyncEnforcer>], state: &SharedState, force: bool) -> Vec<String> {
    reconcile_only(enforcers, state, force, None).await
}

/// The first pass after nizhod started: repairs what the check finds wrong, and what it cannot
/// vouch for (see `AsyncEnforcer::check_covers_repair`).
pub async fn reconcile_at_start(enforcers: &[Box<dyn AsyncEnforcer>], state: &SharedState) -> Vec<String> {
    pass(enforcers, state, |e| !e.check_covers_repair(), true, None).await
}

/// The same, for one control by name (None = all).
pub async fn reconcile_only(enforcers: &[Box<dyn AsyncEnforcer>], state: &SharedState, force: bool, only: Option<&str>) -> Vec<String> {
    pass(enforcers, state, |_| force, force, only).await
}

async fn pass(enforcers: &[Box<dyn AsyncEnforcer>], state: &SharedState, force: impl Fn(&dyn AsyncEnforcer) -> bool,
              log_times: bool, only: Option<&str>) -> Vec<String> {
    let mut failed = Vec::new();
    for e in enforcers.iter().filter(|e| only.is_none_or(|n| e.name() == n)) {
        let force = force(e.as_ref());
        let was_healthy = state.read().await.control_healthy(e.name());
        let t = Instant::now();
        let found = observe(e.as_ref(), state).await;
        let observe_ms = t.elapsed().as_millis() as u64;
        let healthy = state.read().await.control_healthy(e.name());
        let (mut enforce_ms, mut verify_ms, mut ok) = (0, 0, healthy);
        if was_healthy && !healthy {
            crate::log::log_event(e.name(), "drift", "Setting could not be confirmed; trying again");
            lock_recovering(drifted()).insert(e.name());
        } else if healthy && lock_recovering(drifted()).remove(e.name()) {
            let chosen = e.name() == "mac" && state.read().await.real_mac_chosen;
            crate::log::log_event(e.name(), "recovered",
                if chosen { "The real address is in use on a network that is set to use it" } else { "Setting confirmed again" });
        }
        let held = !healthy && state.read().await.held.get(e.name())
            .is_some_and(|h| Some(&h.finding) == found.as_ref() && h.at.elapsed() < RETRY_EVERY);
        if !held || force {
            state.write().await.held.remove(e.name());
        }
        if held && !force {
            failed.push(e.name().to_owned());
        } else if force || !healthy {
            let t = Instant::now();
            let applied = tokio::time::timeout(Duration::from_secs(15), e.enforce()).await;
            let apply_ok = matches!(applied, Ok(Ok(())));
            if !apply_ok {
                tracing::warn!(enforcer = e.name(), "enforcement failed or timed out");
            }
            enforce_ms = t.elapsed().as_millis() as u64;
            let t = Instant::now();
            let finding = observe(e.as_ref(), state).await;
            verify_ms = t.elapsed().as_millis() as u64;
            let verified = state.read().await.control_healthy(e.name());
            if let (true, false, Some(finding)) = (apply_ok, verified, finding) {
                state.write().await.held.insert(e.name(), Held { at: Instant::now(), finding });
            }
            ok = apply_ok && verified;
            if !apply_ok || !verified {
                failed.push(e.name().to_owned());
            } else if !healthy {
                lock_recovering(drifted()).remove(e.name());
                crate::log::log_event(e.name(), "recovered", "Setting confirmed after applying it again");
            }
        }
        if log_times {
            tracing::info!(control = e.name(), observe_ms, enforce_ms, verify_ms, ok, "full check of one control");
        }
        // A slow control must not starve the service watchdog between controls.
        let _ = sd_notify::notify(false, &[sd_notify::NotifyState::Watchdog]);
    }
    let mut s = state.write().await;
    s.privacy_score = score::compute(&s);
    let closed = s.firewall;
    crate::record::store().tell(&mut s.settings, only.is_none_or(|n| n == "ipv6"), closed);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    // The time is shown for all settings. One that was looked at does not make the others fresh again: after
    // sleep the network comes up long before the next check of everything.
    if only.is_none() || fresh(s.last_check, now) { s.last_check = now; }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}};
    use crate::{error::NizhodError, state::NizhodState};

    #[test]
    fn a_repair_of_the_computer_name_or_the_ipv6_values_is_never_held_back() {
        let cfg = crate::config::Config::default();
        assert_eq!(crate::enforcers::hostname::HostnameEnforcer::new(&cfg).finding(), None);
        assert_eq!(crate::enforcers::ipv6::Ipv6Enforcer::new(&cfg).finding(), None);
    }

    /// Never good. The repair counts itself and ends as the first field says.
    struct Unhelped(bool, Arc<AtomicUsize>);
    #[async_trait::async_trait]
    impl AsyncEnforcer for Unhelped {
        fn name(&self) -> &'static str { "hostname" }
        async fn enforce(&self) -> Result<(), NizhodError> {
            self.1.fetch_add(1, Ordering::SeqCst);
            if self.0 { Ok(()) } else { Err(NizhodError::Enforce("test failure".into())) }
        }
        async fn update_state(&self, s: &SharedState) { s.write().await.hostname_privacy = false; }
    }

    #[tokio::test(start_paused = true)]
    async fn unchanged_failure_is_reported_every_time_and_retried_every_ten_minutes() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(Unhelped(true, attempts.clone()))];
        let s = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));
        for minute in 0..=20 {
            assert_eq!(reconcile(&es, &s, false).await, ["hostname"]);
            assert_eq!(attempts.load(Ordering::SeqCst), 1 + minute / 10);
            tokio::time::advance(Duration::from_secs(60)).await;
        }
        assert_eq!(reconcile(&es, &s, true).await, ["hostname"]);
        assert_eq!(attempts.load(Ordering::SeqCst), 4, "asked for: not held back");
        assert!(!s.read().await.hostname_privacy);
        assert!(s.read().await.last_check > 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_repair_that_itself_failed_is_tried_again_every_round() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(Unhelped(false, attempts.clone()))];
        let s = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));
        // As in main.rs: five seconds apart just after the start, then a minute.
        for round in 1..=20 {
            assert_eq!(reconcile(&es, &s, false).await, ["hostname"]);
            assert_eq!(attempts.load(Ordering::SeqCst), round);
            tokio::time::advance(Duration::from_secs(if round <= 4 { 5 } else { 60 })).await;
        }
    }

    /// The repair runs, but no check ever finishes.
    struct NoAnswer(Arc<AtomicUsize>);
    #[async_trait::async_trait]
    impl AsyncEnforcer for NoAnswer {
        fn name(&self) -> &'static str { "hostname" }
        async fn enforce(&self) -> Result<(), NizhodError> { self.0.fetch_add(1, Ordering::SeqCst); Ok(()) }
        async fn update_state(&self, _: &SharedState) { std::future::pending::<()>().await; }
    }

    #[tokio::test(start_paused = true)]
    async fn a_repair_is_not_held_back_by_a_check_that_did_not_finish() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(NoAnswer(attempts.clone()))];
        let s = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));
        for round in 1..=3 {
            assert_eq!(reconcile(&es, &s, false).await, ["hostname"]);
            assert_eq!(attempts.load(Ordering::SeqCst), round);
        }
    }

    /// A value somebody can set wrong; the repair works while `works`.
    #[derive(Clone, Default)]
    struct Value { wrong: Arc<AtomicBool>, works: Arc<AtomicBool>, attempts: Arc<AtomicUsize> }
    #[async_trait::async_trait]
    impl AsyncEnforcer for Value {
        fn name(&self) -> &'static str { "hostname" }
        async fn enforce(&self) -> Result<(), NizhodError> {
            self.attempts.fetch_add(1, Ordering::SeqCst);
            if self.works.load(Ordering::SeqCst) { self.wrong.store(false, Ordering::SeqCst); }
            Ok(())
        }
        async fn update_state(&self, s: &SharedState) { s.write().await.hostname_privacy = !self.wrong.load(Ordering::SeqCst); }
    }

    #[tokio::test(start_paused = true)]
    async fn a_reapply_that_helped_leaves_no_repair_waiting() {
        let v = Value::default();
        let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(v.clone())];
        let s = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));
        v.wrong.store(true, Ordering::SeqCst);
        for _ in 0..2 { assert_eq!(reconcile(&es, &s, false).await, ["hostname"]); }
        assert_eq!(v.attempts.load(Ordering::SeqCst), 1, "waiting");
        v.works.store(true, Ordering::SeqCst);
        assert!(reconcile(&es, &s, true).await.is_empty());
        assert_eq!(v.attempts.load(Ordering::SeqCst), 2);
        // The same wrong value again, before any other check.
        v.wrong.store(true, Ordering::SeqCst);
        assert!(reconcile(&es, &s, false).await.is_empty(), "repaired at once");
        assert_eq!(v.attempts.load(Ordering::SeqCst), 3);
    }

    /// A control that is right already; the switch says whether its check covers its repair.
    struct Right(bool, Arc<AtomicUsize>);
    #[async_trait::async_trait]
    impl AsyncEnforcer for Right {
        fn name(&self) -> &'static str { "hostname" }
        async fn enforce(&self) -> Result<(), NizhodError> { self.1.fetch_add(1, Ordering::SeqCst); Ok(()) }
        async fn update_state(&self, s: &SharedState) { s.write().await.hostname_privacy = true; }
        fn check_covers_repair(&self) -> bool { self.0 }
    }

    #[tokio::test]
    async fn at_start_only_a_control_the_check_cannot_vouch_for_is_applied_again() {
        for (covered, at_start) in [(true, 0), (false, 1)] {
            let repairs = Arc::new(AtomicUsize::new(0));
            let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(Right(covered, repairs.clone()))];
            let s = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));
            assert!(reconcile_at_start(&es, &s).await.is_empty());
            assert_eq!(repairs.load(Ordering::SeqCst), at_start);
            reconcile(&es, &s, false).await;
            assert_eq!(repairs.load(Ordering::SeqCst), at_start);
            reconcile(&es, &s, true).await;
            assert_eq!(repairs.load(Ordering::SeqCst), at_start + 1, "the user asked: all of them");
        }
    }

    #[test]
    fn the_checks_that_cover_their_repair_are_these_three() {
        use crate::enforcers::*;
        let cfg = crate::config::Config::default();
        let all: [Box<dyn AsyncEnforcer>; 6] = [
            Box::new(mac::MacEnforcer::new(&cfg)), Box::new(dns::DnsEnforcer::new(&cfg)),
            Box::new(hostname::HostnameEnforcer::new(&cfg)), Box::new(ipv6::Ipv6Enforcer::new(&cfg)),
            Box::new(firewall::FirewallEnforcer::new(&cfg)), Box::new(sandbox::SandboxEnforcer::new()),
        ];
        let covered: Vec<_> = all.iter().filter(|e| e.check_covers_repair()).map(|e| e.name()).collect();
        assert_eq!(covered, ["dns", "firewall", "sandbox"]);
    }
}

#[cfg(test)]
mod drift_tracking_tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use crate::{error::NizhodError, state::NizhodState};

    // Healthy or not according to a switch; enforce always fails, so only an
    // outside change can bring it back (like firewalld restarted by hand).
    struct Switch(Arc<AtomicBool>);
    #[async_trait::async_trait]
    impl AsyncEnforcer for Switch {
        fn name(&self) -> &'static str { "ipv6" }
        async fn enforce(&self) -> Result<(), NizhodError> { Err(NizhodError::Enforce("no".into())) }
        async fn update_state(&self, s: &SharedState) { s.write().await.ipv6_privacy = self.0.load(Ordering::SeqCst); }
    }

    #[tokio::test]
    async fn a_drift_fixed_from_outside_is_tracked_until_confirmed() {
        let on = Arc::new(AtomicBool::new(true));
        let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(Switch(on.clone()))];
        let s = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));
        assert!(reconcile(&es, &s, false).await.is_empty());
        on.store(false, Ordering::SeqCst);
        assert_eq!(reconcile(&es, &s, false).await, ["ipv6"]);
        assert!(lock_recovering(drifted()).contains("ipv6"), "drift remembered");
        on.store(true, Ordering::SeqCst);
        assert!(reconcile(&es, &s, false).await.is_empty());
        assert!(!lock_recovering(drifted()).contains("ipv6"), "confirmed again, forgotten");
    }
}

#[cfg(test)]
mod freshness_tests {
    use super::*;
    use std::sync::Arc;
    use crate::{error::NizhodError, state::NizhodState};

    struct BlockedControl(Arc<tokio::sync::Notify>);
    #[async_trait::async_trait]
    impl AsyncEnforcer for BlockedControl {
        fn name(&self) -> &'static str { "hostname" }
        async fn enforce(&self) -> Result<(), NizhodError> { Ok(()) }
        async fn update_state(&self, state: &SharedState) {
            self.0.notify_one();
            std::future::pending::<()>().await;
            state.write().await.hostname_privacy = true;
        }
    }

    #[tokio::test]
    async fn unfinished_or_cancelled_reconcile_does_not_refresh_timestamp() {
        let state = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));
        assert_eq!(state.read().await.last_check, 0);
        reconcile(&[], &state, false).await;
        let completed = state.read().await.last_check;
        assert!(completed > 0);
        let started = Arc::new(tokio::sync::Notify::new());
        let enforcers: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(BlockedControl(started.clone()))];
        let copy = state.clone();
        let task = tokio::spawn(async move { reconcile(&enforcers, &copy, false).await });
        started.notified().await;
        assert_eq!(state.read().await.last_check, completed);
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert_eq!(state.read().await.last_check, completed);
    }
}

#[cfg(test)]
mod poison_tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use crate::{error::NizhodError, state::NizhodState};

    fn poison<T: Send + 'static>(mutex: &'static Mutex<T>) {
        let panicked = std::thread::spawn(move || {
            let _guard = mutex.lock().unwrap_or_else(|p| p.into_inner());
            panic!("deliberate panic to poison the lock (expected in this test)");
        })
        .join();
        assert!(panicked.is_err());
    }

    #[test]
    fn a_poisoned_lock_is_recovered_with_its_contents_and_cleared() {
        static LOCAL: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
        let mutex = LOCAL.get_or_init(|| Mutex::new(HashSet::from(["dns"])));
        poison(mutex);
        assert!(mutex.is_poisoned());
        assert!(mutex.lock().is_err(), "a plain lock() would have failed here");
        assert!(lock_recovering(mutex).contains("dns"));
        assert!(!mutex.is_poisoned());
        assert!(mutex.lock().is_ok());
    }

    // Uses "mac", which no other test in this file tracks in the shared set.
    struct Switch(Arc<AtomicBool>);
    #[async_trait::async_trait]
    impl AsyncEnforcer for Switch {
        fn name(&self) -> &'static str { "mac" }
        async fn enforce(&self) -> Result<(), NizhodError> { Err(NizhodError::Enforce("no".into())) }
        async fn update_state(&self, s: &SharedState) { s.write().await.mac_randomization = self.0.load(Ordering::SeqCst); }
    }

    #[tokio::test]
    async fn reconcile_keeps_running_and_tracking_after_the_drift_lock_is_poisoned() {
        let on = Arc::new(AtomicBool::new(true));
        let es: Vec<Box<dyn AsyncEnforcer>> = vec![Box::new(Switch(on.clone()))];
        let s = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));
        assert!(reconcile(&es, &s, false).await.is_empty());
        poison(drifted());
        on.store(false, Ordering::SeqCst);
        assert_eq!(reconcile(&es, &s, false).await, ["mac"]);
        assert!(lock_recovering(drifted()).contains("mac"), "drift still remembered");
        poison(drifted());
        on.store(true, Ordering::SeqCst);
        assert!(reconcile(&es, &s, false).await.is_empty());
        assert!(!lock_recovering(drifted()).contains("mac"), "confirmed again, forgotten");
        assert!(s.read().await.last_check > 0);
    }
}
