//! What touchpad swipes do: the words Settings writes to kwinrc `[NizhoGestures]` and the KWin
//! plugin reads (desktop/kwin-gestures/decision.h has the same list), and what the touchpad can do.
//! No KWin and no GTK in here.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

pub const WAYS: [Way; 4] = [Way::Up, Way::Down, Way::Left, Way::Right];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ShowWindows,
    ShowDesktop,
    Maximise,
    Minimise,
    DesktopGrid,
    NextDesktop,
    PreviousDesktop,
    NextApp,
    PreviousApp,
    Launcher,
    VolumeUp,
    VolumeDown,
    PlayPause,
    NextTrack,
    PreviousTrack,
    Nothing,
}

/// Each action, its word in kwinrc and what people read.
pub const ACTIONS: [(Action, &str, &str); 16] = [
    (Action::ShowWindows, "ShowWindows", "Show all windows"),
    (Action::ShowDesktop, "ShowDesktop", "Show the desktop"),
    (Action::Maximise, "Maximise", "Maximise"),
    (Action::Minimise, "Minimise", "Minimise"),
    (Action::DesktopGrid, "DesktopGrid", "Desktop grid"),
    (Action::NextDesktop, "NextDesktop", "Next desktop"),
    (Action::PreviousDesktop, "PreviousDesktop", "Previous desktop"),
    (Action::NextApp, "NextApp", "Next app"),
    (Action::PreviousApp, "PreviousApp", "Previous app"),
    (Action::Launcher, "Launcher", "Open the launcher"),
    (Action::VolumeUp, "VolumeUp", "Volume up"),
    (Action::VolumeDown, "VolumeDown", "Volume down"),
    (Action::PlayPause, "PlayPause", "Play or pause"),
    (Action::NextTrack, "NextTrack", "Next track"),
    (Action::PreviousTrack, "PreviousTrack", "Previous track"),
    (Action::Nothing, "Nothing", "Nothing"),
];

impl Action {
    pub fn word(self) -> &'static str {
        ACTIONS.iter().find(|a| a.0 == self).map_or("", |a| a.1)
    }

    pub fn label(self) -> &'static str {
        ACTIONS.iter().find(|a| a.0 == self).map_or("", |a| a.2)
    }

    fn of_word(word: &str) -> Option<Action> {
        ACTIONS.iter().find(|a| a.1 == word).map(|a| a.0)
    }
}

/// The ready-made sets, in the order of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    Default,
    Apps,
    Media,
    Off,
    Own,
}

pub const SETS: [(Set, &str); 5] =
    [(Set::Default, "Nizho default"), (Set::Apps, "Switch apps"), (Set::Media, "Volume and media"), (Set::Off, "Off"), (Set::Own, "Choose each one")];

impl Set {
    /// Up, down, left, right. None for the two that have no list of their own.
    fn actions(self) -> Option<[Action; 4]> {
        match self {
            Set::Apps => Some([Action::ShowWindows, Action::ShowDesktop, Action::PreviousApp, Action::NextApp]),
            Set::Media => Some([Action::VolumeUp, Action::VolumeDown, Action::PreviousTrack, Action::NextTrack]),
            Set::Off => Some([Action::Nothing; 4]),
            Set::Default | Set::Own => None,
        }
    }
}

/// What a swipe does when nothing is set. None: with more than one row of desktops KWin uses three
/// fingers up and down to change the row, and that is not one of the choices.
pub fn shipped(fingers: u8, way: Way, rows: u32) -> Option<Action> {
    Some(match (fingers, way) {
        (3, Way::Up | Way::Down) if rows > 1 => return None,
        (_, Way::Up) => Action::ShowWindows,
        (3, Way::Down) => Action::ShowDesktop,
        (_, Way::Down) => Action::DesktopGrid,
        (_, Way::Left) => Action::NextDesktop,
        (_, Way::Right) => Action::PreviousDesktop,
    })
}

/// The words for that default. KWin moves the desktops with the hand, so up brings the one below.
pub fn shipped_label(fingers: u8, way: Way, rows: u32) -> &'static str {
    match shipped(fingers, way, rows) {
        Some(action) => action.label(),
        None if way == Way::Up => "Desktop below",
        None => "Desktop above",
    }
}

const KEYS: [&str; 8] = ["ThreeUp", "ThreeDown", "ThreeLeft", "ThreeRight", "FourUp", "FourDown", "FourLeft", "FourRight"];
const GROUP: &str = "NizhoGestures";

fn at(fingers: u8, way: Way) -> usize {
    (if fingers == 4 { 4 } else { 0 }) + way as usize
}

/// What kwinrc holds about swipes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    words: [Option<String>; 8],
    /// The switch there was before the single choices; off counts for three fingers.
    enabled: Option<bool>,
    /// Rows of desktops.
    pub rows: u32,
}

