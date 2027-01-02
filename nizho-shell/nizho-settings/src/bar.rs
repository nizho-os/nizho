//! The top bar's hiding and when Crest is there, for the Desktop page.
//!
//! How a bar hides is Plasma's own panel setting, and only the bar itself changes it, from inside
//! plasmashell (desktop/plasma-statuspill, BarChoice). This leaves a file whose name says what is wanted
//! and reads what each bar says is in use. No desktop script: reading or writing a panel that has no view,
//! from a script, can crash plasmashell. (nizho-panels only asks which screens have one and makes one that
//! is missing, as at every sign-in.)

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What the Nizho top bars do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    Shown,
    /// While a window fills the screen (maximised or full screen): the status pill keeps that rule.
    Hidden,
    /// Set in Plasma's panel settings: not one of the two choices here.
    AutoHide,
    GoBelow,
    /// The screens do not have the same.
    Differs,
}

/// Where the bars hear a choice, where they say what is in use, and Crest's own file.
#[derive(Debug, Clone)]
pub struct Places {
    pub ask: PathBuf,
    pub state: PathBuf,
    pub crest: PathBuf,
}

pub fn places() -> Places {
    let config = gtk4::glib::user_config_dir();
    Places { ask: config.join("nizho-bar"), state: gtk4::glib::user_runtime_dir().join("nizho-bar"), crest: config.join("nizhocrestrc") }
}

fn safe(screen: &str) -> String {
    screen.chars().map(|c| if c.is_ascii_alphanumeric() || "_.-".contains(c) { c } else { '_' }).collect()
}

/// What the bars on these screens say. None when no Nizho bar says anything.
pub fn read(state: &Path, screens: &[String]) -> Option<Bar> {
    let mut found = None;
    for screen in screens {
        let Ok(word) = std::fs::read_to_string(state.join(format!("is-{}", safe(screen)))) else { continue };
        let bar = match word.trim() {
            "none" => Bar::Shown,
            "dodgewindows" => Bar::Hidden,
            "autohide" => Bar::AutoHide,
            "windowsgobelow" => Bar::GoBelow,
            _ => continue,
        };
        found = Some(match found { Some(other) if other != bar => Bar::Differs, _ => bar });
    }
    found
}

/// The number of a new choice: the time now, or one more than the highest in the folder when the clock is
/// behind that. A choice made while the clock was ahead must not outrank the next one. Numbers more than
/// a day ahead are not counted, as in the bar (BarChoice.js).
fn number(dir: &Path, now_ms: u128) -> u128 {
    let mut next = now_ms;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(rest) = name.strip_prefix("all-").or_else(|| name.strip_prefix("screen-")) else { continue };
        let Some((digits, _)) = rest.split_once('-') else { continue };
        if digits.len() != 13 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let n: u128 = digits.parse().unwrap_or(0);
        if n <= now_ms + 86_400_000 && n >= next {
            next = n + 1;
        }
    }
    next
}

