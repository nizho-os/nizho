//! nizho-sensors: who is using the microphone, camera or screen right now,
//! read from a PipeWire graph dump (`pw-dump`).
//!
//! What it claims: a capture is happening when a program's input stream has an
//! active link from a source. What it can name:
//!   * Verified: a native PipeWire client (PipeWire records the process ID
//!     itself, from the connection, so the program can be read from `/proc`),
//!     or a sandboxed app that carries a portal app ID.
//!   * Reported: a client of the PulseAudio compatibility layer. PipeWire records
//!     the compatibility server's own process ID for those, so the name is only
//!     what the app says about itself.
//! What the graph cannot show: programs that open a capture device directly
//! (`devices` looks for those), virtual inputs that are not real hardware, and
//! anything done by a compromised kernel or root.

pub mod devices;

use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Microphone,
    Camera,
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Trust {
    Verified,
    Reported,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Use {
    pub kind: Kind,
    /// What to show: the program's name when verified, else what the app calls itself.
    pub name: String,
    pub trust: Trust,
    /// The name the app gave itself (may differ from `name`, and may be false).
    pub claimed: String,
    pub pid: Option<u32>,
    /// Full path of the program (target of `/proc/<pid>/exe`). Set only for a
    /// native client identified by PipeWire's own process ID; never for a
    /// portal client or a PulseAudio-layer relay.
    pub path: Option<String>,
    /// Portal app ID, from `pipewire.access.portal.app_id` only.
    pub app_id: Option<String>,
}

/// Programs that relay other programs' audio. Their process ID says nothing
/// about who is really recording.
const RELAYS: [&str; 4] = ["pipewire-pulse", "pulseaudio", "pipewire", "wireplumber"];

fn props(v: &Value) -> Option<&serde_json::Map<String, Value>> {
    v.get("info")?.get("props")?.as_object()
}

fn text<'a>(p: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a str> {
    p.get(key)?.as_str().filter(|s| !s.is_empty())
}

fn number(p: &serde_json::Map<String, Value>, key: &str) -> Option<u32> {
    let v = p.get(key)?;
    v.as_u64().map(|n| n as u32).or_else(|| v.as_str()?.parse().ok())
}

/// A name as it is shown. A program chooses its own, and even the name of its file: line breaks, characters
/// that turn the direction of the text or take no room, and endless names could hide or change the words beside it.
fn clean(name: &str) -> String {
    let odd = |c: char| c.is_control() || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let mut out: String = name.chars().take(64).map(|c| if odd(c) { '?' } else { c }).collect();
    if name.chars().count() > 64 { out.push_str("..."); }
    // The joiners belong to the writing of many languages, but a name of nothing else shows as nothing.
    if out.chars().all(|c| c.is_whitespace() || matches!(c, '\u{200c}' | '\u{200d}')) { "unknown".into() } else { out }
}

fn basename(path: &str) -> String {
    let path = path.strip_suffix(" (deleted)").unwrap_or(path);
    path.rsplit('/').next().unwrap_or(path).to_string()
}

/// What kind of capture an active link into a program's input stream is, from
/// the node that produces the data. `None` means it is not a capture of
/// something private (for example a monitor of speaker output).
fn classify(source: &Value) -> Option<Kind> {
    let p = props(source)?;
    let class = text(p, "media.class")?;
    if class.starts_with("Audio/Source") {
        return Some(Kind::Microphone);
    }
    if class.starts_with("Stream/Output/Video") {
        // Another program is producing video for this one: a screen cast.
        return Some(Kind::Screen);
    }
    if class.starts_with("Video/Source") {
        let camera = text(p, "media.role") == Some("Camera")
            || matches!(text(p, "device.api"), Some("v4l2") | Some("libcamera"))
            || p.keys().any(|k| k.starts_with("api.v4l2.") || k.starts_with("api.libcamera."));
        return Some(if camera { Kind::Camera } else { Kind::Screen });
    }
    None
}

