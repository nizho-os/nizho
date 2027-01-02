//! Battery saver: on low battery (or when switched on by hand) background apps get less processor time.
//!
//! The saver is on when the laptop runs on battery at 20% or less, or when the manual flag is set
//! (`org.nizho.Priority.BatterySaver`). The manual flag can only be set on battery, is cleared when the
//! charger is plugged in, and is kept in `$XDG_RUNTIME_DIR/nizho-priority/battery-saver`, so it survives a
//! restart of the service but not a reboot. Switched off by hand at 20% or less, it stays off until the charger was
//! connected: `~/.local/state/nizho/battery-saver-off` keeps that, with the battery's percentage, so that a charge while
//! the laptop was off counts too. While on it
//! * holds the `power-saver` profile with the power profile service (tuned-ppd) and lets go of it when it
//!   turns off;
//! * limits every background app unit (same unit rules and deny list as the focus marking) to 50% of one
//!   processor through `SetUnitProperties(runtime=true)` on the user manager: `CPUQuotaPerSecUSec` 500000,
//!   and `u64::MAX` (infinity) to lift it. The app in front and terminals are never limited, and neither
//!   is an app that is in a call or uses the microphone, the camera or the screen (`spare.rs`; when it
//!   cannot be said which app that is, none is limited meanwhile);
//! * says so once with a notification.
//!
//! The profile is asked for first. By hand, the saver turns on only when it was taken; on low battery the
//! apps are limited without it, and it is asked for again every 30 seconds.
//!
//! tuned-ppd drops our hold in two cases that look the same on the bus. The person chose another profile:
//! then the profile in force is not `power-saver`, and the saver is off until it is switched on by hand or
//! the charger was in between. Or the kernel reported tuned's own change of the ACPI platform profile late
//! (tuned-ppd 2.27 to 2.29, `check_platform_profile`): then the profile in force is still `power-saver`, but
//! tuned-ppd has saved it as the person's choice. The hold is taken again, and when the saver turns off the
//! profile from before is given back. That profile is kept in `~/.local/state/nizho/profile-before-saver`,
//! so it also comes back after the battery ran empty. No app is limited while meeting mode is on. A new app is limited at the next look at `app.slice` (every 30 seconds while the saver
//! is on), not the moment it starts.
//!
//! The units limited are written to `$XDG_RUNTIME_DIR/nizho-priority/capped`; after a crash only those units are
//! lifted at the next start, so a limit somebody else set on another unit is never touched.
//!
//! `Saver` is pure: events in, `Action`s out. `Applier` runs the actions against a `Backend`, so the tests
//! use a recording fake instead of D-Bus.

use std::collections::BTreeSet;
use std::path::Path;

pub const THRESHOLD_PERCENT: f64 = 20.0;
pub const QUOTA_CAPPED: u64 = 500_000; // microseconds of processor per second = 50%
pub const QUOTA_NONE: u64 = u64::MAX;
pub const POWER_SAVER: &str = "power-saver";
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

/// What Settings has to say besides On and Off.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    #[default]
    Nothing,
    /// Off, because another power profile was chosen.
    OtherProfile,
    /// The power saver profile could not be turned on.
    NoProfile,
    /// Off by hand on low battery, until the charger was connected.
    SwitchedOff,
}

impl Note {
    pub fn word(self) -> &'static str {
        match self {
            Note::Nothing => "",
            Note::OtherProfile => "other-profile",
            Note::NoProfile => "no-profile",
            Note::SwitchedOff => "switched-off",
        }
    }
}

#[derive(Debug, Default)]
pub struct Saver {
    on_battery: bool,
    percent: f64,
    manual: bool,
    /// Switched off by hand on low battery, and the lowest percentage since.
    refused: Option<f64>,
    on: bool,
    holding: bool,
    /// The profile has to be asked for (again).
    hold_due: bool,
    notify_due: bool,
    note: Note,
    front: Option<String>,
    units: Vec<String>,
    capped: BTreeSet<String>,
    power_known: bool,
    overridden: bool,
    meeting: bool,
    spared: crate::spare::Spare,
}

impl Saver {
    pub fn new(manual: bool, refused: Option<f64>) -> Self {
        let note = if refused.is_some() { Note::SwitchedOff } else { Note::Nothing };
        Saver { manual, refused, note, ..Default::default() }
    }

    /// Power source changed. On the charger the manual flag is cleared.
    pub fn set_power(&mut self, on_battery: bool, percent: f64) {
        self.power_known = true;
        self.on_battery = on_battery;
        self.percent = percent;
        // More charge than before: the charger was connected while nobody looked. A gauge may waver by a point or two.
        let charged = self.refused.is_some_and(|low| percent > low + 2.0);
        if !on_battery || charged {
            self.refused = None;
            self.note = Note::Nothing;
        }
        if !on_battery {
            self.manual = false;
        }
        self.refused = self.refused.map(|low| low.min(percent));
    }

    /// Whether the manual flag may be turned on: only on battery (or when there is no power information).
    pub fn manual_allowed(&self) -> bool {
        !self.power_known || self.on_battery
    }