/// Leave the choice for every bar. Older ones, and Crest's "Show top bar", give way to it.
pub fn ask(dir: &Path, hidden: bool, now_ms: u128) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = format!("all-{}-{}", number(dir, now_ms), if hidden { "hidden" } else { "shown" });
    std::fs::write(dir.join(&name), "")?;
    for entry in std::fs::read_dir(dir)?.flatten() {
        let old = entry.file_name();
        let old = old.to_string_lossy();
        if old != name && (old.starts_with("all-") || old.starts_with("screen-")) {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(dir.join(name))
}

/// Ask, then wait for the bars to say they are so. False when they do not.
pub fn set(places: &Places, screens: &[String], hidden: bool, wait: Duration) -> bool {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let Ok(asked) = ask(&places.ask, hidden, now) else { return false };
    let want = if hidden { Bar::Hidden } else { Bar::Shown };
    let until = Instant::now() + wait;
    loop {
        if read(&places.state, screens) == Some(want) {
            return true;
        }
        if Instant::now() >= until {
            // Said to have failed, so it must not be applied when the desktop starts again.
            let _ = std::fs::remove_file(asked);
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The program that puts the bars on the screens; it also says where there is none.
const PANELS: &str = "/usr/libexec/nizho-panels";

/// "1 2": one of the two screens has no bar.
fn counted(text: &str) -> Option<(u32, u32)> {
    let (none, all) = text.trim().split_once(' ')?;
    let (none, all) = (none.parse().ok()?, all.parse().ok()?);
    (all > 0 && none <= all).then_some((none, all))
}

/// Screens with no bar, and all screens. The bars' own files cannot say it: a deleted bar leaves its file.
pub fn missing() -> Option<(u32, u32)> {
    let out = std::process::Command::new(PANELS).arg("--missing").output().ok()?;
    counted(&String::from_utf8_lossy(&out.stdout))
}

pub fn bring_back() -> bool {
    std::process::Command::new(PANELS).arg("--back").status().is_ok_and(|s| s.success())
}

/// Does a push at the top edge open Crest now? Only when Crest says it takes the push and the dots hold a
/// bar's edge: in Meeting mode, or after either stopped, the push brings the bar.
pub fn push_opens(takes: Option<bool>, bars: Option<Vec<String>>) -> bool {
    takes == Some(true) && bars.is_some_and(|bars| !bars.is_empty())
}

/// What is in force, asked of Crest and of the dots on the session bus. No answer counts as no.
pub fn crest_takes_push() -> bool {
    use gtk4::gio;
    use gtk4::glib::prelude::*;
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else { return false };
    let get = |name: &str, path: &str, prop: &str| {
        bus.call_sync(Some(name), path, "org.freedesktop.DBus.Properties", "Get", Some(&(name, prop).to_variant()), None,
            gio::DBusCallFlags::NO_AUTO_START, 300, gio::Cancellable::NONE)
            .ok().and_then(|reply| reply.child_value(0).as_variant())
    };
    let takes = get("org.nizho.Crest", "/Crest", "TakesPush").and_then(|v| v.get::<bool>());
    let bars = get("org.nizho.PrivacyIndicator", "/org/nizho/PrivacyIndicator", "Bars").and_then(|v| v.get::<Vec<String>>());
    push_opens(takes, bars)
}

/// The value of a key in Crest's file; the last one counts, as for Crest.
fn value<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut general = true;
    let mut found = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            general = line == "[General]";
        } else if let Some((key, value)) = line.split_once('=') {
            if general && key.trim() == name {
                found = Some(value.trim());
            }
        }
    }
    found
}

/// Does Crest's file say Rest=always? Anything else is "only while something plays".
pub fn rest_always(text: &str) -> bool {
    value(text, "Rest") == Some("always")
}

/// Does Crest's first page show the last thing copied? Only when the file says so.
pub fn copied_on_home(text: &str) -> bool {
    value(text, "HomeClipboard") == Some("true")
}

/// The file with one key set, everything else as it was.
fn with(text: &str, name: &str, value: &str) -> String {
    let line = format!("{name}={value}");
    let mut out: Vec<String> = Vec::new();
    let (mut general, mut done) = (true, false);
    for old in text.lines() {
        let trimmed = old.trim();
        if trimmed.starts_with('[') {
            general = trimmed == "[General]";
        } else if general && trimmed.split_once('=').is_some_and(|(k, _)| k.trim() == name) {
            if !done {
                out.push(line.clone());
                done = true;
            }
            continue;
        }
        out.push(old.to_string());
    }
    if !done {
        match out.iter().position(|l| l.trim() == "[General]") {
            Some(at) => out.insert(at + 1, line),
            None => {
                out.insert(0, "[General]".to_string());
                out.insert(1, line);
            }
        }
    }
    out.join("\n") + "\n"
}

pub fn rest_set(file: &Path, always: bool) -> bool {
    set_key(file, "Rest", if always { "always" } else { "playing" })
}

pub fn copied_on_home_set(file: &Path, on: bool) -> bool {
    set_key(file, "HomeClipboard", if on { "true" } else { "false" })
}

fn set_key(file: &Path, name: &str, value: &str) -> bool {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(_) => return false,
    };
    let write = || -> io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(file, with(&text, name, value))
    };
    write().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nizho-bar-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }
    fn screens(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_page_shows_what_the_bars_say_is_in_use() {
        let d = tmp("read");
        let both = screens(&["DP-1", "HDMI-A-1"]);
        assert_eq!(read(&d, &both), None, "no Nizho bar says anything");
        std::fs::write(d.join("is-DP-1"), "none").unwrap();
        assert_eq!(read(&d, &both), Some(Bar::Shown));
        std::fs::write(d.join("is-HDMI-A-1"), "dodgewindows").unwrap();
        assert_eq!(read(&d, &both), Some(Bar::Differs));
        std::fs::write(d.join("is-DP-1"), "dodgewindows").unwrap();
        assert_eq!(read(&d, &both), Some(Bar::Hidden));
        assert_eq!(read(&d, &screens(&["eDP-1"])), None, "a screen that is gone does not count");
        std::fs::write(d.join("is-DP-1"), "autohide").unwrap();
        assert_eq!(read(&d, &screens(&["DP-1"])), Some(Bar::AutoHide), "a change made in Plasma is shown as it is");
    }

    #[test]
    fn the_count_of_screens_without_a_bar() {
        assert_eq!(counted("1 2\n"), Some((1, 2)));
        for bad in ["", "1", "0 0", "3 2", "error 1"] {
            assert_eq!(counted(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_choice_is_a_file_name_and_takes_the_place_of_older_ones() {
        let d = tmp("ask");
        std::fs::write(d.join("screen-5-shown-DP-1"), "").unwrap();
        std::fs::write(d.join("keep"), "").unwrap();
        ask(&d, true, 100).unwrap();
        ask(&d, false, 101).unwrap();
        assert_eq!(names(&d), ["all-101-shown", "keep"]);
    }

    #[test]
    fn a_choice_made_after_the_clock_was_set_back_is_still_the_newest() {
        let d = tmp("clock");
        let now = 1_700_000_000_000;
        std::fs::write(d.join("screen-1700019800000-shown-DP-1"), "").unwrap();
        ask(&d, false, now).unwrap();
        assert_eq!(names(&d), ["all-1700019800001-shown"], "above the one from the clock that was ahead");
        std::fs::write(d.join("all-1700086400002-hidden"), "").unwrap();
        std::fs::write(d.join("all-99999999999999-hidden"), "").unwrap();
        ask(&d, true, now).unwrap();
        assert_eq!(names(&d), ["all-1700019800002-hidden"], "a number more than a day ahead is not counted");
    }

    #[test]
    fn a_change_no_bar_takes_up_is_not_reported_as_done() {
        let d = tmp("set");
        let places = Places { ask: d.join("ask"), state: d.join("state"), crest: d.join("rc") };
        assert!(!set(&places, &screens(&["DP-1"]), true, Duration::from_millis(100)));
        assert!(names(&places.ask).is_empty(), "the choice that was not taken up does not wait for the next start");
        std::fs::create_dir_all(&places.state).unwrap();
        std::fs::write(places.state.join("is-DP-1"), "dodgewindows").unwrap();
        assert!(set(&places, &screens(&["DP-1"]), true, Duration::from_millis(100)));
    }

    #[test]
    fn a_push_opens_crest_only_while_crest_and_the_dots_say_so() {
        let bars = || Some(vec!["DP-1".to_string()]);
        assert!(push_opens(Some(true), bars()));
        assert!(!push_opens(Some(false), bars()), "Meeting mode, or Crest covered");
        assert!(!push_opens(None, bars()), "Crest is not on the bus");
        assert!(!push_opens(Some(true), None), "the dots are not on the bus: the edge stays Plasma's");
        assert!(!push_opens(Some(true), Some(vec![])), "the dots know no bar");
    }

    #[test]
    fn crests_file_keeps_everything_else() {
        assert!(!rest_always(""));
        assert!(!rest_always("[General]\nRest=sometimes\n"));
        assert_eq!(with("", "Rest", "always"), "[General]\nRest=always\n");
        let old = "[General]\nHomeClipboard=true\nRest=playing\n\n[Other]\nRest=x\n";
        let new = with(old, "Rest", "always");
        assert_eq!(new, "[General]\nHomeClipboard=true\nRest=always\n\n[Other]\nRest=x\n");
        assert!(rest_always(&new));
        assert_eq!(with("[General]\nHomeClipboard=true\n", "Rest", "playing"), "[General]\nRest=playing\nHomeClipboard=true\n");
        let d = tmp("rest");
        assert!(rest_set(&d.join("sub/rc"), true));
        assert!(rest_always(&std::fs::read_to_string(d.join("sub/rc")).unwrap()));
        // the last thing copied: off until somebody turns it on
        assert!(!copied_on_home("") && !copied_on_home("[General]\nHomeClipboard=\n") && !copied_on_home("[Other]\nHomeClipboard=true\n"));
        assert!(copied_on_home_set(&d.join("sub/rc"), true));
        let text = std::fs::read_to_string(d.join("sub/rc")).unwrap();
        assert!(copied_on_home(&text) && rest_always(&text), "{text}");
        assert!(copied_on_home_set(&d.join("sub/rc"), false));
        assert_eq!(std::fs::read_to_string(d.join("sub/rc")).unwrap(), "[General]\nHomeClipboard=false\nRest=always\n");
    }
}
