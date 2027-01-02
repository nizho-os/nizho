//! nizho-priority: the app in front gets a larger share of the processor and the disk when apps compete.
//!
//! KWin tells this service which window is in front (`org.nizho.Priority.Focused(pid)`, sent by the
//! `nizho-focus` KWin script). The service finds the app's systemd unit and marks its cgroup the way GNOME
//! Shell does: the extended attribute `user.xdg.inactive-since` holds `-1` while the app is in front, and a
//! CLOCK_MONOTONIC timestamp in microseconds otherwise.
//!
//! Why the attribute and not `SetUnitProperties` (decided from evidence, 17 Dec 2026):
//! * uresourced 0.5.6 is in the image (user service `uresourced.service`, `/etc/uresourced.conf` `[AppBoost]`
//!   ActiveCPUWeight=300 ActiveIOWeight=300). Its source (r-app-monitor.c, r-app-policy.c) watches every cgroup
//!   under `app.slice` with inotify (IN_ATTRIB), reads `xattr::xdg.inactive-since` through GIO (that is the
//!   `user.` namespace), and treats exactly the value `-1` as "active"; it then calls `SetUnitProperties`
//!   itself. KWin writes nothing, so without this service that boost never happens on Nizho.
//! * An ordinary user may write that attribute on the cgroups of its own apps: checked on a live cgroup2
//!   (kernel 7.1, scope owned by the user): set, read back, remove all worked without privileges.
//! * Two services setting CPUWeight on the same unit would fight; letting uresourced own the weights keeps
//!   one writer and the weights stay in `/etc/uresourced.conf`.
//! * Removing the attribute would NOT put an app back: uresourced keeps the old value when the attribute is
//!   missing. So "back to normal" is a fresh timestamp, never a removal.
//!
//! Fallback if the VM shows uresourced does not react: call the user manager's
//! `SetUnitProperties(unit, true, [CPUWeight, IOWeight])` instead (not built, nothing to fall back from yet).
//!
//! Only the unit directly under `app.slice` whose name starts with `app-` and ends in `.scope` or `.service`
//! is touched; desktop pieces (Plasma, xdg portals, KWin, the Nizho shell) are never marked.
//!
//! The same service also runs the battery saver, see `battery.rs`, what follows the power source, see
//! `watch.rs`, and starts the screen saver, see `idle.rs`.

use std::ffi::CString;
mod backup;
mod battery;
mod call;
mod spare;
mod idle;
mod screen;
mod sleepfail;
mod wake;
mod watch;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use battery::{Applier, Backend, Saver};
use futures_util::stream::{self, select_all, Stream, StreamExt};
use nizho_shell_common::bus::answers;
use tokio::sync::mpsc;
use zbus::zvariant::Value;
use zbus::{interface, Connection};

const BUS_NAME: &str = "org.nizho.Priority";
const OBJ_PATH: &str = "/org/nizho/Priority";
const ATTR: &str = "user.xdg.inactive-since";
const CGROUP_ROOT: &str = "/sys/fs/cgroup";
const DEBOUNCE: Duration = Duration::from_millis(300);
const RESCAN: Duration = Duration::from_secs(30);
/// tuned may be in the middle of a change when our hold is dropped: that long until it is taken again.
const HOLD_AGAIN: Duration = Duration::from_secs(2);

/// Unit names (after `app-`, with `\x2d` unescaped) that are part of the desktop and are never marked.
const DENY_PREFIXES: &[&str] = &[
    "plasma", "org.kde.plasma", "xdg-", "kwin", "org.kde.kwin", "org.kde.kded", "org.kde.polkit",
    "polkit", "nizho-", "org.nizho.", "crystal-dock", "org.kde.crystal", "gmenudbusmenuproxy",
    "kdeconnect", "org.kde.kdeconnect", "at-spi", "pipewire", "wireplumber", "ibus", "fcitx",
];

/// What a pid is, as far as this service cares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The cgroup directory (below the cgroup root) of an app unit that may be marked.
    App(String),
    /// A desktop piece or something outside `app.slice`.
    Skip,
}

fn unescape(name: &str) -> String {
    name.replace("\\x2d", "-")
}

fn denied(unit: &str) -> bool {
    let bare = unescape(unit);
    let bare = bare.strip_prefix("app-").unwrap_or(&bare);
    DENY_PREFIXES.iter().any(|p| bare.starts_with(p))
}

/// True for the name of a unit that may be marked or limited: `app-*.scope` or `app-*.service`, not a
/// desktop piece.
pub fn eligible(unit: &str) -> bool {
    unit.starts_with("app-") && (unit.ends_with(".scope") || unit.ends_with(".service")) && !denied(unit)
}

/// Reads the cgroup v2 line of `/proc/<pid>/cgroup` (`0::/user.slice/.../app.slice/app-x.scope/main.scope`).
pub fn classify(proc_cgroup: &str) -> Target {
    let Some(path) = proc_cgroup.lines().find_map(|l| l.strip_prefix("0::")) else {
        return Target::Skip;
    };
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let Some(i) = parts.iter().position(|p| *p == "app.slice") else { return Target::Skip };
    // The unit must be the direct child of app.slice, inside the user's own manager.
    if !parts.iter().take(i).any(|p| p.starts_with("user@") && p.ends_with(".service")) {
        return Target::Skip;
    }
    let Some(unit) = parts.get(i + 1) else { return Target::Skip };
    if !eligible(unit) {
        return Target::Skip;
    }
    Target::App(parts[..=i + 1].join("/"))
}

