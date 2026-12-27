//! The JSON published on the session bus as the `Captures` property, and the
//! bookkeeping that keeps each capture's "since" time stable.
//!
//! Identity of a capture is (kind, name, path, app_id). `pid` is left out on
//! purpose: it changes when a program restarts but the capture the user cares
//! about ("this app on the microphone") is the same, and a program that opens
//! several streams would otherwise show up several times. `trust` and `claimed`
//! are left out too; they describe how sure we are of the name, not who it is.
//! Two streams with the same self-reported name, or two instances of the same
//! program, show as one entry.
//! `since: 0` means unknown (no first-seen time was recorded).

use crate::history::History;
use nizho_sensors::{Kind, Use};
use serde_json::{json, Value};
use std::collections::HashMap;

/// (kind, name, path, app_id)
pub type Key = (Kind, String, Option<String>, Option<String>);

/// First-seen unix seconds for every capture that is currently active.
pub type Since = HashMap<Key, u64>;

pub fn key(u: &Use) -> Key {
    (u.kind, u.name.clone(), u.path.clone(), u.app_id.clone())
}

fn kind_rank(k: Kind) -> u8 {
    match k {
        Kind::Camera => 0,
        Kind::Microphone => 1,
        Kind::Screen => 2,
    }
}

pub fn kind_str(k: Kind) -> &'static str {
    match k {
        Kind::Camera => "camera",
        Kind::Microphone => "microphone",
        Kind::Screen => "screen",
    }
}

/// How the program was identified: by its executable path, by a portal app ID,
/// or only by the name the app gave itself.
pub fn source(u: &Use) -> &'static str {
    if u.path.is_some() {
        "program"
    } else if u.app_id.is_some() {
        "portal"
    } else {
        "app"
    }
}

/// Keep `since` in step with `uses`: continuing captures keep their first-seen
/// time, new ones get `now`, gone ones are dropped.
pub fn update_since(since: &mut Since, uses: &[Use], now: u64) {
    let current: Vec<Key> = uses.iter().map(key).collect();
    since.retain(|k, _| current.contains(k));
    for k in current {
        since.entry(k).or_insert(now);
    }
}

/// The captures in published order (camera, microphone, screen, then name), each identity once.
fn rows(uses: &[Use]) -> Vec<(Key, &Use)> {
    let mut rows: Vec<(Key, &Use)> = uses.iter().map(|u| (key(u), u)).collect();
    rows.sort_by(|a, b| (kind_rank(a.1.kind), &a.1.name, &a.1.path, &a.1.app_id).cmp(&(kind_rank(b.1.kind), &b.1.name, &b.1.path, &b.1.app_id)));
    rows.dedup_by(|a, b| a.0 == b.0);
    rows
}

/// Hover text for the corner dots, the same wording as `tooltip()` in Captures.js:
/// "Camera: Zoom · Microphone: Zoom".
pub fn tooltip(uses: &[Use]) -> String {
    let rows = rows(uses);
    let mut parts = Vec::new();
    for (kind, label) in [(Kind::Camera, "Camera"), (Kind::Microphone, "Microphone"), (Kind::Screen, "Screen sharing")] {
        let mut names: Vec<String> = Vec::new();
        for (_, u) in rows.iter().filter(|(_, u)| u.kind == kind) {
            let mut n = if !u.name.is_empty() { u.name.clone() } else { u.app_id.clone().unwrap_or_else(|| "An app".into()) };
            // A name the app chose itself is not something we checked: say so.
            if source(u) == "app" {
                n.push_str(" (name given by the app)");
            }
            if !names.contains(&n) {
                names.push(n);
            }
        }
        if !names.is_empty() {
            parts.push(format!("{label}: {}", names.join(", ")));
        }
    }
    parts.join(" \u{b7} ")
}

/// The JSON array for the `Captures` property. `since` should already have been
/// updated for `uses`; a missing entry falls back to 0.
pub fn captures_json(uses: &[Use], since: &Since) -> String {
    let arr: Vec<Value> = rows(uses)
        .iter()
        .map(|(k, u)| {
            json!({
                "kind": kind_str(u.kind),
                "name": u.name,
                "source": source(u),
                "path": u.path,
                "app_id": u.app_id,
                "since": since.get(k).copied().unwrap_or(0),
            })
        })
        .collect();
    Value::Array(arr).to_string()
}

