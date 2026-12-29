//! nizho-privacy-dots: the detector behind the top bar's capture dots. It works
//! out which programs are using the microphone, camera or screen, publishes
//! that on the session bus (the `Captures`, `State` and `History` properties and
//! `SetAnchor` of org.nizho.PrivacyIndicator), and plays a short run animation on one screen
//! when a dot starts or stops.
//!
//! It only reads: `pw-dump --monitor` says when the audio and video graph
//! changes, a fresh `pw-dump` gives the picture, and nizho-sensors turns that
//! into "who is capturing". A second watcher in nizho-sensors (`devices`) finds
//! programs that open a camera or recording device without PipeWire.
//! Nothing is written, logged or sent anywhere.
//!
//! `State` is "unknown" until the first complete read and whenever a read
//! fails (PipeWire not running); `Captures` then has at most the programs that
//! use a device without PipeWire. It is also "unknown" while the devices can not be watched. Readers must treat
//! that as "not checked", not as "no use". `State` is "ok" otherwise. One
//! failed read while a list is on show is read again after a second first;
//! only when that fails too does the list go and `State` become "unknown".
//! In that second the list is the one from the last complete read.
//!
//! `History` is who captured what earlier (history.rs): in this program's memory only, at most a day.
//!
//! What it can honestly say, and what it cannot, is in
//! docs/NIZHO-PRIVACY-DOTS-PLAN.md. Names marked "name given by the app" come
//! from the app itself; the dot does not depend on them: it appears for an active
//! capture stream or an open device.

mod history;
mod motion;
mod state;

use nizho_sensors::devices::{self, is_pipewire, Watcher};
use nizho_sensors::{find_uses, Change, Kind, Monitor, Use};
use motion::Place;
use state::{Reading, Step};
use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// Only what the strip window needs: no background of its own.
const CSS: &str = "window.dots { background: transparent; }";
const DEBOUNCE: Duration = Duration::from_millis(200);
const SAFETY_REFRESH: Duration = Duration::from_secs(60);
// After a failed read, look again this often until one succeeds.
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(10);
// The first failed read after a complete one is tried again this soon, before the list is dropped.
const QUICK_RETRY: Duration = Duration::from_secs(1);
// A burst of events (for example volume changes during a call) cannot delay a read longer than this.
const MAX_WAIT: Duration = Duration::from_secs(1);

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn exe_of(pid: u32) -> Option<String> {
    devices::program_of(std::path::Path::new("/proc"), pid)
}

/// What a program prints, or `None` when it fails or takes longer than `secs`.
fn printed(program: &[&str], secs: &str) -> Option<Vec<u8>> {
    let out = Command::new("timeout").arg(secs).args(program).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then_some(out.stdout)
}

fn snapshot() -> Option<Vec<Use>> {
    // A PipeWire that hangs keeps pw-dump waiting for ever. That is a failed read like any other.
    let dump: serde_json::Value = serde_json::from_slice(&printed(&["pw-dump"], "5")?).ok()?;
    Some(find_uses(&dump, &exe_of))
}

/// What the watching thread tells the main loop.
enum News {
    Read(Reading),
    /// The computer slept from, to (unix seconds; the time of the first look after it, so at most a minute late).
    Slept(u64, u64),
    /// Whether the camera and sound devices can not be watched.
    Unwatched(bool),
}

/// What wakes the reading thread.
enum Event {
    /// The graph may have changed, and these captures have just begun.
    Graph(Vec<Use>),
    /// Who has a device open without PipeWire.
    Devices(devices::News),
    /// Whether the devices can not be watched.
    Unwatched(bool),
}

/// Watch the devices themselves for programs that do without PipeWire.
fn watch_devices(tx: mpsc::Sender<Event>, places: impl Fn() -> devices::Places) {
    let (mut told, mut off) = (false, false);
    loop {
        let e = match Watcher::new(places(), |pid| is_pipewire(std::path::Path::new("/proc"), pid)) {
            Ok(mut w) => loop {
                if std::mem::take(&mut off) && tx.send(Event::Unwatched(false)).is_err() {
                    return;
                }
                match w.next() {
                    Ok(news) => {
                        if tx.send(Event::Devices(news)).is_err() {
                            return;
                        }
                    }
                    Err(e) => break e,
                }
            },
            Err(e) => e,
        };
        if !std::mem::replace(&mut told, true) {
            eprintln!("nizho-privacy-dots: cannot watch the camera and sound devices, trying again every minute: {e}");
        }
        off = true;
        if tx.send(Event::Unwatched(true)).is_err() || tx.send(Event::Devices(devices::News::default())).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_secs(60));
    }
}

