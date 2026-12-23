//! What follows the power source: the 60 Hz screen switch (`screen.rs`) and a daily backup that waited
//! for the charger. Nothing is polled. UPower's `OnBattery` and `LidIsClosed` and logind's
//! `PrepareForSleep` wake it, and it looks a few seconds after the last of them, so a loose plug or a
//! quick unplug and plug back changes nothing twice.

use std::pin::Pin;
use std::time::Duration;

use futures_util::stream::{self, select_all, Stream, StreamExt};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use zbus::Connection;

use crate::screen::{config_home, KScreen, Store};

const SETTLE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(10);
const TRIES: u32 = 3;

pub enum Request {
    /// (there is something to lower, the switch is on)
    Get(oneshot::Sender<(bool, bool)>),
    Set(bool, oneshot::Sender<Result<(), String>>),
}

async fn on_battery(system: Option<&Connection>) -> Option<bool> {
    let up = zbus::Proxy::new(system?, "org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower")
        .await
        .ok()?;
    up.get_property("OnBattery").await.ok()
}

/// A scheduled backup left `backup.waiting` behind (see nizho-backup). On the charger, start it again.
async fn backup_due(session: &Connection) {
    if !config_home().join("nizho/backup.waiting").exists() {
        return;
    }
    let started = session
        .call_method(
            Some("org.freedesktop.systemd1"),
            "/org/freedesktop/systemd1",
            Some("org.freedesktop.systemd1.Manager"),
            "StartUnit",
            &("nizho-backup.service", "replace"),
        )
        .await;
    if let Err(e) = started {
        tracing::warn!("could not start the waiting backup: {e}");
    }
}

async fn apply(store: &Store, power: Option<bool>) -> Result<(), String> {
    let store = store.clone();
    tokio::task::spawn_blocking(move || store.apply(&KScreen, power))
        .await
        .map_err(|e| e.to_string())?
}

type Events = Pin<Box<dyn Stream<Item = ()> + Send>>;

async fn events(system: &Connection) -> zbus::Result<Events> {
    let up = zbus::Proxy::new(system, "org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower").await?;
    let mut all: Vec<Events> = Vec::new();
    for name in ["OnBattery", "LidIsClosed"] {
        all.push(Box::pin(up.receive_property_changed::<bool>(name).await.map(|_| ())));
    }
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.login1.Manager")?
        .member("PrepareForSleep")?
        .build();
    all.push(Box::pin(zbus::MessageStream::for_match_rule(rule, system, None).await?.map(|_| ())));
    Ok(Box::pin(select_all(all)))
}

pub async fn run(session: Connection, system: Option<Connection>, mut requests: mpsc::UnboundedReceiver<Request>) {
    let store = Store::user();
    let mut changes: Events = match &system {
        Some(s) => events(s).await.unwrap_or_else(|e| {
            tracing::warn!("cannot follow the power source: {e}");
            Box::pin(stream::pending())
        }),
        None => Box::pin(stream::pending()),
    };
    // One look at the start: the laptop may have been plugged in while nobody was signed in.
    let mut due = Some(Instant::now() + SETTLE);
    let mut tries = 0;
    loop {
        let settled = async {
            match due {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            r = requests.recv() => match r {
                None => break,
                Some(Request::Get(reply)) => {
                    let s = store.clone();
                    let can = tokio::task::spawn_blocking(move || matches!(s.panel(&KScreen), Ok(Some(p)) if p.can_lower()))
                        .await
                        .unwrap_or(false);
                    let _ = reply.send((can, store.enabled()));
                }
                Some(Request::Set(on, reply)) => {
                    let done = match store.set_enabled(on) {
                        Ok(()) => apply(&store, on_battery(system.as_ref()).await).await,
                        Err(e) => Err(e.to_string()),
                    };
                    let _ = reply.send(done);
                }
            },
            Some(()) = changes.next() => {
                due = Some(Instant::now() + SETTLE);
                tries = 0;
            }
            _ = settled => {
                due = None;
                let power = on_battery(system.as_ref()).await;
                if power == Some(false) {
                    backup_due(&session).await;
                }
                if let Err(e) = apply(&store, power).await {
                    tracing::warn!("screen rate: {e}");
                    tries += 1;
                    if tries < TRIES {
                        due = Some(Instant::now() + RETRY);
                    }
                }
            }
        }
    }
}
