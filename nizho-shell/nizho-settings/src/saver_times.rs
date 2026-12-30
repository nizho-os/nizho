//! KDE's lock, dim, screen-off and sleep times beside the screen saver: whether the saver has room before
//! them, and moving them later when the person presses "Change times". Times are only ever made longer, only
//! by that press, and never the ones for battery (`[Battery]`, `[LowBattery]`), except that KDE has one lock
//! time for both.
//!
//! What was there before is written to `~/.config/nizho/screen-saver-times` BEFORE anything changes, one line
//! for each time: `NAME BEFORE NOW`, with `-` for a time that was not set. Putting back touches a time only
//! while it still holds what we wrote.

use std::path::PathBuf;
use std::process::Command;

/// The times that can be moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Time {
    Lock,
    Dim,
    Off,
    Sleep,
}

const TIMES: [Time; 4] = [Time::Lock, Time::Dim, Time::Off, Time::Sleep];

impl Time {
    fn name(self) -> &'static str {
        match self {
            Time::Lock => "lock",
            Time::Dim => "dim",
            Time::Off => "off",
            Time::Sleep => "sleep",
        }
    }

    /// (file, groups, key)
    fn place(self) -> (&'static str, &'static [&'static str], &'static str) {
        match self {
            Time::Lock => ("kscreenlockerrc", &["Daemon"], "Timeout"),
            Time::Dim => ("powerdevilrc", &["AC", "Display"], "DimDisplayIdleTimeoutSec"),
            Time::Off => ("powerdevilrc", &["AC", "Display"], "TurnOffDisplayIdleTimeoutSec"),
            Time::Sleep => ("powerdevilrc", &["AC", "SuspendAndShutdown"], "AutoSuspendIdleTimeoutSec"),
        }
    }

    /// As KDE stores it: the lock time in minutes, the others in seconds.
    fn stored(self, seconds: u32) -> String {
        if self == Time::Lock { (seconds / 60).to_string() } else { seconds.to_string() }
    }
}

/// Seconds without use until each thing happens while plugged in; `None` when it is switched off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Times {
    pub lock: Option<u32>,
    pub dim: Option<u32>,
    pub off: Option<u32>,
    pub sleep: Option<u32>,
    /// The screen going off on battery; only read, for one sentence.
    pub battery_off: Option<u32>,
}

/// Whether the saver has room at the chosen time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// It shows; this comes next.
    Next(Time, u32),
    /// It shows, on a screen that is already dimmed.
    Dimmed(u32),
    /// This comes first, so it never shows.
    Blocked(Time, u32),
    /// Nothing else is set to happen.
    Alone,
}

fn minutes(seconds: u32) -> String {
    let text = format!("{:.1}", f64::from(seconds) / 60.0);
    text.strip_suffix(".0").unwrap_or(&text).to_string()
}

fn with_unit(seconds: u32) -> String {
    let n = minutes(seconds);
    format!("{n} {}", if n == "1" { "minute" } else { "minutes" })
}

impl Times {
    pub fn fit(&self, choice: u32) -> Fit {
        let first = [(Time::Lock, self.lock), (Time::Off, self.off), (Time::Sleep, self.sleep)]
            .into_iter()
            .filter_map(|(what, at)| Some((what, at?)))
            .min_by_key(|(_, at)| *at); // the first of equals: lock before the others
        match (first, self.dim) {
            (Some((what, at)), _) if at <= choice => Fit::Blocked(what, at),
            (_, Some(dim)) if dim <= choice => Fit::Dimmed(dim),
            (Some((what, at)), _) => Fit::Next(what, at),
            (None, _) => Fit::Alone,
        }
    }

