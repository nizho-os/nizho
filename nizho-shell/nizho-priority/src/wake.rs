//! The screens after waking from sleep, on computers that run NVIDIA's driver.
//!
//! That driver has the kernel switch to another console for sleep. KWin loses the graphics card for
//! that moment, and after waking every screen can stay switched off until someone switches it on by
//! hand (HP Victus, 27 December 2026). So, from the moment logind says the computer is awake again,
//! the screens are looked at every half second for up to three seconds, and switched on only if the
//! lid is open and every screen is off. Nothing is done while the lid is closed, when a screen is on,
//! or when either cannot be told. It stops with the first picture after switching on, so a screen
//! that someone switches off afterwards stays off. Outside those seconds nothing is polled: without
//! that driver's module the signal is not even looked at.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use futures_util::StreamExt;
use zbus::Connection;

/// The last look after waking, and the time between the looks before it.
const WAIT: Duration = Duration::from_secs(3);
const EVERY: Duration = Duration::from_millis(500);
/// Present while NVIDIA's display driver is loaded.
const DRIVER: &str = "/sys/module/nvidia_drm";

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Seen {
    AScreenIsOn,
    AllOff,
    Unknown,
}

/// Reads `kscreen-doctor --dpms show`: one line "dpms mode for screen NAME: on|off" per screen.
pub fn parse(text: &str) -> Seen {
    let mut off = false;
    for line in text.lines().map(str::trim_end).filter(|l| l.starts_with("dpms mode for screen ")) {
        if line.ends_with(": on") {
            return Seen::AScreenIsOn;
        } else if line.ends_with(": off") {
            off = true;
        } else {
            return Seen::Unknown;
        }
    }
    if off { Seen::AllOff } else { Seen::Unknown }
}

pub trait Screens {
    fn modes(&self) -> String;
    fn switch_on(&self) -> Result<(), String>;
}

pub struct KScreenDpms;

fn dpms(arg: &str) -> Result<std::process::Output, String> {
    // timeout(1): a stuck kscreen-doctor must not stick the service.
    Command::new("timeout").args(["5", "kscreen-doctor", "--dpms", arg]).stdin(Stdio::null()).output()
        .map_err(|e| e.to_string())
}

impl Screens for KScreenDpms {
    fn modes(&self) -> String {
        dpms("show").map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    }
    fn switch_on(&self) -> Result<(), String> {
        let out = dpms("on")?;
        if out.status.success() { Ok(()) } else { Err(format!("kscreen-doctor --dpms on: {}", out.status)) }
    }
}

#[derive(Debug, PartialEq)]
pub enum Done {
    Nothing(&'static str),
    SwitchedOn,
    Failed(String),
}

/// The rules. `lid_closed` is None when UPower cannot say.
pub fn after_waking(lid_closed: Option<bool>, screens: &impl Screens) -> Done {
    match lid_closed {
        Some(false) => {}
        Some(true) => return Done::Nothing("the lid is closed"),
        None => return Done::Nothing("the state of the lid is unknown"),
    }
    match parse(&screens.modes()) {
        Seen::AScreenIsOn => Done::Nothing("a screen is on"),
        Seen::Unknown => Done::Nothing("the state of the screens is unknown"),
        Seen::AllOff => match screens.switch_on() {
            Ok(()) => Done::SwitchedOn,
            Err(e) => Done::Failed(e),
        },
    }
}

pub trait Clock {
    /// Time since the computer was said to be awake.
    fn now(&self) -> Duration;
    fn sleep(&self, how_long: Duration);
}

/// The looks of one waking: one at once, then every `EVERY`, the last one `WAIT` after the start. Dark screens
/// are switched on at each look, as the card can come back late, and it ends with the first picture after that.
/// Without a switch it looks to the end: a screen can still be called on right after waking and go off then, and
/// the lid can be told open late.
pub fn watch(mut lid_closed: impl FnMut() -> Option<bool>, screens: &impl Screens, clock: &impl Clock) -> Done {
    let (mut switched, mut failed) = (false, None);
    loop {
        let done = after_waking(lid_closed(), screens);
        match &done {
            Done::SwitchedOn => switched = true,
            Done::Failed(why) => failed = Some(why.clone()),
            Done::Nothing("a screen is on") if switched => return Done::SwitchedOn,
            Done::Nothing(_) => {}
        }
        let left = WAIT.saturating_sub(clock.now());
        if left.is_zero() {
            return match failed {
                _ if switched => Done::SwitchedOn,
                Some(why) => Done::Failed(why),
                None => done,
            };
        }
        clock.sleep(left.min(EVERY));
    }
}

/// The real clock, for a thread that may wait.
struct Since(std::time::Instant);

impl Clock for Since {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
    fn sleep(&self, how_long: Duration) {
        std::thread::sleep(how_long);
    }
}

pub(crate) async fn lid_closed(system: &Connection) -> Option<bool> {
    let up = zbus::Proxy::new(system, "org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower")
        .await
        .ok()?;
    up.get_property("LidIsClosed").await.ok()
}

fn awake_rule() -> zbus::Result<zbus::MatchRule<'static>> {
    Ok(zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.login1")?
        .interface("org.freedesktop.login1.Manager")?
        .member("PrepareForSleep")?
        .build())
}

pub async fn run(system: Connection) {
    let stream = match awake_rule() {
        Ok(rule) => zbus::MessageStream::for_match_rule(rule, &system, None).await,
        Err(e) => Err(e),
    };
    let mut stream = match stream {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("cannot follow sleep and waking: {e}");
            return;
        }
    };
    while let Some(msg) = stream.next().await {
        // (true) is "going to sleep", (false) is "awake again".
        let awake = matches!(msg.as_ref().map(|m| m.body().deserialize::<bool>()), Ok(Ok(false)));
        if !awake || !Path::new(DRIVER).exists() {
            continue;
        }
        let (bus, runtime) = (system.clone(), tokio::runtime::Handle::current());
        let looks = move || watch(|| runtime.block_on(lid_closed(&bus)), &KScreenDpms, &Since(std::time::Instant::now()));
        match tokio::task::spawn_blocking(looks).await {
            // nvidia/check-sleep.sh of the NVIDIA image looks for the words "every screen off: switched
            // them on" in this program, to stop a build on a default image without this. Keep them.
            Ok(Done::SwitchedOn) => tracing::warn!("awake with the lid open and every screen off: switched them on"),
            Ok(Done::Failed(e)) => tracing::warn!("every screen was off after waking, and switching on failed: {e}"),
            Ok(Done::Nothing(why)) => tracing::debug!("screens after waking: nothing done, {why}"),
            Err(e) => tracing::warn!("screens after waking: {e}"),
        }
    }
}

#[cfg(test)]
mod tests;
