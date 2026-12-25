//! The sound devices and the default ones, read from `pw-dump`, changed with
//! `wpctl` and then read again. Nothing is filled in: what could not be read is
//! missing, and a change counts only when the next read shows it.

use serde_json::Value;
use std::process::Command;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Output,
    Input,
}

/// What a device is, as far as PipeWire says; used to pick an icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Speakers,
    Headphones,
    Headset,
    Screen,
    Microphone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// PipeWire's own name for the node; it stays the same when the number does not.
    pub node: String,
    id: u32,
    /// The description PipeWire gives, shown as it is.
    pub name: String,
    pub direction: Direction,
    pub kind: Kind,
    pub bluetooth: bool,
    pub usb: bool,
    /// 0.0 to 1.0 and above, on the scale `wpctl` uses. None when not reported.
    pub volume: Option<f64>,
    pub muted: Option<bool>,
    /// The device sound goes to (or comes from) now.
    pub is_default: bool,
}

/// A program that is playing right now.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    /// PipeWire never gives this number to a second stream.
    pub serial: u64,
    id: u32,
    /// The name the program gives itself. What it plays is not read.
    pub app: String,
    pub volume: Option<f64>,
    pub muted: Option<bool>,
    /// Node names of the outputs it is connected to.
    pub outputs: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graph {
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub streams: Vec<Stream>,
    /// Sound cards and sound devices PipeWire knows of, with or without a usable output.
    pub cards: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    MakeDefault,
    Volume(f64),
    Mute(bool),
}

fn text<'a>(props: &'a Value, key: &str) -> Option<&'a str> {
    props.get(key).and_then(Value::as_str).filter(|v| !v.is_empty())
}

fn number(value: &Value) -> Option<u32> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok()).and_then(|v| u32::try_from(v).ok())
}

fn kind(direction: Direction, node: &str, form: &str) -> Kind {
    match (direction, form) {
        (_, "headset" | "hands-free") => Kind::Headset,
        (Direction::Input, _) => Kind::Microphone,
        (_, "headphone") => Kind::Headphones,
        (_, "tv") => Kind::Screen,
        _ if node.contains("hdmi") => Kind::Screen,
        _ => Kind::Speakers,
    }
}

/// A node's volume, on wpctl's scale, and whether it is muted.
fn level(object: &Value) -> (Option<f64>, Option<bool>) {
    let setting = &object["info"]["params"]["Props"];
    let find = |key: &str| setting.as_array().into_iter().flatten().find_map(|p| p.get(key));
    let volume = find("channelVolumes")
        .and_then(Value::as_array)
        .and_then(|c| c.iter().filter_map(Value::as_f64).reduce(f64::max))
        .filter(|v| v.is_finite() && *v >= 0.0)
        // PipeWire stores the cube of the number people (and wpctl) see.
        .map(|v| (v.cbrt() * 100.0).round() / 100.0);
    (volume, find("mute").and_then(Value::as_bool))
}

/// Nizho's own sound filter for a laptop's speakers (system/speakers): neither a device nor an app.
fn speaker_filter(o: &Value) -> bool {
    text(&o["info"]["props"], "node.name").is_some_and(|n| n == "nizho_speakers" || n == "nizho_speakers_out")
}

/// The nodes that take the sound of node `id`.
fn linked(objects: &[Value], id: u32) -> Vec<u32> {
    objects
        .iter()
        .filter(|l| l["type"] == "PipeWire:Interface:Link" && number(&l["info"]["output-node-id"]) == Some(id))
        .filter_map(|l| number(&l["info"]["input-node-id"]))
        .collect()
}