    /// Returns false when the request is refused (turning it on while plugged in).
    pub fn set_manual(&mut self, manual: bool) -> bool {
        if manual && !self.manual_allowed() {
            return false;
        }
        if !manual && self.is_on() && self.low() {
            self.refused = Some(self.percent);
            self.note = Note::SwitchedOff;
        }
        self.manual = manual;
        if manual {
            self.refused = None;
            self.note = Note::Nothing;
            if self.overridden {
                // Another profile had ended it: this is a new turn-on.
                self.overridden = false;
                self.on = false;
            }
        }
        true
    }

    pub fn manual(&self) -> bool {
        self.manual
    }

    /// Off by hand until the charger was connected, and the lowest percentage since.
    pub fn refused(&self) -> Option<f64> {
        self.refused
    }

    /// Whether the profile is held, as far as is known.
    pub fn holding(&self) -> bool {
        self.holding
    }

    pub fn note(&self) -> Note {
        self.note
    }

    pub fn set_meeting(&mut self, on: bool) {
        self.meeting = on;
    }

    /// The apps that are in a call or record (see `spare.rs`): they are not limited.
    pub fn set_spared(&mut self, spared: crate::spare::Spare) {
        self.spared = spared;
    }

    pub fn capped(&self) -> &BTreeSet<String> {
        &self.capped
    }

    pub fn set_front(&mut self, unit: Option<String>) {
        self.front = unit;
    }

    /// The app units now running (already filtered to the ones that may be limited).
    pub fn set_units(&mut self, units: Vec<String>) {
        self.units = units;
    }

    /// Another profile was chosen while the saver was on: it is off, and takes nothing again until it is
    /// switched on by hand or the charger was in between.
    pub fn profile_changed(&mut self) {
        if self.on {
            self.holding = false;
            self.hold_due = false;
            self.overridden = true;
            self.manual = false;
            self.note = Note::OtherProfile;
        }
    }

    /// Our hold is gone, but nobody chose another profile: ask again.
    pub fn hold_lost(&mut self) {
        self.holding = false;
        self.hold_due = self.is_on();
    }

    /// Nothing to do while the hold is there.
    pub fn retry_hold(&mut self) {
        self.hold_due = self.is_on() && !self.holding;
    }

    /// On, and doing what it says.
    pub fn is_on(&self) -> bool {
        self.on && !self.overridden
    }

    fn wanted(&self) -> bool {
        self.manual || (self.low() && self.refused.is_none())
    }

    fn low(&self) -> bool {
        self.on_battery && self.percent <= THRESHOLD_PERCENT
    }

