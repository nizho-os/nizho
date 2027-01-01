//! What follows the power source: the 60 Hz screen choice (`screen.rs`) and a daily backup that waited
//! for the charger. UPower's `OnBattery` and `LidIsClosed` and logind's `PrepareForSleep` wake it, and it
//! looks a few seconds after the last of them, so a loose plug or a quick unplug and plug back changes
//! nothing twice. The privacy indicator's changes tell it about calls (`call.rs`). Nothing is polled,
//! except while a rate is still to be given back and the screen could not be reached.

use std::pin::Pin;
use std::time::Duration;

use futures_util::stream::{self, select_all, Stream, StreamExt};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use zbus::Connection;

use crate::call::{use_from, Call, Use};
use crate::spare::{captures_from, Capture};
use crate::screen::{config_home, now_word, off_but_lowerable, parse_panel, Choice, KScreen, Record, Screen, Store};

const SETTLE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(10);
const TRIES: u32 = 3;
const OWED: Duration = Duration::from_secs(30);
const INDICATOR: &str = "org.nizho.PrivacyIndicator";
const INDICATOR_PATH: &str = "/org/nizho/PrivacyIndicator";

/// For the battery saver (`spare.rs`): who uses the microphone, the camera or the screen, and whether a
/// call is on.
#[derive(Debug, Default)]
pub struct Heard {
    pub captures: Vec<Capture>,
    pub call: bool,
}

pub enum Request {
    /// (there is something to lower, the choice, what is so now: `now_word`)
    Get(oneshot::Sender<(bool, String, String)>),
    Set(Choice, oneshot::Sender<Result<(), String>>),
    /// The session is ending: a rate lowered for a call is given back.
    Stop(oneshot::Sender<()>),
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

async fn apply(session: &Connection, store: &Store, power: Option<bool>, call: &Call) -> Result<(), String> {
    let (store, in_call) = (store.clone(), call.active() == Some(true));
    let done = tokio::task::spawn_blocking(move || store.apply(&KScreen, power, in_call))
        .await
        .map_err(|e| e.to_string())?;
    changed(session).await;
    done
}

/// For an open Settings window.
async fn changed(session: &Connection) {
    let _ = session
        .emit_signal(None::<&str>, "/org/nizho/Priority", "org.nizho.Priority", "ScreenRateChanged", &())
        .await;
}

/// What the privacy indicator says is in use now. No indicator, or one that cannot say, is "nothing".
async fn in_use(session: &Connection) -> (Use, Vec<Capture>) {
    let read = async {
        let proxy: zbus::Proxy = zbus::proxy::Builder::new(session)
            .destination(INDICATOR)?
            .path(INDICATOR_PATH)?
            .interface(INDICATOR)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        let state: String = proxy.get_property("State").await?;
        let captures: String = proxy.get_property("Captures").await?;
        zbus::Result::Ok((use_from(&state, &captures), captures_from(&captures)))
    };
    tokio::time::timeout(Duration::from_secs(5), read).await.ok().and_then(Result::ok).unwrap_or_default()
}

async fn indicator_events(session: &Connection) -> zbus::Result<Events> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")?
        .path(INDICATOR_PATH)?
        .build();
    let said = zbus::MessageStream::for_match_rule(rule, session, None).await?.map(|_| ());
    let dbus = zbus::fdo::DBusProxy::new(session).await?;
    let owner = dbus.receive_name_owner_changed_with_args(&[(0, INDICATOR)]).await?.map(|_| ());
    Ok(Box::pin(stream::select(said, owner)))
}