    /// The times that would make room for `choice`, or nothing when there is room.
    pub fn moved(&self, choice: u32) -> Vec<(Time, u32)> {
        let later = |now: Option<u32>, to: u32| now.filter(|t| *t < to).map(|_| to);
        let dim = later(self.dim, choice + 300).map(|t| (Time::Dim, t));
        match self.fit(choice) {
            Fit::Next(..) | Fit::Alone => Vec::new(),
            Fit::Dimmed(_) => dim.into_iter().collect(),
            Fit::Blocked(..) => {
                let sleep = self.sleep.filter(|t| *t <= choice + 360).map(|_| (Time::Sleep, choice + 900));
                [later(self.lock, choice + 300).map(|t| (Time::Lock, t)), dim, later(self.off, choice + 360).map(|t| (Time::Off, t)), sleep]
                    .into_iter().flatten().collect()
            }
        }
    }

    /// The offer: a title and what the button would do, in numbers.
    pub fn offer(&self, choice: u32) -> Option<(&'static str, String)> {
        let moved = self.moved(choice);
        if moved.is_empty() {
            return None;
        }
        let to = |what: Time| moved.iter().find(|(t, _)| *t == what).map(|(_, at)| *at);
        let mut sentences = Vec::new();
        if let (Some(new), Some(old)) = (to(Time::Lock), self.lock) {
            sentences.push(format!("Locks after {} instead of {}, also on battery.", with_unit(new), minutes(old)));
        }
        let mut parts: Vec<String> = Vec::new();
        for what in [Time::Dim, Time::Off, Time::Sleep] {
            let Some(at) = to(what) else { continue };
            let does = match what {
                Time::Dim => "the screen dims after",
                Time::Off if parts.is_empty() => "the screen turns off after",
                Time::Off => "turns off after",
                _ => "the computer sleeps after",
            };
            parts.push(format!("{does} {}", if parts.is_empty() { with_unit(at) } else { minutes(at) }));
        }
        if let Some(last) = parts.pop() {
            let list = if parts.is_empty() { last } else { format!("{} and {last}", parts.join(", ")) };
            sentences.push(format!("While plugged in, {list}."));
        }
        if to(Time::Lock).is_some_and(|new| self.battery_off.is_some_and(|off| off < new)) {
            sentences.push("On battery the screen can turn off before the computer locks.".into());
        }
        let title = if to(Time::Lock).is_some() { "Lock later to make room" } else { "Change times to make room" };
        Some((title, sentences.join(" ")))
    }
}

impl Fit {
    pub fn text(&self) -> String {
        let when = |what: Time, at: u32| match what {
            Time::Lock => format!("This computer locks after {}", with_unit(at)),
            Time::Sleep => format!("This computer sleeps after {}", with_unit(at)),
            Time::Off | Time::Dim => format!("The screen turns off after {}", with_unit(at)),
        };
        match *self {
            Fit::Next(what, at) => format!("{}.", when(what, at)),
            Fit::Blocked(what, at) => format!("{}, so the screen saver will not show.", when(what, at)),
            Fit::Dimmed(at) => format!("The screen dims after {}, so the screen saver starts dimmed.", with_unit(at)),
            Fit::Alone => String::new(),
        }
    }
}

/// Why times could not be moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    /// Everything is as it was.
    Undone,
    /// Some time could not be set back either.
    Partly,
}

impl Failed {
    pub fn text(self) -> &'static str {
        match self {
            Failed::Undone => "Couldn't change the times. Nothing was changed.",
            Failed::Partly => "Couldn't change all the times. Check Screen locking and Sleep in System Settings.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    time: Time,
    /// What the person's own file held, if anything.
    before: Option<String>,
    now: String,
}

/// One written number: digits, a dot, a sign. Anything else in the record is not ours.
fn number(text: &str) -> Option<String> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b'-')).then(|| text.to_string())
}

fn read_record(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| {
            let [name, before, now] = line.split(' ').collect::<Vec<_>>()[..] else { return None };
            Some(Entry {
                time: TIMES.into_iter().find(|t| t.name() == name)?,
                before: if before == "-" { None } else { Some(number(before)?) },
                now: number(now)?,
            })
        })
        .collect()
}