impl Default for Stored {
    fn default() -> Self {
        Stored { words: Default::default(), enabled: None, rows: 1 }
    }
}

impl Stored {
    /// From the text of kwinrc.
    pub fn read(kwinrc: &str) -> Stored {
        let mut out = Stored::default();
        let mut group = "";
        for line in kwinrc.lines().map(str::trim) {
            if line.starts_with('[') {
                group = line;
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let (key, value) = (key.trim(), value.trim());
            if group == "[NizhoGestures]" {
                if key == "Enabled" {
                    out.enabled = Some(!matches!(value.to_ascii_lowercase().as_str(), "false" | "0" | "no" | "off"));
                } else if let Some(i) = KEYS.iter().position(|k| *k == key) {
                    out.words[i] = Some(value.to_string());
                }
            } else if group == "[Desktops]" && key == "Rows" {
                out.rows = value.parse().unwrap_or(1).max(1);
            }
        }
        out
    }

    /// The choice made for a swipe, None while it does what Nizho ships. A word this version does
    /// not know counts as none, as in the plugin.
    pub fn chosen(&self, fingers: u8, way: Way) -> Option<Action> {
        self.words[at(fingers, way)].as_deref().and_then(Action::of_word)
            .or_else(|| (fingers == 3 && self.enabled == Some(false)).then_some(Action::Nothing))
            .filter(|a| Some(*a) != shipped(fingers, way, self.rows))
    }

    /// What the swipe does now, in words.
    pub fn label(&self, fingers: u8, way: Way) -> &'static str {
        self.chosen(fingers, way).map_or_else(|| shipped_label(fingers, way, self.rows), Action::label)
    }

    /// The set the four choices make.
    pub fn set(&self, fingers: u8) -> Set {
        let now = WAYS.map(|way| self.chosen(fingers, way));
        if now == [None; 4] {
            return Set::Default;
        }
        SETS.iter().map(|s| s.0)
            .find(|set| set.actions().is_some_and(|all| (0..4).all(|i| now[i] == Some(all[i]).filter(|a| Some(*a) != shipped(fingers, WAYS[i], self.rows)))))
            .unwrap_or(Set::Own)
    }

    /// Is any swipe changed?
    pub fn changed(&self) -> bool {
        [3, 4].iter().any(|n| self.set(*n) != Set::Default)
    }

    /// The same with one choice made; None gives the swipe back to what Nizho ships.
    pub fn with(&self, fingers: u8, way: Way, action: Option<Action>) -> Stored {
        let mut out = self.clone();
        // The old switch goes, and what it meant is written down for each way.
        if out.enabled.take() == Some(false) {
            for w in WAYS {
                out.words[at(3, w)] = self.chosen(3, w).map(|a| a.word().to_string());
            }
        }
        out.words[at(fingers, way)] = action.filter(|a| Some(*a) != shipped(fingers, way, self.rows)).map(|a| a.word().to_string());
        out
    }

    /// The same with a ready-made set for one number of fingers. Own keeps what is there.
    pub fn with_set(&self, fingers: u8, set: Set) -> Stored {
        if set == Set::Own {
            return self.clone();
        }
        let actions = set.actions();
        WAYS.iter().enumerate().fold(self.clone(), |out, (i, way)| out.with(fingers, *way, actions.map(|a| a[i])))
    }

    /// Everything as Nizho ships it.
    pub fn plain(&self) -> Stored {
        Stored { rows: self.rows, ..Stored::default() }
    }

    /// The kwriteconfig6 calls that turn this into `to`. The plugin watches the file.
    pub fn calls(&self, to: &Stored) -> Vec<Vec<String>> {
        let call = |key: &str, word: Option<&str>| {
            let mut args = ["--notify", "--file", "kwinrc", "--group", GROUP, "--key", key].map(String::from).to_vec();
            args.push(word.unwrap_or("--delete").to_string());
            args
        };
        let mut out: Vec<_> = (0..8).filter(|i| self.words[*i] != to.words[*i]).map(|i| call(KEYS[i], to.words[i].as_deref())).collect();
        if self.enabled != to.enabled {
            // Last: until it is gone the plugin still has the meaning it had.
            out.push(call("Enabled", to.enabled.map(|on| if on { "true" } else { "false" })));
        }
        out
    }
}

// ── the touchpad, as the kernel describes it ────────────────────────────────

const ABS_X: usize = 0;
const ABS_Y: usize = 1;
const BTN_TOOL_PEN: usize = 0x140;
const BTN_TOOL_FINGER: usize = 0x145;
const BTN_TOOL_QUINTTAP: usize = 0x148;
const BTN_TOOL_DOUBLETAP: usize = 0x14d;
const BTN_TOOL_TRIPLETAP: usize = 0x14e;
const BTN_TOOL_QUADTAP: usize = 0x14f;
const INPUT_PROP_DIRECT: usize = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Touchpad {
    pub name: String,
    /// The most fingers it can count at once.
    pub fingers: u8,
}

