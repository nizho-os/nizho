//! "60 Hz screen on battery": Off, During video calls, or Always. The built-in screen goes to its 60 Hz
//! mode at the same resolution and returns to the rate the person had: with Always when the laptop is
//! plugged in, with During video calls when the call ends (`call.rs`; only a call that started on
//! battery). Off until chosen in Settings.
//! External screens are never touched. Only the mode is set, through `kscreen-doctor`, so scale,
//! position and variable refresh stay as they are.
//!
//! KWin keeps the mode it was last given (`kwinoutputconfig.json`, per screen), so after a restart the
//! screen can still be at 60. What was there before is therefore written to disk BEFORE the change:
//! `~/.local/state/nizho/screen-60hz`, one line, one of
//! * `lowered BOOT OUTPUT WIDTH HEIGHT RATE pending|done`: we set 60; RATE is what to give back.
//!   `pending` while a change is under way, so a crash in the middle is not taken for the person's choice.
//! * `kept BOOT`: on battery the person has their own rate (they picked one, or were already at 60);
//!   leave it until the charger is plugged in, or the next boot.
//!
//! The choice is `~/.config/nizho/screen-60hz`: `off`, `calls`, or `on` for Always (the word the earlier
//! switch wrote, so an older version of Nizho still reads it).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq)]
pub struct Mode {
    pub id: String,
    pub width: u64,
    pub height: u64,
    pub rate: f64,
}

/// The built-in screen, when it is connected and enabled.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub name: String,
    pub modes: Vec<Mode>,
    pub current: Mode,
}

fn is_sixty(rate: f64) -> bool {
    (59.0..=61.0).contains(&rate)
}

impl Panel {
    fn same_size(&self) -> impl Iterator<Item = &Mode> {
        self.modes.iter().filter(|m| m.width == self.current.width && m.height == self.current.height)
    }

    /// The mode at the current resolution whose rate is closest to `rate`, within `slack`.
    fn near(&self, rate: f64, slack: f64) -> Option<&Mode> {
        self.same_size()
            .filter(|m| (m.rate - rate).abs() <= slack)
            .min_by(|a, b| (a.rate - rate).abs().total_cmp(&(b.rate - rate).abs()))
    }

    pub fn sixty(&self) -> Option<&Mode> {
        self.near(60.0, 1.0)
    }

    /// True when there is something to lower: a 60 Hz mode and a faster one at this resolution.
    pub fn can_lower(&self) -> bool {
        self.sixty().is_some() && self.same_size().any(|m| m.rate > 61.0)
    }
}