pub fn target_for_pid(pid: i32) -> Target {
    if pid <= 0 {
        return Target::Skip;
    }
    match std::fs::read_to_string(format!("/proc/{pid}/cgroup")) {
        Ok(s) => classify(&s),
        Err(_) => Target::Skip, // the window's process is gone
    }
}

/// Writes the attribute on a cgroup directory. Abstracted so the logic can be tested without cgroupfs.
pub trait Marker {
    fn set(&mut self, cgroup_dir: &str, value: &str) -> std::io::Result<()>;
}

pub struct CgroupMarker;

fn cstr(path: &Path) -> std::io::Result<CString> {
    CString::new(path.as_os_str().as_encoded_bytes())
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))
}

fn set_attr(path: &Path, value: &str) -> std::io::Result<()> {
    let c = cstr(path)?;
    let a = CString::new(ATTR).expect("no NUL");
    // SAFETY: valid NUL-terminated strings and a value buffer of the stated length.
    let r = unsafe { libc::setxattr(c.as_ptr(), a.as_ptr(), value.as_ptr().cast(), value.len(), 0) };
    if r == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn get_attr(path: &Path) -> Option<String> {
    let c = cstr(path).ok()?;
    let a = CString::new(ATTR).expect("no NUL");
    let mut buf = [0u8; 64];
    // SAFETY: valid strings; buf is writable for its full length.
    let n = unsafe { libc::getxattr(c.as_ptr(), a.as_ptr(), buf.as_mut_ptr().cast(), buf.len()) };
    if n < 0 {
        return None;
    }
    Some(String::from_utf8_lossy(&buf[..n as usize]).trim().to_string())
}

impl Marker for CgroupMarker {
    fn set(&mut self, cgroup_dir: &str, value: &str) -> std::io::Result<()> {
        set_attr(&Path::new(CGROUP_ROOT).join(cgroup_dir.trim_start_matches('/')), value)
    }
}

/// A crash or restart can leave apps marked as in front. Gives every direct child of `app_slice` that is
/// still marked `-1` a fresh timestamp; returns how many it cleared.
pub fn clear_stale(app_slice: &Path, now: i64) -> usize {
    let Ok(entries) = std::fs::read_dir(app_slice) else { return 0 };
    let mut cleared = 0;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() && get_attr(&p).as_deref() == Some("-1") && set_attr(&p, &now.to_string()).is_ok() {
            tracing::info!("cleared stale front mark on {}", p.display());
            cleared += 1;
        }
    }
    cleared
}

fn own_app_slice() -> PathBuf {
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    PathBuf::from(format!("{CGROUP_ROOT}/user.slice/user-{uid}.slice/user@{uid}.service/app.slice"))
}

fn monotonic_micros() -> i64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: ts is a valid out pointer.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec * 1_000_000 + ts.tv_nsec / 1000
}

/// Which app is marked active right now, and how to put it back.
pub struct Focus<M: Marker> {
    marker: M,
    now: fn() -> i64,
    active: Option<String>,
}

impl<M: Marker> Focus<M> {
    pub fn new(marker: M, now: fn() -> i64) -> Self {
        Focus { marker, now, active: None }
    }

    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// A window of `target` came to the front. Desktop pieces change nothing.
    pub fn focus(&mut self, target: Target) {
        let Target::App(dir) = target else { return };
        if self.active.as_deref() == Some(dir.as_str()) {
            return;
        }
        self.deactivate();
        match self.marker.set(&dir, "-1") {
            Ok(()) => self.active = Some(dir),
            Err(e) => tracing::warn!("could not mark {dir}: {e}"),
        }
    }

    /// Puts the marked app back to inactive: a fresh timestamp, because uresourced ignores a removed attribute.
    pub fn deactivate(&mut self) {
        if let Some(dir) = self.active.take() {
            let ts = (self.now)().to_string();
            if let Err(e) = self.marker.set(&dir, &ts) {
                // ENOENT: the app already exited and its cgroup is gone.
                tracing::debug!("could not release {dir}: {e}");
            }
        }
    }
}

/// Waits for a first value, then for `window` of quiet; returns the last value. None when the channel closed.
pub async fn debounce<T>(rx: &mut mpsc::UnboundedReceiver<T>, window: Duration) -> Option<T> {
    let mut last = rx.recv().await?;
    loop {
        match tokio::time::timeout(window, rx.recv()).await {
            Ok(Some(v)) => last = v,
            Ok(None) | Err(_) => return Some(last),
        }
    }
}

/// Finds the process behind a D-Bus sender name. The service asks the bus itself
/// (`GetConnectionUnixProcessID`); tests hand in a fixed answer.
type PidLookup = Arc<dyn Fn(String) -> Pin<Box<dyn std::future::Future<Output = Option<u32>> + Send>> + Send + Sync>;

/// The window managers that may say which window is in front. A path is accepted only under /usr/bin.
const WINDOW_MANAGERS: [&str; 2] = ["kwin_wayland", "nizhowm"];

