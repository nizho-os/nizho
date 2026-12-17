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

use std::ffi::CString;
use std::path::Path;
use std::time::Duration;

use tokio::sync::mpsc;
use zbus::{interface, Connection};

const BUS_NAME: &str = "org.nizho.Priority";
const OBJ_PATH: &str = "/org/nizho/Priority";
const ATTR: &str = "user.xdg.inactive-since";
const CGROUP_ROOT: &str = "/sys/fs/cgroup";
const DEBOUNCE: Duration = Duration::from_millis(300);

/// Unit names (after `app-`, with `\x2d` unescaped) that are part of the desktop and are never marked.
const DENY_PREFIXES: &[&str] = &[
    "plasma", "org.kde.plasma", "xdg-", "kwin", "org.kde.kwin", "org.kde.kded", "org.kde.polkit",
    "polkit", "nizho-", "org.nizho.", "crystal-dock", "org.kde.crystal", "gmenudbusmenuproxy",
    "kdeconnect", "org.kde.kdeconnect", "at-spi", "pipewire", "wireplumber", "ibus", "fcitx",
];

/// What a pid is, as far as this service cares.
#[derive(Debug, PartialEq, Eq)]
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
    let is_unit = unit.starts_with("app-") && (unit.ends_with(".scope") || unit.ends_with(".service"));
    if !is_unit || denied(unit) {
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

impl Marker for CgroupMarker {
    fn set(&mut self, cgroup_dir: &str, value: &str) -> std::io::Result<()> {
        let path = Path::new(CGROUP_ROOT).join(cgroup_dir.trim_start_matches('/'));
        let c = CString::new(path.as_os_str().as_encoded_bytes())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        let a = CString::new(ATTR).expect("no NUL");
        // SAFETY: valid NUL-terminated strings and a value buffer of the stated length.
        let r = unsafe { libc::setxattr(c.as_ptr(), a.as_ptr(), value.as_ptr().cast(), value.len(), 0) };
        if r == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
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

struct Priority {
    tx: mpsc::UnboundedSender<i32>,
}

#[interface(name = "org.nizho.Priority")]
impl Priority {
    /// The process id of the window now in front. KWin sends a plain integer, so the argument is `i`.
    async fn focused(&self, pid: i32) {
        let _ = self.tx.send(pid);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let conn: Connection = Connection::session().await?;
    conn.object_server().at(OBJ_PATH, Priority { tx }).await?;
    conn.request_name(BUS_NAME).await?;
    tracing::info!("ready");

    let mut focus = Focus::new(CgroupMarker, monotonic_micros);
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut int = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    loop {
        tokio::select! {
            _ = term.recv() => break,
            _ = int.recv() => break,
            pid = debounce(&mut rx, DEBOUNCE) => match pid {
                Some(pid) => focus.focus(target_for_pid(pid)),
                None => break,
            },
        }
    }
    tracing::info!("stopping");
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