/// Watch the graph on background threads; send a fresh list of captures whenever it may have changed.
/// `wake` is written to after each send so the main loop sleeps until there is news.
fn watch(tx: mpsc::Sender<News>, mut wake: UnixStream) {
    let (ev_tx, ev_rx) = mpsc::channel::<Event>();
    let dev_tx = ev_tx.clone();
    std::thread::spawn(move || watch_devices(dev_tx, devices::Places::default));
    std::thread::spawn(move || {
        let mut backoff = Duration::from_secs(3);
        loop {
            // `pw-dump --monitor` prints on every change. If it ends (the audio
            // system restarted), start it again after a pause.
            let mut got_output = false;
            if let Ok(mut child) = Command::new("pw-dump").arg("--monitor").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
                if let Some(out) = child.stdout.take() {
                    // Only changes that can alter who is capturing count; see Monitor.
                    let mut monitor = Monitor::default();
                    for line in BufReader::new(out).lines().map_while(Result::ok) {
                        got_output = true;
                        let began = match monitor.push_line(&line, &exe_of) {
                            Change::Nothing => continue,
                            Change::Look => Vec::new(),
                            Change::Began(uses) => uses,
                        };
                        if ev_tx.send(Event::Graph(began)).is_err() {
                            return;
                        }
                    }
                }
                let _ = child.wait();
                // The graph was rebuilt: look again once it is back. Not when PipeWire never answered.
                if got_output && ev_tx.send(Event::Graph(Vec::new())).is_err() {
                    return;
                }
            }
            // With PipeWire down, retry less and less often (3 s up to 60 s).
            if got_output {
                backoff = Duration::from_secs(3);
            }
            std::thread::sleep(backoff);
            if !got_output {
                backoff = (backoff * 2).min(Duration::from_secs(60));
            }
        }
    });
    std::thread::spawn(move || {
        let mut last_run = Instant::now() - SAFETY_REFRESH;
        // Startup counts as an event, as before: the first read happens straight away.
        let mut pending: Option<(Instant, Instant)> = Some((Instant::now() - DEBOUNCE, Instant::now()));
        let mut last_sent: Option<Reading> = None;
        let (began, mut sleep) = (Instant::now(), history::Sleep::new());
        let mut refresh = SAFETY_REFRESH;
        // The last read failed and the quick retry has not been used up yet.
        let mut retried = false;
        // Captures that have just begun stay on show for a moment, also when they are over already.
        let mut held = state::Held::default();
        // Programs that have a device open without PipeWire.
        let mut direct: Vec<Use> = Vec::new();
        // NIZHO_DOTS_DEBUG=1 prints how often the graph is re-read (for tuning idle cost).
        let debug = std::env::var_os("NIZHO_DOTS_DEBUG").is_some();
        let mut count = 0u64;
        loop {
            // Sleep until the debounce ends or the safety refresh is due; an event ends the sleep early.
            let wait = match pending {
                Some((last, first)) => DEBOUNCE.saturating_sub(last.elapsed()).min(MAX_WAIT.saturating_sub(first.elapsed())),
                None => refresh.saturating_sub(last_run.elapsed()).min(held.wait(Instant::now()).unwrap_or(refresh)),
            };
            match ev_rx.recv_timeout(wait) {
                Ok(event) => {
                    let n = Instant::now();
                    let (began, of_devices) = match event {
                        Event::Graph(began) => (began, false),
                        Event::Unwatched(off) => {
                            if tx.send(News::Unwatched(off)).is_err() {
                                return;
                            }
                            let _ = wake.write_all(&[1]);
                            continue;
                        }
                        Event::Devices(news) => {
                            direct = news.now;
                            (news.began, true)
                        }
                    };
                    // Shown now: by the time the graph is read again it may be gone.
                    let mut reading = held.begin(began, &last_sent, n);
                    if of_devices && !matches!(last_sent, Some(Reading::Known(_))) {
                        // PipeWire has not answered (yet): what the devices say does not wait for it.
                        reading = state::to_send(&last_sent, None, &held.with(direct.clone()));
                    }
                    if let Some(reading) = reading {
                        last_sent = Some(reading.clone());
                        if tx.send(News::Read(reading)).is_err() {
                            return;
                        }
                        let _ = wake.write_all(&[1]);
                    }
                    pending = Some((n, pending.map_or(n, |(_, f)| f)));
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            pending = None;
            last_run = Instant::now();
            let started = Instant::now();
            let result = snapshot();
            if let Some(secs) = history::uptime().and_then(|up| sleep.slept(began.elapsed().as_secs_f64(), up)) {
                let now = unix_now();
                if tx.send(News::Slept(now.saturating_sub(secs), now)).is_err() {
                    return;
                }
                let _ = wake.write_all(&[1]);
            }
            if debug {
                count += 1;
                eprintln!("snapshot #{count} took {:?}", started.elapsed());
            }
            refresh = if result.is_some() { SAFETY_REFRESH } else { RETRY_AFTER_FAILURE };
            held.forget_old(Instant::now());
            let direct = held.with(direct.clone());
            let step = state::after_read(&last_sent, result, &direct, retried);
            retried = step == Step::RetrySoon;
            match step {
                // One failed read: keep the list for one more second and read again.
                Step::RetrySoon => refresh = QUICK_RETRY,
                Step::Nothing => {}
                // A second failed read is sent on as "unknown": the list from before is not kept.
                Step::Send(reading) => {
                    last_sent = Some(reading.clone());
                    if tx.send(News::Read(reading)).is_err() {
                        return;
                    }
                    let _ = wake.write_all(&[1]);
                }
            }
        }
    });
}

const BUS_NAME: &str = "org.nizho.PrivacyIndicator";
const BUS_PATH: &str = "/org/nizho/PrivacyIndicator";
const BUS_IFACE: &str = "org.nizho.PrivacyIndicator";
const INTROSPECTION_XML: &str = r#"
<node>
  <interface name="org.nizho.PrivacyIndicator">
    <property name="Captures" type="s" access="read"/>
    <property name="State" type="s" access="read"/>
    <property name="History" type="s" access="read">
      <annotation name="org.freedesktop.DBus.Property.EmitsChangedSignal" value="invalidates"/>
    </property>
    <property name="RunScreen" type="s" access="read"/>
    <property name="RunInMs" type="u" access="read"/>
    <property name="Bars" type="as" access="read"/>
    <property name="Middle" type="as" access="read"/>
    <method name="SetAnchor">
      <arg name="screen" type="s" direction="in"/>
      <arg name="x_from_right" type="i" direction="in"/>
      <arg name="y_centre" type="i" direction="in"/>
      <arg name="bar_bottom" type="i" direction="in"/>
      <arg name="animate" type="b" direction="in"/>
    </method>
    <method name="ClearAnchor">
      <arg name="screen" type="s" direction="in"/>
    </method>
    <method name="SetCovered">
      <arg name="screen" type="s" direction="in"/>
      <arg name="covered" type="b" direction="in"/>
    </method>
    <method name="BarChanged">
      <arg name="screen" type="s" direction="in"/>
      <arg name="bottom" type="i" direction="in"/>
    </method>
  </interface>
</node>"#;

/// Where one bar says its dot row is, in px on its own screen.
#[derive(Clone)]
struct Anchor {
    x_from_right: f64,
    y_centre: f64,
    bar_bottom: f64,
    animate: bool,
    sender: String,
}

/// What the bus methods and properties read, and the display code writes.
struct Shared {
    anchors: HashMap<String, Anchor>,
    /// Screens where a full-screen window covers the bar, as KWin's script reports them.
    covered: HashSet<String>,
    /// How far down the bar reaches on a screen, 0 while it is hidden, as KWin's script reports it.
    bars: HashMap<String, i32>,
    /// Screens where Crest's tab or panel is out at the very top, as Crest says (its property `Out`).
    crest_out: HashSet<String>,
    conn: ConnRef,
    /// `Bars` (screens whose bar carries the dots, sorted) and `Middle` (screens with the plate), as last told.
    told: [Vec<String>; 2],
    run_screen: String,
    /// Meeting mode is on (org.nizho.Meeting1 has an owner): no run animation.
    meeting_on: bool,
    slowmo: u32,
    watchers: HashMap<String, Box<dyn FnOnce()>>,
    // For the corner dots on screens whose bar shows none.
    app: gtk4::Application,
    uses: Vec<Use>,
    quiet_until: HashMap<String, u64>,
    startup_until: u64,
    corners: HashMap<String, Corner>,
    plates: HashMap<String, Plate>,
    /// Since when the dots wait for KWin's word on a bar nothing is known of.
    asked_at: HashMap<String, u64>,
    wake_at: Option<u64>,
}

/// The corner dots of one screen.
struct Corner {
    window: gtk4::Window,
    row: gtk4::Box,
    monitor: gdk::Monitor,
    // What the dots show now, so an unchanged state does not rebuild them (that would reset a hover tooltip).
    shown: Option<(Vec<Kind>, String)>,
}

/// The dots at the top middle of a screen whose bar is hidden: a small plate that hangs from the edge.
struct Plate {
    window: gtk4::Window,
    area: gtk4::DrawingArea,
    monitor: gdk::Monitor,
    look: Rc<RefCell<PlateLook>>,
    /// The desktop's colours, watched only while the plate is there.
    colours: Option<gio::FileMonitor>,
}

#[derive(Clone, PartialEq, Default)]
struct PlateLook {
    kinds: Vec<Kind>,
    /// Nothing is drawn yet: the window only makes KWin's script speak.
    blank: bool,
    over_full_screen: bool,
    /// Crest's tab or panel lies behind it: no edge between the two.
    on_crest: bool,
}

/// How long the dots wait for KWin's word before a bar nobody speaks about counts as hidden.
const ASK_MS: u64 = 400;

/// Milliseconds on a clock that only moves forward.
fn now_ms() -> u64 {
    (glib::monotonic_time() / 1000).max(0) as u64
}

type SharedRef = Rc<RefCell<Shared>>;
type ConnRef = Rc<RefCell<Option<gio::DBusConnection>>>;

/// What the session bus shows: the current JSON, the connection once we have
/// one, and the first-seen times behind it.
struct Published {
    board: Rc<RefCell<state::Board>>,
    conn: ConnRef,
}

fn valid_screen(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
}

/// Only KWin may say that a screen is covered or where a bar is: another program could hide the dots with it.
fn is_kwin(conn: &gio::DBusConnection, sender: &str) -> bool {
    conn.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "GetNameOwner",
        Some(&("org.kde.KWin",).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
    )
    .ok()
    .and_then(|v| v.get::<(String,)>())
    .is_some_and(|(owner,)| owner == sender)
}

fn in_range(n: i32) -> bool {
    (0..=16384).contains(&n)
}

/// Forget a bar's anchors when the program that sent them leaves the bus.
fn watch_sender(conn: &gio::DBusConnection, sender: &str, shared: &SharedRef) {
    if shared.borrow().watchers.contains_key(sender) {
        return;
    }
    let weak = Rc::downgrade(shared);
    let id = gio::bus_watch_name_on_connection(
        conn,
        sender,
        gio::BusNameWatcherFlags::NONE,
        |_, _, _| {},
        move |_, name| {
            let (weak, name) = (weak.clone(), name.to_string());
            // Not inside the watcher's own callback.
            glib::idle_add_local_once(move || {
                if let Some(shared) = weak.upgrade() {
                    let mut s = shared.borrow_mut();
                    let gone: Vec<String> = s.anchors.iter().filter(|(_, a)| a.sender == name).map(|(k, _)| k.clone()).collect();
                    for screen in gone {
                        s.anchors.remove(&screen);
                        s.quiet_until.insert(screen, now_ms() + motion::GRACE_MS);
                    }
                    tell_bars(&mut s);
                    if let Some(unwatch) = s.watchers.remove(&name) {
                        unwatch();
                    }
                    drop(s);
                    update_corners(&shared);
                }
            });
        },
    );
    // WatcherId is not nameable outside gio, so keep the way to stop it.
    let unwatch: Box<dyn FnOnce()> = Box::new(move || gio::bus_unwatch_name(id));
    shared.borrow_mut().watchers.insert(sender.to_string(), unwatch);
}

/// Own the name and serve `Captures`, `State`, `RunScreen`, `RunInMs`, `Bars`, `Middle`, `SetAnchor`,
/// `SetCovered` and `BarChanged`.
/// If the name is taken (another instance), say so once and carry on without the bus.
fn publish_start(shared: &SharedRef) -> Published {
    // Nothing has been read yet: the board starts as State "unknown".
    let board = Rc::new(RefCell::new(state::Board::default()));
    let conn: ConnRef = shared.borrow().conn.clone();
    let (json_get, conn_set, conn_lost, shared) = (board.clone(), conn.clone(), conn.clone(), shared.clone());
    let owner = gio::bus_own_name(
        gio::BusType::Session,
        BUS_NAME,
        gio::BusNameOwnerFlags::DO_NOT_QUEUE,
        move |connection, _| {
            let info = match gio::DBusNodeInfo::for_xml(INTROSPECTION_XML).ok().and_then(|n| n.lookup_interface(BUS_IFACE)) {
                Some(i) => i,
                None => {
                    eprintln!("nizho-privacy-dots: bad introspection XML; not publishing on the bus");
                    return;
                }
            };
            let (json_get, shared_get, shared_call) = (json_get.clone(), shared.clone(), shared.clone());
            let reg = connection
                .register_object(BUS_PATH, &info)
                .method_call(move |conn, sender, _, _, method, params, invocation| {
                    match method {
                        "SetAnchor" => {
                            let parsed = params.get::<(String, i32, i32, i32, bool)>();
                            match (parsed, sender) {
                                (Some((screen, x, y, bottom, animate)), Some(sender)) if valid_screen(&screen) && [x, y, bottom].into_iter().all(in_range) => {
                                    watch_sender(&conn, sender, &shared_call);
                                    let anchor = Anchor { x_from_right: x as f64, y_centre: y as f64, bar_bottom: bottom as f64, animate, sender: sender.to_string() };
                                    {
                                        let mut s = shared_call.borrow_mut();
                                        s.anchors.insert(screen, anchor);
                                        tell_bars(&mut s);
                                    }
                                    invocation.return_value(None);
                                    update_corners(&shared_call);
                                }
                                _ => invocation.return_dbus_error("org.freedesktop.DBus.Error.InvalidArgs", "SetAnchor wants (screen [A-Za-z0-9._-]{1,64}, x_from_right, y_centre, bar_bottom in 0..16384, animate)"),
                            }
                        }
                        "ClearAnchor" => match (params.get::<(String,)>(), sender) {
                            (Some((screen,)), Some(sender)) if valid_screen(&screen) => {
                                {
                                    // Only the bar that set an anchor can clear it.
                                    let mut s = shared_call.borrow_mut();
                                    if s.anchors.get(&screen).is_some_and(|a| a.sender == sender) {
                                        s.anchors.remove(&screen);
                                        s.quiet_until.insert(screen, now_ms() + motion::GRACE_MS);
                                    }
                                    tell_bars(&mut s);
                                }
                                invocation.return_value(None);
                                update_corners(&shared_call);
                            }
                            _ => invocation.return_dbus_error("org.freedesktop.DBus.Error.InvalidArgs", "ClearAnchor wants (screen [A-Za-z0-9._-]{1,64})"),
                        },
                        "SetCovered" => match (params.get::<(String, bool)>(), sender) {
                            (Some((screen, covered)), Some(sender)) if valid_screen(&screen) => {
                                if !is_kwin(&conn, sender) {
                                    invocation.return_dbus_error("org.freedesktop.DBus.Error.AccessDenied", "only KWin may call SetCovered");
                                    return;
                                }
                                {
                                    let mut s = shared_call.borrow_mut();
                                    if covered {
                                        s.covered.insert(screen);
                                    } else {
                                        s.covered.remove(&screen);
                                    }
                                }
                                invocation.return_value(None);
                                update_corners(&shared_call);
                            }
                            _ => invocation.return_dbus_error("org.freedesktop.DBus.Error.InvalidArgs", "SetCovered wants (screen [A-Za-z0-9._-]{1,64}, covered)"),
                        },
                        "BarChanged" => match (params.get::<(String, i32)>(), sender) {
                            (Some((screen, bottom)), Some(sender)) if valid_screen(&screen) && in_range(bottom) => {
                                if !is_kwin(&conn, sender) {
                                    invocation.return_dbus_error("org.freedesktop.DBus.Error.AccessDenied", "only KWin may call BarChanged");
                                    return;
                                }
                                shared_call.borrow_mut().bars.insert(screen, bottom);
                                invocation.return_value(None);
                                update_corners(&shared_call);
                            }
                            _ => invocation.return_dbus_error("org.freedesktop.DBus.Error.InvalidArgs", "BarChanged wants (screen [A-Za-z0-9._-]{1,64}, bottom in 0..16384)"),
                        },
                        _ => invocation.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", "no such method"),
                    }
                })
                .property(move |_, _, _, _, prop| match prop {
                    "Captures" => json_get.borrow().json.to_variant(),
                    "State" => json_get.borrow().state.to_variant(),
                    "History" => json_get.borrow().history.json().to_variant(),
                    "RunScreen" => shared_get.borrow().run_screen.to_variant(),
                    "RunInMs" => (motion::RUN_IN_MS * shared_get.borrow().slowmo).to_variant(),
                    "Bars" => shared_get.borrow().told[0].to_variant(),
                    "Middle" => shared_get.borrow().told[1].to_variant(),
                    _ => ().to_variant(),
                })
                .build();
            match reg {
                Ok(_) => *conn_set.borrow_mut() = Some(connection),
                Err(e) => eprintln!("nizho-privacy-dots: cannot register on the bus: {e}"),
            }
        },
        |_, _| {},
        move |_, name| {
            // Stop emitting from a connection that no longer owns the name.
            // This instance keeps running without the bus; it does not try to take the name again.
            *conn_lost.borrow_mut() = None;
            eprintln!("nizho-privacy-dots: could not own or lost {name} on the session bus (another instance?); continuing without it");
        },
    );
    std::mem::forget(owner);
    Published { board, conn }
}

/// Announce one changed property on the bus (nothing happens before we have a connection).
fn emit_changed(conn: &ConnRef, prop: &str, value: glib::Variant) {
    if let Some(conn) = conn.borrow().as_ref() {
        let mut changed: HashMap<String, glib::Variant> = HashMap::new();
        changed.insert(prop.into(), value);
        let invalidated: Vec<String> = Vec::new();
        let params = (BUS_IFACE.to_string(), changed, invalidated).to_variant();
        if let Err(e) = conn.emit_signal(None, BUS_PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", Some(&params)) {
            eprintln!("nizho-privacy-dots: could not announce a change: {e}");
        }
    }
}

/// Say that `History` is another now. Its text is not sent along: only the page that shows it asks for it.
fn history_changed(conn: &ConnRef) {
    if let Some(conn) = conn.borrow().as_ref() {
        let params = (BUS_IFACE.to_string(), HashMap::<String, glib::Variant>::new(), vec!["History".to_string()]).to_variant();
        let _ = conn.emit_signal(None, BUS_PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", Some(&params));
    }
}

/// Announce `Bars` (which = 0) or `Middle` (1) when it changed.
fn tell(s: &mut Shared, which: usize, mut now: Vec<String>) {
    now.sort();
    if s.told[which] != now {
        emit_changed(&s.conn, ["Bars", "Middle"][which], now.to_variant());
        s.told[which] = now;
    }
}

fn tell_bars(s: &mut Shared) {
    let now = s.anchors.keys().cloned().collect();
    tell(s, 0, now);
}

/// Take a reading onto the bus; announce `Captures` and `State` only when they changed.
fn publish(p: &mut Published, reading: &Reading) {
    let (captures_changed, state_changed) = p.board.borrow_mut().apply(reading, unix_now());
    let (text, state) = {
        let b = p.board.borrow();
        (b.json.clone(), b.state)
    };
    // State first: a reader that gets the emptied list already knows it means "not checked".
    if state_changed {
        emit_changed(&p.conn, "State", state.to_variant());
    }
    if captures_changed {
        emit_changed(&p.conn, "Captures", text.to_variant());
    }
    if state_changed || captures_changed {
        history_changed(&p.conn);
    }
}

fn monitors_of(display: &gdk::Display) -> Vec<gdk::Monitor> {
    let list = display.monitors();
    (0..list.n_items()).filter_map(|i| list.item(i).and_then(|o| o.downcast::<gdk::Monitor>().ok())).collect()
}

/// Work out which screen runs the animation; announce it only when it changes.
fn update_run_screen(display: &gdk::Display, shared: &SharedRef, conn: &ConnRef) {
    let connectors: Vec<String> = monitors_of(display).iter().filter_map(|m| m.connector()).map(|c| c.to_string()).collect();
    let meeting_on = shared.borrow().meeting_on;
    let chosen = motion::run_screen_for(meeting_on, &connectors, std::env::var("NIZHO_DOTS_RUN_SCREEN").ok().as_deref()).unwrap_or_default();
    if shared.borrow().run_screen == chosen {
        return;
    }
    shared.borrow_mut().run_screen = chosen.clone();
    emit_changed(conn, "RunScreen", chosen.to_variant());
}

/// Show the dots on every screen whose bar does not show them, while something is capturing: at the top
/// middle where a bar is hidden, else in the top-right corner (motion::place). Called whenever anything
/// that decides this may have changed.
fn update_corners(shared: &SharedRef) {
    let Some(display) = gdk::Display::default() else { return };
    let now = now_ms();
    let monitors: Vec<(String, gdk::Monitor)> = monitors_of(&display).into_iter().filter_map(|m| m.connector().map(|c| (c.to_string(), m))).collect();
    let mut s = shared.borrow_mut();
    let anchored: Vec<String> = s.anchors.keys().cloned().collect();
    let places: HashMap<String, Place> = {
        let desk = motion::Desk { anchored: &anchored, bars: &s.bars, covered: &s.covered, quiet_until_ms: &s.quiet_until, startup_until_ms: s.startup_until };
        monitors.iter().filter(|_| !s.uses.is_empty()).map(|(name, _)| (name.clone(), motion::place(name, &desk, now))).collect()
    };
    let wanted = |name: &String, place| places.get(name) == Some(&place);
    s.quiet_until.retain(|_, q| *q > now);
    let tip = state::tooltip(&s.uses);
    let kinds: Vec<Kind> = [Kind::Camera, Kind::Microphone, Kind::Screen].into_iter().filter(|k| s.uses.iter().any(|u| u.kind == *k)).collect();

    s.corners.retain(|name, c| {
        // A different monitor object under the same connector (unplugged and replugged) needs a new window.
        let keep = monitors.iter().any(|(n, m)| n == name && *m == c.monitor);
        if !keep {
            c.window.destroy();
        }
        keep
    });
    for (name, monitor) in &monitors {
        if !wanted(name, Place::Corner) {
            if let Some(c) = s.corners.get(name) {
                c.window.set_visible(false);
            }
            continue;
        }
        if !s.corners.contains_key(name) {
            let corner = make_corner(&s.app, monitor);
            s.corners.insert(name.clone(), corner);
        }
        let c = s.corners.get_mut(name).expect("corner was just made");
        if c.shown.as_ref().is_some_and(|(k, t)| *k == kinds && *t == tip) {
            c.window.set_visible(true);
            continue;
        }
        while let Some(child) = c.row.first_child() {
            c.row.remove(&child);
        }
        for kind in &kinds {
            let kind = *kind;
            let ring = motion::corner_ring(dot_style());
            let dot = gtk4::DrawingArea::new();
            dot.set_content_width((motion::DOT + 2.0 * ring) as i32);
            dot.set_content_height((motion::DOT + 2.0 * ring) as i32);
            dot.set_draw_func(move |_, cr, w, h| {
                let (cx, cy, outer) = (w as f64 / 2.0, h as f64 / 2.0, w.min(h) as f64 / 2.0);
                if ring > 0.0 {
                    let (rr, rg, rb) = motion::CORNER_RING_COLOUR;
                    cr.set_source_rgb(rr, rg, rb);
                    cr.arc(cx, cy, outer, 0.0, std::f64::consts::TAU);
                    let _ = cr.fill();
                }
                let (r, g, b) = motion::rgb(kind, light_scheme());
                cr.set_source_rgb(r, g, b);
                cr.arc(cx, cy, outer - ring, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
            });
            c.row.append(&dot);
        }
        c.row.set_tooltip_text(Some(&tip));
        c.row.update_property(&[gtk4::accessible::Property::Label(&tip)]);
        c.shown = Some((kinds.clone(), tip.clone()));
        c.window.set_visible(true);
    }

    update_plates(&mut s, &monitors, &places, &kinds, now);

    // Come back when a quiet time, the startup wait or the wait for KWin's word ends.
    let asks = s.asked_at.values().map(|t| t + ASK_MS);
    let next = s.quiet_until.values().copied().chain(asks).chain(std::iter::once(s.startup_until)).filter(|&t| t > now).min();
    if let Some(t) = next {
        if s.wake_at.is_none_or(|w| t < w) {
            s.wake_at = Some(t);
            let shared = shared.clone();
            glib::timeout_add_local_once(Duration::from_millis(t - now + 1), move || {
                shared.borrow_mut().wake_at = None;
                update_corners(&shared);
            });
        }
    }
}

/// The plates: made, changed or put away as `places` says.
fn update_plates(s: &mut Shared, monitors: &[(String, gdk::Monitor)], places: &HashMap<String, Place>, kinds: &[Kind], now: u64) {
    s.plates.retain(|name, p| {
        let keep = monitors.iter().any(|(n, m)| n == name && *m == p.monitor);
        if !keep {
            p.window.destroy();
        }
        keep
    });
    let mut middle = Vec::new();
    for (name, monitor) in monitors {
        if places.get(name) != Some(&Place::Middle) {
            s.asked_at.remove(name);
            if let Some(p) = s.plates.get_mut(name) {
                p.window.set_visible(false);
                p.colours = None;
            }
            continue;
        }
        // KWin's script speaks when a window appears. So over a bar nothing is known of, the plate comes
        // empty first, and stays empty until the answer is there or did not come.
        let blank = !s.bars.contains_key(name) && now < *s.asked_at.entry(name.clone()).or_insert(now) + ASK_MS;
        let look = PlateLook { kinds: kinds.to_vec(), blank, over_full_screen: s.covered.contains(name), on_crest: s.crest_out.contains(name) };
        if !blank {
            middle.push(name.clone());
        }
        if !s.plates.contains_key(name) {
            let plate = make_plate(&s.app, monitor);
            s.plates.insert(name.clone(), plate);
        }
        let p = s.plates.get_mut(name).expect("plate was just made");
        if p.colours.is_none() {
            let area = p.area.clone();
            p.colours = kdeglobals_path().and_then(|f| gio::File::for_path(f).monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE).ok());
            if let Some(m) = &p.colours {
                m.connect_changed(move |_, _, _, _| area.queue_draw());
            }
        }
        if *p.look.borrow() != look {
            let (w, h) = motion::plate_size(look.kinds.len());
            p.area.set_content_width(w);
            p.area.set_content_height(h);
            *p.look.borrow_mut() = look;
            p.area.queue_draw();
        }
        p.window.set_visible(true);
    }
    tell(s, 1, middle);
}

/// The plate's window: hangs from the top middle over everything, also a full-screen window, and takes no input.
fn make_plate(app: &gtk4::Application, monitor: &gdk::Monitor) -> Plate {
    let window = gtk4::Window::builder().application(app).title("Nizho privacy dots (middle)").decorated(false).resizable(false).focusable(false).build();
    window.add_css_class("dots");
    #[cfg(feature = "layer-shell")]
    {
        use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace("nizho-privacy-dots-middle");
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_anchor(Edge::Top, true);
        window.set_exclusive_zone(-1);
        window.set_monitor(monitor);
    }
    window.connect_realize(click_through);
    window.connect_map(click_through);
    let look = Rc::new(RefCell::new(PlateLook::default()));
    let area = gtk4::DrawingArea::new();
    let drawn = look.clone();
    area.set_draw_func(move |area, cr, w, _| draw_plate(cr, f64::from(w), area.native().and_then(|n| n.surface()).map_or(1.0, |s| s.property::<f64>("scale")), &drawn.borrow()));
    window.set_child(Some(&area));
    Plate { window, area, monitor: monitor.clone(), look, colours: None }
}

fn draw_plate(cr: &gtk4::cairo::Context, width: f64, scale: f64, look: &PlateLook) {
    if look.blank {
        return;
    }
    let colours = kdeglobals_path().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let (face, edge, light) = motion::plate_colours(&colours, look.over_full_screen);
    let (from, path) = motion::plate_outline(look.kinds.len(), width / 2.0, scale);
    cr.move_to(from.0, from.1);
    for piece in &path {
        match piece {
            motion::Piece::Line(x, y) => cr.line_to(*x, *y),
            motion::Piece::Curve(c) => cr.curve_to(c[0], c[1], c[2], c[3], c[4], c[5]),
        }
    }
    cr.set_source_rgb(face[0], face[1], face[2]);
    if look.on_crest {
        let _ = cr.fill();
    } else {
        let _ = cr.fill_preserve();
        // one device pixel inside the outline: twice that, cut off at the outline
        cr.save().ok();
        cr.clip_preserve();
        cr.set_source_rgb(edge[0], edge[1], edge[2]);
        cr.set_line_width(2.0 / scale);
        let _ = cr.stroke();
        cr.restore().ok();
    }
    cr.new_path();
    let left = (width - motion::dots_width(look.kinds.len())) / 2.0;
    for (i, kind) in look.kinds.iter().enumerate() {
        let (r, g, b) = motion::rgb(*kind, light);
        cr.set_source_rgb(r, g, b);
        cr.arc(left + motion::PLATE_PITCH * i as f64 + motion::DOT / 2.0, motion::PLATE_DOT_Y + motion::DOT / 2.0, motion::DOT / 2.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    }
}

/// Every click and movement goes to what lies below this window.
fn click_through(w: &gtk4::Window) {
    if let Some(surface) = w.surface() {
        surface.set_input_region(&gtk4::cairo::Region::create());
    }
}

/// Follow Crest's `Out`: over its tab the plate has no edge of its own. Without Crest nothing is out.
fn follow_crest(shared: &SharedRef) {
    const CREST: &str = "org.nizho.Crest";
    const PROPS: &str = "org.freedesktop.DBus.Properties";
    fn heard(shared: &SharedRef, out: Vec<String>) {
        shared.borrow_mut().crest_out = out.into_iter().collect();
        update_corners(shared);
    }
    let (here, gone, asked) = (shared.clone(), shared.clone(), shared.clone());
    let subscribed = std::cell::Cell::new(false);
    let _ = gio::bus_watch_name(
        gio::BusType::Session,
        CREST,
        gio::BusNameWatcherFlags::NONE,
        move |conn, _, _| {
            if !subscribed.replace(true) {
                let shared = here.clone();
                // for as long as the process runs
                let _ = conn.signal_subscribe(Some(CREST), Some(PROPS), Some("PropertiesChanged"), Some("/Crest"), None, gio::DBusSignalFlags::NONE, move |_, _, _, _, _, params| {
                    if let Some((_, changed, _)) = params.get::<(String, HashMap<String, glib::Variant>, Vec<String>)>() {
                        if let Some(out) = changed.get("Out").and_then(|v| v.get::<Vec<String>>()) {
                            heard(&shared, out);
                        }
                    }
                });
            }
            let shared = asked.clone();
            conn.call(Some(CREST), "/Crest", PROPS, "Get", Some(&(CREST, "Out").to_variant()), None, gio::DBusCallFlags::NO_AUTO_START, 5000, gio::Cancellable::NONE, move |answer| {
                if let Some((v,)) = answer.ok().and_then(|v| v.get::<(glib::Variant,)>()) {
                    heard(&shared, v.get::<Vec<String>>().unwrap_or_default());
                }
            });
        },
        move |_, _| heard(&gone, Vec::new()),
    );
}

/// The corner window for one screen: transparent, takes the mouse (for the tooltip), under a bar that reserves space.
fn make_corner(app: &gtk4::Application, monitor: &gdk::Monitor) -> Corner {
    let window = gtk4::Window::builder().application(app).title("Nizho privacy dots (corner)").decorated(false).resizable(false).focusable(false).build();
    window.add_css_class("dots");
    #[cfg(feature = "layer-shell")]
    {
        use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace("nizho-privacy-dots-corner");
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Right, true);
        window.set_margin(Edge::Top, 6);
        window.set_margin(Edge::Right, 8);
        window.set_exclusive_zone(0);
        window.set_monitor(monitor);
    }
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 5);
    for set in [gtk4::Widget::set_margin_top, gtk4::Widget::set_margin_bottom, gtk4::Widget::set_margin_start, gtk4::Widget::set_margin_end] {
        set(row.upcast_ref(), 6);
    }
    window.set_child(Some(&row));
    Corner { window, row, monitor: monitor.clone(), shown: None }
}

/// One dot travelling between the webcam and its slot in the bar.
struct Run {
    kind: Kind,
    out: bool,
    j: usize,
    n: usize,
    start_us: Option<i64>,
}

/// A dot as drawn this frame: kind, centre, opacity.
type Frame = (Kind, f64, f64, f64);

struct Anim {
    window: gtk4::Window,
    area: gtk4::DrawingArea,
    runs: Vec<Run>,
    frame: Vec<Frame>,
    kinds: Vec<Kind>,
    ticking: bool,
    light: bool,
}

fn kdeglobals_path() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    dir.map(|d| d.join("kdeglobals"))
}