/// The programs playing now, with the outputs each one is linked to.
fn streams(objects: &[Value], outputs: &[Device]) -> Vec<Stream> {
    let mut list: Vec<Stream> = objects
        .iter()
        .filter(|o| o["type"] == "PipeWire:Interface:Node" && o["info"]["state"] == "running")
        .filter_map(|o| {
            let props = &o["info"]["props"];
            // Our own test sound is not an app.
            if props["media.class"] != "Stream/Output/Audio" || props["media.role"] == TEST_ROLE || speaker_filter(o) {
                return None;
            }
            let id = number(&o["id"])?;
            let serial = props["object.serial"].as_u64()?;
            let app = text(props, "application.name").or_else(|| text(props, "node.description"))?.to_owned();
            let mut sinks = linked(objects, id);
            // Through the speaker filter to the speakers behind it.
            if objects.iter().any(|n| speaker_filter(n) && number(&n["id"]).is_some_and(|f| sinks.contains(&f))) {
                sinks.extend(objects.iter().filter(|n| speaker_filter(n)).filter_map(|n| number(&n["id"])).flat_map(|f| linked(objects, f)));
            }
            let mut to: Vec<String> = sinks
                .into_iter()
                .filter_map(|sink| outputs.iter().find(|d| d.id == sink))
                .map(|d| d.node.clone())
                .collect();
            // One link for each channel.
            to.sort();
            to.dedup();
            let (volume, muted) = level(o);
            Some(Stream { serial, id, app, volume, muted, outputs: to })
        })
        .collect();
    list.sort_by(|a, b| (&a.app, a.serial).cmp(&(&b.app, b.serial)));
    list
}

/// Reads the output of `pw-dump`.
pub fn parse(dump: &str) -> Result<Graph, String> {
    let objects: Vec<Value> = serde_json::from_str(dump).map_err(|_| "Unrecognized sound state".to_string())?;
    let is = |o: &Value, what: &str| o["type"].as_str() == Some(what);
    // Without PipeWire's own object the list is not an answer, and "no devices" would be a guess.
    if !objects.iter().any(|o| is(o, "PipeWire:Interface:Core")) {
        return Err("Sound service did not answer".into());
    }

    let mut default_sink = None;
    let mut default_source = None;
    for o in objects.iter().filter(|o| is(o, "PipeWire:Interface:Metadata") && o["props"]["metadata.name"] == "default") {
        for entry in o["metadata"].as_array().into_iter().flatten() {
            let name = entry["value"]["name"].as_str().map(str::to_owned);
            match entry["key"].as_str() {
                Some("default.audio.sink") => default_sink = name,
                Some("default.audio.source") => default_source = name,
                _ => {}
            }
        }
    }

    let cards: Vec<(u32, &Value)> = objects
        .iter()
        .filter(|o| is(o, "PipeWire:Interface:Device"))
        .filter(|o| o["info"]["props"]["media.class"] == "Audio/Device")
        .filter_map(|o| Some((number(&o["id"])?, &o["info"]["props"])))
        .collect();

    let mut graph = Graph { cards: cards.len(), ..Graph::default() };
    for o in objects.iter().filter(|o| is(o, "PipeWire:Interface:Node")) {
        let props = &o["info"]["props"];
        let class = text(props, "media.class").unwrap_or("");
        let (out, input) = (
            class == "Audio/Sink" || class == "Audio/Duplex" || class.starts_with("Audio/Sink/"),
            class == "Audio/Source" || class == "Audio/Duplex" || class.starts_with("Audio/Source/"),
        );
        let (Some(id), Some(node)) = (number(&o["id"]), text(props, "node.name")) else { continue };
        // The stand-in PipeWire makes when there is nothing to play on is not a device.
        if (!out && !input) || node == "auto_null" || speaker_filter(o) {
            continue;
        }
        let card = number(&props["device.id"]).and_then(|want| cards.iter().find(|c| c.0 == want)).map(|c| c.1);
        // A node's own property first, then its card's.
        let prop = |key: &str| text(props, key).or_else(|| card.and_then(|c| text(c, key)));
        let form = prop("device.form-factor").or_else(|| prop("device.form_factor")).unwrap_or("");
        let bus = prop("device.bus").unwrap_or("");
        let (volume, muted) = level(o);
        for (wanted, direction, default) in [(out, Direction::Output, &default_sink), (input, Direction::Input, &default_source)] {
            if !wanted {
                continue;
            }
            let device = Device {
                node: node.to_owned(),
                id,
                name: text(props, "node.description").or_else(|| text(props, "node.nick")).unwrap_or(node).to_owned(),
                direction,
                kind: kind(direction, node, form),
                bluetooth: bus == "bluetooth" || node.starts_with("bluez_"),
                usb: bus == "usb",
                volume,
                muted,
                is_default: default.as_deref() == Some(node),
            };
            match direction {
                Direction::Output => graph.outputs.push(device),
                Direction::Input => graph.inputs.push(device),
            }
        }
    }
    // A stable order: the list must not shuffle between two reads.
    graph.outputs.sort_by(|a, b| (&a.name, &a.node).cmp(&(&b.name, &b.node)));
    graph.inputs.sort_by(|a, b| (&a.name, &a.node).cmp(&(&b.name, &b.node)));
    graph.streams = streams(&objects, &graph.outputs);
    Ok(graph)
}