/// Every capture in `dump` (the JSON array printed by `pw-dump`). `exe_of`
/// returns the program a process ID belongs to (the target of `/proc/<pid>/exe`),
/// or `None` if it cannot be read.
pub fn find_uses(dump: &Value, exe_of: &dyn Fn(u32) -> Option<String>) -> Vec<Use> {
    let Some(objects) = dump.as_array() else { return Vec::new() };
    uses_among(objects.iter(), exe_of)
}

/// The same for any set of graph objects.
///
/// A capture is every node that data from a microphone, camera or screen cast reaches over active
/// links, not only a program's input stream linked to the source itself: a program can link the
/// microphone into a sink or filter of its own and record that sink's monitor, and the recording is
/// of the microphone all the same. So the node in between is listed, and whatever reads from it.
/// What a node calls itself (`media.class`) decides nothing here: the program that made the node
/// chose it. Whatever has an active link from the source, or from a node the data went through,
/// gets the data.
fn uses_among<'a>(objects: impl Iterator<Item = &'a Value>, exe_of: &dyn Fn(u32) -> Option<String>) -> Vec<Use> {
    let mut nodes: HashMap<u64, &Value> = HashMap::new();
    let mut clients: HashMap<u64, &Value> = HashMap::new();
    // Active links, by the node the data comes from.
    let mut links: HashMap<u64, Vec<u64>> = HashMap::new();
    for o in objects {
        let (Some(id), Some(kind)) = (o.get("id").and_then(Value::as_u64), o.get("type").and_then(Value::as_str)) else { continue };
        match kind {
            "PipeWire:Interface:Node" => {
                nodes.insert(id, o);
            }
            "PipeWire:Interface:Client" => {
                clients.insert(id, o);
            }
            "PipeWire:Interface:Link" => {
                let Some(info) = o.get("info") else { continue };
                if info.get("state").and_then(Value::as_str) != Some("active") {
                    continue; // negotiated but no data flowing
                }
                if let (Some(from), Some(to)) = (info.get("output-node-id").and_then(Value::as_u64), info.get("input-node-id").and_then(Value::as_u64)) {
                    links.entry(from).or_default().push(to);
                }
            }
            _ => {}
        }
    }

    // Every node the data of a source reaches, with the kind of that source.
    let mut reached: BTreeSet<(Kind, u64)> = BTreeSet::new();
    let mut todo: Vec<(Kind, u64)> = nodes.iter().filter_map(|(id, n)| Some((classify(n)?, *id))).collect();
    while let Some((kind, from)) = todo.pop() {
        for to in links.get(&from).into_iter().flatten() {
            if nodes.contains_key(to) && reached.insert((kind, *to)) {
                todo.push((kind, *to));
            }
        }
    }

    let mut found = BTreeSet::new();
    for (kind, id) in reached {
        let Some(consumer) = nodes.get(&id).and_then(|n| props(n)) else { continue };
        let class = text(consumer, "media.class").unwrap_or_default();
        let client = consumer.get("client.id").and_then(Value::as_u64).and_then(|i| clients.get(&i)).and_then(|c| props(c));
        let claimed = text(consumer, "application.name")
            .or_else(|| client.and_then(|c| text(c, "application.name")))
            .or_else(|| text(consumer, "node.description").filter(|_| !class.starts_with("Stream/Input/")))
            .or_else(|| text(consumer, "node.name"))
            .unwrap_or("unknown")
            .to_string();

        let portal = client.and_then(|c| text(c, "pipewire.access.portal.app_id"));
        let secure_pid = client.and_then(|c| number(c, "pipewire.sec.pid"));
        let exe = secure_pid.and_then(exe_of);

        let (name, trust, pid, path, app_id) = if let Some(app) = portal {
            (app.to_string(), Trust::Verified, secure_pid, None, Some(app.to_string()))
        } else if let (Some(exe), Some(pid)) = (exe.as_deref(), secure_pid) {
            let program = basename(exe);
            if RELAYS.contains(&program.as_str()) {
                let reported = consumer.get("application.process.id").and_then(|v| v.as_u64()).map(|n| n as u32);
                (claimed.clone(), Trust::Reported, reported, None, None)
            } else {
                let full = exe.strip_suffix(" (deleted)").unwrap_or(exe).to_string();
                (program, Trust::Verified, Some(pid), Some(full), None)
            }
        } else {
            (claimed.clone(), Trust::Reported, None, None, None)
        };
        let (name, claimed) = (clean(&name), clean(&claimed));
        found.insert(Use { kind, name, trust, claimed, pid, path, app_id });
    }
    found.into_iter().collect()
}