/// Is the process `pid` one of them? `proc_root` is /proc (a temporary tree in tests).
/// kwin_wayland carries a file capability, so its own user cannot read its exe link; then the short
/// name in comm decides, and a program can set that name for itself. This keeps other programs from
/// naming a front window by mistake or with one plain call. It is no wall against code that runs as
/// the same user.
fn is_window_manager(proc_root: &Path, pid: u32) -> bool {
    let base = proc_root.join(pid.to_string());
    if let Ok(exe) = std::fs::read_link(base.join("exe")) {
        let exe = exe.to_string_lossy();
        let exe = exe.strip_suffix(" (deleted)").unwrap_or(&exe);
        return WINDOW_MANAGERS.iter().any(|name| exe == format!("/usr/bin/{name}"));
    }
    std::fs::read_to_string(base.join("comm")).is_ok_and(|comm| WINDOW_MANAGERS.contains(&comm.trim()))
}

/// Who may name the front window. A sender that passed is remembered: the bus never gives a unique name
/// to a second program, and without a lookup in between, window changes stay in the order they came.
struct FrontSender {
    lookup: PidLookup,
    proc_root: PathBuf,
    known: Mutex<Option<String>>,
    /// The short names of the programs that were refused, so that each is logged once.
    refused: Mutex<Vec<String>>,
}

/// More refused names than this are not logged: anyone can call, under any name.
const REFUSED_LOGGED: usize = 8;

impl FrontSender {
    fn new(lookup: PidLookup, proc_root: impl Into<PathBuf>) -> Self {
        Self { lookup, proc_root: proc_root.into(), known: Default::default(), refused: Default::default() }
    }

    async fn accepts(&self, sender: &str) -> bool {
        if self.known.lock().unwrap().as_deref() == Some(sender) {
            return true;
        }
        let pid = (self.lookup)(sender.to_string()).await.filter(|pid| *pid > 0);
        let ok = pid.is_some_and(|pid| is_window_manager(&self.proc_root, pid));
        if ok {
            *self.known.lock().unwrap() = Some(sender.to_string());
            tracing::info!("the window manager (process {}) says which window is in front", pid.unwrap_or_default());
        } else if let Some(line) = self.refusal(pid) {
            tracing::warn!("{line}");
        }
        ok
    }

    /// The line for the log when a program is refused, once for each name. If the real window manager were
    /// refused, no app would be put in front, so that must be seen.
    fn refusal(&self, pid: Option<u32>) -> Option<String> {
        let comm = pid.and_then(|pid| std::fs::read_to_string(self.proc_root.join(pid.to_string()).join("comm")).ok());
        let name = comm.map_or_else(|| "unknown".to_string(), |c| c.trim().to_string());
        let mut refused = self.refused.lock().unwrap();
        if refused.len() >= REFUSED_LOGGED || refused.contains(&name) {
            return None;
        }
        let line = format!("refused {name:?} (process {}): only the window manager may say which window is in front. \
            If this is the window manager, the app in front gets no priority", pid.unwrap_or_default());
        refused.push(name);
        Some(line)
    }
}

struct Priority {
    front: FrontSender,
    screen_tx: mpsc::UnboundedSender<watch::Request>,
    pid_tx: mpsc::UnboundedSender<i32>,
    manual_tx: mpsc::UnboundedSender<SaverRequest>,
    manual: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    note: Arc<Mutex<&'static str>>,
    idle_tx: mpsc::UnboundedSender<IdleSetting>,
    idle_on: Arc<AtomicBool>,
    idle_minutes: Arc<AtomicU32>,
}