impl Graph {
    pub fn find(&self, direction: Direction, node: &str) -> Option<&Device> {
        let list = if direction == Direction::Output { &self.outputs } else { &self.inputs };
        list.iter().find(|d| d.node == node)
    }
}

/// Runs one program with its arguments and gives back what it printed.
type Run<'a> = dyn FnMut(&str, &[&str]) -> Result<String, String> + 'a;

fn read_with(run: &mut Run) -> Result<Graph, String> {
    parse(&run("pw-dump", &[])?)
}

/// How often to look again before saying a change could not be confirmed: the
/// default device is moved by the session manager a moment after `wpctl` returns.
const LOOKS: usize = 10;

fn change_with(
    direction: Direction,
    node: &str,
    change: Change,
    run: &mut Run,
    wait: &mut dyn FnMut(),
) -> Result<Graph, String> {
    if let Change::Volume(value) = change {
        if !(value.is_finite() && (0.0..=1.0).contains(&value)) {
            return Err("Invalid requested volume".into());
        }
    }
    // The number is looked up just before use: it is handed to another device
    // once this one is unplugged.
    let id = read_with(run)?.find(direction, node).ok_or("That device is no longer there")?.id.to_string();
    let written = match change {
        Change::MakeDefault => run("wpctl", &["set-default", &id]),
        Change::Volume(value) => run("wpctl", &["set-volume", &id, &format!("{value:.2}")]),
        Change::Mute(muted) => run("wpctl", &["set-mute", &id, if muted { "1" } else { "0" }]),
    };
    written?;
    for look in 0..LOOKS {
        if look > 0 {
            wait();
        }
        let graph = read_with(run)?;
        let device = graph.find(direction, node).ok_or("That device is no longer there")?;
        let done = match change {
            Change::MakeDefault => device.is_default,
            Change::Volume(value) => device.volume.is_some_and(|v| (v - value).abs() < 0.011),
            Change::Mute(muted) => device.muted == Some(muted),
        };
        if done {
            return Ok(graph);
        }
    }
    Err("Audio change could not be confirmed".into())
}

fn change_stream_with(serial: u64, change: Change, run: &mut Run, wait: &mut dyn FnMut()) -> Result<Graph, String> {
    let gone = "That app is no longer playing";
    let find = |g: &Graph| g.streams.iter().find(|s| s.serial == serial).cloned();
    let id = find(&read_with(run)?).ok_or(gone)?.id.to_string();
    match change {
        Change::Volume(value) if value.is_finite() && (0.0..=1.0).contains(&value) => {
            run("wpctl", &["set-volume", &id, &format!("{value:.2}")])?
        }
        Change::Mute(muted) => run("wpctl", &["set-mute", &id, if muted { "1" } else { "0" }])?,
        _ => return Err("Invalid requested change".into()),
    };
    for look in 0..LOOKS {
        if look > 0 {
            wait();
        }
        let graph = read_with(run)?;
        let stream = find(&graph).ok_or(gone)?;
        let done = match change {
            Change::Volume(value) => stream.volume.is_some_and(|v| (v - value).abs() < 0.011),
            Change::Mute(muted) => stream.muted == Some(muted),
            Change::MakeDefault => false,
        };
        if done {
            return Ok(graph);
        }
    }
    Err("Audio change could not be confirmed".into())
}

/// The media role that marks our test sound.
const TEST_ROLE: &str = "Test";

/// A short sound of the Nizho sound theme.
pub const TEST_SOUND: &str = "/usr/share/sounds/Nizho/stereo/desktop-login.wav";