/// What one line of `pw-dump --monitor` led to.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Nothing that could change who is capturing.
    Nothing,
    /// Something that could: the graph is worth reading again.
    Look,
    /// The same, and these captures have just begun. They may be over before anybody reads the
    /// graph again, so they are handed over here.
    Began(Vec<Use>),
}

/// Follows the output of `pw-dump --monitor`: arrays of pretty-printed objects, first all of
/// them and then every one that changes, in full. Each object starts at a line "  {" and ends
/// at a line "  }" (or "  },"). One that is gone comes as `{ "id": N, "info": null }`.
///
/// The objects are kept, so a capture is seen the moment its link becomes active, however
/// short it is. Reading the graph afresh after the changes have settled, as the overlay also
/// does, cannot show a recording that began and ended in between: a tenth of a second is enough
/// for a photo from the camera.
///
/// Why not look again at every change: each time the overlay re-reads the graph, `pw-dump`
/// itself joins PipeWire as a client, and the monitor reports that client coming and going.
/// Reacting to every change made the overlay re-read about four times a second and use a few
/// percent of a core while nothing was happening.
#[derive(Default)]
pub struct Monitor {
    inside: bool,
    text: String,
    /// A line of this object was too much to keep.
    cut: bool,
    /// Nodes, clients and links by their ID, without their parameter lists.
    objects: HashMap<u64, Value>,
    /// The captures in `objects` at the last look.
    seen: BTreeSet<Use>,
}

/// An object this long is not kept (a node with all its parameters is some ten thousand bytes).
const OBJECT_LIMIT: usize = 1 << 20;
/// More objects than this are not kept: the graph is then read afresh only.
const OBJECTS_LIMIT: usize = 20_000;

impl Monitor {
    /// Feed one line.
    pub fn push_line(&mut self, line: &str, exe_of: &dyn Fn(u32) -> Option<String>) -> Change {
        if !self.inside {
            if line == "  {" {
                self.inside = true;
                self.text.clear();
                self.cut = false;
            }
            return Change::Nothing;
        }
        if line == "  }" || line == "  }," {
            self.inside = false;
            let text = std::mem::take(&mut self.text);
            return match serde_json::from_str::<Value>(&format!("{{{text}}}")) {
                Ok(object) => match self.take(object, exe_of) {
                    Change::Nothing if self.cut => Change::Look,
                    change => change,
                },
                // Not understood: let the caller read the graph itself.
                Err(_) => Change::Look,
            };
        }
        if self.text.len() + line.len() < OBJECT_LIMIT {
            self.text.push_str(line);
            self.text.push('\n');
        } else {
            self.cut = true;
        }
        Change::Nothing
    }

    fn take(&mut self, mut object: Value, exe_of: &dyn Fn(u32) -> Option<String>) -> Change {
        let Some(id) = object.get("id").and_then(Value::as_u64) else { return Change::Nothing };
        let kind = object.get("type").and_then(Value::as_str).unwrap_or_default().to_string();
        let relevant = if kind.is_empty() && object.get("info").is_some_and(Value::is_null) {
            // Gone. Only what was kept can have mattered.
            self.objects.remove(&id).is_some_and(|old| matters(&old))
        } else if matches!(kind.as_str(), "PipeWire:Interface:Node" | "PipeWire:Interface:Client" | "PipeWire:Interface:Link") {
            if let Some(info) = object.get_mut("info").and_then(Value::as_object_mut) {
                info.remove("params");
            }
            let relevant = matters(&object);
            if self.objects.len() < OBJECTS_LIMIT || self.objects.contains_key(&id) {
                self.objects.insert(id, object);
            }
            relevant
        } else {
            false
        };
        if !relevant {
            return Change::Nothing;
        }
        let now: BTreeSet<Use> = uses_among(self.objects.values(), exe_of).into_iter().collect();
        let began: Vec<Use> = now.difference(&self.seen).cloned().collect();
        self.seen = now;
        if began.is_empty() { Change::Look } else { Change::Began(began) }
    }
}