/// The battery saver switch was moved: the wanted state, and where to say what became of it.
type SaverRequest = (bool, tokio::sync::oneshot::Sender<Result<(), &'static str>>);

/// A change to the screen saver's two settings.
enum IdleSetting {
    Switch(bool),
    Minutes(u32),
}

fn not_saved(e: std::io::Error) -> zbus::fdo::Error {
    zbus::fdo::Error::Failed(format!("not saved: {e}"))
}

// Every setter takes `&self`. One with `&mut self` would lock the whole object while it waits, and the main
// loop needs the object to announce changes: the battery saver's setter waits for the main loop.
#[interface(name = "org.nizho.Priority")]
impl Priority {
    /// The process id of the window now in front. KWin sends a plain integer, so the argument is `i`.
    /// Only the window manager may call it: any other program on the session bus could name itself the
    /// front app and step out of the battery saver's limits.
    async fn focused(&self, pid: i32, #[zbus(header)] hdr: zbus::message::Header<'_>) -> zbus::fdo::Result<()> {
        let sender = hdr.sender().map(|s| s.to_string()).unwrap_or_default();
        if !self.front.accepts(&sender).await {
            return Err(zbus::fdo::Error::AccessDenied("only the window manager may say which window is in front".into()));
        }
        let _ = self.pid_tx.send(pid);
        Ok(())
    }

    /// The battery saver switch (the manual flag). It can only be turned on while the laptop runs on battery,
    /// and plugging in clears it. The saver can also be on by itself on low battery; `Active` tells whether
    /// it is on right now, and turning this off then keeps it off until the charger was connected. Setting it answers when the saver is really on or off, or with an error.
    #[zbus(property)]
    async fn battery_saver(&self) -> bool {
        self.manual.load(Ordering::Relaxed)
    }

    #[zbus(property)]
    async fn set_battery_saver(&self, on: bool) -> zbus::fdo::Result<()> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _ = self.manual_tx.send((on, tx));
        rx.await.map_err(|_| zbus::fdo::Error::Failed("not running".into()))?.map_err(|e| zbus::fdo::Error::Failed(e.into()))
    }

    /// What there is to say besides on and off: "", "other-profile" (off, because another power profile was
    /// chosen), "switched-off" (off by hand on low battery, until the charger was connected) or "no-profile" (the
    /// power saver profile could not be turned on).
    #[zbus(property)]
    async fn battery_saver_note(&self) -> String {
        self.note.lock().unwrap().to_string()
    }

    /// "60 Hz screen on battery": whether there is something to lower, the choice ("off", "calls",
    /// "always") and which line to say about now (`screen::now_word`).
    async fn screen_rate(&self) -> zbus::fdo::Result<(bool, String, String)> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _ = self.screen_tx.send(watch::Request::Get(tx));
        rx.await.map_err(|_| zbus::fdo::Error::Failed("not running".into()))
    }

    /// Takes the choice and acts on it at once.
    async fn set_screen_rate(&self, choice: &str) -> zbus::fdo::Result<()> {
        let choice = screen::Choice::from_word(choice).ok_or_else(|| zbus::fdo::Error::InvalidArgs("off, calls or always".into()))?;
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _ = self.screen_tx.send(watch::Request::Set(choice, tx));
        rx.await.map_err(|_| zbus::fdo::Error::Failed("not running".into()))?.map_err(zbus::fdo::Error::Failed)
    }

    #[zbus(property)]
    async fn active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    /// The screen saver switch.
    #[zbus(property)]
    async fn screen_saver(&self) -> bool {
        self.idle_on.load(Ordering::Relaxed)
    }

    #[zbus(property)]
    async fn set_screen_saver(&self, on: bool) -> zbus::fdo::Result<()> {
        idle::save(&idle::switch_path(), if on { "on" } else { "off" }).map_err(not_saved)?;
        self.idle_on.store(on, Ordering::Relaxed);
        let _ = self.idle_tx.send(IdleSetting::Switch(on));
        Ok(())
    }

    /// Minutes without use before it starts: 3, 5, 10, 15, 20, 25 or 30.
    #[zbus(property)]
    async fn screen_saver_minutes(&self) -> u32 {
        self.idle_minutes.load(Ordering::Relaxed)
    }

    #[zbus(property)]
    async fn set_screen_saver_minutes(&self, minutes: u32) -> zbus::fdo::Result<()> {
        if !idle::MINUTES.contains(&minutes) {
            return Err(zbus::fdo::Error::InvalidArgs("3, 5, 10, 15, 20, 25 or 30".into()));
        }
        idle::save(&idle::minutes_path(), &minutes.to_string()).map_err(not_saved)?;
        self.idle_minutes.store(minutes, Ordering::Relaxed);
        let _ = self.idle_tx.send(IdleSetting::Minutes(minutes));
        Ok(())
    }

    /// What `screen_rate` answers may have changed.
    #[zbus(signal)]
    async fn screen_rate_changed(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;
}

fn bus_pid_lookup(conn: Connection) -> PidLookup {
    Arc::new(move |sender: String| {
        let conn = conn.clone();
        Box::pin(async move {
            let dbus = zbus::fdo::DBusProxy::new(&conn).await.ok()?;
            let name = zbus::names::BusName::try_from(sender).ok()?;
            dbus.get_connection_unix_process_id(name).await.ok()
        })
    })
}

const PROFILES: [(&str, &str); 2] = [
    ("org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles"),
    ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
];
const SYSTEMD: &str = "org.freedesktop.systemd1";

/// tuned takes about half a second for a change. When it hangs, nothing here waits for ever.
const PROFILE_WAIT: Duration = Duration::from_secs(15);
const OTHERS_WAIT: Duration = Duration::from_secs(5);

async fn within<T, E: ToString>(time: Duration, call: impl std::future::Future<Output = Result<T, E>>) -> Result<T, String> {
    match tokio::time::timeout(time, call).await {
        Ok(done) => done.map_err(|e| e.to_string()),
        Err(_) => Err(format!("no answer in {} s", time.as_secs())),
    }
}

/// The real systemd (user manager, session bus), power profiles (system bus) and notifications.
struct Real {
    session: Connection,
    system: Option<Connection>,
    /// The connection that holds the profile, and with which service. tuned-ppd ends a hold when its
    /// connection goes away, so even one that was taken after we stopped waiting for it does not stay.
    held: Mutex<Option<Held>>,
}

struct Held {
    connection: Connection,
    /// Its place in PROFILES.
    service: usize,
    /// The unique name of the service: another one knows nothing of the hold.
    owner: String,
}

