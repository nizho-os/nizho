//! Keeps systemd's watchdog from ending nizhod at the moment the computer wakes.
//!
//! systemd counts the watchdog time (WatchdogSec in nizhod.service) on CLOCK_MONOTONIC. On most computers that clock
//! stands still during sleep. Where it runs on (a virtual machine without a cpuidle driver, seen on 29 December 2026:
//! three minutes of sleep, "Watchdog timeout (limit 2min)", SIGABRT), the time is over when systemd wakes, before
//! nizhod can say that it is alive. systemd's own code has nothing for this (src/core/service.c counts on).
//!
//! So nizhod listens to logind. Before sleep it asks systemd for SLEEP_ALLOWANCE instead of the unit's time, and after
//! waking for the unit's time again; each message starts the count anew (WATCHDOG_USEC in sd_notify(3)).
//! What that costs: a nizhod that hangs completely between the two messages is ended after SLEEP_ALLOWANCE of the
//! clock, not after the unit's time. A sleep longer than that on such a computer ends nizhod at waking as before, and
//! systemd starts it again. It takes no inhibitor lock, so sleep is never held up. logind sends its signal before it
//! starts systemd-sleep; that nizhod's one message always gets out in that time is not proven.

use std::time::Duration;

use futures_util::StreamExt;
use zbus::{Connection, MatchRule, MessageStream};

pub const LOGIND: &str = "org.freedesktop.login1";
/// The watchdog time while asleep, on the clock systemd counts with.
pub const SLEEP_ALLOWANCE: Duration = Duration::from_secs(30 * 60);

/// What systemd is told: `normal_usec` is the unit's own watchdog time. Never a shorter time than the unit's.
pub fn message(going_to_sleep: bool, normal_usec: u64) -> String {
    let usec = if going_to_sleep { normal_usec.max(SLEEP_ALLOWANCE.as_micros() as u64) } else { normal_usec };
    format!("WATCHDOG_USEC={usec}")
}

/// Calls `tell` with the message for each PrepareForSleep of whoever owns `sender`. `listening` runs once the
/// subscription is in place. Ends when the connection drops.
pub async fn watch(conn: Connection, sender: &str, normal_usec: u64, tell: impl Fn(String), listening: impl FnOnce()) -> zbus::Result<()> {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(sender)?
        .path("/org/freedesktop/login1")?
        .interface("org.freedesktop.login1.Manager")?
        .member("PrepareForSleep")?
        .build();
    let mut signals = MessageStream::for_match_rule(rule, &conn, None).await?;
    listening();
    while let Some(signal) = signals.next().await {
        if let Ok(going_to_sleep) = signal?.body().deserialize::<bool>() {
            tell(message(going_to_sleep, normal_usec));
        }
    }
    Ok(())
}

/// Nothing to do without a watchdog (WATCHDOG_USEC is not in the environment: not started by systemd, or no WatchdogSec).
pub fn spawn() {
    let mut normal_usec = 0;
    if !sd_notify::watchdog_enabled(false, &mut normal_usec) || normal_usec == 0 { return; }
    tokio::spawn(async move {
        loop {
            let tell = |text: String| { let _ = sd_notify::notify(false, &[sd_notify::NotifyState::Custom(&text)]); };
            match Connection::system().await {
                Ok(conn) => if let Err(e) = watch(conn, LOGIND, normal_usec, tell, || ()).await { tracing::warn!("sleep watcher stopped: {e}") },
                Err(e) => tracing::warn!("sleep watcher could not connect: {e}"),
            }
            // Not listening: back to the unit's time, in case the allowance was the last thing said.
            let _ = sd_notify::notify(false, &[sd_notify::NotifyState::Custom(&message(false, normal_usec))]);
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, Mutex};

    struct Bus { child: Child, addr: String }
    impl Drop for Bus { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }

    fn bus() -> Bus {
        let sock = std::env::temp_dir().join(format!("nizhod-bus-{}-sleep", std::process::id()));
        let _ = std::fs::remove_file(&sock);
        let addr = format!("unix:path={}", sock.display());
        let child = Command::new("dbus-daemon").args(["--session", "--nofork", &format!("--address={addr}")])
            .stdout(Stdio::null()).spawn().expect("dbus-daemon");
        for _ in 0..100 {
            if sock.exists() { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
        Bus { child, addr }
    }

    async fn peer(addr: &str) -> Connection {
        zbus::connection::Builder::address(addr).unwrap().build().await.unwrap()
    }

    async fn says(conn: &Connection, going_to_sleep: bool) {
        conn.emit_signal(None::<&str>, "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "PrepareForSleep", &going_to_sleep).await.unwrap();
    }

    const TWO_MINUTES: u64 = 120_000_000;

    #[test]
    fn the_time_is_long_for_sleep_and_the_units_own_after_waking() {
        assert_eq!(message(true, TWO_MINUTES), "WATCHDOG_USEC=1800000000");
        assert_eq!(message(false, TWO_MINUTES), "WATCHDOG_USEC=120000000");
        // A unit with a longer time than the allowance keeps it: sleep never shortens the time.
        assert_eq!(message(true, 7_200_000_000), "WATCHDOG_USEC=7200000000");
        // The unit says two minutes, which the numbers above stand for.
        assert!(include_str!("../nizhod.service").lines().any(|l| l == "WatchdogSec=120s"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn logind_going_to_sleep_and_waking_are_told_to_systemd_and_nobody_elses() {
        let bus = bus();
        let logind = peer(&bus.addr).await;
        logind.request_name(LOGIND).await.unwrap();
        let other = peer(&bus.addr).await;
        let told = Arc::new(Mutex::new(Vec::new()));
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let (into, conn) = (told.clone(), peer(&bus.addr).await);
        let watcher = tokio::spawn(async move {
            watch(conn, LOGIND, TWO_MINUTES, move |text| into.lock().unwrap().push(text), move || { let _ = ready_tx.send(()); }).await
        });
        ready_rx.await.unwrap();
        // Anybody on the bus can send a signal with this name: only logind's counts.
        says(&other, true).await;
        says(&logind, true).await;
        says(&logind, false).await;
        for _ in 0..100 {
            if told.lock().unwrap().len() >= 2 { break; }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(*told.lock().unwrap(), ["WATCHDOG_USEC=1800000000", "WATCHDOG_USEC=120000000"]);
        watcher.abort();
    }

    #[test]
    fn main_starts_the_watcher_before_it_says_ready() {
        let main = include_str!("main.rs");
        let (start, ready) = (main.find("sleep_watch::spawn();").expect("started in main"), main.find("NotifyState::Ready").unwrap());
        assert!(start < ready);
    }
}