/// One look at the PipeWire graph: the captures in it, or `Unknown` when it could not be read
/// (PipeWire is not running, `pw-dump` failed, or its output was not complete JSON).
#[derive(Clone, Debug, PartialEq)]
pub enum Reading {
    Unknown,
    Known(Vec<Use>),
}

/// The `State` property while no complete read exists. `Captures` is "[]" then, which means
/// "nothing is known", not "nothing is capturing".
pub const STATE_UNKNOWN: &str = "unknown";
/// The `State` property when `Captures` is what the last complete read found.
pub const STATE_OK: &str = "ok";

/// What a read turns into for the main loop: `None` when it would repeat the last thing sent.
/// A failed read is passed on (once), so an old list is not kept while nothing can be checked.
pub fn to_send(last_sent: &Option<Reading>, result: Option<Vec<Use>>) -> Option<Reading> {
    let reading = result.map_or(Reading::Unknown, Reading::Known);
    (last_sent.as_ref() != Some(&reading)).then_some(reading)
}

/// What the reading thread does after one look at the graph.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Pass this reading on to the main loop.
    Send(Reading),
    /// Nothing changed; nothing to pass on.
    Nothing,
    /// The read failed while a list from a complete read is on show: read once more, soon,
    /// before the list is dropped. Nothing is passed on yet.
    RetrySoon,
}

/// Decide what follows a read. One failed read (`pw-dump` killed, a half-written answer) does
/// not empty a list that a complete read produced: the graph is read once more first
/// (`retried` says that this already happened). If that read fails too, "unknown" is passed on
/// as before, so an old list is never kept for longer than one quick retry.
pub fn after_read(last_sent: &Option<Reading>, result: Option<Vec<Use>>, retried: bool) -> Step {
    if result.is_none() && !retried && matches!(last_sent, Some(Reading::Known(_))) {
        return Step::RetrySoon;
    }
    to_send(last_sent, result).map_or(Step::Nothing, Step::Send)
}

/// What is on the bus: the `Captures` text and the `State` word. Starts as unknown.
pub struct Board {
    pub json: String,
    pub state: &'static str,
    pub history: History,
    since: Since,
}

impl Default for Board {
    fn default() -> Self {
        Board { json: "[]".into(), state: STATE_UNKNOWN, history: History::default(), since: Since::new() }
    }
}

impl Board {
    /// Take a reading in. Returns (the Captures text changed, the State word changed).
    /// An unknown reading empties the list and forgets the start times: a capture seen
    /// again afterwards counts from then, since nothing was watched in between.
    pub fn apply(&mut self, reading: &Reading, now: u64) -> (bool, bool) {
        self.history.apply(reading, now);
        let (uses, state): (&[Use], _) = match reading {
            Reading::Known(uses) => (uses, STATE_OK),
            Reading::Unknown => (&[], STATE_UNKNOWN),
        };
        let text = render(uses, &mut self.since, now);
        let changed = (self.json != text, self.state != state);
        self.json = text;
        self.state = state;
        changed
    }
}