/// Bit `n` of a /proc/bus/input/devices bitmap: 64-bit hex words, most significant first.
fn bit(map: &str, n: usize) -> bool {
    let words: Vec<&str> = map.split_whitespace().collect();
    let Some(idx) = words.len().checked_sub(1 + n / 64) else { return false };
    u64::from_str_radix(words[idx], 16).is_ok_and(|w| (w >> (n % 64)) & 1 == 1)
}

/// The touchpads in the text of /proc/bus/input/devices. A touchpad has ABS_X/ABS_Y and
/// BTN_TOOL_FINGER, is not a direct (touchscreen) device and is not a pen tablet. How many fingers
/// it counts is in its keys, one for each number.
pub fn touchpads(proc_devices: &str) -> Vec<Touchpad> {
    proc_devices.split("\n\n").filter_map(|block| {
        let field = |prefix: &str| block.lines().find_map(|l| l.strip_prefix(prefix)).map(str::trim).unwrap_or("");
        let (prop, key, abs) = (field("B: PROP="), field("B: KEY="), field("B: ABS="));
        let is_pad = bit(abs, ABS_X) && bit(abs, ABS_Y) && bit(key, BTN_TOOL_FINGER) && !bit(key, BTN_TOOL_PEN) && !bit(prop, INPUT_PROP_DIRECT);
        is_pad.then(|| Touchpad {
            name: crate::plain_text(field("N: Name=").trim_matches('"').trim()),
            fingers: [(BTN_TOOL_QUINTTAP, 5), (BTN_TOOL_QUADTAP, 4), (BTN_TOOL_TRIPLETAP, 3), (BTN_TOOL_DOUBLETAP, 2)]
                .iter().find(|(b, _)| bit(key, *b)).map_or(1, |(_, n)| *n),
        })
    }).collect()
}

