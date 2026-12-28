//! When to show the screen saver: after the chosen time without use, only on the charger, never in
//! meeting mode. This service only starts and stops `nizho-screen-saver.service`; that program makes
//! its own checks (lock, video, microphone ...) and draws. Nothing here writes a KDE setting: the
//! lock, screen-off and sleep times change only by the person's own click in Nizho Settings.
//!
//! KWin is asked for two notices with the same time (ext-idle-notify-v1):
//! * idle, which waits while an app keeps the screen on: this one starts the saver;
//! * idle from input alone: when that one ends, someone is back and the saver is stopped. The first
//!   kind sends nothing then if an app is keeping the screen on.
//!
//! Both exist only while the switch is on, the charger is in and meeting mode is off, so on battery
//! nothing here runs at all.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::io::unix::AsyncFd;
use tokio::sync::{mpsc, watch};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::{self as note, ExtIdleNotificationV1};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

pub const UNIT: &str = "nizho-screen-saver.service";
pub const MINUTES: [u32; 7] = [3, 5, 10, 15, 20, 25, 30];
pub const DEFAULT_MINUTES: u32 = 3;
const DEFAULT_ON: bool = true;

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("nizho")
}

pub fn switch_path() -> PathBuf {
    config_dir().join("screen-saver")
}

pub fn minutes_path() -> PathBuf {
    config_dir().join("screen-saver-minutes")
}

pub fn load_switch(path: &Path) -> bool {
    match std::fs::read_to_string(path).as_deref().map(str::trim) {
        Ok("on") => true,
        Ok("off") => false,
        _ => DEFAULT_ON,
    }
}

/// Anything but one of the seven choices counts as the default.
pub fn load_minutes(path: &Path) -> u32 {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .filter(|m| MINUTES.contains(m))
        .unwrap_or(DEFAULT_MINUTES)
}

pub fn save(path: &Path, value: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, format!("{value}\n"))
}

/// The time without use. `test_seconds` is NIZHO_SAVER_IDLE_SECS, for tests only (at least 5).
pub fn wait_for(minutes: u32, test_seconds: Option<&str>) -> Duration {
    match test_seconds.and_then(|s| s.parse::<u64>().ok()) {
        Some(s) => Duration::from_secs(s.max(5)),
        None => Duration::from_secs(u64::from(minutes) * 60),
    }
}

/// What KWin says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The time passed and nothing keeps the screen on.
    Idle,
    /// A key, pointer or touch after the time had passed.
    Input,
}

/// What to do with the saver's unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
}

/// The decisions, with nothing that talks to the system.
#[derive(Debug, Clone)]
pub struct Idle {
    pub switch: bool,
    pub minutes: u32,
    /// False when it is not known.
    pub charger: bool,
    pub meeting: bool,
    /// One attempt for each idle period.
    tried: bool,
}

impl Idle {
    pub fn new(switch: bool, minutes: u32) -> Self {
        Idle { switch, minutes, charger: false, meeting: false, tried: false }
    }

    /// Whether KWin should be asked at all.
    pub fn watching(&self) -> bool {
        self.switch && self.charger && !self.meeting
    }

    pub fn event(&mut self, event: Event) -> Option<Action> {
        match event {
            Event::Idle if self.watching() && !self.tried => {
                self.tried = true;
                Some(Action::Start)
            }
            Event::Idle => None,
            Event::Input => std::mem::take(&mut self.tried).then_some(Action::Stop),
        }
    }

    /// After any condition changed: a saver that was started ends when watching ends.
    pub fn settle(&mut self) -> Option<Action> {
        (!self.watching() && std::mem::take(&mut self.tried)).then_some(Action::Stop)
    }
}

struct Seen {
    events: mpsc::UnboundedSender<Event>,
}