/// What Settings asks for.
fn now(store: &Store, power: Option<bool>, call: &Call) -> (bool, String, String) {
    let choice = store.choice();
    let json = KScreen.query().unwrap_or_default();
    let panel = parse_panel(&json, store.builtin.as_deref());
    let off = off_but_lowerable(&json, store.builtin.as_deref());
    let lowered = matches!(store.record(), Some(Record::Lowered { .. }))
        && panel.as_ref().is_some_and(|p| (59.0..=61.0).contains(&p.current.rate));
    let show = off || panel.is_some_and(|p| p.can_lower());
    (show, choice.word().into(), now_word(choice, lowered, power, call.active(), off).into())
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

pub async fn run(
    session: Connection,
    system: Option<Connection>,
    mut requests: mpsc::UnboundedReceiver<Request>,
    heard: mpsc::UnboundedSender<Heard>,
) {
    let store = Store::user();
    let mut changes: Events = match &system {
        Some(s) => events(s).await.unwrap_or_else(|e| {
            tracing::warn!("cannot follow the power source: {e}");
            Box::pin(stream::pending())
        }),
        None => Box::pin(stream::pending()),
    };
    let mut uses: Events = indicator_events(&session).await.unwrap_or_else(|e| {
        tracing::warn!("cannot follow the camera and screen sharing: {e}");
        Box::pin(stream::pending())
    });
    let mut call = Call::default();
    let (first, mut captures) = in_use(&session).await;
    // Started again in the middle of a call (not after a restart of the computer): no rate change for that.
    if first.holds && store.choice() == Choice::Calls && matches!(store.record(), Some(Record::Lowered { boot, .. }) if boot == store.boot) {
        call.resume();
    }
    call.set(Instant::now(), first);
    let _ = heard.send(Heard { captures: captures.clone(), call: call.active().is_some() });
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
        let call_due = call.deadline();
        let ripe = async {
            match call_due {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            r = requests.recv() => match r {
                None => break,
                Some(Request::Get(reply)) => {
                    let (s, power) = (store.clone(), on_battery(system.as_ref()).await);
                    let c = call;
                    let answer = tokio::task::spawn_blocking(move || now(&s, power, &c))
                        .await
                        .unwrap_or_else(|_| (false, "off".into(), String::new()));
                    let _ = reply.send(answer);
                }
                Some(Request::Set(choice, reply)) => {
                    let former = store.choice();
                    let done = match store.set_choice(choice) {
                        Ok(()) => apply(&session, &store, on_battery(system.as_ref()).await, &call).await,
                        Err(e) => Err(e.to_string()),
                    };
                    // Not taken: the choice stays what it was, as Settings then says.
                    if done.is_err() && store.set_choice(former).is_ok() {
                        changed(&session).await;
                    }
                    let _ = reply.send(done);
                }
                Some(Request::Stop(reply)) => {
                    if store.choice() == Choice::Calls {
                        if let Err(e) = apply(&session, &store, None, &Call::default()).await {
                            tracing::warn!("screen rate at sign-out: {e}");
                        }
                    }
                    let _ = reply.send(());
                }
            },
            Some(()) = uses.next() => {
                let current;
                (current, captures) = in_use(&session).await;
                call.set(Instant::now(), current);
                let _ = heard.send(Heard { captures: captures.clone(), call: call.active().is_some() });
            }
            _ = ripe => {
                let power = on_battery(system.as_ref()).await;
                if call.tick(Instant::now(), power == Some(true)) {
                    due = Some(Instant::now());
                    tries = 0;
                    let _ = heard.send(Heard { captures: captures.clone(), call: call.active().is_some() });
                }
            }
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
                let done = apply(&session, &store, power, &call).await;
                if let Err(e) = &done {
                    tracing::warn!("screen rate: {e}");
                    tries += 1;
                    if tries < TRIES {
                        due = Some(Instant::now() + RETRY);
                    }
                }
                // A rate still to be given back (the screen was off or gone): look again until it is.
                let wanted = match store.choice() {
                    Choice::Off => false,
                    Choice::Calls => call.active() == Some(true),
                    Choice::Always => power != Some(false),
                };
                if due.is_none() && !wanted && matches!(store.record(), Some(Record::Lowered { .. })) {
                    due = Some(Instant::now() + OWED);
                }
            }
        }
    }
}