/// Reads `kscreen-doctor -j`. `builtin` names the built-in screen for tests; otherwise it is the output
/// whose connector is eDP, LVDS or DSI.
pub fn parse_panel(json: &str, builtin: Option<&str>) -> Option<Panel> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.get("outputs")?.as_array()?.iter().find_map(|o| {
        let name = o.get("name")?.as_str()?;
        let ours = match builtin {
            Some(b) => name == b,
            None => ["eDP", "LVDS", "DSI"].iter().any(|p| name.starts_with(p)),
        };
        let on = |k| o.get(k).and_then(|x| x.as_bool()) == Some(true);
        if !ours || !on("enabled") || !on("connected") {
            return None;
        }
        let modes: Vec<Mode> = o.get("modes")?.as_array()?.iter().filter_map(|m| {
            Some(Mode {
                id: m.get("id")?.as_str()?.to_string(),
                width: m.get("size")?.get("width")?.as_u64()?,
                height: m.get("size")?.get("height")?.as_u64()?,
                rate: m.get("refreshRate")?.as_f64()?,
            })
        }).collect();
        let current = o.get("currentModeId")?.as_str()?;
        let current = modes.iter().find(|m| m.id == current)?.clone();
        Some(Panel { name: name.to_string(), modes, current })
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Record {
    Lowered { boot: String, output: String, width: u64, height: u64, before: f64, done: bool },
    Kept { boot: String },
}

impl Record {
    fn line(&self) -> String {
        match self {
            Record::Lowered { boot, output, width, height, before, done } => format!(
                "lowered {boot} {output} {width} {height} {before} {}\n", if *done { "done" } else { "pending" }),
            Record::Kept { boot } => format!("kept {boot}\n"),
        }
    }

    /// None for anything unreadable. A `kept` from an earlier boot no longer counts: the charger may have
    /// been used while the computer was off.
    pub fn parse(text: &str, this_boot: &str) -> Option<Record> {
        let w: Vec<&str> = text.split_whitespace().collect();
        match w.as_slice() {
            ["kept", boot] if *boot == this_boot => Some(Record::Kept { boot: boot.to_string() }),
            ["lowered", boot, output, width, height, before, state @ ("pending" | "done")] => Some(Record::Lowered {
                boot: boot.to_string(),
                output: output.to_string(),
                width: width.parse().ok()?,
                height: height.parse().ok()?,
                before: before.parse().ok().filter(|r: &f64| r.is_finite())?,
                done: *state == "done",
            }),
            _ => None,
        }
    }
}

/// What to do now: write `before`, set the mode if any, and only then write `after`.
#[derive(Debug, PartialEq)]
pub struct Step {
    pub set: Option<String>,
    pub before: Option<Record>,
    pub after: Option<Record>,
}

fn stay(r: Option<Record>) -> Step {
    Step { set: None, before: r.clone(), after: r }
}

/// The rules. `enabled` is the switch.
pub fn decide(enabled: bool, on_battery: bool, panel: &Panel, record: Option<Record>, boot: &str) -> Step {
    // A record about another screen (a new panel after a repair) says nothing about this one.
    let record = record.filter(|r| !matches!(r, Record::Lowered { output, .. } if *output != panel.name));
    let at_sixty = is_sixty(panel.current.rate);
    let lowered = |width, height, before, done| Some(Record::Lowered {
        boot: boot.to_string(), output: panel.name.clone(), width, height, before, done,
    });
    let kept = || Some(Record::Kept { boot: boot.to_string() });

    if enabled && on_battery {
        return match record {
            None if !panel.can_lower() => stay(None),
            None if at_sixty => stay(kept()),
            None => {
                let c = &panel.current;
                Step {
                    set: panel.sixty().map(|m| m.id.clone()),
                    before: lowered(c.width, c.height, c.rate, false),
                    after: lowered(c.width, c.height, c.rate, true),
                }
            }
            Some(Record::Lowered { width, height, before, .. }) if at_sixty => stay(lowered(width, height, before, true)),
            // Interrupted before the change happened: the old rate is still there, so make the change now.
            Some(Record::Lowered { width, height, before, done: false, .. })
                if (panel.current.rate - before).abs() < 0.5 && panel.sixty().is_some() =>
            {
                Step {
                    set: panel.sixty().map(|m| m.id.clone()),
                    before: lowered(width, height, before, false),
                    after: lowered(width, height, before, true),
                }
            }
            // Not at 60 any more and not by us: the person's choice.
            Some(Record::Lowered { .. }) => stay(kept()),
            Some(k @ Record::Kept { .. }) => stay(Some(k)),
        };
    }
    match record {
        Some(Record::Lowered { width, height, before, .. }) if at_sixty => match panel.near(before, 0.5) {
            // Give the rate back. A mode that no longer exists is not brought back.
            Some(m) if m.id != panel.current.id => Step {
                set: Some(m.id.clone()),
                before: lowered(width, height, before, false),
                after: None,
            },
            _ => stay(None),
        },
        _ => stay(None),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Off,
    Calls,
    Always,
}

impl Choice {
    /// The word on the bus.
    pub fn word(self) -> &'static str {
        match self {
            Choice::Off => "off",
            Choice::Calls => "calls",
            Choice::Always => "always",
        }
    }

    pub fn from_word(word: &str) -> Option<Choice> {
        [Choice::Off, Choice::Calls, Choice::Always].into_iter().find(|c| c.word() == word)
    }
}

/// The built-in screen is there but switched off (lid closed), and it could be lowered when on.
pub fn off_but_lowerable(json: &str, builtin: Option<&str>) -> bool {
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(json) else { return false };
    let Some(outputs) = v.get_mut("outputs").and_then(|o| o.as_array_mut()) else { return false };
    if parse_panel(json, builtin).is_some() {
        return false;
    }
    // Read it as if it were on, once with each of its modes as the current one.
    outputs.iter().any(|o| {
        if o.get("enabled").and_then(|x| x.as_bool()) != Some(false) {
            return false;
        }
        let ids: Vec<serde_json::Value> = o["modes"].as_array().into_iter().flatten().map(|m| m["id"].clone()).collect();
        ids.into_iter().any(|id| {
            let mut on = o.clone();
            on["enabled"] = true.into();
            on["currentModeId"] = id;
            parse_panel(&serde_json::json!({ "outputs": [on] }).to_string(), builtin).is_some_and(|p| p.can_lower())
        })
    })
}

/// Which line Settings says about the screen right now; "" for none.
pub fn now_word(choice: Choice, lowered: bool, on_battery: Option<bool>, call: Option<bool>, screen_off: bool) -> &'static str {
    let plugged = on_battery == Some(false);
    match choice {
        Choice::Off => "",
        _ if screen_off => "screen-off",
        Choice::Calls if lowered && plugged => "plugged-in-call",
        Choice::Calls if lowered => "call",
        Choice::Always if lowered && !plugged => "until-plug",
        _ if lowered => "",
        _ if plugged => "plugged",
        Choice::Calls if call == Some(false) => "started-plugged",
        _ => "",
    }
}

/// The screen, so tests can use a fake one.
pub trait Screen {
    fn query(&self) -> Result<String, String>;
    fn set(&self, output: &str, mode: &str) -> Result<(), String>;
}

pub struct KScreen;

fn doctor(arg: &str) -> Result<String, String> {
    // timeout(1): a stuck kscreen-doctor must not stick the service.
    let out = Command::new("timeout").args(["10", "kscreen-doctor", arg]).stdin(Stdio::null()).output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("kscreen-doctor {arg}: {}", out.status))
    }
}

