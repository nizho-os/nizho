//! Telling the person that the computer could not go to sleep.
//!
//! When going to sleep fails with the lid closed, `nizho-sleep-again` tries three more times and
//! then gives up: the computer stays on in the closed lid, warm and using the battery. Until now
//! only the journal said so. It now leaves `/run/nizho-sleep-failed` (the seconds since the computer
//! started), and this shows one notification for it when the lid is open again, or at the next
//! sign-in. The notification stays until it is closed. What was told is remembered per start of the
//! computer, so the same failure is not told twice, also not after signing out and in.

use std::path::PathBuf;

use futures_util::StreamExt;
use zbus::zvariant::Value;
use zbus::Connection;

const MARK: &str = "/run/nizho-sleep-failed";
pub const TITLE: &str = "Sleep did not work";
pub const TEXT: &str = "This computer could not go to sleep and stayed on while the lid was closed.";

/// The failure to tell about, if the mark names one that `told` does not: "BOOT STAMP".
pub fn due(mark: Option<&str>, told: Option<&str>, boot: &str) -> Option<String> {
    let stamp = mark?.trim();
    if stamp.is_empty() || !stamp.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let this = format!("{boot} {stamp}");
    (told.map(str::trim) != Some(this.as_str())).then_some(this)
}

pub struct Marks {
    pub mark: PathBuf,
    pub told: PathBuf,
    pub boot: String,
}

impl Marks {
    pub fn user() -> Marks {
        let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"));
        Marks {
            mark: PathBuf::from(MARK),
            told: state.join("nizho/sleep-failed-told"),
            boot: std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
                .map(|s| s.trim().to_string()).unwrap_or_else(|_| "unknown".into()),
        }
    }

    pub fn due(&self) -> Option<String> {
        let read = |p: &PathBuf| std::fs::read_to_string(p).ok();
        due(read(&self.mark).as_deref(), read(&self.told).as_deref(), &self.boot)
    }

    pub fn remember(&self, this: &str) -> std::io::Result<()> {
        if let Some(dir) = self.told.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&self.told, format!("{this}\n"))
    }
}

async fn notify(session: &Connection) -> zbus::Result<()> {
    let hints: std::collections::HashMap<&str, Value> = std::collections::HashMap::new();
    // 0: stays until the person closes it. They may be at the lock screen when it is sent.
    session
        .call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &("Nizho", 0u32, "", TITLE, TEXT, Vec::<&str>::new(), hints, 0i32),
        )
        .await
        .map(|_| ())
}

async fn look(session: &Connection, system: &Connection, marks: &Marks) {
    let Some(this) = marks.due() else { return };
    // Somebody is there when the lid is open. Closed or unknown: wait for the next change.
    if crate::wake::lid_closed(system).await != Some(false) {
        return;
    }
    match notify(session).await {
        Ok(()) => {
            if let Err(e) = marks.remember(&this) {
                tracing::warn!("could not remember that the failed sleep was told: {e}");
            }
        }
        Err(e) => tracing::warn!("could not tell that sleep failed: {e}"),
    }
}

pub async fn run(session: Connection, system: Connection) {
    let marks = Marks::user();
    let up = zbus::Proxy::new(&system, "org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower").await;
    let Ok(up) = up else { return };
    let mut lid = up.receive_property_changed::<bool>("LidIsClosed").await;
    loop {
        look(&session, &system, &marks).await;
        if lid.next().await.is_none() {
            break;
        }
    }
}

#[cfg(test)]
mod tests;