/// Whether the desktop uses a light colour scheme, read from kdeglobals (the bar follows it).
fn light_scheme() -> bool {
    kdeglobals_path().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| motion::light_text(&t))
}

/// Whether the saved style is Dot (~/.config/nizho-style).
fn dot_style() -> bool {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    dir.and_then(|d| std::fs::read_to_string(d.join("nizho-style")).ok()).is_some_and(|t| motion::dot_style(&t))
}

/// Where each run's dot is at `now_us`; finished runs are dropped. Sets the start time of new runs.
fn step(anim: &mut Anim, shared: &Shared, width: f64, now_us: i64) {
    let Some(anchor) = shared.anchors.get(&shared.run_screen).cloned() else {
        anim.runs.clear();
        anim.frame.clear();
        return;
    };
    let mut frame = Vec::new();
    anim.runs.retain_mut(|r| {
        let start = *r.start_us.get_or_insert(now_us);
        let dur = (if r.out { motion::RUN_OUT_MS } else { motion::RUN_IN_MS } * shared.slowmo) as f64;
        let t = motion::progress(now_us - start, dur);
        if t >= 1.0 {
            return false;
        }
        let from = motion::webcam(width);
        let to = (motion::slot_x(width, anchor.x_from_right, r.j, r.n), anchor.y_centre);
        let (pos, alpha) = if r.out {
            (motion::point_at(1.0 - motion::ease_in_cubic(t), from, to, anchor.bar_bottom), ((1.0 - t) / 0.2).min(1.0))
        } else {
            (motion::point_at(motion::ease_out_cubic(t), from, to, anchor.bar_bottom), (t / 0.15).min(1.0))
        };
        frame.push((r.kind, pos.0, pos.1, alpha));
        true
    });
    anim.frame = frame;
}

