//! Battery saver: on low battery (or when switched on by hand) background apps get less processor time.
//!
//! The saver is on when the laptop runs on battery at 20% or less, or when the manual flag is set
//! (`org.nizho.Priority.BatterySaver`, kept in `~/.config/nizho/battery-saver`). While on it
//! * holds the `power-saver` profile with the power profile service (tuned-ppd) and lets go of it when it
//!   turns off; if somebody else releases that hold it is not taken again until the next time the saver
//!   turns on;
//! * limits every background app unit (same unit rules and deny list as the focus marking) to 50% of one
//!   processor through `SetUnitProperties(runtime=true)` on the user manager: `CPUQuotaPerSecUSec` 500000,
//!   and `u64::MAX` (infinity) to lift it. The app in front and terminals are never limited;
//! * says so once with a notification.
//!
//! `Saver` is pure: events in, `Action`s out. `Applier` runs the actions against a `Backend`, so the tests
//! use a recording fake instead of D-Bus.

use std::collections::BTreeSet;
use std::path::Path;

pub const THRESHOLD_PERCENT: f64 = 20.0;
pub const QUOTA_CAPPED: u64 = 500_000; // microseconds of processor per second = 50%
pub const QUOTA_NONE: u64 = u64::MAX;
pub const NOTIFY_SUMMARY: &str = "Battery saver is on";
pub const NOTIFY_BODY: &str = "Background apps get less processor time until you plug in.";

/// Apps that are never limited: a terminal may be running the user's own long job.
const TERMINALS: &[&str] = &[
    "org.kde.konsole", "org.kde.yakuake", "org.gnome.ptyxis", "org.gnome.terminal", "org.gnome.console",
    "kitty", "alacritty", "foot", "wezterm", "org.wezfurlong.wezterm", "com.mitchellh.ghostty",
    "terminator", "tilix", "xfce4-terminal", "lxterminal", "xterm", "st", "cool-retro-term",
];

/// True for the unit of a terminal emulator (`app-org.kde.konsole-3298.scope`).
pub fn is_terminal(unit: &str) -> bool {
    let name = unit.replace("\\x2d", "-");
    let bare = name.strip_prefix("app-").unwrap_or(&name).to_ascii_lowercase();
    TERMINALS.iter().any(|t| {
        bare.strip_prefix(t)
            .is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_ascii_alphanumeric()))
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Notify,
    Hold,
    Release,
    Cap(String),
    Uncap(String),
}

#[derive(Debug, Default)]
pub struct Saver {
    on_battery: bool,
    percent: f64,
    manual: bool,
    on: bool,
    holding: bool,
    front: Option<String>,
    units: Vec<String>,
    capped: BTreeSet<String>,
}

impl Saver {
    pub fn new(manual: bool) -> Self {
        Saver { manual, ..Default::default() }
    }

    pub fn set_power(&mut self, on_battery: bool, percent: f64) {
        self.on_battery = on_battery;
        self.percent = percent;
    }

    pub fn set_manual(&mut self, manual: bool) {
        self.manual = manual;
    }

    pub fn set_front(&mut self, unit: Option<String>) {
        self.front = unit;
    }

    /// The app units now running (already filtered to the ones that may be limited).
    pub fn set_units(&mut self, units: Vec<String>) {
        self.units = units;
    }

