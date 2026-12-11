//! nizho-meeting: the meeting mode agent.
//!
//! `run` takes up to three inhibits (Do Not Disturb, screen hold, power hold)
//! and then publishes `org.nizho.Meeting1`. A server that is missing, or has no
//! Inhibit method, is skipped and picked up if it (re)appears; a server that
//! refuses makes the start fail. The agent never bus-activates a server.
//! `restore` is a stub until step 2b.

use futures_util::stream::{select_all, StreamExt};
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zbus::proxy::{CacheProperties, MethodFlags};
use zbus::zvariant::Value;
use zbus::Connection;

const BUS_NAME: &str = "org.nizho.Meeting1";
const OBJ_PATH: &str = "/org/nizho/Meeting1";
const APP_NAME: &str = "Nizho Settings";
const REASON: &str = "Meeting mode";
/// Plasma's Notifications.Inhibit takes a desktop entry, not a display name.
const DESKTOP_ENTRY: &str = "org.nizho.settings";
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Notifications,
    ScreenSaver,
    Power,
}

struct Service {
    kind: Kind,
    name: &'static str,
    /// Object paths to try in order.
    paths: &'static [&'static str],
    iface: &'static str,
}

const SERVICES: [Service; 3] = [
    Service {
        kind: Kind::Notifications,
        name: "org.freedesktop.Notifications",
        paths: &["/org/freedesktop/Notifications"],
        iface: "org.freedesktop.Notifications",
    },
    Service {
        kind: Kind::ScreenSaver,
        name: "org.freedesktop.ScreenSaver",
        paths: &["/org/freedesktop/ScreenSaver", "/ScreenSaver"],
        iface: "org.freedesktop.ScreenSaver",
    },
    Service {
        kind: Kind::Power,
        name: "org.freedesktop.PowerManagement",
        paths: &["/org/freedesktop/PowerManagement/Inhibit"],
        iface: "org.freedesktop.PowerManagement.Inhibit",
    },
];

/// One inhibit we hold: the server that issued the cookie, and where.
#[derive(Clone, Debug, PartialEq)]
struct Held {
    owner: String,
    path: &'static str,
    cookie: u32,
}

/// Why an Inhibit call did not give us a cookie.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Class {
    /// Nothing owns the name.
    Absent,
    /// Something owns the name but has no such object, interface or method.
    Unsupported,
    /// A server that is there said no, or did not answer.
    Refused,
}

fn classify_name(error_name: &str) -> Class {
    match error_name.strip_prefix("org.freedesktop.DBus.Error.") {
        Some("ServiceUnknown" | "NameHasNoOwner") => Class::Absent,
        Some("UnknownMethod" | "UnknownInterface" | "UnknownObject") => Class::Unsupported,
        _ => Class::Refused,
    }
}

fn classify(e: &zbus::Error) -> Class {
    match e {
        zbus::Error::MethodError(name, _, _) => classify_name(name.as_str()),
        zbus::Error::FDO(f) => classify_name(zbus::DBusError::name(f.as_ref()).as_str()),
        _ => Class::Refused,
    }
}