/// KDE's settings files, through KDE's own two programs.
pub struct Kde {
    /// Another settings folder, for tests; the person's own otherwise.
    home: Option<PathBuf>,
    /// The program that writes, and what stands before its arguments.
    writer: Vec<String>,
    record: PathBuf,
}

impl Kde {
    pub fn user() -> Kde {
        let home = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| gtk4::glib::home_dir().join(".config"), PathBuf::from);
        Kde { home: None, writer: vec!["kwriteconfig6".into()], record: home.join("nizho/screen-saver-times") }
    }

    fn command(&self, program: &str) -> Command {
        let mut c = Command::new(program);
        c.current_dir("/");
        if let Some(home) = &self.home {
            c.env("XDG_CONFIG_HOME", home);
        }
        c
    }

    fn get(&self, file: &str, groups: &[&str], key: &str, own_file_only: bool) -> Option<String> {
        let mut c = self.command("kreadconfig6");
        if own_file_only {
            c.env("XDG_CONFIG_DIRS", "/nonexistent");
        }
        c.args(["--file", file]);
        groups.iter().for_each(|g| { c.args(["--group", g]); });
        let out = c.args(["--key", key]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (out.status.success() && !text.is_empty()).then_some(text)
    }

    /// Writes a value, or takes the key out, and reads it back: a value the administrator has fixed stays.
    fn put(&self, time: Time, value: Option<&str>) -> bool {
        let (file, groups, key) = time.place();
        let mut c = self.command(&self.writer[0]);
        c.args(&self.writer[1..]).args(["--file", file]);
        groups.iter().for_each(|g| { c.args(["--group", g]); });
        c.args(["--key", key]);
        match value {
            Some(v) => c.arg(v),
            None => c.args(["--delete", ""]),
        };
        c.output().is_ok_and(|o| o.status.success()) && self.get(file, groups, key, true).as_deref() == value
    }

    fn own(&self, time: Time) -> Option<String> {
        let (file, groups, key) = time.place();
        self.get(file, groups, key, true)
    }

    /// The times in use, with KDE's defaults for what is not set. `sleeps` is KDE's default for automatic
    /// sleep: off in a virtual machine and on a computer that cannot sleep.
    pub fn times(&self, sleeps: bool) -> Times {
        let seconds = |groups: &[&str], key: &str, default: u32| {
            let v = self.get("powerdevilrc", groups, key, false).and_then(|v| v.parse::<i64>().ok()).unwrap_or(i64::from(default));
            u32::try_from(v).ok().filter(|v| *v > 0)
        };
        let on = |file: &str, groups: &[&str], key: &str| {
            self.get(file, groups, key, false).is_none_or(|v| !matches!(v.to_lowercase().as_str(), "false" | "off" | "no" | "0"))
        };
        const AC: [&str; 2] = ["AC", "Display"];
        const BATTERY: [&str; 2] = ["Battery", "Display"];
        const SLEEP: [&str; 2] = ["AC", "SuspendAndShutdown"];
        let lock = self.get("kscreenlockerrc", &["Daemon"], "Timeout", false).and_then(|v| v.parse::<f64>().ok()).unwrap_or(5.0);
        let action = self.get("powerdevilrc", &SLEEP, "AutoSuspendAction", false).and_then(|v| v.parse::<u32>().ok());
        Times {
            lock: on("kscreenlockerrc", &["Daemon"], "Autolock").then_some((lock * 60.0).round() as u32).filter(|t| *t > 0),
            dim: on("powerdevilrc", &AC, "DimDisplayWhenIdle").then(|| seconds(&AC, "DimDisplayIdleTimeoutSec", 300)).flatten(),
            off: on("powerdevilrc", &AC, "TurnOffDisplayWhenIdle").then(|| seconds(&AC, "TurnOffDisplayIdleTimeoutSec", 600)).flatten(),
            sleep: action.map_or(sleeps, |a| a != 0).then(|| seconds(&SLEEP, "AutoSuspendIdleTimeoutSec", 900)).flatten(),
            battery_off: on("powerdevilrc", &BATTERY, "TurnOffDisplayWhenIdle").then(|| seconds(&BATTERY, "TurnOffDisplayIdleTimeoutSec", 300)).flatten(),
        }
    }

    /// Minutes without use until the screen locks; `Some(None)` when it does not lock by itself. None when KDE's
    /// program cannot say.
    pub fn locks_after(&self) -> Option<Option<f64>> {
        self.command("kreadconfig6").args(["--file", "kscreenlockerrc", "--group", "Daemon", "--key", "Timeout"]).output().ok().filter(|o| o.status.success())?;
        let set = |key: &str| self.get("kscreenlockerrc", &["Daemon"], key, false);
        if set("Autolock").is_some_and(|v| matches!(v.to_lowercase().as_str(), "false" | "off" | "no" | "0")) {
            return Some(None);
        }
        let minutes: f64 = set("Timeout").map_or(Some(5.0), |v| v.parse().ok())?;
        minutes.is_finite().then_some((minutes > 0.0).then_some(minutes))
    }

    fn entries(&self) -> Vec<Entry> {
        std::fs::read_to_string(&self.record).map(|t| read_record(&t)).unwrap_or_default()
    }

    fn save(&self, entries: &[Entry]) -> bool {
        if entries.is_empty() {
            return match std::fs::remove_file(&self.record) {
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
                Ok(()) => true,
            };
        }
        let text: String = entries.iter().map(|e| format!("{} {} {}\n", e.time.name(), e.before.as_deref().unwrap_or("-"), e.now)).collect();
        self.record.parent().is_none_or(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&self.record, text).is_ok()
    }

    /// Some time still holds what the button wrote.
    pub fn changed(&self) -> bool {
        self.entries().iter().any(|e| self.own(e.time).as_deref() == Some(e.now.as_str()))
    }

    /// Makes room for `choice`, if the times are still the `shown` ones, which is what the row said it would
    /// change. Otherwise nothing is written: a time made longer elsewhere meanwhile is not shortened.
    pub fn make_room_as_shown(&self, shown: &Times, sleeps: bool, choice: u32) -> Result<(), Failed> {
        if self.times(sleeps) != *shown {
            return Ok(());
        }
        self.make_room(shown, choice)
    }

    /// Makes room for `choice`. Nothing is written when the record of the earlier times cannot be.
    fn make_room(&self, times: &Times, choice: u32) -> Result<(), Failed> {
        let old = self.entries();
        // What this press changes, with what is there now.
        let steps: Vec<Entry> = times.moved(choice).into_iter()
            .map(|(time, to)| Entry { time, before: self.own(time), now: time.stored(to) })
            .collect();
        // Times that still hold what an earlier press wrote stay in the record, and a time that moves again
        // keeps what it had before the first press: that is what "Put back" promises.
        let ours = |e: &&Entry| self.own(e.time).as_deref() == Some(e.now.as_str());
        let mut entries: Vec<Entry> = old.iter().filter(ours).cloned().collect();
        for step in &steps {
            match entries.iter_mut().find(|e| e.time == step.time) {
                Some(e) => e.now = step.now.clone(),
                None => entries.push(step.clone()),
            }
        }
        // A value of another shape could not be put back as it was.
        if entries.iter().any(|e| e.before.as_deref().is_some_and(|b| number(b).is_none())) || !self.save(&entries) {
            return Err(Failed::Undone);
        }
        let done = steps.iter().take_while(|e| self.put(e.time, Some(&e.now))).count();
        if done == steps.len() {
            return Ok(());
        }
        // Only this press is undone. What an earlier one changed was wanted, and stays.
        let mut undone = true;
        for step in &steps {
            if self.own(step.time) != step.before && !self.put(step.time, step.before.as_deref()) {
                undone = false;
            }
        }
        Err(if undone && self.save(&old) { Failed::Undone } else { Failed::Partly })
    }

    /// Puts the earlier times back where ours are still in place, and forgets the rest. False when one could
    /// not be written; it then stays in the record.
    pub fn put_back(&self) -> bool {
        let mut left = self.entries();
        left.retain(|e| self.own(e.time).as_deref() == Some(e.now.as_str()) && !self.put(e.time, e.before.as_deref()));
        self.save(&left) && left.is_empty()
    }
}