fn test_with(node: &str, file: &str, run: &mut Run) -> Result<(), String> {
    // pw-play would fall back to another output if this one were gone.
    read_with(run)?.find(Direction::Output, node).ok_or("That device is no longer there")?;
    run("pw-play", &["--target", node, "--media-role", TEST_ROLE, file]).map(|_| ())
}

fn system(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new("timeout")
        .args(["--kill-after=1s", "3s", program])
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("Could not query audio: {e}"))?;
    if !output.status.success() {
        return Err(format!("Audio command failed ({})", output.status));
    }
    String::from_utf8(output.stdout).map_err(|_| "Invalid audio response".into())
}

/// The devices as they are now. Blocks; call it off the interface's thread.
pub fn read() -> Result<Graph, String> {
    read_with(&mut system)
}

/// Changes the volume or mute of a playing app and returns what was read afterwards. Blocks.
pub fn change_stream(serial: u64, change: Change) -> Result<Graph, String> {
    change_stream_with(serial, change, &mut system, &mut || std::thread::sleep(Duration::from_millis(100)))
}

/// Plays the test sound on one output. A success means the player ran, not that
/// anything was heard. Blocks for as long as the sound lasts.
pub fn play_test(node: &str) -> Result<(), String> {
    test_with(node, TEST_SOUND, &mut system)
}