/// Update `since` and return the JSON in one step.
pub fn render(uses: &[Use], since: &mut Since, now: u64) -> String {
    update_since(since, uses, now);
    captures_json(uses, since)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nizho_sensors::Trust;

    fn u(kind: Kind, name: &str, path: Option<&str>, app_id: Option<&str>) -> Use {
        Use { kind, name: name.into(), trust: Trust::Reported, claimed: name.into(), pid: None, path: path.map(Into::into), app_id: app_id.map(Into::into) }
    }

    fn parse(s: &str) -> Vec<Value> {
        serde_json::from_str::<Value>(s).unwrap().as_array().unwrap().clone()
    }

    #[test]
    fn empty_is_an_empty_array() {
        let mut s = Since::new();
        assert_eq!(render(&[], &mut s, 5), "[]");
    }

    #[test]
    fn order_is_camera_microphone_screen_then_name() {
        let uses = vec![
            u(Kind::Screen, "a", None, None),
            u(Kind::Microphone, "z", None, None),
            u(Kind::Microphone, "b", None, None),
            u(Kind::Camera, "m", None, None),
        ];
        let out = parse(&render(&uses, &mut Since::new(), 1));
        let seq: Vec<(&str, &str)> = out.iter().map(|v| (v["kind"].as_str().unwrap(), v["name"].as_str().unwrap())).collect();
        assert_eq!(seq, vec![("camera", "m"), ("microphone", "b"), ("microphone", "z"), ("screen", "a")]);
    }

    #[test]
    fn source_mapping() {
        let uses = vec![
            u(Kind::Camera, "a", Some("/usr/bin/a"), Some("x.y")),
            u(Kind::Camera, "b", None, Some("x.y")),
            u(Kind::Camera, "c", None, None),
        ];
        let out = parse(&render(&uses, &mut Since::new(), 1));
        assert_eq!(out[0]["source"], "program");
        assert_eq!(out[0]["path"], "/usr/bin/a");
        assert_eq!(out[1]["source"], "portal");
        assert_eq!(out[1]["app_id"], "x.y");
        assert_eq!(out[1]["path"], Value::Null);
        assert_eq!(out[2]["source"], "app");
        assert_eq!(out[2]["app_id"], Value::Null);
    }

    #[test]
    fn since_is_stable_new_gets_now_gone_is_dropped() {
        let mut s = Since::new();
        let a = u(Kind::Microphone, "a", None, None);
        let b = u(Kind::Screen, "b", None, None);
        render(&[a.clone()], &mut s, 100);
        let out = parse(&render(&[a.clone(), b.clone()], &mut s, 200));
        assert_eq!(out[0]["since"], 100);
        assert_eq!(out[1]["since"], 200);
        let out = parse(&render(&[b.clone()], &mut s, 300));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["since"], 200);
        assert_eq!(s.len(), 1);
        // gone then back again is a new capture
        render(&[], &mut s, 400);
        let out = parse(&render(&[b], &mut s, 500));
        assert_eq!(out[0]["since"], 500);
    }

    #[test]
    fn pid_change_keeps_identity_and_duplicates_collapse() {
        let mut s = Since::new();
        let mut a = u(Kind::Microphone, "a", Some("/p"), None);
        a.pid = Some(1);
        let mut a2 = a.clone();
        a2.pid = Some(2);
        let out = parse(&render(&[a.clone(), a2.clone()], &mut s, 10));
        assert_eq!(out.len(), 1);
        let out = parse(&render(&[a2], &mut s, 99));
        assert_eq!(out[0]["since"], 10);
    }

    #[test]
    fn escaping_of_quotes_backslashes_newlines() {
        let nasty = "a\"b\\c\nd";
        let uses = vec![u(Kind::Camera, nasty, Some("/x\"y"), None)];
        let text = render(&uses, &mut Since::new(), 1);
        assert!(!text.contains('\n'));
        assert!(text.contains(r#"a\"b\\c\nd"#));
        let back = parse(&text);
        assert_eq!(back[0]["name"], nasty);
        assert_eq!(back[0]["path"], "/x\"y");
    }

    #[test]
    fn output_shape_and_no_forbidden_words() {
        let text = render(&[u(Kind::Camera, "cheese", None, None)], &mut Since::new(), 7);
        assert_eq!(text, r#"[{"app_id":null,"kind":"camera","name":"cheese","path":null,"since":7,"source":"app"}]"#.to_string());
        assert!(!text.contains("verified") && !text.contains("secure"));
    }

    #[test]
    fn nothing_read_yet_is_unknown_not_an_empty_answer() {
        let b = Board::default();
        assert_eq!((b.json.as_str(), b.state), ("[]", "unknown"));
    }

    #[test]
    fn a_complete_read_with_no_captures_is_ok_and_empty() {
        let mut b = Board::default();
        assert_eq!(b.apply(&Reading::Known(vec![]), 1), (false, true));
        assert_eq!((b.json.as_str(), b.state), ("[]", "ok"));
    }

    #[test]
    fn a_failed_read_drops_the_old_list_and_says_unknown() {
        let mut b = Board::default();
        let mic = u(Kind::Microphone, "a", None, None);
        assert_eq!(b.apply(&Reading::Known(vec![mic.clone()]), 100), (true, true));
        assert_eq!(parse(&b.json)[0]["since"], 100);
        assert_eq!(b.apply(&Reading::Unknown, 200), (true, true));
        assert_eq!((b.json.as_str(), b.state), ("[]", "unknown"));
        // Seen again after the gap: counted from now, because nothing was watched in between.
        assert_eq!(b.apply(&Reading::Known(vec![mic]), 300), (true, true));
        assert_eq!(parse(&b.json)[0]["since"], 300);
        assert_eq!(b.state, "ok");
    }

    #[test]
    fn unknown_keeps_the_captures_text_a_json_array_for_old_readers() {
        let mut b = Board::default();
        b.apply(&Reading::Unknown, 1);
        assert!(serde_json::from_str::<Value>(&b.json).unwrap().as_array().unwrap().is_empty());
    }

    #[test]
    fn a_failed_read_is_passed_on_once_and_a_first_failure_too() {
        let mic = vec![u(Kind::Microphone, "a", None, None)];
        assert_eq!(to_send(&None, None), Some(Reading::Unknown));
        assert_eq!(to_send(&None, Some(vec![])), Some(Reading::Known(vec![])));
        assert_eq!(to_send(&Some(Reading::Known(mic.clone())), None), Some(Reading::Unknown));
        assert_eq!(to_send(&Some(Reading::Unknown), None), None);
        assert_eq!(to_send(&Some(Reading::Unknown), Some(mic.clone())), Some(Reading::Known(mic.clone())));
        assert_eq!(to_send(&Some(Reading::Known(mic.clone())), Some(mic)), None);
    }

    #[test]
    fn one_failed_read_is_tried_again_before_a_known_list_is_dropped() {
        let mic = Some(Reading::Known(vec![u(Kind::Microphone, "a", None, None)]));
        // First failure with a list on show: nothing is sent, the list stays, a quick retry follows.
        assert_eq!(after_read(&mic, None, false), Step::RetrySoon);
        // The retry failed too: now it is "unknown". The old list is not kept any longer.
        assert_eq!(after_read(&mic, None, true), Step::Send(Reading::Unknown));
        // The retry worked and found the same captures: nothing to send, the dot never went away.
        assert_eq!(after_read(&mic, Some(vec![u(Kind::Microphone, "a", None, None)]), true), Step::Nothing);
        // The retry worked and the capture has ended: that is sent.
        assert_eq!(after_read(&mic, Some(vec![]), true), Step::Send(Reading::Known(vec![])));
        // An empty list from a complete read is a list too.
        assert_eq!(after_read(&Some(Reading::Known(vec![])), None, false), Step::RetrySoon);
    }

    #[test]
    fn with_no_known_list_a_failed_read_is_unknown_at_once() {
        // Nothing read yet, or already unknown: there is no list a retry could keep.
        assert_eq!(after_read(&None, None, false), Step::Send(Reading::Unknown));
        assert_eq!(after_read(&Some(Reading::Unknown), None, false), Step::Nothing);
        assert_eq!(after_read(&None, Some(vec![]), false), Step::Send(Reading::Known(vec![])));
    }

    #[test]
    fn the_tooltip_matches_the_bar_wording() {
        let z = |k| u(k, "Zoom", Some("/usr/bin/zoom"), None);
        assert_eq!(tooltip(&[z(Kind::Microphone), z(Kind::Camera)]), "Camera: Zoom \u{b7} Microphone: Zoom");
        assert_eq!(tooltip(&[z(Kind::Camera), u(Kind::Camera, "Cheese", Some("/usr/bin/cheese"), None)]), "Camera: Cheese, Zoom");
        assert_eq!(tooltip(&[u(Kind::Screen, "OBS", Some("/usr/bin/obs"), None)]), "Screen sharing: OBS");
        assert_eq!(tooltip(&[]), "");
        assert_eq!(tooltip(&[u(Kind::Camera, "Firefox", None, None)]), "Camera: Firefox (name given by the app)");
        assert_eq!(
            tooltip(&[u(Kind::Microphone, "X", None, None), u(Kind::Microphone, "X", Some("/usr/bin/x"), None)]),
            "Microphone: X (name given by the app), X"
        );
        assert_eq!(tooltip(&[u(Kind::Camera, "", None, Some("org.a.B"))]), "Camera: org.a.B");
        assert_eq!(tooltip(&[u(Kind::Camera, "", None, None)]), "Camera: An app (name given by the app)");
        let t = tooltip(&[u(Kind::Camera, "Zoom", Some("/z"), None)]).to_lowercase();
        assert!(!t.contains("verified") && !t.contains("secure"));
    }
}
