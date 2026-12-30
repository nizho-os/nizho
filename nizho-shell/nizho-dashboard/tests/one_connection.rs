//! The workers that read the privacy service share one connection to the system bus, ask nothing
//! while the window is not seen, ask at once when it comes back, and find a new bus after the old
//! one is gone.
//!
//! A `dbus-daemon` of its own in a temporary folder stands in for the system bus. The computer's
//! real buses are not touched. Without `dbus-daemon` the test says so and does nothing.

use futures::StreamExt;
use nizho_dashboard::state::StateUpdate;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Bus(Child);

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start_bus(dir: &Path) -> Option<Bus> {
    let (socket, conf) = (dir.join("bus"), dir.join("bus.conf"));
    let _ = std::fs::remove_file(&socket);
    std::fs::File::create(&conf).unwrap().write_all(format!(
        "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\" \
         \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\
         <busconfig><type>system</type><listen>unix:path={}</listen><auth>EXTERNAL</auth>\
         <policy context=\"default\"><allow send_destination=\"*\"/><allow receive_sender=\"*\"/><allow own=\"*\"/></policy></busconfig>",
        socket.display()).as_bytes()).unwrap();
    let child = Command::new("dbus-daemon").arg(format!("--config-file={}", conf.display())).args(["--nofork", "--nopidfile"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let bus = Bus(child);
    let end = Instant::now() + Duration::from_secs(10);
    while !socket.exists() {
        assert!(Instant::now() < end, "dbus-daemon made no socket");
        std::thread::sleep(Duration::from_millis(20));
    }
    Some(bus)
}

/// Counts the connections that come to this bus after the call, the counter's own left out.
fn count_new_connections(runtime: &tokio::runtime::Runtime, address: &str) -> Arc<AtomicUsize> {
    let count = Arc::new(AtomicUsize::new(0));
    let (address, counted) = (address.to_string(), count.clone());
    let (ready, is_ready) = std::sync::mpsc::channel();
    runtime.spawn(async move {
        let conn = zbus::connection::Builder::address(address.as_str()).unwrap().build().await.unwrap();
        let bus = zbus::fdo::DBusProxy::new(&conn).await.unwrap();
        let mut changes = bus.receive_name_owner_changed().await.unwrap();
        ready.send(()).unwrap();
        while let Some(change) = changes.next().await {
            let args = change.args().unwrap();
            if args.name().starts_with(':') && args.old_owner().is_none() {
                counted.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    is_ready.recv_timeout(Duration::from_secs(10)).expect("the counter did not reach the bus");
    count
}

/// The next full answer, or None when none comes in this time.
fn answer(from: &Receiver<StateUpdate>, within: Duration) -> Option<nizho_dashboard::state::DashboardState> {
    let end = Instant::now() + within;
    loop {
        match from.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(StateUpdate::Full(state)) => return Some(*state),
            Ok(_) => continue,
            Err(RecvTimeoutError::Timeout) => return None,
            Err(RecvTimeoutError::Disconnected) => panic!("the worker ended"),
        }
    }
}

struct FakeNizhod;

#[zbus::interface(name = "org.nizho.nizhod")]
impl FakeNizhod {
    #[zbus(property)]
    fn last_check(&self) -> u64 { 7 }
    #[zbus(property)]
    fn dns_status(&self) -> String { "encrypted".into() }
    #[zbus(property)]
    fn mac_randomization(&self) -> bool { true }
    #[zbus(property)]
    fn hostname_privacy(&self) -> bool { true }
    #[zbus(property)]
    fn ipv6_privacy(&self) -> bool { true }
    #[zbus(property)]
    fn sandbox_status(&self) -> String { "active".into() }
    #[zbus(property)]
    fn browser_sandbox(&self) -> String { "persistent".into() }
}

#[test]
fn one_connection_and_nothing_asked_while_the_window_is_not_seen() {
    if Command::new("dbus-daemon").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() {
        eprintln!("dbus-daemon is not installed here: NOT TESTED");
        return;
    }
    let dir = std::env::temp_dir().join(format!("nizho-one-connection-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let address = format!("unix:path={}", dir.join("bus").display());
    assert!(!address.contains(' ') && !address.contains("/run/"), "not a bus of our own: {address}");
    let bus = start_bus(&dir).unwrap();
    // This test is alone in its program, so nothing else reads the environment meanwhile.
    std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", &address);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let connections = count_new_connections(&runtime, &address);

    // Two workers, as Settings has them for its side bar and its first page.
    let (to, from) = std::sync::mpsc::channel();
    nizho_dashboard::dbus::start_worker(to);
    let (to, second) = std::sync::mpsc::channel();
    nizho_dashboard::dbus::start_worker(to);

    // No privacy service at all: each asks three times, on one connection for both.
    for _ in 0..3 {
        assert!(!answer(&from, Duration::from_secs(8)).expect("no answer").available);
        assert!(!answer(&second, Duration::from_secs(8)).expect("no answer").available);
    }
    assert_eq!(connections.load(Ordering::SeqCst), 1, "more than the one connection");

    // The service appears (as after its restart): the same connection reads it.
    let nizhod = runtime.block_on(async {
        zbus::connection::Builder::address(address.as_str()).unwrap().name("org.nizho.nizhod").unwrap()
            .serve_at("/org/nizho/nizhod", FakeNizhod).unwrap().build().await.unwrap()
    });
    let end = Instant::now() + Duration::from_secs(10);
    while !answer(&from, Duration::from_secs(8)).expect("no answer").available {
        assert!(Instant::now() < end, "the service was never read");
    }
    assert_eq!(connections.load(Ordering::SeqCst), 2, "the workers' one and the service's own");

    // Not seen: nothing is asked. More than one round of four seconds.
    nizho_dashboard::dbus::set_seen(false);
    std::thread::sleep(Duration::from_millis(300));
    while from.try_recv().is_ok() || second.try_recv().is_ok() {}
    assert!(answer(&from, Duration::from_millis(6500)).is_none(), "asked while the window was not seen");
    assert!(second.try_recv().is_err(), "asked while the window was not seen");

    // Seen again: asked at once, not at the next round.
    nizho_dashboard::dbus::set_seen(true);
    let state = answer(&from, Duration::from_millis(1500)).expect("not asked at once when the window came back");
    assert!(state.available && state.last_check == 7);
    assert_eq!(connections.load(Ordering::SeqCst), 2);

    // A worker whose reader is gone ends at its next answer. The other one keeps the connection.
    drop(second);
    for _ in 0..2 {
        assert!(answer(&from, Duration::from_secs(8)).expect("no answer").available);
    }

    // The bus goes and another one comes at the same place: the workers find it, with one connection.
    let (to, second) = std::sync::mpsc::channel();
    nizho_dashboard::dbus::start_worker(to);
    drop(nizhod);
    drop(bus);
    let bus = start_bus(&dir).unwrap();
    let connections = count_new_connections(&runtime, &address);
    let end = Instant::now() + Duration::from_secs(20);
    while connections.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < end, "the worker did not come to the new bus");
        let _ = answer(&from, Duration::from_secs(1));
    }
    for _ in 0..2 {
        assert!(answer(&from, Duration::from_secs(8)).is_some());
        assert!(answer(&second, Duration::from_secs(8)).is_some());
    }
    assert_eq!(connections.load(Ordering::SeqCst), 1);
    drop(bus);
    let _ = std::fs::remove_dir_all(&dir);
}