/// Makes one change and returns the devices as read afterwards. Blocks.
pub fn change(direction: Direction, node: &str, change: Change) -> Result<Graph, String> {
    change_with(direction, node, change, &mut system, &mut || std::thread::sleep(Duration::from_millis(100)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(id: u32, name: &str, class: &str, extra: Value) -> Value {
        let mut props = json!({ "node.name": name, "node.description": name.to_uppercase(), "media.class": class });
        props.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        json!({ "id": id, "type": "PipeWire:Interface:Node",
                "info": { "props": props, "params": { "Props": [ { "mute": false, "channelVolumes": [0.262144, 0.125] } ] } } })
    }

    fn dump(default_sink: &str, mut more: Vec<Value>) -> String {
        let mut objects = vec![
            json!({ "id": 0, "type": "PipeWire:Interface:Core" }),
            json!({ "id": 37, "type": "PipeWire:Interface:Metadata", "props": { "metadata.name": "default" },
                    "metadata": [ { "subject": 0, "key": "default.audio.sink", "value": { "name": default_sink } },
                                  { "subject": 0, "key": "default.audio.source", "value": { "name": "mic" } } ] }),
        ];
        objects.append(&mut more);
        Value::from(objects).to_string()
    }

    fn two_outputs(default: &str) -> String {
        dump(default, vec![
            node(41, "speakers", "Audio/Sink", json!({})),
            node(46, "out.hdmi-stereo", "Audio/Sink", json!({})),
            node(51, "mic", "Audio/Source", json!({})),
        ])
    }

    #[test]
    fn lists_outputs_and_inputs_with_the_defaults_marked() {
        let graph = parse(&two_outputs("speakers")).unwrap();
        assert_eq!(graph.outputs.iter().map(|d| (d.node.as_str(), d.is_default, d.kind)).collect::<Vec<_>>(),
                   [("out.hdmi-stereo", false, Kind::Screen), ("speakers", true, Kind::Speakers)]);
        assert_eq!(graph.inputs.len(), 1);
        assert!(graph.inputs[0].is_default);
        assert_eq!(graph.inputs[0].kind, Kind::Microphone);
        // The louder channel, on wpctl's scale.
        assert_eq!(graph.outputs[1].volume, Some(0.64));
        assert_eq!(graph.outputs[1].muted, Some(false));
    }

    #[test]
    fn what_the_card_says_is_used_for_its_outputs() {
        let card = json!({ "id": 60, "type": "PipeWire:Interface:Device",
            "info": { "props": { "media.class": "Audio/Device", "device.form-factor": "headset", "device.bus": "bluetooth" } } });
        let camera = json!({ "id": 61, "type": "PipeWire:Interface:Device", "info": { "props": { "media.class": "Video/Device" } } });
        let graph = parse(&dump("x", vec![card, camera, node(70, "buds", "Audio/Sink", json!({ "device.id": 60 }))])).unwrap();
        assert_eq!(graph.cards, 1);
        assert_eq!((graph.outputs[0].kind, graph.outputs[0].bluetooth, graph.outputs[0].usb), (Kind::Headset, true, false));
    }

    #[test]
    fn the_stand_in_output_and_programs_playing_are_not_devices() {
        let graph = parse(&dump("auto_null", vec![
            node(80, "auto_null", "Audio/Sink", json!({})),
            node(81, "Firefox", "Stream/Output/Audio", json!({})),
            node(82, "camera", "Video/Source", json!({})),
        ])).unwrap();
        assert_eq!(graph, Graph::default());
    }

    #[test]
    fn what_is_not_reported_stays_missing() {
        let bare = json!({ "id": 9, "type": "PipeWire:Interface:Node",
            "info": { "props": { "node.name": "bare", "media.class": "Audio/Sink" } } });
        let d = &parse(&dump("other", vec![bare])).unwrap().outputs[0];
        assert_eq!((d.volume, d.muted, d.is_default, d.name.as_str()), (None, None, false, "bare"));
    }

    #[test]
    fn a_failed_or_empty_read_is_an_error_not_an_empty_list() {
        for text in ["", "[]", "{}", "not json"] {
            assert!(parse(text).is_err(), "{text:?}");
        }
    }

    /// A fake sound service: `wpctl set-default 46` moves the default after `after` more reads.
    fn fake(after: usize, calls: &mut Vec<String>) -> impl FnMut(&str, &[&str]) -> Result<String, String> + '_ {
        let (mut asked, mut reads) = (false, 0);
        move |program, args| {
            calls.push(format!("{program} {}", args.join(" ")).trim().to_owned());
            if program == "wpctl" {
                asked = true;
                return Ok(String::new());
            }
            if asked {
                reads += 1;
            }
            Ok(two_outputs(if asked && reads > after { "out.hdmi-stereo" } else { "speakers" }))
        }
    }

    #[test]
    fn a_new_default_is_waited_for_and_read_back() {
        let mut calls = Vec::new();
        let mut waits = 0;
        let graph = change_with(Direction::Output, "out.hdmi-stereo", Change::MakeDefault, &mut fake(2, &mut calls), &mut || waits += 1).unwrap();
        assert!(graph.find(Direction::Output, "out.hdmi-stereo").unwrap().is_default);
        assert_eq!(calls[..2], ["pw-dump", "wpctl set-default 46"]);
        assert_eq!(waits, 2);
    }

    #[test]
    fn a_change_that_never_shows_is_not_called_done() {
        let mut calls = Vec::new();
        let result = change_with(Direction::Output, "out.hdmi-stereo", Change::MakeDefault, &mut fake(100, &mut calls), &mut || {});
        assert_eq!(result.unwrap_err(), "Audio change could not be confirmed");
        assert_eq!(calls.len(), 2 + LOOKS);
        let result = change_with(Direction::Output, "speakers", Change::Mute(true), &mut fake(0, &mut calls), &mut || {});
        assert!(result.is_err());
    }

    #[test]
    fn nothing_is_written_for_a_device_that_is_gone_or_a_bad_volume() {
        for (node, change) in [("unplugged", Change::MakeDefault), ("speakers", Change::Volume(f64::NAN)), ("speakers", Change::Volume(1.5))] {
            let mut calls = Vec::new();
            assert!(change_with(Direction::Output, node, change, &mut fake(0, &mut calls), &mut || {}).is_err());
            assert!(!calls.iter().any(|c| c.starts_with("wpctl")), "{calls:?}");
        }
    }

    fn playing(state: &str, serial: u64, volume: f64) -> Vec<Value> {
        let mut app = node(90, "firefox", "Stream/Output/Audio", json!({ "application.name": "Firefox", "object.serial": serial }));
        app["info"]["state"] = json!(state);
        app["info"]["params"]["Props"][0]["channelVolumes"] = json!([volume * volume * volume]);
        let link = |id: u32| json!({ "id": id, "type": "PipeWire:Interface:Link", "info": { "output-node-id": 90, "input-node-id": 41 } });
        vec![node(41, "speakers", "Audio/Sink", json!({})), app, link(91), link(92)]
    }

    #[test]
    fn only_apps_that_are_playing_are_listed_with_where_they_play() {
        let graph = parse(&dump("speakers", playing("running", 500, 0.8))).unwrap();
        assert_eq!(graph.streams.len(), 1);
        let s = &graph.streams[0];
        assert_eq!((s.app.as_str(), s.volume, s.outputs.as_slice()), ("Firefox", Some(0.8), &["speakers".to_string()][..]));
        assert!(parse(&dump("speakers", playing("idle", 500, 0.8))).unwrap().streams.is_empty());
        let mut test = playing("running", 500, 0.8);
        test[1]["info"]["props"]["media.role"] = json!("Test");
        assert!(parse(&dump("speakers", test)).unwrap().streams.is_empty());
    }

    #[test]
    fn the_speaker_filter_is_not_shown_and_apps_still_play_on_the_speakers() {
        let mut out = node(71, "nizho_speakers_out", "Stream/Output/Audio", json!({ "object.serial": 7 }));
        out["info"]["state"] = json!("running");
        let link = |id: u32, from: u32, to: u32| json!({ "id": id, "type": "PipeWire:Interface:Link", "info": { "output-node-id": from, "input-node-id": to } });
        let mut nodes = playing("running", 500, 0.8);
        nodes.truncate(2);
        nodes.extend([node(70, "nizho_speakers", "Audio/Sink", json!({})), out, link(91, 90, 70), link(92, 71, 41)]);
        let graph = parse(&dump("speakers", nodes)).unwrap();
        assert_eq!(graph.outputs.iter().map(|d| d.node.as_str()).collect::<Vec<_>>(), ["speakers"]);
        assert_eq!(graph.streams.len(), 1);
        assert_eq!(graph.streams[0].outputs, ["speakers"]);
    }

    #[test]
    fn an_app_that_stopped_is_not_written_to_even_when_its_number_is_reused() {
        let mut calls = Vec::new();
        let result = change_stream_with(500, Change::Volume(0.3), &mut |program, _| {
            calls.push(program.to_string());
            Ok(dump("speakers", playing("running", 501, 0.8)))
        }, &mut || {});
        assert_eq!(result.unwrap_err(), "That app is no longer playing");
        assert_eq!(calls, ["pw-dump"]);
        let mut volume = 0.8;
        let graph = change_stream_with(500, Change::Volume(0.3), &mut |program, args| {
            if program == "wpctl" {
                assert_eq!(args, ["set-volume", "90", "0.30"]);
                volume = 0.3;
            }
            Ok(dump("speakers", playing("running", 500, volume)))
        }, &mut || {});
        assert_eq!(graph.unwrap().streams[0].volume, Some(0.3));
    }

    #[test]
    fn the_test_sound_is_not_played_somewhere_else() {
        let mut calls = Vec::new();
        let mut run = |program: &str, args: &[&str]| {
            calls.push(format!("{program} {}", args.join(" ")));
            Ok(two_outputs("speakers"))
        };
        assert!(test_with("unplugged", "/x.wav", &mut run).is_err());
        assert!(test_with("speakers", "/x.wav", &mut run).is_ok());
        assert_eq!(calls, ["pw-dump ", "pw-dump ", "pw-play --target speakers --media-role Test /x.wav"]);
    }

    #[test]
    fn a_failed_write_is_reported() {
        let result = change_with(Direction::Output, "speakers", Change::Mute(true), &mut |program, _| {
            if program == "wpctl" { Err("timed out".into()) } else { Ok(two_outputs("speakers")) }
        }, &mut || {});
        assert_eq!(result.unwrap_err(), "timed out");
    }

    #[test]
    fn the_image_names_the_package_of_the_programs_this_runs() {
        // pw-dump and pw-play come from pipewire-utils.
        let containerfile = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Containerfile");
        let text = std::fs::read_to_string(containerfile).expect("Containerfile");
        assert!(text.lines().any(|l| !l.trim_start().starts_with('#') && l.split_whitespace().any(|w| w == "pipewire-utils")));
    }
}