impl Real {
    async fn profiles_get(&self, name: &str) -> Result<zbus::zvariant::OwnedValue, String> {
        let sys = self.system.as_ref().ok_or("no system bus")?;
        let mut last = String::new();
        for (dest, path) in PROFILES {
            match within(PROFILE_WAIT, sys.call_method(Some(dest), path, Some("org.freedesktop.DBus.Properties"), "Get", &(dest, name))).await {
                Ok(m) => return m.body().deserialize().map_err(|e| e.to_string()),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// The cookie, the place of the service in PROFILES and its unique name.
    async fn hold_on(&self, own: &Connection) -> Result<(u32, usize, String), String> {
        let mut last = String::from("no power profile service");
        for (i, (dest, path)) in PROFILES.iter().enumerate() {
            match within(PROFILE_WAIT, own.call_method(Some(*dest), *path, Some(*dest), "HoldProfile", &(battery::POWER_SAVER, "Battery saver", BUS_NAME))).await {
                Ok(m) => {
                    let cookie = m.body().deserialize::<u32>().map_err(|e| e.to_string())?;
                    // tuned-ppd answers with a hold even when tuned refused the profile.
                    let now = self.profile().await?;
                    if now != battery::POWER_SAVER {
                        return Err(format!("the profile stayed {now}"));
                    }
                    return Ok((cookie, i, m.header().sender().map(|s| s.to_string()).unwrap_or_default()));
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn held_by(&self, owner: &str) -> bool {
        self.held.lock().unwrap().as_ref().is_some_and(|h| h.owner == owner)
    }
}

impl Backend for Real {
    async fn set_quota(&self, unit: &str, quota: u64) -> Result<(), String> {
        let props = vec![("CPUQuotaPerSecUSec", Value::from(quota))];
        let args = (unit, true, props);
        within(OTHERS_WAIT, self.session.call_method(
            Some(SYSTEMD),
            "/org/freedesktop/systemd1",
            Some("org.freedesktop.systemd1.Manager"),
            "SetUnitProperties",
            &args,
        ))
        .await
        .map(|_| ())
    }

    async fn profile(&self) -> Result<String, String> {
        String::try_from(self.profiles_get("ActiveProfile").await?).map_err(|e| e.to_string())
    }

    async fn hold(&self) -> Result<u32, String> {
        let own = within(OTHERS_WAIT, Connection::system()).await?;
        let taken = self.hold_on(&own).await;
        match taken {
            Ok((cookie, service, owner)) => {
                let before = self.held.lock().unwrap().replace(Held { connection: own, service, owner });
                if let Some(old) = before {
                    let _ = old.connection.close().await;
                }
                Ok(cookie)
            }
            Err(e) => {
                let _ = own.close().await;
                Err(e)
            }
        }
    }

    async fn release(&self, cookie: u32) -> Result<(), String> {
        let held = self.held.lock().unwrap().take().ok_or("nothing held")?;
        let (dest, path) = PROFILES[held.service];
        let done = within(PROFILE_WAIT, held.connection.call_method(Some(dest), path, Some(dest), "ReleaseProfile", &(cookie,))).await;
        let _ = held.connection.close().await;
        done.map(|_| ())
    }

    async fn give_back(&self, profile: &str) -> Result<bool, String> {
        if self.profile().await? != battery::POWER_SAVER {
            return Ok(true);
        }
        let holds = self.profiles_get("ActiveProfileHolds").await?;
        if !zbus::zvariant::Array::try_from(holds).map_err(|e| e.to_string())?.is_empty() {
            return Ok(false);
        }
        let sys = self.system.as_ref().ok_or("no system bus")?;
        let (dest, path) = PROFILES[0];
        let args = (dest, "ActiveProfile", Value::from(profile));
        within(PROFILE_WAIT, sys.call_method(Some(dest), path, Some("org.freedesktop.DBus.Properties"), "Set", &args)).await?;
        tracing::info!("power profile back to {profile}");
        Ok(true)
    }

    async fn notify(&self, summary: &str, body: &str) -> Result<(), String> {
        let hints: HashMap<&str, Value> = HashMap::new();
        let args = ("Nizho", 0u32, "", summary, body, Vec::<&str>::new(), hints, -1i32);
        within(OTHERS_WAIT, self.session.call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &args,
        ))
        .await
        .map(|_| ())
    }
}

/// The app units now in `app.slice`.
fn list_units(app_slice: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(app_slice) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| eligible(n))
        .collect()
}

async fn read_power(sys: &Connection) -> Option<(bool, f64)> {
    let up = zbus::Proxy::new(sys, "org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower")
        .await
        .ok()?;
    let dev = zbus::Proxy::new(
        sys,
        "org.freedesktop.UPower",
        "/org/freedesktop/UPower/devices/DisplayDevice",
        "org.freedesktop.UPower.Device",
    )
    .await
    .ok()?;
    let on_battery: bool = up.get_property("OnBattery").await.ok()?;
    let percent: f64 = dev.get_property("Percentage").await.unwrap_or(100.0);
    Some((on_battery, percent))
}

type Ticks<'a> = Pin<Box<dyn Stream<Item = ()> + 'a>>;

/// Everything the main loop works on.
struct Daemon {
    backend: Real,
    saver: Saver,
    applier: Applier,
    app_slice: PathBuf,
    manual_path: PathBuf,
    capped_path: PathBuf,
    iface: zbus::object_server::InterfaceRef<Priority>,
    dbus: zbus::fdo::DBusProxy<'static>,
    manual: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    note: Arc<Mutex<&'static str>>,
    last_manual: bool,
    last_active: bool,
    last_note: &'static str,
    last_refused: Option<f64>,
    /// When to look whether the lost hold has to be taken again.
    look_at: Option<tokio::time::Instant>,
    recorded: std::collections::BTreeSet<String>,
    idle: idle::Idle,
    /// Who records and whether a call is on, as `watch.rs` last heard it.
    heard: watch::Heard,
    keeper: spare::Keeper,
    /// The time KWin is asked for, or nothing while the screen saver may not start.
    idle_wanted: tokio::sync::watch::Sender<Option<Duration>>,
}

impl Daemon {
    fn record_capped(&mut self) {
        if &self.recorded != self.saver.capped() {
            self.recorded = self.saver.capped().clone();
            if let Err(e) = battery::save_capped(&self.capped_path, &self.recorded) {
                tracing::warn!("could not record the limited apps: {e}");
            }
        }
    }

    /// Ends a saver that may no longer run, and asks KWin for the right notices.
    async fn update_idle(&mut self) {
        if let Some(action) = self.idle.settle() {
            idle::carry_out(&self.backend.session, action).await;
        }
        let test = std::env::var("NIZHO_SAVER_IDLE_SECS").ok();
        let time = self.idle.watching().then(|| idle::wait_for(self.idle.minutes, test.as_deref()));
        self.idle_wanted.send_if_modified(|old| std::mem::replace(old, time) != time);
    }

    async fn refresh(&mut self) {
        let meeting = match "org.nizho.Meeting1".try_into() {
            Ok(name) => self.dbus.name_has_owner(name).await.unwrap_or(false),
            Err(_) => false,
        };
        self.saver.set_meeting(meeting);
        self.idle.meeting = meeting;
        self.update_idle().await;
        let units = list_units(&self.app_slice);
        // An app in a call, or one that records, is not limited.
        let now = if self.heard.captures.is_empty() {
            spare::Spare::None
        } else {
            let running: Vec<spare::Unit> = units
                .iter()
                .map(|u| spare::Unit { name: u.clone(), programs: spare::programs(&self.app_slice.join(u), Path::new("/proc")) })
                .collect();
            spare::spared(&self.heard.captures, &running)
        };
        self.saver.set_spared(self.keeper.update(now, self.heard.call));
        self.saver.set_units(units);
        loop {
            let actions = self.saver.step();
            // Only what follows a hold depends on how it went. A limit that failed waits for the next look.
            let again = actions.contains(&battery::Action::Hold);
            self.record_capped();
            self.applier.apply(&self.backend, &mut self.saver, actions).await;
            if !again {
                break;
            }
        }
        self.record_capped();
        self.sync_flags().await;
    }

    /// Reads the power source. Not known: what was known before stays.
    async fn read_power(&mut self) {
        let Some(sys) = self.backend.system.clone() else { return };
        let power = tokio::time::timeout(OTHERS_WAIT, read_power(&sys)).await.ok().flatten();
        // Not known counts as battery.
        self.idle.charger = matches!(power, Some((false, _)));
        if let Some((b, p)) = power {
            self.saver.set_power(b, p);
        }
    }

    /// The switch was moved. Says what became of it; every refusal is in the log.
    async fn switch(&mut self, on: bool) -> Result<(), &'static str> {
        // Asked now, so that a change of the power source that was not heard cannot refuse anybody.
        self.read_power().await;
        if !self.saver.set_manual(on) {
            tracing::warn!("battery saver not turned on: the computer is not on battery");
            return Err("only on battery");
        }
        self.refresh().await;
        if on && !self.saver.is_on() {
            tracing::warn!("battery saver not turned on: {}", self.saver.note().word());
            return Err("the power saver profile could not be turned on");
        }
        Ok(())
    }

    /// Our hold may be gone, or another profile may be in force.
    async fn look(&mut self) {
        self.look_at = None;
        if !self.saver.is_on() && self.applier.owes() {
            // Another person or program had the profile when the saver turned off.
            self.applier.let_go(&self.backend, false).await;
        }
        if !self.saver.is_on() || !self.saver.holding() {
            return;
        }
        match self.applier.look(&self.backend).await {
            battery::Hold::Kept => {}
            battery::Hold::OtherProfile => {
                tracing::info!("another power profile was chosen: the battery saver is off");
                self.applier.let_go(&self.backend, true).await;
                self.saver.profile_changed();
                self.refresh().await;
            }
            battery::Hold::Gone => {
                self.applier.owe();
                self.look_at = Some(tokio::time::Instant::now() + HOLD_AGAIN);
            }
        }
    }

    /// Still no other profile in force: the hold is taken again.
    async fn look_again(&mut self) {
        self.look().await;
        if self.look_at.take().is_some() {
            tracing::info!("the hold on the power saver profile was lost: asking for it again");
            self.saver.hold_lost();
            self.refresh().await;
        }
    }

    /// Keeps the properties and the manual file in line with the saver, and announces changes.
    async fn sync_flags(&mut self) {
        let (on, manual, note) = (self.saver.is_on(), self.saver.manual(), self.saver.note().word());
        self.active.store(on, Ordering::Relaxed);
        self.manual.store(manual, Ordering::Relaxed);
        *self.note.lock().unwrap() = note;
        let _ = battery::save_manual(&self.manual_path, manual);
        let refused = self.saver.refused();
        if std::mem::replace(&mut self.last_refused, refused) != refused {
            if let Err(e) = battery::save_refused(&battery::refused_path(), refused) {
                tracing::warn!("could not note that the battery saver was switched off: {e}");
            }
        }
        let iface = self.iface.get().await;
        if std::mem::replace(&mut self.last_note, note) != note {
            let _ = iface.battery_saver_note_changed(self.iface.signal_emitter()).await;
        }
        if std::mem::replace(&mut self.last_active, on) != on {
            tracing::info!("battery saver {}", match (on, manual) {
                (true, true) => "on: switched on",
                (true, false) => "on: low battery",
                _ if !self.saver.manual_allowed() => "off: plugged in",
                _ => "off",
            });
            let _ = iface.active_changed(self.iface.signal_emitter()).await;
        }
        if std::mem::replace(&mut self.last_manual, manual) != manual {
            let _ = iface.battery_saver_changed(self.iface.signal_emitter()).await;
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let (pid_tx, mut pid_rx) = mpsc::unbounded_channel();
    let (manual_tx, mut manual_rx) = mpsc::unbounded_channel();
    let manual_path = battery::manual_path();
    let manual = Arc::new(AtomicBool::new(battery::load_manual(&manual_path)));
    let active = Arc::new(AtomicBool::new(false));
    let note = Arc::new(Mutex::new(""));
    let (idle_set_tx, mut idle_set_rx) = mpsc::unbounded_channel();
    let idle_on = Arc::new(AtomicBool::new(idle::load_switch(&idle::switch_path())));
    let idle_minutes = Arc::new(AtomicU32::new(idle::load_minutes(&idle::minutes_path())));

    let (screen_tx, screen_rx) = mpsc::unbounded_channel();
    let screen_end = screen_tx.clone();
    let conn: Connection = Connection::session().await?;
    conn.object_server()
        .at(
            OBJ_PATH,
            Priority {
                front: FrontSender::new(bus_pid_lookup(conn.clone()), "/proc"),
                screen_tx,
                pid_tx,
                manual_tx,
                manual: manual.clone(),
                active: active.clone(),
                note: note.clone(),
                idle_tx: idle_set_tx,
                idle_on: idle_on.clone(),
                idle_minutes: idle_minutes.clone(),
            },
        )
        .await?;
    answers(&conn).await?;
    conn.request_name(BUS_NAME).await?;
    tracing::info!("ready");

    // The 300 ms wait lives in its own task: a select! arm that is dropped half way would lose the pid.
    let (front_tx, mut front_rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(pid) = debounce(&mut pid_rx, DEBOUNCE).await {
            if front_tx.send(pid).is_err() {
                break;
            }
        }
    });

    let system = Connection::system().await.map_err(|e| tracing::warn!("no system bus: {e}")).ok();
    let backend = Real { session: conn.clone(), system: system.clone(), held: Mutex::new(None) };
    let (heard_tx, mut heard_rx) = mpsc::unbounded_channel();
    tokio::spawn(watch::run(conn.clone(), system.clone(), screen_rx, heard_tx));
    tokio::spawn(backup::run(conn.clone(), system.clone(), backup::WAIT));
    if let Some(sys) = &system {
        tokio::spawn(wake::run(sys.clone()));
        tokio::spawn(sleepfail::run(conn.clone(), sys.clone()));
    }

    // Watch the battery. Without UPower (a desktop) only the manual switch can turn the saver on.
    let mut ticks: Vec<Ticks> = Vec::new();
    // Our hold was dropped, another profile is in force, or the power profile service started anew.
    let mut profiles: Pin<Box<dyn Stream<Item = zbus::Message>>> = Box::pin(stream::pending());
    let up_proxy;
    let dev_proxy;
    if let Some(sys) = &system {
        up_proxy = zbus::Proxy::new(sys, "org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower").await?;
        dev_proxy = zbus::Proxy::new(
            sys,
            "org.freedesktop.UPower",
            "/org/freedesktop/UPower/devices/DisplayDevice",
            "org.freedesktop.UPower.Device",
        )
        .await?;
        ticks.push(Box::pin(up_proxy.receive_property_changed::<bool>("OnBattery").await.map(|_| ())));
        ticks.push(Box::pin(dev_proxy.receive_property_changed::<f64>("Percentage").await.map(|_| ())));
        let mut all = Vec::new();
        for (name, path) in PROFILES {
            let of = || zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal);
            let rules = [
                of().interface(name)?.member("ProfileReleased")?.build(),
                of().path(path)?.interface("org.freedesktop.DBus.Properties")?.member("PropertiesChanged")?.build(),
                of().sender("org.freedesktop.DBus")?.member("NameOwnerChanged")?.arg(0, name)?.build(),
            ];
            for rule in rules {
                all.push(zbus::MessageStream::for_match_rule(rule, sys, None).await?.filter_map(|m| std::future::ready(m.ok())));
            }
        }
        profiles = Box::pin(select_all(all));
    }
    let mut power: Ticks = if ticks.is_empty() { Box::pin(stream::pending()) } else { Box::pin(select_all(ticks)) };

    let dbus = zbus::fdo::DBusProxy::new(&conn).await?;
    let mut meeting_changes = dbus.receive_name_owner_changed_with_args(&[(0, "org.nizho.Meeting1")]).await?;

    let app_slice = own_app_slice();
    let capped_path = battery::capped_path();
    // A crash can leave limits behind: lift exactly the ones recorded, nothing else.
    battery::sweep(&backend, &capped_path).await;
    clear_stale(&app_slice, monotonic_micros());

    let refused = battery::load_refused(&battery::refused_path());
    let saver = Saver::new(manual.load(Ordering::Relaxed), refused);
    let idle = idle::Idle::new(idle_on.load(Ordering::Relaxed), idle_minutes.load(Ordering::Relaxed));
    let (idle_wanted, wanted) = tokio::sync::watch::channel(None);
    let (idle_tx, mut idle_rx) = mpsc::unbounded_channel();
    tokio::spawn(idle::watch_kwin(wanted, idle_tx));
    let iface = conn.object_server().interface::<_, Priority>(OBJ_PATH).await?;
    let mut d = Daemon {
        backend,
        saver,
        applier: Applier::new(battery::before_path()),
        app_slice,
        manual_path,
        capped_path,
        iface,
        dbus,
        manual,
        active,
        note,
        last_manual: false,
        last_active: false,
        last_note: "",
        last_refused: refused,
        look_at: None,
        recorded: Default::default(),
        idle,
        heard: watch::Heard::default(),
        keeper: spare::Keeper::default(),
        idle_wanted,
    };
    d.read_power().await;
    d.refresh().await;
    if !d.saver.is_on() {
        // A run that was cut short (an empty battery) may still owe the profile from before the saver.
        d.applier.let_go(&d.backend, false).await;
    }

    let mut focus = Focus::new(CgroupMarker, monotonic_micros);
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut int = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    loop {
        // While the saver is on, look again now and then: apps that start later are limited at the next look.
        let scan_on = d.saver.is_on();
        let rescan = async {
            if scan_on {
                tokio::time::sleep(RESCAN).await
            } else {
                std::future::pending::<()>().await
            }
        };
        let look_at = d.look_at;
        let look_again = async {
            match look_at {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = term.recv() => break,
            _ = int.recv() => break,
            pid = front_rx.recv() => {
                let Some(pid) = pid else { break };
                let target = target_for_pid(pid);
                focus.focus(target.clone());
                if let Target::App(dir) = target {
                    d.saver.set_front(dir.rsplit('/').next().map(str::to_string));
                    d.refresh().await;
                }
            }
            request = manual_rx.recv() => {
                let Some((on, reply)) = request else { break };
                let done = d.switch(on).await;
                let _ = reply.send(done);
            }
            _ = power.next() => {
                d.read_power().await;
                d.refresh().await;
            }
            _ = meeting_changes.next() => d.refresh().await,
            Some(heard) = heard_rx.recv() => {
                d.heard = heard;
                d.refresh().await;
            }
            Some(msg) = profiles.next() => match msg.header().member().map(|m| m.as_str()) {
                Some("ProfileReleased") => {
                    if msg.body().deserialize::<u32>().is_ok_and(|cookie| d.applier.released(cookie)) {
                        d.look().await;
                    }
                }
                // Started anew (or gone, then there is nothing to ask).
                Some("NameOwnerChanged") => {
                    let anew = msg.body().deserialize::<(String, String, String)>().is_ok_and(|(_, _, new)| !new.is_empty() && !d.backend.held_by(&new));
                    if anew && d.saver.is_on() {
                        d.applier.forget();
                        d.saver.hold_lost();
                        d.refresh().await;
                    }
                }
                _ => d.look().await,
            },
            _ = look_again => d.look_again().await,
            Some(event) = idle_rx.recv() => {
                if let Some(action) = d.idle.event(event) {
                    idle::carry_out(&d.backend.session, action).await;
                }
            }
            Some(change) = idle_set_rx.recv() => {
                let iface = d.iface.get().await;
                match change {
                    IdleSetting::Switch(on) => {
                        d.idle.switch = on;
                        let _ = iface.screen_saver_changed(d.iface.signal_emitter()).await;
                    }
                    IdleSetting::Minutes(minutes) => {
                        d.idle.minutes = minutes;
                        let _ = iface.screen_saver_minutes_changed(d.iface.signal_emitter()).await;
                    }
                }
                drop(iface);
                d.update_idle().await;
            }
            _ = rescan => {
                d.saver.retry_hold();
                d.refresh().await;
            }
        }
    }
    tracing::info!("stopping");
    // A screen lowered for a call goes back before the session ends (at the next sign-in it would too).
    let (done, given) = tokio::sync::oneshot::channel();
    if screen_end.send(watch::Request::Stop(done)).is_ok() {
        let _ = tokio::time::timeout(Duration::from_secs(5), given).await;
    }
    let actions = d.saver.shutdown();
    d.applier.apply(&d.backend, &mut d.saver, actions).await;
    d.record_capped();
    // The manual flag file stays: it has to survive a restart of the service.
    d.active.store(false, Ordering::Relaxed);
    focus.deactivate();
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
    if let Err(e) = run().await {
        tracing::error!("{e}");
        std::process::exit(1);
    }
}


#[cfg(test)]
mod tests;
