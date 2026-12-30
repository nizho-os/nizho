//! Whether a video call is on, from what `org.nizho.PrivacyIndicator` says is in use. There is no better
//! sign than that: a call is taken to start after 20 s of camera or screen sharing without a break, and to
//! end after camera, screen and microphone have all been free for two minutes. A screen recording counts
//! the same as sharing, and an app that opens the camera by itself is not seen. "Not checked" is "free".

use std::time::Duration;

use tokio::time::Instant;

pub const START: Duration = Duration::from_secs(20);
pub const END: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Use {
    /// Camera or screen: what a call starts with.
    pub begins: bool,
    /// Camera, screen or microphone: what keeps it going.
    pub holds: bool,
}

/// From the indicator's `State` and `Captures`.
pub fn use_from(state: &str, captures: &str) -> Use {
    let mut now = Use::default();
    if state != "ok" {
        return now;
    }
    let list: serde_json::Value = serde_json::from_str(captures).unwrap_or_default();
    for one in list.as_array().into_iter().flatten() {
        match one.get("kind").and_then(|k| k.as_str()) {
            Some("camera" | "screen") => now = Use { begins: true, holds: true },
            Some("microphone") => now.holds = true,
            _ => {}
        }
    }
    now
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Call {
    busy_since: Option<Instant>,
    free_since: Option<Instant>,
    active: Option<bool>,
}

impl Call {
    /// A call is on: whether the laptop ran on battery when it started. Decided once, for the whole call.
    pub fn active(&self) -> Option<bool> {
        self.active
    }

    /// The service started again in the middle of a call it had lowered the screen for.
    pub fn resume(&mut self) {
        self.active = Some(true);
    }

    pub fn set(&mut self, at: Instant, now: Use) {
        self.busy_since = now.begins.then(|| self.busy_since.unwrap_or(at));
        self.free_since = (!now.holds).then(|| self.free_since.unwrap_or(at));
    }

    /// When the next `tick` can change something.
    pub fn deadline(&self) -> Option<Instant> {
        match self.active {
            None => self.busy_since.map(|t| t + START),
            Some(_) => self.free_since.map(|t| t + END),
        }
    }

    /// True when a call started or ended.
    pub fn tick(&mut self, at: Instant, on_battery: bool) -> bool {
        if self.deadline().map_or(true, |d| at < d) {
            return false;
        }
        self.active = match self.active {
            None => Some(on_battery),
            Some(_) => None,
        };
        true
    }
}

#[cfg(test)]
mod tests;