/// The kernel's list of input devices. For previews and tests, NIZHO_INPUT_DEVICES names another file.
pub fn input_devices() -> String {
    let path = std::env::var_os("NIZHO_INPUT_DEVICES").unwrap_or_else(|| "/proc/bus/input/devices".into());
    std::fs::read_to_string(path).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plugin_and_settings_use_the_same_words() {
        let header = include_str!("../../../desktop/kwin-gestures/decision.h");
        for (action, word, label) in ACTIONS {
            assert!(header.contains(&format!("{{\"{word}\", Action::{action:?}}}")), "{word}");
            assert!(!label.is_empty());
        }
        assert_eq!(header.matches("\", Action::").count(), ACTIONS.len());
        for key in KEYS {
            assert!(header.contains(&format!("\"{key}\"")), "{key}");
        }
    }

    #[test]
    fn nothing_set_is_what_nizho_ships() {
        for text in ["", "[NizhoGestures]\nEnabled=true\n", "[NizhoGestures]\nFourUp=SomethingNewer\n", "[Other]\nFourUp=Nothing\n"] {
            let s = Stored::read(text);
            assert!(!s.changed(), "{text}");
            assert_eq!(WAYS.map(|w| s.label(3, w)), ["Show all windows", "Show the desktop", "Next desktop", "Previous desktop"]);
            assert_eq!(WAYS.map(|w| s.label(4, w)), ["Show all windows", "Desktop grid", "Next desktop", "Previous desktop"]);
            assert_eq!((s.set(3), s.set(4)), (Set::Default, Set::Default));
        }
    }

    #[test]
    fn the_old_switch_off_means_off_for_three_fingers() {
        let s = Stored::read("[NizhoGestures]\nEnabled=false\n");
        assert_eq!((s.set(3), s.set(4)), (Set::Off, Set::Default));
        // One choice made: the others stay off, and the old key goes last.
        let to = s.with(3, Way::Up, Some(Action::VolumeUp));
        assert_eq!(to.set(3), Set::Own);
        assert_eq!(WAYS.map(|w| to.label(3, w)), ["Volume up", "Nothing", "Nothing", "Nothing"]);
        let calls = s.calls(&to);
        assert_eq!(calls.len(), 5);
        assert_eq!(calls[4].join(" "), "--notify --file kwinrc --group NizhoGestures --key Enabled --delete");
        // Back to the default for one way really gives it back.
        assert_eq!(s.with(3, Way::Up, None).label(3, Way::Up), "Show all windows");
        // A choice for four fingers leaves three off.
        assert_eq!(s.with(4, Way::Up, Some(Action::Nothing)).set(3), Set::Off);
    }

    #[test]
    fn each_set_is_recognised_after_it_was_chosen_and_changing_one_way_leaves_it() {
        for rows in [1, 2] {
            for n in [3, 4] {
                let plain = Stored { rows, ..Stored::default() };
                for (set, _) in SETS.iter().take(4) {
                    let s = plain.with_set(n, *set);
                    assert_eq!(s.set(n), *set, "{n} fingers, {rows} rows");
                    assert_eq!(s.set(7 - n), Set::Default);
                    assert_eq!(s.with(n, Way::Left, Some(Action::Maximise)).set(n), Set::Own);
                    assert_eq!(s.with_set(n, Set::Own), s);
                    assert_eq!(s.with_set(n, Set::Default), plain);
                }
            }
        }
        let apps = Stored::default().with_set(3, Set::Apps);
        assert_eq!(WAYS.map(|w| apps.label(3, w)), ["Show all windows", "Show the desktop", "Previous app", "Next app"]);
        let media = Stored::default().with_set(3, Set::Media);
        assert_eq!(WAYS.map(|w| media.label(3, w)), ["Volume up", "Volume down", "Previous track", "Next track"]);
    }

    #[test]
    fn only_what_differs_is_written_and_a_default_is_taken_out_of_the_file() {
        let s = Stored::read("[NizhoGestures]\nThreeLeft=PreviousApp\nThreeRight=NextApp\nFourUp=SomethingNewer\n");
        assert_eq!(s.set(3), Set::Apps);
        let calls = s.calls(&s.with(3, Way::Left, Some(Action::NextDesktop)));
        assert_eq!(calls.iter().map(|c| c.join(" ")).collect::<Vec<_>>(), ["--notify --file kwinrc --group NizhoGestures --key ThreeLeft --delete"]);
        assert!(s.calls(&s).is_empty());
        // Back to default takes out the unknown word too.
        assert_eq!(s.calls(&s.plain()).len(), 3);
        assert_eq!(Stored::default().calls(&Stored::default().with(4, Way::Down, Some(Action::Launcher)))[0].last().unwrap(), "Launcher");
    }

    #[test]
    fn with_two_rows_three_fingers_up_and_down_are_kwins() {
        let s = Stored::read("[Desktops]\nNumber=4\nRows=2\n");
        assert_eq!(s.rows, 2);
        assert_eq!((s.label(3, Way::Up), s.label(3, Way::Down)), ("Desktop below", "Desktop above"));
        assert_eq!(s.label(4, Way::Up), "Show all windows");
        assert!(!s.changed());
        // "Show all windows" is a choice there, not the default.
        let to = s.with(3, Way::Up, Some(Action::ShowWindows));
        assert_eq!((to.label(3, Way::Up), to.changed()), ("Show all windows", true));
    }

    // Copied in shape from /proc/bus/input/devices on x86_64.
    const KEYBOARD: &str = "N: Name=\"AT Translated Set 2 keyboard\"\nB: PROP=0\nB: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe\n";
    const PAD5: &str = "N: Name=\"ELAN1201:00 04F3:3140 Touchpad\"\nB: PROP=5\nB: KEY=e520 10000 0 0 0 0\nB: ABS=260800000000003\n";
    const PAD2: &str = "N: Name=\"SynPS/2 Synaptics TouchPad\"\nB: PROP=9\nB: KEY=2420 10000 0 0 0 0\nB: ABS=260800000000003\n";
    const TOUCHSCREEN: &str = "N: Name=\"ILITEK touch\"\nB: PROP=2\nB: KEY=420 30000 0 0 0 0\nB: ABS=260800000000003\n";

    #[test]
    fn touchpads_are_found_with_the_fingers_they_count() {
        let found = |parts: &[&str]| touchpads(&parts.join("\n")).iter().map(|p| (p.name.clone(), p.fingers)).collect::<Vec<_>>();
        assert!(found(&[KEYBOARD, TOUCHSCREEN]).is_empty());
        assert!(found(&[""]).is_empty());
        assert_eq!(found(&[KEYBOARD, PAD5]), [("ELAN1201:00 04F3:3140 Touchpad".to_string(), 5)]);
        assert_eq!(found(&[PAD2]), [("SynPS/2 Synaptics TouchPad".to_string(), 2)]);
        // 3 and 4 are the same with fewer of the bits.
        assert_eq!(found(&[&PAD5.replace("e520", "e420")])[0].1, 4);
        assert_eq!(found(&[&PAD5.replace("e520", "6420")])[0].1, 3);
        assert_eq!(found(&[&PAD5.replace("e520", "420")])[0].1, 1);
    }

    #[test]
    fn bitmap_words_count_from_the_right() {
        assert!(bit("e520 10000 0 0 0 0", 0x145));
        assert!(!bit("2420 10000 0 0 0 0", 0x14e));
        assert!(!bit("", 0));
        assert!(!bit("1", 64));
    }
}
