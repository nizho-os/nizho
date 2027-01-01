//! Which apps the battery saver leaves alone because they are in a call or use the microphone, the camera
//! or the screen. Without this a video call in the background got half of one processor at 20% battery.
//!
//! The privacy indicator's `Captures` names a program by the path of its executable (a program that talks
//! to PipeWire itself) or by its portal app ID (a Flatpak app's camera or screen sharing); most sound goes
//! through the PulseAudio layer and comes with a name the app gave itself only. So:
//! * a path: the app units that run that program are left alone. If none does, the program is not one the
//!   saver limits at all;
//! * an app ID: the units named after that app are left alone;
//! * an app ID no unit is named after, or neither path nor ID: it cannot be said which app it is, so no app
//!   is limited while that capture lasts.
//!
//! While a call is on (`call.rs`), what was left alone at any moment of the call stays so until the call
//! ends: the call lasts two minutes longer than the last capture, and a muted microphone must not bring
//! the limit back in the middle of it.

use std::collections::BTreeSet;
use std::path::Path;

/// What the saver may not limit.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Spare {
    #[default]
    None,
    Units(BTreeSet<String>),
    All,
}

impl Spare {
    pub fn has(&self, unit: &str) -> bool {
        match self {
            Spare::None => false,
            Spare::Units(set) => set.contains(unit),
            Spare::All => true,
        }
    }

    pub fn join(self, other: Spare) -> Spare {
        match (self, other) {
            (Spare::All, _) | (_, Spare::All) => Spare::All,
            (Spare::None, x) | (x, Spare::None) => x,
            (Spare::Units(mut a), Spare::Units(b)) => {
                a.extend(b);
                Spare::Units(a)
            }
        }
    }
}

/// One entry of the indicator's `Captures`: who uses the microphone, the camera or the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub path: Option<String>,
    pub app_id: Option<String>,
}

/// From the indicator's `Captures` text. Whatever is listed counts, also while the indicator says its
/// list may be incomplete. Text that is no list is "nothing".
pub fn captures_from(captures: &str) -> Vec<Capture> {
    let list: serde_json::Value = serde_json::from_str(captures).unwrap_or_default();
    let text = |one: &serde_json::Value, key: &str| {
        one.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string)
    };
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|one| matches!(one.get("kind").and_then(|k| k.as_str()), Some("camera" | "screen" | "microphone")))
        .map(|one| Capture { path: text(one, "path"), app_id: text(one, "app_id") })
        .collect()
}

/// An app unit and the programs that run in it (the targets of `/proc/<pid>/exe`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub name: String,
    pub programs: Vec<String>,
}

/// True when the unit is named after the app: `app-org.zoom.Zoom-812.scope`,
/// `app-flatpak-org.zoom.Zoom-812.scope`, `app-org.zoom.Zoom@1f3a.service`. Not `app-org.zoom.ZoomHelper-1.scope`.
pub fn unit_is_app(unit: &str, app_id: &str) -> bool {
    if app_id.is_empty() {
        return false;
    }
    let name = unit.replace("\\x2d", "-");
    let Some(bare) = name.strip_prefix("app-") else { return false };
    let bare = bare.strip_prefix("flatpak-").unwrap_or(bare);
    bare.strip_prefix(app_id)
        .is_some_and(|rest| rest.starts_with('-') || rest.starts_with('@') || rest == ".scope" || rest == ".service")
}

pub fn spared(captures: &[Capture], units: &[Unit]) -> Spare {
    let mut set = BTreeSet::new();
    for c in captures {
        match (&c.path, &c.app_id) {
            (Some(path), _) => set.extend(units.iter().filter(|u| u.programs.contains(path)).map(|u| u.name.clone())),
            (None, Some(id)) => {
                if !units.iter().any(|u| unit_is_app(&u.name, id)) {
                    return Spare::All;
                }
                set.extend(units.iter().filter(|u| unit_is_app(&u.name, id)).map(|u| u.name.clone()));
            }
            (None, None) => return Spare::All,
        }
    }
    if set.is_empty() {
        Spare::None
    } else {
        Spare::Units(set)
    }
}

/// Remembers what was left alone during a call.
#[derive(Debug, Default)]
pub struct Keeper {
    during_call: Spare,
}

impl Keeper {
    /// `now`: what the captures of this moment ask for. Returns what the saver has to leave alone.
    pub fn update(&mut self, now: Spare, call: bool) -> Spare {
        self.during_call = if call { std::mem::take(&mut self.during_call).join(now.clone()) } else { Spare::None };
        now.join(self.during_call.clone())
    }
}

/// The programs running in a unit's cgroup (and the groups inside it, three levels deep at most).
pub fn programs(unit_dir: &Path, proc_: &Path) -> Vec<String> {
    fn walk(dir: &Path, proc_: &Path, depth: u8, out: &mut Vec<String>) {
        for pid in std::fs::read_to_string(dir.join("cgroup.procs")).unwrap_or_default().lines() {
            if !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(exe) = std::fs::read_link(proc_.join(pid).join("exe")) {
                    let exe = exe.to_string_lossy().into_owned();
                    if !out.contains(&exe) {
                        out.push(exe);
                    }
                }
            }
        }
        if depth == 0 {
            return;
        }
        for sub in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if sub.file_type().is_ok_and(|t| t.is_dir()) {
                walk(&sub.path(), proc_, depth - 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(unit_dir, proc_, 3, &mut out);
    out
}

#[cfg(test)]
mod tests;