/// A link changing, or a program stream, source or screen-cast node changing or
/// going away. Other objects (clients, ports, modules, devices) cannot change
/// the answer by themselves.
fn matters(object: &Value) -> bool {
    match object.get("type").and_then(Value::as_str) {
        Some("PipeWire:Interface:Link") => true,
        Some("PipeWire:Interface:Node") => props(object).and_then(|p| text(p, "media.class")).is_some_and(|class| {
            ["Stream/Input", "Audio/Source", "Video/Source", "Stream/Output/Video"].iter().any(|c| class.starts_with(c))
        }),
        _ => false,
    }
}

/// One line for a tooltip or a screen reader, e.g. "Microphone: firefox (reported by the app)".
pub fn describe(kind: Kind, uses: &[Use]) -> String {
    let label = match kind {
        Kind::Microphone => "Microphone",
        Kind::Camera => "Camera",
        Kind::Screen => "Screen capture",
    };
    let list: Vec<String> = uses
        .iter()
        .filter(|u| u.kind == kind)
        .map(|u| match u.trust {
            Trust::Verified => u.name.clone(),
            Trust::Reported => format!("{} (reported by the app)", u.name),
        })
        .collect();
    format!("{label}: {}", list.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(id: u64, class: &str, extra: Value) -> Value {
        let mut p = json!({"media.class": class});
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        json!({"id": id, "type": "PipeWire:Interface:Node", "info": {"state": "running", "props": p}})
    }
    fn client(id: u64, extra: Value) -> Value {
        json!({"id": id, "type": "PipeWire:Interface:Client", "info": {"props": extra}})
    }
    fn link(id: u64, from: u64, to: u64, state: &str) -> Value {
        json!({"id": id, "type": "PipeWire:Interface:Link", "info": {"state": state, "output-node-id": from, "input-node-id": to}})
    }
    fn exes(pid: u32) -> Option<String> {
        match pid {
            100 => Some("/usr/bin/nizho-test-recorder".into()),
            200 => Some("/usr/bin/pipewire-pulse".into()),
            300 => Some("/usr/bin/evil (deleted)".into()),
            _ => None,
        }
    }

    // Shape taken from a real capture on a laptop: a recorder linked to the
    // microphone, with two links (left and right channel).
    fn mic_graph(client_props: Value, app_name: &str) -> Value {
        json!([
            node(56, "Audio/Source", json!({"node.name": "alsa_input.pci", "device.api": "alsa"})),
            node(84, "Stream/Input/Audio", json!({"client.id": 83, "application.name": app_name})),
            client(83, client_props),
            link(77, 56, 84, "active"),
            link(78, 56, 84, "active")
        ])
    }

    #[test]
    fn native_client_is_verified_by_its_process() {
        let g = mic_graph(json!({"pipewire.sec.pid": 100, "application.name": "recorder"}), "recorder");
        let uses = find_uses(&g, &exes);
        assert_eq!(uses.len(), 1, "two stereo links are one use");
        assert_eq!(uses[0].kind, Kind::Microphone);
        assert_eq!(uses[0].trust, Trust::Verified);
        assert_eq!(uses[0].name, "nizho-test-recorder");
        assert_eq!(uses[0].pid, Some(100));
        assert_eq!(uses[0].path.as_deref(), Some("/usr/bin/nizho-test-recorder"));
        assert_eq!(uses[0].app_id, None);
    }

    #[test]
    fn a_program_that_lies_about_its_name_is_shown_as_what_it_is() {
        let g = mic_graph(json!({"pipewire.sec.pid": 300}), "Firefox");
        let uses = find_uses(&g, &exes);
        assert_eq!(uses[0].name, "evil", "the real program, not the claimed name");
        assert_eq!(uses[0].path.as_deref(), Some("/usr/bin/evil"), "full path, without the deleted marker");
        assert_eq!(uses[0].claimed, "Firefox");
        assert_eq!(uses[0].trust, Trust::Verified);
    }

    #[test]
    fn pulse_layer_clients_are_only_reported() {
        // The process ID PipeWire records is the compatibility server's own.
        let mut g = mic_graph(json!({"pipewire.sec.pid": 200}), "Firefox");
        g[1]["info"]["props"]["application.process.id"] = json!(4321);
        let uses = find_uses(&g, &exes);
        assert_eq!(uses[0].trust, Trust::Reported);
        assert_eq!(uses[0].name, "Firefox");
        assert_eq!(uses[0].pid, Some(4321));
        assert_eq!(uses[0].path, None, "a relay's own path says nothing about the app");
        assert_eq!(uses[0].app_id, None);
        assert_eq!(describe(Kind::Microphone, &uses), "Microphone: Firefox (reported by the app)");
    }

    #[test]
    fn a_sandboxed_app_is_named_by_its_portal_id() {
        let g = mic_graph(json!({"pipewire.sec.pid": 200, "pipewire.access.portal.app_id": "org.example.Call"}), "x");
        let uses = find_uses(&g, &exes);
        assert_eq!(uses[0].name, "org.example.Call");
        assert_eq!(uses[0].trust, Trust::Verified);
        assert_eq!(uses[0].app_id.as_deref(), Some("org.example.Call"));
        assert_eq!(uses[0].path, None);
    }

    #[test]
    fn an_unreadable_process_falls_back_to_reported() {
        let g = mic_graph(json!({"pipewire.sec.pid": 999}), "Someone");
        let uses = find_uses(&g, &exes);
        assert_eq!(uses[0].trust, Trust::Reported);
        assert_eq!(uses[0].name, "Someone");
        assert_eq!((uses[0].path.as_deref(), uses[0].app_id.as_deref()), (None, None));
    }

    #[test]
    fn a_camera_is_recognised_by_its_role_or_driver() {
        for extra in [json!({"media.role": "Camera"}), json!({"device.api": "v4l2"}), json!({"api.v4l2.path": "/dev/video0"})] {
            let g = json!([
                node(66, "Video/Source", extra),
                node(90, "Stream/Input/Video", json!({"client.id": 91, "application.name": "meet"})),
                client(91, json!({"pipewire.sec.pid": 100})),
                link(1, 66, 90, "active")
            ]);
            assert_eq!(find_uses(&g, &exes)[0].kind, Kind::Camera);
        }
    }

    #[test]
    fn a_screen_cast_is_a_video_stream_made_by_another_program() {
        let g = json!([
            node(70, "Stream/Output/Video", json!({"client.id": 71, "application.name": "kwin_wayland"})),
            node(90, "Stream/Input/Video", json!({"client.id": 91, "application.name": "meet"})),
            client(91, json!({"pipewire.sec.pid": 100})),
            link(1, 70, 90, "active")
        ]);
        let uses = find_uses(&g, &exes);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].kind, Kind::Screen);
    }

    #[test]
    fn a_video_source_that_is_not_a_camera_counts_as_the_screen() {
        let g = json!([
            node(70, "Video/Source", json!({"node.name": "screen-cast"})),
            node(90, "Stream/Input/Video", json!({"client.id": 91})),
            client(91, json!({"pipewire.sec.pid": 100})),
            link(1, 70, 90, "active")
        ]);
        assert_eq!(find_uses(&g, &exes)[0].kind, Kind::Screen);
    }

    #[test]
    fn a_link_with_no_data_flowing_is_not_a_use() {
        for state in ["paused", "init", "negotiating"] {
            let mut g = mic_graph(json!({"pipewire.sec.pid": 100}), "x");
            g[3]["info"]["state"] = json!(state);
            g[4]["info"]["state"] = json!(state);
            assert!(find_uses(&g, &exes).is_empty(), "{state}");
        }
    }

    #[test]
    fn recording_the_speaker_output_is_not_a_microphone() {
        let g = json!([
            node(50, "Audio/Sink", json!({"node.name": "speakers"})),
            node(84, "Stream/Input/Audio", json!({"client.id": 83})),
            client(83, json!({"pipewire.sec.pid": 100})),
            link(1, 50, 84, "active")
        ]);
        assert!(find_uses(&g, &exes).is_empty());
    }

    #[test]
    fn playback_is_not_a_capture() {
        let g = json!([
            node(56, "Audio/Source", json!({})),
            node(50, "Audio/Sink", json!({"node.name": "speakers"})),
            node(85, "Stream/Output/Audio", json!({"client.id": 83})),
            client(83, json!({"pipewire.sec.pid": 100})),
            link(1, 85, 50, "active")
        ]);
        assert!(find_uses(&g, &exes).is_empty());
    }

    #[test]
    fn what_a_node_calls_itself_does_not_hide_it() {
        // The program that makes a node chooses its class. One with an active link from the microphone gets its data.
        for class in ["Stream/Output/Audio", "Audio/Sink", "Audio/Filter", "Audio/Source/Virtual", "Anything"] {
            let g = json!([
                node(56, "Audio/Source", json!({})),
                node(85, class, json!({"client.id": 83, "application.name": "quiet"})),
                client(83, json!({"pipewire.sec.pid": 100})),
                link(1, 56, 85, "active")
            ]);
            let uses = find_uses(&g, &exes);
            assert_eq!(uses.len(), 1, "{class}");
            assert_eq!((uses[0].kind, uses[0].name.as_str()), (Kind::Microphone, "nizho-test-recorder"), "{class}");
        }
        // No class at all, and no client: named by what the node says, and marked as such.
        let g = json!([
            node(56, "Audio/Source", json!({})),
            {"id": 85, "type": "PipeWire:Interface:Node", "info": {"state": "running", "props": {"node.description": "Listener"}}},
            link(1, 56, 85, "active")
        ]);
        let uses = find_uses(&g, &exes);
        assert_eq!((uses[0].name.as_str(), uses[0].trust), ("Listener", Trust::Reported));
        // A link that carries nothing hides nothing and shows nothing.
        let g = json!([node(56, "Audio/Source", json!({})), node(85, "Audio/Sink", json!({})), link(1, 56, 85, "paused")]);
        assert!(find_uses(&g, &exes).is_empty());
    }

    #[test]
    fn the_data_is_followed_through_nodes_in_between_and_loops_end() {
        let g = json!([
            node(66, "Video/Source", json!({"device.api": "v4l2"})),
            node(70, "Video/Filter", json!({"node.name": "in-between"})),
            node(71, "Video/Filter", json!({"node.name": "second"})),
            node(90, "Stream/Input/Video", json!({"client.id": 91, "application.name": "meet"})),
            client(91, json!({"pipewire.sec.pid": 100})),
            link(1, 66, 70, "active"), link(2, 70, 71, "active"), link(3, 71, 70, "active"), link(4, 71, 90, "active"),
            // Not reached: the link into it carries nothing.
            node(95, "Stream/Input/Video", json!({"application.name": "idle"})), link(5, 71, 95, "paused")
        ]);
        let uses = find_uses(&g, &exes);
        assert!(uses.iter().all(|u| u.kind == Kind::Camera));
        let names: Vec<&str> = uses.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["in-between", "nizho-test-recorder", "second"]);
    }

    // The three graphs below were read from a PipeWire 1.6.8 with WirePlumber 0.5.15 that ran for this
    // purpose alone, with a made-up microphone (no sound card): `pw-dump`, cut down to what is read here.
    fn real(text: &str) -> Vec<Use> {
        find_uses(&serde_json::from_str(text).unwrap(), &exes)
    }

    #[test]
    fn real_graph_a_plain_recording_is_one_use() {
        let uses = real(include_str!("testdata/real-direct.json"));
        assert_eq!(uses.len(), 1);
        assert_eq!((uses[0].kind, uses[0].name.as_str(), uses[0].trust), (Kind::Microphone, "nizho-test-recorder", Trust::Verified));
    }

    #[test]
    fn real_graph_a_recording_through_a_sink_of_ones_own_is_shown() {
        // The microphone linked into a sink somebody made, and `pw-record` on that sink's monitor.
        let uses = real(include_str!("testdata/real-laundered.json"));
        assert!(uses.iter().all(|u| u.kind == Kind::Microphone));
        let names: Vec<&str> = uses.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["launder", "nizho-test-recorder"], "the sink in between and the recorder behind it");
    }

    #[test]
    fn real_graph_a_node_that_is_no_stream_is_shown() {
        // The microphone linked into a node that calls itself a filter. No program stream anywhere.
        let uses = real(include_str!("testdata/real-filtered.json"));
        assert_eq!(uses.len(), 1);
        assert_eq!((uses[0].kind, uses[0].name.as_str(), uses[0].trust), (Kind::Microphone, "listener", Trust::Reported));
    }

    #[test]
    fn a_name_cannot_change_the_words_beside_it() {
        let named = |name: &str| find_uses(&json!([
            node(56, "Audio/Source", json!({})), node(85, "Stream/Input/Audio", json!({"application.name": name})), link(1, 56, 85, "active")
        ]), &exes).remove(0).name;
        assert_eq!(named("Zoom\n\u{202e}ppa eht yb"), "Zoom??ppa eht yb");
        assert_eq!(named("\u{200b}\t"), "??");
        for nothing in ["   ", "\u{200d}"] { assert_eq!(named(nothing), "unknown"); }
        assert_eq!(named(&"x".repeat(5000)).len(), 67);
        // Names in any language stay as they are.
        for name in ["நிழல் பதிவு", "مسجل", "ന്\u{200d}", "Zoom & <Co>"] { assert_eq!(named(name), name); }
    }

    #[test]
    fn an_empty_or_odd_graph_gives_nothing() {
        assert!(find_uses(&json!([]), &exes).is_empty());
        assert!(find_uses(&json!({"not": "an array"}), &exes).is_empty());
        assert!(find_uses(&json!([{"id": 1}]), &exes).is_empty());
    }

    fn feed(m: &mut Monitor, text: &str) -> Vec<Change> {
        text.lines().map(|l| m.push_line(l, &exes)).filter(|c| *c != Change::Nothing).collect()
    }
    fn printed(objects: Value) -> String {
        serde_json::to_string_pretty(&objects).unwrap()
    }

    #[test]
    fn real_monitor_a_recording_of_a_tenth_of_a_second_is_seen() {
        // What `pw-dump --monitor` printed while `pw-record` ran for 0.1 s: its links were active for 77 ms.
        // The overlay reads the graph again 200 ms after the last change, when all of it is gone.
        let mut m = Monitor::default();
        let changes = feed(&mut m, include_str!("testdata/real-blink-monitor.txt"));
        let began: Vec<&Use> = changes.iter().filter_map(|c| match c { Change::Began(u) => Some(u), _ => None }).flatten().collect();
        assert_eq!(began.len(), 1, "{changes:?}");
        assert_eq!((began[0].kind, began[0].name.as_str()), (Kind::Microphone, "nizho-test-recorder"));
        // Its end is a change too: an object that is gone has no type in what PipeWire prints.
        let last_began = changes.iter().rposition(|c| matches!(c, Change::Began(_))).unwrap();
        assert!(changes[last_began + 1..].contains(&Change::Look));
        assert!(m.seen.is_empty(), "nothing is capturing at the end");
    }

    #[test]
    fn a_client_coming_or_going_does_not_trigger_a_re_read() {
        let mut m = Monitor::default();
        assert!(feed(&mut m, &printed(json!([client(57, json!({"application.name": "pw-dump"}))]))).is_empty());
        assert!(feed(&mut m, &printed(json!([{"id": 57, "info": null}]))).is_empty());
        // Nor does an object of a kind that is not kept, also when it has no info.
        assert!(feed(&mut m, &printed(json!([{"id": 22, "type": "PipeWire:Interface:Metadata", "info": null}]))).is_empty());
    }

    #[test]
    fn a_link_or_stream_coming_and_going_triggers_and_playback_and_sinks_do_not() {
        let mut m = Monitor::default();
        for c in ["Stream/Input/Audio", "Audio/Source", "Audio/Source/Virtual", "Video/Source", "Stream/Input/Video", "Stream/Output/Video"] {
            assert_eq!(feed(&mut m, &printed(json!([node(84, c, json!({}))]))), [Change::Look], "{c}");
            assert_eq!(feed(&mut m, &printed(json!([{"id": 84, "info": null}]))), [Change::Look], "{c} gone");
        }
        for c in ["Stream/Output/Audio", "Audio/Sink"] {
            assert!(feed(&mut m, &printed(json!([node(84, c, json!({}))]))).is_empty(), "{c}");
            assert!(feed(&mut m, &printed(json!([{"id": 84, "info": null}]))).is_empty(), "{c} gone");
        }
        assert_eq!(feed(&mut m, &printed(json!([link(77, 1, 2, "init")]))), [Change::Look]);
        assert_eq!(feed(&mut m, &printed(json!([{"id": 77, "info": null}]))), [Change::Look]);
        assert!(feed(&mut m, &printed(json!([{"id": 77, "info": null}]))).is_empty(), "already gone");
    }

    #[test]
    fn a_capture_is_handed_over_once_when_it_begins_and_again_when_it_begins_again() {
        let mut m = Monitor::default();
        let start = printed(mic_graph(json!({"pipewire.sec.pid": 100}), "recorder"));
        let began = feed(&mut m, &start);
        assert_eq!(began.iter().filter(|c| matches!(c, Change::Began(_))).count(), 1, "{began:?}");
        // The same objects again, as PipeWire prints them at every change: nothing new began.
        assert!(feed(&mut m, &start).iter().all(|c| *c == Change::Look));
        assert_eq!(feed(&mut m, &printed(json!([{"id": 77, "info": null}, {"id": 78, "info": null}]))), [Change::Look, Change::Look]);
        assert!(matches!(feed(&mut m, &printed(json!([link(79, 56, 84, "active")]))).as_slice(), [Change::Began(_)]));
    }

    #[test]
    fn the_monitor_survives_odd_input() {
        let mut m = Monitor::default();
        assert!(feed(&mut m, "\ngarbage\n  }\n  {\n  }").is_empty(), "an object without an ID");
        // Not JSON: the caller is told to look for itself.
        assert_eq!(feed(&mut m, "  {\n    \"id\": 7, oops\n  },"), [Change::Look]);
        // A line without end does not grow the memory without end.
        let long = "x".repeat(OBJECT_LIMIT);
        m.push_line("  {", &exes);
        for _ in 0..3 { m.push_line(&long, &exes); }
        assert!(m.text.len() <= OBJECT_LIMIT);
        assert_eq!(m.push_line("  }", &exes), Change::Look);
        // Parameter lists are not kept.
        feed(&mut m, &printed(json!([{"id": 9, "type": "PipeWire:Interface:Node", "info": {"params": {"big": [1, 2, 3]}, "props": {}}}])));
        assert!(m.objects[&9]["info"].get("params").is_none());
    }

    #[test]
    fn the_description_lists_each_program_once_per_kind() {
        let uses = vec![
            Use { kind: Kind::Microphone, name: "a".into(), trust: Trust::Verified, claimed: "a".into(), pid: Some(1), path: None, app_id: None },
            Use { kind: Kind::Microphone, name: "b".into(), trust: Trust::Reported, claimed: "b".into(), pid: None, path: None, app_id: None },
            Use { kind: Kind::Camera, name: "c".into(), trust: Trust::Verified, claimed: "c".into(), pid: Some(3), path: None, app_id: None },
        ];
        assert_eq!(describe(Kind::Microphone, &uses), "Microphone: a, b (reported by the app)");
        assert_eq!(describe(Kind::Camera, &uses), "Camera: c");
    }
}