/// A NameOwnerChanged with a non-empty new owner means the server (re)started.
/// Inhibit again unless we already hold a cookie from exactly that owner.
fn should_reinhibit(held: Option<&Held>, new_owner: &str) -> bool {
    !new_owner.is_empty() && held.map(|h| h.owner != new_owner).unwrap_or(true)
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

struct Meeting {
    since: u64,
}

#[zbus::interface(name = "org.nizho.Meeting1")]
impl Meeting {
    #[zbus(property)]
    fn active(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn since(&self) -> u64 {
        self.since
    }
}

/// One method call that never bus-activates and never waits forever.
async fn call<B, R>(
    conn: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    body: &B,
) -> zbus::Result<R>
where
    B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
    R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
{
    let proxy: zbus::Proxy<'_> = zbus::proxy::Builder::new(conn)
        .destination(dest)?
        .path(path)?
        .interface(iface)?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let reply = proxy.call_with_flags(method, MethodFlags::NoAutoStart.into(), body);
    match tokio::time::timeout(CALL_TIMEOUT, reply).await {
        Ok(r) => r?.ok_or_else(|| zbus::Error::Failure("no reply".into())),
        Err(_) => Err(zbus::Error::Failure(format!("{method} timed out"))),
    }
}

/// Call Inhibit on one service, trying each of its object paths.
async fn inhibit(conn: &Connection, svc: &Service) -> Result<Held, (Class, zbus::Error)> {
    let fail = |e: zbus::Error| (classify(&e), e);
    // Address the unique owner, so the cookie is tied to a known server.
    let owner: String = call(
        conn,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "GetNameOwner",
        &(svc.name,),
    )
    .await
    .map_err(fail)?;

    let mut last = (Class::Unsupported, zbus::Error::Unsupported);
    for &path in svc.paths {
        let r: zbus::Result<u32> = match svc.kind {
            Kind::Notifications => {
                let hints: HashMap<&str, Value<'_>> = HashMap::new();
                call(conn, &owner, path, svc.iface, "Inhibit", &(DESKTOP_ENTRY, REASON, hints)).await
            }
            Kind::ScreenSaver | Kind::Power => {
                call(conn, &owner, path, svc.iface, "Inhibit", &(APP_NAME, REASON)).await
            }
        };
        match r {
            Ok(cookie) => return Ok(Held { owner, path, cookie }),
            Err(e) => {
                last = fail(e);
                if last.0 != Class::Unsupported {
                    break;
                }
            }
        }
    }
    Err(last)
}

async fn uninhibit(conn: &Connection, svc: &Service, held: &Held) {
    let r: zbus::Result<()> =
        call(conn, &held.owner, held.path, svc.iface, "UnInhibit", &(held.cookie,)).await;
    if let Err(e) = r {
        tracing::debug!("UnInhibit {} failed (ignored): {e}", svc.name);
    }
}

async fn release_all(conn: &Connection, held: &[Option<Held>; 3]) {
    for (svc, h) in SERVICES.iter().zip(held.iter()) {
        if let Some(h) = h {
            uninhibit(conn, svc, h).await;
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let conn = Connection::session().await?;

    // Subscribe before inhibiting so a restart in between is not missed.
    let dbus = zbus::fdo::DBusProxy::new(&conn).await?;
    // One match per server name, so other bus clients do not wake the agent.
    let mut streams = Vec::new();
    for svc in &SERVICES {
        streams.push(dbus.receive_name_owner_changed_with_args(&[(0, svc.name)]).await?);
    }
    let mut owner_changes = select_all(streams);

    let mut held: [Option<Held>; 3] = [None, None, None];
    for (i, svc) in SERVICES.iter().enumerate() {
        match inhibit(&conn, svc).await {
            Ok(h) => {
                tracing::info!("inhibit {} ok (cookie {})", svc.name, h.cookie);
                held[i] = Some(h);
            }
            Err((Class::Refused, e)) => {
                tracing::error!("inhibit {} refused: {e}", svc.name);
                release_all(&conn, &held).await;
                return Err(format!("inhibit refused: {}", svc.name).into());
            }
            Err((class, e)) => tracing::warn!("{} not held ({class:?}): {e}", svc.name),
        }
    }

    let since = unix_now();
    conn.object_server().at(OBJ_PATH, Meeting { since }).await?;
    if let Err(e) = conn.request_name(BUS_NAME).await {
        tracing::error!("could not take {BUS_NAME}: {e}");
        release_all(&conn, &held).await;
        return Err(e.into());
    }
    tracing::info!("meeting mode on since {since}");

    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut int = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    loop {
        tokio::select! {
            _ = term.recv() => break,
            _ = int.recv() => break,
            ev = owner_changes.next() => {
                let Some(ev) = ev else { break };
                let Ok(args) = ev.args() else { continue };
                let Some(i) = SERVICES.iter().position(|s| s.name == args.name().as_str()) else { continue };
                let old_owner = args.old_owner().as_ref().map(|o| o.to_string()).unwrap_or_default();
                let new_owner = args.new_owner().as_ref().map(|o| o.to_string()).unwrap_or_default();
                if should_reinhibit(held[i].as_ref(), &new_owner) {
                    // The old owner is gone, so its cookie is stale: drop it, do not UnInhibit.
                    held[i] = None;
                    match inhibit(&conn, &SERVICES[i]).await {
                        Ok(h) => {
                            tracing::info!("re-inhibit {} ok (cookie {})", SERVICES[i].name, h.cookie);
                            held[i] = Some(h);
                        }
                        Err((class, e)) => {
                            tracing::warn!("re-inhibit {} failed ({class:?}): {e}", SERVICES[i].name)
                        }
                    }
                } else if new_owner.is_empty() && held[i].as_ref().is_some_and(|h| h.owner == old_owner) {
                    tracing::info!("{} left the bus", SERVICES[i].name);
                    held[i] = None;
                }
            }
        }
    }

    tracing::info!("stopping");
    release_all(&conn, &held).await;
    let _ = conn.release_name(BUS_NAME).await;
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_ansi(false)
        .with_target(false)
        .without_time()
        .init();
    let code = match std::env::args().nth(1).as_deref() {
        Some("run") => match run().await {
            Ok(()) => 0,
            Err(e) => {
                tracing::error!("{e}");
                1
            }
        },
        Some("restore") => 0, // step 2b
        _ => {
            eprintln!("usage: nizho-meeting run|restore");
            2
        }
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(o: &str) -> Held {
        Held { owner: o.into(), path: "/x", cookie: 7 }
    }

    #[test]
    fn reinhibit_on_new_owner() {
        assert!(should_reinhibit(Some(&h(":1.5")), ":1.9"));
    }
    #[test]
    fn no_reinhibit_same_owner() {
        assert!(!should_reinhibit(Some(&h(":1.5")), ":1.5"));
    }
    #[test]
    fn no_reinhibit_when_owner_leaves() {
        assert!(!should_reinhibit(Some(&h(":1.5")), ""));
        assert!(!should_reinhibit(None, ""));
    }
    #[test]
    fn inhibit_when_late_service_appears() {
        assert!(should_reinhibit(None, ":1.3"));
    }
    fn class(n: &str) -> Class {
        classify_name(&format!("org.freedesktop.DBus.Error.{n}"))
    }
    #[test]
    fn classify_absent() {
        assert_eq!(class("ServiceUnknown"), Class::Absent);
        assert_eq!(class("NameHasNoOwner"), Class::Absent);
    }
    #[test]
    fn classify_unsupported() {
        for n in ["UnknownMethod", "UnknownInterface", "UnknownObject"] {
            assert_eq!(class(n), Class::Unsupported, "{n}");
        }
    }
    #[test]
    fn classify_refused() {
        for n in ["Failed", "AccessDenied", "NoReply", "Timeout"] {
            assert_eq!(class(n), Class::Refused, "{n}");
        }
        assert_eq!(classify_name("com.example.UnknownMethod"), Class::Refused);
        assert_eq!(classify(&zbus::Error::Failure("Inhibit timed out".into())), Class::Refused);
    }
    #[test]
    fn classify_fdo_variant() {
        let e = zbus::Error::FDO(Box::new(zbus::fdo::Error::NameHasNoOwner("x".into())));
        assert_eq!(classify(&e), Class::Absent);
    }
}