/// The two kinds of notice, told apart by what is attached to each.
#[derive(Clone, Copy)]
enum Kind {
    Idle,
    InputOnly,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Seen {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_seat::WlSeat, ()> for Seen {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ExtIdleNotifierV1, ()> for Seen {
    fn event(_: &mut Self, _: &ExtIdleNotifierV1, _: <ExtIdleNotifierV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ExtIdleNotificationV1, Kind> for Seen {
    fn event(state: &mut Self, _: &ExtIdleNotificationV1, event: note::Event, kind: &Kind, _: &Connection, _: &QueueHandle<Self>) {
        let event = match (kind, event) {
            (Kind::Idle, note::Event::Idled) => Event::Idle,
            (Kind::InputOnly, note::Event::Resumed) => Event::Input,
            _ => return,
        };
        let _ = state.events.send(event);
    }
}

/// One connection to KWin: holds the notices for as long as `wanted` says, until something fails.
async fn connection(wanted: &mut watch::Receiver<Option<Duration>>, events: &mpsc::UnboundedSender<Event>) -> Result<(), String> {
    let text = |e: &dyn std::fmt::Display| e.to_string();
    let connection = Connection::connect_to_env().map_err(|e| text(&e))?;
    let (globals, mut queue) = registry_queue_init::<Seen>(&connection).map_err(|e| text(&e))?;
    let handle = queue.handle();
    // Version 2 has the input-only notice.
    let notifier: ExtIdleNotifierV1 = globals.bind(&handle, 2..=2, ()).map_err(|e| text(&e))?;
    let seat: wl_seat::WlSeat = globals.bind(&handle, 1..=1, ()).map_err(|e| text(&e))?;
    let mut seen = Seen { events: events.clone() };
    let readable = AsyncFd::new(connection.backend().poll_fd().try_clone_to_owned().map_err(|e| text(&e))?).map_err(|e| text(&e))?;
    let mut notices: Vec<ExtIdleNotificationV1> = Vec::new();
    wanted.mark_changed();
    loop {
        if wanted.has_changed().map_err(|e| text(&e))? {
            notices.drain(..).for_each(|n| n.destroy());
            if let Some(time) = *wanted.borrow_and_update() {
                let ms = u32::try_from(time.as_millis()).unwrap_or(u32::MAX);
                notices.push(notifier.get_idle_notification(ms, &seat, &handle, Kind::Idle));
                notices.push(notifier.get_input_idle_notification(ms, &seat, &handle, Kind::InputOnly));
            }
        }
        queue.dispatch_pending(&mut seen).map_err(|e| text(&e))?;
        queue.flush().map_err(|e| text(&e))?;
        let Some(guard) = queue.prepare_read() else { continue };
        tokio::select! {
            changed = wanted.changed() => {
                changed.map_err(|e| text(&e))?;
                wanted.mark_changed();
            }
            ready = readable.readable() => {
                let mut ready = ready.map_err(|e| text(&e))?;
                match guard.read() {
                    Ok(_) => {}
                    Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(text(&e)),
                }
                ready.clear_ready();
            }
        }
    }
}

/// Keeps a connection to KWin, trying again after an error: 2 s at first, up to a minute.
pub async fn watch_kwin(mut wanted: watch::Receiver<Option<Duration>>, events: mpsc::UnboundedSender<Event>) {
    let mut pause = Duration::from_secs(2);
    loop {
        let started = std::time::Instant::now();
        let Err(e) = connection(&mut wanted, &events).await else { return };
        if wanted.has_changed().is_err() {
            return;
        }
        if started.elapsed() > Duration::from_secs(60) {
            pause = Duration::from_secs(2);
        }
        tracing::warn!("no idle notices from KWin ({e}); trying again in {} s", pause.as_secs());
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(60));
    }
}

/// Starts or stops the saver's unit in the user's systemd.
pub async fn carry_out(session: &zbus::Connection, action: Action) {
    let method = match action {
        Action::Start => "StartUnit",
        Action::Stop => "StopUnit",
    };
    let done = session
        .call_method(
            Some("org.freedesktop.systemd1"),
            "/org/freedesktop/systemd1",
            Some("org.freedesktop.systemd1.Manager"),
            method,
            &(UNIT, "replace"),
        )
        .await;
    if let Err(e) = done {
        tracing::warn!("{method} {UNIT}: {e}");
    }
}
