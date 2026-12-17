//! Runs the firewall check when firewalld reports a change, instead of on every minute.
//! Listens to every signal firewalld sends (Reloaded and the zone, service, policy, direct and
//! config change signals all come from the name org.fedoraproject.FirewallD1) and to the name
//! gaining or losing its owner (firewalld restarted). A burst of signals counts as one change.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{FutureExt, StreamExt};
use tokio::sync::mpsc::UnboundedSender;
use zbus::{Connection, MatchRule, MessageStream};

use crate::enforcers::AsyncEnforcer;
use crate::state::SharedState;

pub const NAME: &str = "org.fedoraproject.FirewallD1";
pub const DEBOUNCE: Duration = Duration::from_secs(1);

/// Sends one `()` per burst of firewalld changes. Ends when the connection or the receiver is gone.
pub async fn events(conn: Connection, tx: UnboundedSender<()>, debounce: Duration, name: &'static str) -> zbus::Result<()> {
    let signals = MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(name)?.build();
    let owner = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.DBus")?
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .add_arg(name)?
        .build();
    let mut a = MessageStream::for_match_rule(signals, &conn, None).await?;
    let mut b = MessageStream::for_match_rule(owner, &conn, None).await?;
    loop {
        tokio::select! {
            m = a.next() => { if m.is_none() { return Ok(()); } }
            m = b.next() => { if m.is_none() { return Ok(()); } }
        }
        // One window per burst: wait, then swallow whatever arrived meanwhile.
        tokio::time::sleep(debounce).await;
        while a.next().now_or_never().flatten().is_some() {}
        while b.next().now_or_never().flatten().is_some() {}
        if tx.send(()).is_err() { return Ok(()); }
    }
}

/// On each change: mark the firewall dirty and check just the firewall control now.
pub async fn run(conn: Connection, enforcers: Arc<Vec<Box<dyn AsyncEnforcer>>>, state: SharedState,
                 lock: Arc<tokio::sync::Mutex<()>>, changed: Arc<AtomicBool>, debounce: Duration, name: &'static str) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let watcher = tokio::spawn(events(conn, tx, debounce, name));
    while rx.recv().await.is_some() {
        changed.store(true, Ordering::SeqCst);
        let _guard = lock.lock().await;
        crate::reconcile::reconcile_only(&enforcers, &state, false, Some("firewall")).await;
    }
    if let Ok(Err(e)) = watcher.await {
        tracing::warn!("firewalld watcher stopped: {e}");
    }
}

pub fn spawn(conn: Connection, enforcers: Arc<Vec<Box<dyn AsyncEnforcer>>>, state: SharedState,
             lock: Arc<tokio::sync::Mutex<()>>, changed: Arc<AtomicBool>, debounce: Duration) {
    tokio::spawn(run(conn, enforcers, state, lock, changed, debounce, NAME));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::AtomicUsize;
    use crate::{error::NizhodError, state::NizhodState};

    const FAKE: &str = "org.nizho.test.FakeFirewallD1";

    struct Bus { child: Child, addr: String }
    impl Drop for Bus { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }

    fn bus() -> Bus {
        use std::io::BufRead;
        let mut child = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped()).spawn().expect("dbus-daemon");
        let mut addr = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut addr).unwrap();
        Bus { child, addr: addr.trim().to_string() }
    }

    async fn peer(addr: &str) -> Connection {
        zbus::connection::Builder::address(addr).unwrap().build().await.unwrap()
    }

    struct Counting(Arc<AtomicUsize>);
    #[async_trait::async_trait]
    impl AsyncEnforcer for Counting {
        fn name(&self) -> &'static str { "firewall" }
        async fn enforce(&self) -> Result<(), NizhodError> { Ok(()) }
        async fn update_state(&self, s: &SharedState) { self.0.fetch_add(1, Ordering::SeqCst); s.write().await.firewall = true; }
    }

    async fn wait_for(n: &AtomicUsize, at_least: usize) -> bool {
        for _ in 0..100 {
            if n.load(Ordering::SeqCst) >= at_least { return true; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }

    #[tokio::test]
    async fn a_firewalld_signal_is_followed_by_one_check_and_a_burst_counts_once() {
        let bus = bus();
        let fake = peer(&bus.addr).await;
        fake.request_name(FAKE).await.unwrap();
        let ours = peer(&bus.addr).await;

        let checks = Arc::new(AtomicUsize::new(0));
        let es: Arc<Vec<Box<dyn AsyncEnforcer>>> = Arc::new(vec![Box::new(Counting(checks.clone()))]);
        let state: SharedState = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));
        let changed = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn(run(ours, es, state, Arc::new(tokio::sync::Mutex::new(())), changed.clone(),
                                    Duration::from_millis(150), FAKE));
        tokio::time::sleep(Duration::from_millis(300)).await; // match rules are in place

        for _ in 0..5 {
            fake.emit_signal(None::<&str>, "/org/fedoraproject/FirewallD1", "org.fedoraproject.FirewallD1", "Reloaded", &()).await.unwrap();
        }
        assert!(wait_for(&checks, 1).await, "no check followed the signal");
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(checks.load(Ordering::SeqCst), 1, "five signals in a burst are one change");
        assert!(changed.load(Ordering::SeqCst), "the firewall was marked changed");

        // A later signal, on another interface (a zone change), is a new change.
        fake.emit_signal(None::<&str>, "/org/fedoraproject/FirewallD1", "org.fedoraproject.FirewallD1.zone", "ServiceAdded", &("nizho", "ssh", 0i32)).await.unwrap();
        assert!(wait_for(&checks, 2).await);
        task.abort();
    }

    #[tokio::test]
    async fn firewalld_restarting_triggers_a_check() {
        let bus = bus();
        let fake = peer(&bus.addr).await;
        fake.request_name(FAKE).await.unwrap();
        let ours = peer(&bus.addr).await;
        let checks = Arc::new(AtomicUsize::new(0));
        let es: Arc<Vec<Box<dyn AsyncEnforcer>>> = Arc::new(vec![Box::new(Counting(checks.clone()))]);
        let state: SharedState = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));
        let task = tokio::spawn(run(ours, es, state, Arc::new(tokio::sync::Mutex::new(())), Arc::new(AtomicBool::new(false)),
                                    Duration::from_millis(100), FAKE));
        tokio::time::sleep(Duration::from_millis(300)).await;
        fake.release_name(FAKE).await.unwrap();
        assert!(wait_for(&checks, 1).await, "losing the name was not noticed");
        fake.request_name(FAKE).await.unwrap();
        assert!(wait_for(&checks, 2).await, "getting the name back was not noticed");
        task.abort();
    }
}