    /// Somebody else let go of our power-saver hold: do not take it again until the next turn-on.
    pub fn profile_released(&mut self) {
        self.holding = false;
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    fn wanted(&self) -> bool {
        self.manual || (self.on_battery && self.percent <= THRESHOLD_PERCENT)
    }

    /// Works out what has to change, after one or more events.
    pub fn step(&mut self) -> Vec<Action> {
        let mut out = Vec::new();
        let wanted = self.wanted();
        if wanted && !self.on {
            self.on = true;
            self.holding = true;
            out.push(Action::Notify);
            out.push(Action::Hold);
        } else if !wanted && self.on {
            self.on = false;
            if self.holding {
                self.holding = false;
                out.push(Action::Release);
            }
        }
        let desired: BTreeSet<&String> = if self.on {
            self.units.iter().filter(|u| !is_terminal(u) && self.front.as_ref() != Some(*u)).collect()
        } else {
            BTreeSet::new()
        };
        let lift: Vec<String> = self.capped.iter().filter(|u| !desired.contains(u)).cloned().collect();
        for u in lift {
            self.capped.remove(&u);
            out.push(Action::Uncap(u));
        }
        let add: Vec<String> = desired.into_iter().filter(|u| !self.capped.contains(*u)).cloned().collect();
        for u in add {
            self.capped.insert(u.clone());
            out.push(Action::Cap(u));
        }
        out
    }

    /// A cap that could not be set (the unit is gone): forget it, so nothing is left to lift.
    pub fn cap_failed(&mut self, unit: &str) {
        self.capped.remove(unit);
    }

    /// A hold that could not be taken.
    pub fn hold_failed(&mut self) {
        self.holding = false;
    }

    /// Everything that has to be undone when the service stops.
    pub fn shutdown(&mut self) -> Vec<Action> {
        self.manual = false;
        self.on_battery = false;
        self.units.clear();
        self.step()
    }
}

/// What the actions are carried out with: the user's systemd, the power profile service, notifications.
#[allow(async_fn_in_trait)]
pub trait Backend {
    async fn set_quota(&self, unit: &str, quota_usec_per_sec: u64) -> Result<(), String>;
    async fn hold(&self) -> Result<u32, String>;
    async fn release(&self, cookie: u32) -> Result<(), String>;
    async fn notify(&self, summary: &str, body: &str) -> Result<(), String>;
}

#[derive(Default)]
pub struct Applier {
    cookie: Option<u32>,
}

impl Applier {
    #[cfg(test)]
    pub fn cookie(&self) -> Option<u32> {
        self.cookie
    }

    /// The power profile service says `cookie` was released. Returns true when it was ours.
    pub fn released(&mut self, cookie: u32, saver: &mut Saver) -> bool {
        if self.cookie == Some(cookie) {
            self.cookie = None;
            saver.profile_released();
            true
        } else {
            false
        }
    }

    pub async fn apply<B: Backend>(&mut self, b: &B, saver: &mut Saver, actions: Vec<Action>) {
        for a in actions {
            match a {
                Action::Notify => {
                    if let Err(e) = b.notify(NOTIFY_SUMMARY, NOTIFY_BODY).await {
                        tracing::warn!("notification failed: {e}");
                    }
                }
                Action::Hold => match b.hold().await {
                    Ok(c) => self.cookie = Some(c),
                    Err(e) => {
                        tracing::warn!("could not hold power-saver: {e}");
                        saver.hold_failed();
                    }
                },
                Action::Release => {
                    if let Some(c) = self.cookie.take() {
                        if let Err(e) = b.release(c).await {
                            tracing::debug!("release {c}: {e}");
                        }
                    }
                }
                Action::Cap(u) => {
                    if let Err(e) = b.set_quota(&u, QUOTA_CAPPED).await {
                        tracing::debug!("cap {u}: {e}");
                        saver.cap_failed(&u);
                    }
                }
                Action::Uncap(u) => {
                    if let Err(e) = b.set_quota(&u, QUOTA_NONE).await {
                        tracing::debug!("uncap {u}: {e}");
                    }
                }
            }
        }
    }
}

pub fn load_manual(path: &Path) -> bool {
    std::fs::read_to_string(path).map(|s| s.trim() == "1").unwrap_or(false)
}

/// Keeps only the manual flag: on writes the file, off removes it.
pub fn save_manual(path: &Path, on: bool) -> std::io::Result<()> {
    if on {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, "1\n")
    } else {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

pub fn manual_path() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")))
        .unwrap_or_else(|| "/nonexistent".into());
    base.join("nizho/battery-saver")
}

#[cfg(test)]
mod tests;