/// Show the strip on the run screen and animate until every run has finished.
fn start_ticking(anim: &Rc<RefCell<Anim>>, shared: &SharedRef, display: &gdk::Display) {
    {
        let mut a = anim.borrow_mut();
        if a.ticking {
            return;
        }
        a.ticking = true;
        a.light = light_scheme();
        let s = shared.borrow();
        if let Some(anchor) = s.anchors.get(&s.run_screen) {
            a.window.set_default_size(1, anchor.bar_bottom as i32 + 24);
        }
        #[cfg(feature = "layer-shell")]
        {
            use gtk4_layer_shell::LayerShell;
            let monitor = monitors_of(display).into_iter().find(|m| m.connector().as_deref() == Some(s.run_screen.as_str()));
            if let Some(m) = monitor.as_ref() {
                a.window.set_monitor(m);
            }
        }
        #[cfg(not(feature = "layer-shell"))]
        let _ = display;
        a.window.set_visible(true);
    }
    let (anim2, shared2) = (anim.clone(), shared.clone());
    let area = anim.borrow().area.clone();
    area.add_tick_callback(move |area, clock| {
        let mut a = anim2.borrow_mut();
        step(&mut a, &shared2.borrow(), area.width() as f64, clock.frame_time());
        area.queue_draw();
        if a.runs.is_empty() {
            a.ticking = false;
            a.window.set_visible(false);
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

fn build(app: &gtk4::Application) {
    let Some(display) = gdk::Display::default() else {
        eprintln!("nizho-privacy-dots: no display; exiting");
        return;
    };
    let css = gtk4::CssProvider::new();
    css.load_from_data(CSS);
    gtk4::style_context_add_provider_for_display(&display, &css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);

    let slowmo = motion::parse_slowmo(std::env::var("NIZHO_DOTS_SLOWMO").ok().as_deref());
    let shared: SharedRef = Rc::new(RefCell::new(Shared {
        anchors: HashMap::new(),
        covered: HashSet::new(),
        bars: HashMap::new(),
        crest_out: HashSet::new(),
        conn: Rc::default(),
        told: Default::default(),
        run_screen: String::new(),
        meeting_on: false,
        slowmo,
        watchers: HashMap::new(),
        app: app.clone(),
        uses: Vec::new(),
        quiet_until: HashMap::new(),
        startup_until: now_ms() + motion::STARTUP_MS,
        corners: HashMap::new(),
        plates: HashMap::new(),
        asked_at: HashMap::new(),
        wake_at: None,
    }));

    // The strip: made once, hidden until a run starts, never takes a click.
    // Resizable on purpose: a non-resizable window keeps its 1 px default width and ignores the size the
    // compositor gives the layer surface, so the strip would be one pixel wide.
    let window = gtk4::Window::builder().application(app).title("Nizho privacy dots").decorated(false).focusable(false).build();
    window.add_css_class("dots");
    #[cfg(feature = "layer-shell")]
    {
        use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
        window.init_layer_shell();
        window.set_layer(Layer::Overlay); // above full-screen windows too
        window.set_namespace("nizho-privacy-dots");
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Left, true);
        window.set_anchor(Edge::Right, true);
        window.set_exclusive_zone(-1);
    }
    window.set_default_size(1, 60);
    window.connect_realize(click_through);
    window.connect_map(click_through);

    let area = gtk4::DrawingArea::new();
    window.set_child(Some(&area));
    let anim = Rc::new(RefCell::new(Anim { window, area: area.clone(), runs: Vec::new(), frame: Vec::new(), kinds: Vec::new(), ticking: false, light: false }));
    let anim_draw = anim.clone();
    area.set_draw_func(move |_, cr, _, _| {
        let a = anim_draw.borrow();
        for (kind, x, y, alpha) in a.frame.iter() {
            let (r, g, b) = motion::rgb(*kind, a.light);
            cr.set_source_rgba(r, g, b, *alpha);
            cr.arc(*x, *y, motion::DOT / 2.0, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        }
    });

    let (tx, rx) = mpsc::channel::<News>();
    // The worker writes a byte here after each send; the main loop sleeps on it instead of a timer.
    let (wake_rx, wake_tx) = UnixStream::pair().expect("socketpair");
    let _ = wake_rx.set_nonblocking(true);
    watch(tx, wake_tx);
    let mut published = publish_start(&shared);
    follow_crest(&shared);
    update_run_screen(&display, &shared, &published.conn);
    update_corners(&shared);
    {
        let (shared, conn) = (shared.clone(), published.conn.clone());
        let display2 = display.clone();
        let shared_meeting = shared.clone();
        let refresh: Rc<dyn Fn()> = Rc::new(move || {
            update_run_screen(&display2, &shared, &conn);
            update_corners(&shared);
        });
        // Meeting mode (org.nizho.Meeting1 owned): publish no run screen, so every bar shows its dots
        // at once instead of the slide. Plays no part in detecting anything.
        {
            let (on, off) = (refresh.clone(), refresh.clone());
            let (shared_on, shared_off) = (shared_meeting.clone(), shared_meeting);
            let _ = gio::bus_watch_name(
                gio::BusType::Session,
                "org.nizho.Meeting1",
                gio::BusNameWatcherFlags::NONE,
                move |_, _, _| {
                    shared_on.borrow_mut().meeting_on = true;
                    on();
                },
                move |_, _| {
                    shared_off.borrow_mut().meeting_on = false;
                    off();
                },
            );
                }
        // A screen that was just plugged in is listed before its connector name is known (seen in a VM
        // with a hot-plugged second output), so look again when the name arrives.
        let watch_connector = {
            let refresh = refresh.clone();
            move |m: &gdk::Monitor| {
                let refresh = refresh.clone();
                m.connect_connector_notify(move |_| refresh());
            }
        };
        for m in monitors_of(&display) {
            watch_connector(&m);
        }
        display.monitors().connect_items_changed(move |list, position, _removed, added| {
            for i in position..position + added {
                if let Some(m) = list.item(i).and_then(|o| o.downcast::<gdk::Monitor>().ok()) {
                    watch_connector(&m);
                }
            }
            refresh();
        });
    }
    let mut wake_rx = wake_rx;
    glib::unix_fd_add_local(wake_rx.as_raw_fd(), glib::IOCondition::IN | glib::IOCondition::HUP, move |_, cond| {
        let mut buf = [0u8; 64];
        let mut eof = cond.contains(glib::IOCondition::HUP);
        loop {
            match wake_rx.read(&mut buf) {
                Ok(0) => {
                    eof = true;
                    break;
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        while let Ok(news) = rx.try_recv() {
            let reading = match news {
                News::Read(reading) => reading,
                News::Unwatched(off) => {
                    let changed = published.board.borrow_mut().unwatched(off);
                    if changed {
                        let state = published.board.borrow().state;
                        emit_changed(&published.conn, "State", state.to_variant());
                        history_changed(&published.conn);
                    }
                    continue;
                }
                News::Slept(from, to) => {
                    published.board.borrow_mut().history.slept(from, to);
                    history_changed(&published.conn);
                    continue;
                }
            };
            publish(&mut published, &reading);
            // Unknown shows no dots: a dot is only drawn for a capture that was found.
            let uses = match reading {
                Reading::Known(uses) | Reading::Partly(uses) => uses,
                Reading::Unknown => Vec::new(),
            };
            shared.borrow_mut().uses = uses.clone();
            update_corners(&shared);
            let new: Vec<Kind> = uses.iter().map(|u| u.kind).collect();
            let (added, removed) = {
                let mut a = anim.borrow_mut();
                let d = motion::diff(&a.kinds, &new);
                a.kinds = new;
                d
            };
            let can_run = {
                let s = shared.borrow();
                // from the webcam to the plate is no way at all: with the bar hidden nothing runs
                s.anchors.get(&s.run_screen).is_some_and(|a| a.animate) && s.bars.get(&s.run_screen) != Some(&0)
            };
            if can_run && (!added.is_empty() || !removed.is_empty()) {
                {
                    let mut a = anim.borrow_mut();
                    for (kind, j, n) in added.into_iter().chain(removed.iter().copied()) {
                        let out = removed.contains(&(kind, j, n));
                        a.runs.retain(|r| r.kind != kind);
                        a.runs.push(Run { kind, out, j, n, start_us: None });
                    }
                }
                start_ticking(&anim, &shared, &display);
            }
        }
        if eof {
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}

fn main() -> glib::ExitCode {
    let app = gtk4::Application::builder().application_id("org.nizho.privacydots").build();
    // No window is shown until something is captured, so keep the app alive.
    std::mem::forget(app.hold());
    app.connect_activate(build);
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_that_can_not_be_watched_are_told_as_such() {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || watch_devices(tx, || devices::Places { dev: "/nonexistent/nizho".into(), ..Default::default() }));
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Event::Unwatched(true))));
    }

    #[test]
    fn a_hanging_pipewire_is_a_failed_read() {
        let t = Instant::now();
        assert_eq!(printed(&["sleep", "30"], "0.2"), None);
        assert!(t.elapsed() < Duration::from_secs(5));
        assert_eq!(printed(&["echo", "x"], "5").as_deref(), Some(&b"x\n"[..]));
        assert_eq!(printed(&["false"], "5"), None);
    }
}