    /// What has to change after one or more events. A `Hold` comes alone: call it again when that was tried,
    /// because the rest depends on whether it was taken.
    pub fn step(&mut self) -> Vec<Action> {
        let mut out = Vec::new();
        let wanted = self.wanted();
        if wanted && !self.on {
            self.on = true;
            self.overridden = false;
            self.hold_due = true;
            self.notify_due = true;
        } else if !wanted && self.on {
            // Another profile chosen by the person stays, and there is nothing left to let go of.
            if !self.overridden {
                out.push(Action::Release);
            }
            self.on = false;
            self.overridden = false;
            self.holding = false;
            self.hold_due = false;
            self.notify_due = false;
        }
        if self.hold_due {
            self.hold_due = false;
            return vec![Action::Hold];
        }
        if std::mem::take(&mut self.notify_due) && self.is_on() {
            out.push(Action::Notify);
        }
        let desired: BTreeSet<&String> = if self.is_on() && !self.meeting {
            self.units
                .iter()
                .filter(|u| !is_terminal(u) && self.front.as_ref() != Some(*u) && !self.spared.has(u))
                .collect()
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

    pub fn hold_taken(&mut self) {
        self.holding = true;
        self.note = Note::Nothing;
    }

    /// The profile could not be turned on. By hand that means the saver is not on; on low battery the apps
    /// are limited without it.
    pub fn hold_failed(&mut self) {
        self.holding = false;
        self.manual = false;
        self.note = Note::NoProfile;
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
    /// The profile in force now.
    async fn profile(&self) -> Result<String, String>;
    async fn hold(&self) -> Result<u32, String>;
    async fn release(&self, cookie: u32) -> Result<(), String>;
    /// Makes `profile` the person's profile again when power-saver is still in force. False: another program
    /// or person holds one, so not yet.
    async fn give_back(&self, profile: &str) -> Result<bool, String>;
    async fn notify(&self, summary: &str, body: &str) -> Result<(), String>;
}

/// What became of our hold.
#[derive(Debug, PartialEq, Eq)]
pub enum Hold {
    /// Still there, or none of ours was meant.
    Kept,
    /// Another profile is in force.
    OtherProfile,
    /// Gone, with power-saver still in force: look again in a moment, tuned may be in the middle of a change.
    Gone,
}

#[derive(Default)]
pub struct Applier {
    cookie: Option<u32>,
    /// The profile from before the saver.
    before: Option<String>,
    /// tuned-ppd took power-saver for the person's choice: `before` has to be given back, now or later.
    owed: bool,
    before_path: Option<std::path::PathBuf>,
    /// The hold failed last time: the next failure is not news.
    failed: bool,
}

impl Applier {
    /// A profile still owed from a run that ended without giving it back is in `path`.
    pub fn new(path: std::path::PathBuf) -> Self {
        let before = std::fs::read_to_string(&path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        Applier { owed: before.is_some(), before, before_path: Some(path), ..Default::default() }
    }

    #[cfg(test)]
    pub fn cookie(&self) -> Option<u32> {
        self.cookie
    }

    /// The power profile service says that `cookie` was released. True when it was ours.
    pub fn released(&mut self, cookie: u32) -> bool {
        if self.cookie != Some(cookie) {
            return false;
        }
        self.cookie = None;
        true
    }

    /// The power profile service started anew: it knows nothing of our hold.
    pub fn forget(&mut self) {
        self.cookie = None;
    }

    /// What is in force decides, not the signal: the same signal comes when the person chose another
    /// profile and when the kernel reported tuned's own change late.
    pub async fn look<B: Backend>(&mut self, b: &B) -> Hold {
        match b.profile().await {
            Ok(p) if p != POWER_SAVER => Hold::OtherProfile,
            _ if self.cookie.is_some() => Hold::Kept,
            _ => Hold::Gone,
        }
    }

    /// The hold is gone and nobody chose another profile: from now on the earlier one is owed.
    pub fn owe(&mut self) {
        if let (Some(before), false) = (&self.before, self.owed) {
            self.owed = true;
            if let Some(path) = &self.before_path {
                let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, format!("{before}\n")));
                if let Err(e) = written {
                    tracing::warn!("could not note the power profile from before the battery saver: {e}");
                }
            }
        }
    }

    /// Whether the earlier profile still has to be given back.
    pub fn owes(&self) -> bool {
        self.owed
    }

    /// Lets go of the profile. `chosen`: the person has picked another one, which stays.
    pub async fn let_go<B: Backend>(&mut self, b: &B, chosen: bool) {
        if let Some(c) = self.cookie.take() {
            if let Err(e) = b.release(c).await {
                // Dropped by tuned-ppd a moment ago: that is looked after below.
                tracing::info!("the hold on the power saver profile was gone already: {e}");
            }
        }
        // Asked every time: tuned-ppd may have taken power-saver for the person's choice without our knowing yet.
        if let (false, Some(before)) = (chosen, self.before.clone()) {
            match b.give_back(&before).await {
                Ok(true) => {}
                Ok(false) => return self.owe(),
                Err(e) => {
                    tracing::warn!("could not put the power profile back to {before}: {e}");
                    return self.owe();
                }
            }
        }
        self.before = None;
        if std::mem::take(&mut self.owed) {
            if let Some(path) = &self.before_path {
                let _ = std::fs::remove_file(path);
            }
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
                Action::Hold => {
                    if self.before.is_none() {
                        // Already on power-saver: that is the person's own choice, and nothing is owed.
                        self.before = b.profile().await.ok().filter(|p| p != POWER_SAVER);
                    }
                    match b.hold().await {
                        Ok(c) => {
                            self.cookie = Some(c);
                            self.failed = false;
                            saver.hold_taken();
                        }
                        Err(e) => {
                            if !std::mem::replace(&mut self.failed, true) {
                                tracing::warn!("the power saver profile could not be turned on: {e}");
                            }
                            saver.hold_failed();
                        }
                    }
                }
                Action::Release => self.let_go(b, false).await,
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

pub fn load_refused(path: &Path) -> Option<f64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok().filter(|p| (0.0..=THRESHOLD_PERCENT).contains(p))
}

pub fn save_refused(path: &Path, refused: Option<f64>) -> std::io::Result<()> {
    match refused {
        Some(percent) => {
            path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
            std::fs::write(path, format!("{percent}\n"))
        }
        None => std::fs::remove_file(path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
    }
}

fn runtime_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            // SAFETY: getuid has no preconditions.
            std::path::PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() }))
        })
        .join("nizho-priority")
}

pub fn manual_path() -> std::path::PathBuf {
    runtime_dir().join("battery-saver")
}

pub fn capped_path() -> std::path::PathBuf {
    runtime_dir().join("capped")
}

pub fn before_path() -> std::path::PathBuf {
    crate::screen::base("XDG_STATE_HOME", ".local/state").join("nizho/profile-before-saver")
}

pub fn refused_path() -> std::path::PathBuf {
    crate::screen::base("XDG_STATE_HOME", ".local/state").join("nizho/battery-saver-off")
}

/// Units recorded as limited by an earlier run.
pub fn load_capped(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

pub fn save_capped(path: &Path, units: &BTreeSet<String>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = String::new();
    for u in units {
        text.push_str(u);
        text.push('\n');
    }
    std::fs::write(path, text)
}

/// At start: lifts exactly the limits an earlier run recorded, then empties the record.
pub async fn sweep<B: Backend>(b: &B, path: &Path) {
    for u in load_capped(path) {
        let _ = b.set_quota(&u, QUOTA_NONE).await;
    }
    let _ = save_capped(path, &BTreeSet::new());
}

#[cfg(test)]
mod tests;