/// KDE's own default for automatic sleep on this computer.
pub fn sleeps_by_default() -> bool {
    let vm = Command::new("systemd-detect-virt").args(["--quiet", "--vm"]).status().is_ok_and(|s| s.success());
    let can = Command::new("busctl")
        .args(["call", "--system", "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "CanSuspend"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("\"yes\""));
    // Without an answer, assume it sleeps: the page then names a sleep time that may not come.
    !vm && can.unwrap_or(true)
}

/// What KDE's own pages do on Apply, so the new times count without signing out.
pub fn reload() {
    for (to, path, method) in [
        ("org.kde.screensaver", "/ScreenSaver", "org.kde.screensaver.configure"),
        ("org.kde.Solid.PowerManagement", "/org/kde/Solid/PowerManagement", "org.kde.Solid.PowerManagement.refreshStatus"),
    ] {
        let dest = format!("--dest={to}");
        if !crate::run_ok("dbus-send", &["--session", "--type=method_call", &dest, path, method]) {
            eprintln!("nizho-settings: {method} could not be called");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULTS: Times = Times { lock: Some(300), dim: Some(300), off: Some(600), sleep: Some(900), battery_off: Some(300) };

    fn m(n: u32) -> u32 {
        n * 60
    }

    #[test]
    fn the_table_of_the_plan_from_kdes_defaults() {
        assert!(DEFAULTS.moved(m(3)).is_empty());
        let rows = [(5, 10, 11, None), (10, 15, 16, Some(25)), (15, 20, 21, Some(30)), (20, 25, 26, Some(35)), (25, 30, 31, Some(40)), (30, 35, 36, Some(45))];
        for (choice, lock, off, sleep) in rows {
            let mut want = vec![(Time::Lock, m(lock)), (Time::Dim, m(lock)), (Time::Off, m(off))];
            want.extend(sleep.map(|s| (Time::Sleep, m(s))));
            assert_eq!(DEFAULTS.moved(m(choice)), want, "{choice}");
        }
    }

    #[test]
    fn no_time_ever_gets_shorter_and_what_is_off_stays_off() {
        for choice in [3, 5, 10, 15, 20, 25, 30].map(m) {
            for lock in [None, Some(60), Some(150), Some(m(5)), Some(m(60))] {
                for off in [None, Some(60), Some(m(10)), Some(m(90))] {
                    for sleep in [None, Some(60), Some(m(16)), Some(m(120))] {
                        for dim in [None, Some(30), Some(m(12)), Some(m(80))] {
                            let t = Times { lock, dim, off, sleep, battery_off: None };
                            let moved = t.moved(choice);
                            let mut after = t;
                            for (what, to) in &moved {
                                let slot = match what { Time::Lock => &mut after.lock, Time::Dim => &mut after.dim, Time::Off => &mut after.off, Time::Sleep => &mut after.sleep };
                                assert!(slot.expect("only what is on") < *to, "{t:?} {what:?}");
                                *slot = Some(*to);
                            }
                            // The button always does what it says: room, and a bright start.
                            assert!(matches!(after.fit(choice), Fit::Next(..) | Fit::Alone), "{t:?} {choice} -> {after:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_line_under_the_choice() {
        let text = |t: Times, choice: u32| t.fit(m(choice)).text();
        assert_eq!(text(DEFAULTS, 3), "This computer locks after 5 minutes.");
        assert_eq!(text(DEFAULTS, 5), "This computer locks after 5 minutes, so the screen saver will not show.");
        let no_lock = Times { lock: None, ..DEFAULTS };
        assert_eq!(text(no_lock, 3), "The screen turns off after 10 minutes.");
        assert_eq!(text(no_lock, 5), "The screen dims after 5 minutes, so the screen saver starts dimmed.");
        assert_eq!(text(no_lock, 10), "The screen turns off after 10 minutes, so the screen saver will not show.");
        let only_sleep = Times { lock: None, dim: None, off: None, ..DEFAULTS };
        assert_eq!(text(only_sleep, 10), "This computer sleeps after 15 minutes.");
        assert_eq!(text(only_sleep, 15), "This computer sleeps after 15 minutes, so the screen saver will not show.");
        assert_eq!(text(Times::default(), 30), "");
        assert_eq!(text(Times { lock: Some(150), ..DEFAULTS }, 3), "This computer locks after 2.5 minutes, so the screen saver will not show.");
        assert_eq!(text(Times { lock: Some(60), ..DEFAULTS }, 3), "This computer locks after 1 minute, so the screen saver will not show.");
    }

    #[test]
    fn the_offer_names_only_what_changes() {
        assert_eq!(DEFAULTS.offer(m(3)), None);
        let (title, text) = DEFAULTS.offer(m(10)).unwrap();
        assert_eq!(title, "Lock later to make room");
        assert_eq!(text, "Locks after 15 minutes instead of 5, also on battery. While plugged in, the screen dims after 15 minutes, turns off after 16 and the computer sleeps after 25. On battery the screen can turn off before the computer locks.");
        // No automatic sleep, as in a virtual machine: sleep is not mentioned.
        let (_, text) = Times { sleep: None, battery_off: Some(m(60)), ..DEFAULTS }.offer(m(10)).unwrap();
        assert_eq!(text, "Locks after 15 minutes instead of 5, also on battery. While plugged in, the screen dims after 15 minutes and turns off after 16.");
        let (title, text) = Times { lock: None, dim: None, ..DEFAULTS }.offer(m(10)).unwrap();
        assert_eq!((title, text.as_str()), ("Change times to make room", "While plugged in, the screen turns off after 16 minutes and the computer sleeps after 25."));
        let (title, text) = Times { lock: Some(m(12)), off: Some(m(60)), sleep: None, ..DEFAULTS }.offer(m(10)).unwrap();
        assert_eq!((title, text.as_str()), ("Change times to make room", "While plugged in, the screen dims after 15 minutes."));
    }

    #[test]
    fn a_strange_record_is_left_out() {
        let ok = Entry { time: Time::Lock, before: None, now: "15".into() };
        assert_eq!(read_record("lock - 15\n"), [ok.clone()]);
        assert_eq!(read_record("lock - 15\nnap 1 2\ndim 5\noff x 9\nsleep 900 $(x)\n\n"), [ok]);
    }

    /// Real KDE programs on a settings folder of their own.
    struct Desk(PathBuf);

    impl Desk {
        fn new(name: &str) -> Option<Desk> {
            if Command::new("kwriteconfig6").arg("--version").output().is_err() {
                eprintln!("skipped: no kwriteconfig6");
                return None;
            }
            let dir = std::env::temp_dir().join(format!("nizho-saver-times-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Some(Desk(dir))
        }
        fn kde(&self) -> Kde {
            Kde { home: Some(self.0.clone()), writer: vec!["kwriteconfig6".into()], record: self.0.join("nizho/screen-saver-times") }
        }
        /// A writer that fails at the `n`th call and, when `after` is false, at every later one too.
        fn failing(&self, n: u32, after: bool) -> Kde {
            let count = self.0.join("count");
            let script = format!(
                "n=$(($(cat '{0}' 2>/dev/null || echo 0) + 1)); echo $n > '{0}'; [ $n {1} {n} ] || exit 1; exec kwriteconfig6 \"$@\"",
                count.display(), if after { "-ne" } else { "-lt" });
            let _ = std::fs::remove_file(&count);
            Kde { writer: ["sh", "-c", &script, "sh"].map(String::from).to_vec(), ..self.kde() }
        }
        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.0.join(name), text).unwrap();
        }
        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.0.join(name)).unwrap_or_default()
        }
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const POWER: &str = "[AC][Display]\nTurnOffDisplayIdleTimeoutSec=480\n\n[Battery][Display]\nTurnOffDisplayIdleTimeoutSec=120\n\n[LowBattery][SuspendAndShutdown]\nAutoSuspendIdleTimeoutSec=60\n";

    #[test]
    fn reading_changes_nothing_and_what_is_not_set_is_kdes_default() {
        let Some(desk) = Desk::new("read") else { return };
        assert_eq!(desk.kde().times(true), DEFAULTS);
        assert_eq!(desk.kde().times(false).sleep, None);
        assert!(!desk.kde().changed());
        desk.write("kscreenlockerrc", "[Daemon]\nTimeout=2.5\n");
        desk.write("powerdevilrc", "[AC][Display]\nDimDisplayWhenIdle=false\nTurnOffDisplayWhenIdle=false\n[AC][SuspendAndShutdown]\nAutoSuspendAction=0\n[Battery][Display]\nTurnOffDisplayIdleTimeoutSec=120\n");
        let before = (desk.read("kscreenlockerrc"), desk.read("powerdevilrc"));
        assert_eq!(desk.kde().times(true), Times { lock: Some(150), dim: None, off: None, sleep: None, battery_off: Some(120) });
        assert_eq!(before, (desk.read("kscreenlockerrc"), desk.read("powerdevilrc")));
        desk.write("kscreenlockerrc", "[Daemon]\nAutolock=false\n");
        assert_eq!(desk.kde().times(true).lock, None);
    }

    #[test]
    fn the_time_shown_beside_screen_locking_is_never_a_guess() {
        let Some(desk) = Desk::new("shown") else { return };
        let kde = desk.kde();
        assert_eq!(kde.locks_after(), Some(Some(5.0)), "KDE's own time when nothing is set");
        for (own, want) in [("[Daemon]\nTimeout=15\n", Some(Some(15.0))), ("[Daemon]\nTimeout=0.5\n", Some(Some(0.5))), ("[Daemon]\nAutolock=false\nTimeout=15\n", Some(None)),
                            ("[Daemon]\nTimeout=0\n", Some(None)), ("[Daemon]\nTimeout=soon\n", None)] {
            desk.write("kscreenlockerrc", own);
            assert_eq!(kde.locks_after(), want, "{own}");
        }
    }

    #[test]
    fn times_move_and_come_back() {
        let Some(desk) = Desk::new("back") else { return };
        desk.write("powerdevilrc", POWER);
        let kde = desk.kde();
        assert_eq!(kde.make_room(&kde.times(true), m(10)), Ok(()));
        assert!(kde.changed());
        assert_eq!(kde.times(true), Times { lock: Some(m(15)), dim: Some(m(15)), off: Some(m(16)), sleep: Some(m(25)), battery_off: Some(120) });
        let changed = desk.read("powerdevilrc");
        assert!(changed.contains("[Battery][Display]\nTurnOffDisplayIdleTimeoutSec=120\n") && changed.contains("[LowBattery][SuspendAndShutdown]\nAutoSuspendIdleTimeoutSec=60\n"), "{changed}");
        assert!(kde.put_back());
        assert!(!kde.changed() && !kde.record.exists());
        // The key that had a value has it again; the ones that were not set are gone.
        let restored = desk.read("powerdevilrc");
        assert!(restored.contains("[AC][Display]\nTurnOffDisplayIdleTimeoutSec=480\n"), "{restored}");
        assert!(!restored.contains("DimDisplayIdleTimeoutSec") && !restored.contains("=1500"), "{restored}");
        assert!(!desk.read("kscreenlockerrc").contains("Timeout"));
    }

    /// Press, a shorter time set in System Settings, press again: "Put back" still knows the first times.
    #[test]
    fn a_second_change_keeps_the_oldest_before() {
        let Some(desk) = Desk::new("twice") else { return };
        let kde = desk.kde();
        kde.make_room(&kde.times(true), m(10)).unwrap();
        assert!(kde.put(Time::Dim, Some("120")) && kde.put(Time::Off, Some("240")));
        kde.make_room(&kde.times(true), m(10)).unwrap();
        assert!(kde.put_back());
        // The lock and the sleep as before the first press; what the person set in between as they set it.
        assert_eq!(kde.times(true), Times { dim: Some(120), off: Some(240), ..DEFAULTS });

        // The same time moved twice.
        kde.make_room(&kde.times(true), m(10)).unwrap();
        kde.make_room(&kde.times(true), m(20)).unwrap();
        assert_eq!(kde.times(true).lock, Some(m(25)));
        assert!(kde.put_back());
        assert_eq!(kde.times(true), Times { dim: Some(120), off: Some(240), ..DEFAULTS });

        // A second press that fails leaves what the first one did, and still knows how to undo it.
        kde.make_room(&kde.times(true), m(10)).unwrap();
        let before = kde.times(true);
        let failing = desk.failing(2, true);
        assert_eq!(failing.make_room(&failing.times(true), m(20)), Err(Failed::Undone));
        assert_eq!(kde.times(true), before);
        assert!(kde.changed() && kde.put_back());
        assert_eq!(kde.times(true).lock, DEFAULTS.lock);
    }

    #[test]
    fn a_time_changed_in_between_stays() {
        let Some(desk) = Desk::new("between") else { return };
        let kde = desk.kde();
        kde.make_room(&kde.times(true), m(10)).unwrap();
        assert!(kde.put(Time::Lock, Some("7")));
        assert!(kde.put_back());
        assert_eq!(kde.times(true), Times { lock: Some(m(7)), ..DEFAULTS });
        assert!(!kde.record.exists());
    }

    #[test]
    fn a_time_changed_since_the_row_was_drawn_is_not_touched() {
        let Some(desk) = Desk::new("stale") else { return };
        let kde = desk.kde();
        let shown = kde.times(true);
        assert!(kde.put(Time::Lock, Some("60")));
        assert_eq!(kde.make_room_as_shown(&shown, true, m(10)), Ok(()));
        assert_eq!(kde.times(true), Times { lock: Some(m(60)), ..DEFAULTS });
        assert!(!kde.changed());
        // Drawn again, the button does what the row now says, and no time gets shorter.
        assert_eq!(kde.make_room_as_shown(&kde.times(true), true, m(10)), Ok(()));
        assert_eq!(kde.times(true).lock, Some(m(60)));
    }

    #[test]
    fn a_failure_at_any_write_undoes_the_others() {
        let Some(desk) = Desk::new("fail") else { return };
        for n in 1..=4 {
            let kde = desk.failing(n, true);
            assert_eq!(kde.make_room(&kde.times(true), m(10)), Err(Failed::Undone), "write {n}");
            assert_eq!(kde.times(true), DEFAULTS, "write {n}");
            assert!(!kde.changed());
        }
        // Nothing can be written from the third call on: the two before it cannot be undone, and stay known.
        let kde = desk.failing(3, false);
        assert_eq!(kde.make_room(&kde.times(true), m(10)), Err(Failed::Partly));
        assert!(kde.changed());
        assert!(desk.kde().put_back(), "the next try puts them back");
        assert_eq!(kde.times(true), DEFAULTS);
    }

    #[test]
    fn without_a_record_nothing_is_changed() {
        let Some(desk) = Desk::new("record") else { return };
        let kde = Kde { record: PathBuf::from("/proc/nizho/none"), ..desk.kde() };
        assert_eq!(kde.make_room(&kde.times(true), m(10)), Err(Failed::Undone));
        assert_eq!(desk.kde().times(true), DEFAULTS);
    }
}