impl Screen for KScreen {
    fn query(&self) -> Result<String, String> {
        doctor("-j")
    }
    fn set(&self, output: &str, mode: &str) -> Result<(), String> {
        doctor(&format!("output.{output}.mode.{mode}")).map(|_| ())
    }
}

/// Where the switch and the record live.
#[derive(Debug, Clone)]
pub struct Store {
    pub switch: PathBuf,
    pub state: PathBuf,
    pub boot: String,
    pub builtin: Option<String>,
}

pub fn base(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(fallback))
}

pub fn config_home() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config")
}

fn write(path: &Path, text: Option<&str>) -> std::io::Result<()> {
    let Some(text) = text else {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let new = path.with_extension("new");
    std::fs::write(&new, text)?;
    std::fs::File::open(&new)?.sync_all()?;
    std::fs::rename(&new, path)
}

impl Store {
    pub fn user() -> Store {
        Store {
            switch: config_home().join("nizho/screen-60hz"),
            state: base("XDG_STATE_HOME", ".local/state").join("nizho/screen-60hz"),
            boot: std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
                .map(|s| s.trim().to_string()).unwrap_or_else(|_| "unknown".into()),
            builtin: std::env::var("NIZHO_SCREEN_BUILTIN").ok(), // tests only: a virtual screen's name
        }
    }

    pub fn choice(&self) -> Choice {
        match std::fs::read_to_string(&self.switch).unwrap_or_default().trim() {
            "on" => Choice::Always,
            "calls" => Choice::Calls,
            _ => Choice::Off,
        }
    }

    pub fn set_choice(&self, choice: Choice) -> std::io::Result<()> {
        write(&self.switch, Some(match choice {
            Choice::Off => "off\n",
            Choice::Calls => "calls\n",
            Choice::Always => "on\n",
        }))
    }

    pub fn record(&self) -> Option<Record> {
        Record::parse(&std::fs::read_to_string(&self.state).ok()?, &self.boot)
    }

    fn save(&self, r: &Option<Record>) -> std::io::Result<()> {
        write(&self.state, r.as_ref().map(Record::line).as_deref())
    }

    pub fn panel(&self, screen: &impl Screen) -> Result<Option<Panel>, String> {
        Ok(parse_panel(&screen.query()?, self.builtin.as_deref()))
    }

    /// Looks at the choice, the power source and the screen once, and does what the rules say.
    /// `on_battery` is None when UPower cannot say; then only switching off is acted on.
    /// `in_call` is true during a call that started on battery.
    pub fn apply(&self, screen: &impl Screen, on_battery: Option<bool>, in_call: bool) -> Result<(), String> {
        let (enabled, on_battery) = match self.choice() {
            Choice::Off => (false, on_battery),
            Choice::Always => (true, on_battery),
            // The power source was looked at when the call started; a plug in the middle changes nothing.
            Choice::Calls => (in_call, Some(in_call)),
        };
        let record = self.record();
        // Nothing to do and nothing to give back: do not even ask about the screen.
        if !enabled && !matches!(record, Some(Record::Lowered { .. })) {
            return self.save(&None).map_err(|e| e.to_string());
        }
        let on_battery = match on_battery {
            Some(b) => b,
            None if !enabled => false,
            None => return Ok(()),
        };
        // Lid closed or screen off: keep the record for when it is back.
        let Some(panel) = self.panel(screen)? else { return Ok(()) };
        let step = decide(enabled, on_battery, &panel, record, &self.boot);
        // Never change the screen without the old rate safely on disk.
        self.save(&step.before).map_err(|e| format!("could not record the screen rate: {e}"))?;
        if let Some(mode) = &step.set {
            screen.set(&panel.name, mode)?;
        }
        self.save(&step.after).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests;
