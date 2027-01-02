//! Made-up stand-ins for the preview and the tests. Every device, app and state
//! here is invented; nothing is read from or changed on the computer.

use crate::health::Backend as HealthBackend;
use crate::permissions::{App, Backend as AppsBackend};
use crate::share::{Backend as ShareBackend, Network, Secret, Security};
use crate::privacy::Backend as PrivacyBackend;
use crate::sound::Backend as SoundBackend;
use crate::touchpad::{Backend as TouchpadBackend, Pad as TouchpadPad, Setting};
use nizho_dashboard::activity::{parse_log_line, LogEvent};
use nizho_dashboard::checks::now_secs;
use nizho_dashboard::dns::{DnsMode, Net, Nets};
use nizho_dashboard::state::{DashboardState, ReliabilityState, StateUpdate};
use nizho_shell_common::{BrowserSandbox, DnsStatus, SandboxStatus};
use nizho_sound::graph::{self, Change, Direction, Graph};
use std::sync::mpsc::Sender;
use std::sync::Arc;

pub struct Sound {
    view: String,
}

impl Sound {
    /// `devices`, `long`, `none` or `unreadable`; else a laptop as in the approved pictures: `speaker`,
    /// `gone`, `buds`, `muted`, `apps`, `mic`, `silent` or `quiet`.
    pub fn new(view: &str) -> Sound {
        Sound { view: view.into() }
    }

    fn graph(&self) -> Result<Graph, String> {
        if self.view == "unreadable" {
            return Err("no answer".into());
        }
        let core = r#"{"id":0,"type":"PipeWire:Interface:Core"}"#.to_string();
        if self.view == "none" {
            return graph::parse(&format!("[{core}]"));
        }
        if !matches!(self.view.as_str(), "devices" | "long") {
            return laptop(&self.view);
        }
        let node = |id: u32, name: &str, words: &str, class: &str, form: &str, volume: f64, extra: &str| {
            let cubed = volume.powi(3);
            format!(r#"{{"id":{id},"type":"PipeWire:Interface:Node","info":{{"state":"running","props":{{"node.name":"{name}","node.description":"{words}","media.class":"{class}","device.form-factor":"{form}","object.serial":{id}{extra}}},"params":{{"Props":[{{"mute":false,"channelVolumes":[{cubed}]}}]}}}}}}"#)
        };
        let link = |from: u32, to: u32| format!(r#"{{"id":{},"type":"PipeWire:Interface:Link","info":{{"output-node-id":{from},"input-node-id":{to}}}}}"#, 900 + from);
        let buds = if self.view == "long" { "மலர் இல்லம் வரவேற்பறை ஒலிபெருக்கி" } else { "Mullai Buds" };
        let app = if self.view == "long" { "A music player with a rather long name indeed" } else { "Music" };
        let objects = [
            core,
            r#"{"id":1,"type":"PipeWire:Interface:Metadata","props":{"metadata.name":"default"},"metadata":[{"key":"default.audio.sink","value":{"name":"buds"}},{"key":"default.audio.source","value":{"name":"budsmic"}}]}"#.into(),
            node(10, "buds", buds, "Audio/Sink", "headphone", 0.64, r#","device.bus":"bluetooth","audio.channels":2,"audio.position":"FL,FR""#),
            node(11, "laptop", "Laptop speakers", "Audio/Sink", "internal", 0.5, r#","device.bus":"pci","audio.channels":2,"audio.position":"FL,FR""#),
            node(12, "hdmi-stereo", "Screen speakers", "Audio/Sink", "", 1.0, ""),
            node(13, "budsmic", "Buds microphone", "Audio/Source", "headset", 0.8, r#","device.bus":"bluetooth","audio.channels":1,"audio.position":"MONO""#),
            node(14, "lapmic", "Laptop microphone", "Audio/Source", "microphone", 0.7, ""),
            node(20, "ff", "ff", "Stream/Output/Audio", "", 0.8, r#","application.name":"Firefox""#),
            node(21, "music", "music", "Stream/Output/Audio", "", 0.45, &format!(r#","application.name":"{app}""#)),
            link(20, 10),
            link(21, 10),
        ];
        graph::parse(&format!("[{}]", objects.join(",")))
    }
}

/// A laptop's own sound card with three screen sockets and one microphone socket.
fn laptop(view: &str) -> Result<Graph, String> {
    let route = |direction: &str, at: u32, words: &str, kind: &str, available: &str| {
        format!(r#"{{"direction":"{direction}","device":{at},"devices":[{at}],"description":"{words}","available":"{available}","info":[1,"port.type","{kind}"]}}"#)
    };
    let routes = [
        route("Output", 1, "Speaker", "speaker", "unknown"),
        route("Output", 2, "HDMI / DisplayPort 1", "hdmi", "no"),
        route("Output", 3, "HDMI / DisplayPort 2", "hdmi", "no"),
        route("Output", 4, "HDMI / DisplayPort 3", "hdmi", "no"),
        route("Input", 6, "Digital Microphone", "mic", "unknown"),
        route("Input", 7, "Stereo Microphone", "mic", "no"),
    ]
    .join(",");
    let node = |id: u32, name: &str, words: &str, class: &str, volume: Option<f64>, muted: bool, extra: &str| {
        let level = volume.map(|v| format!(r#","channelVolumes":[{}]"#, v.powi(3))).unwrap_or_default();
        format!(r#"{{"id":{id},"type":"PipeWire:Interface:Node","info":{{"state":"running","props":{{"node.name":"{name}","node.description":"{words}","media.class":"{class}","object.serial":{id}{extra}}},"params":{{"Props":[{{"mute":{muted}{level}}}]}}}}}}"#)
    };
    let part = |at: u32| format!(r#","device.id":30,"card.profile.device":{at},"audio.channels":2,"audio.position":"FL,FR""#);
    let link = |from: u32, to: u32| format!(r#"{{"id":{},"type":"PipeWire:Interface:Link","info":{{"output-node-id":{from},"input-node-id":{to}}}}}"#, 900 + from);
    let full = "Raptor Lake-P/U/H cAVS";
    let sink = if view == "gone" { "alsa.hdmi1" } else { "alsa.speaker" };
    let mut objects = vec![
        r#"{"id":0,"type":"PipeWire:Interface:Core"}"#.to_string(),
        format!(r#"{{"id":1,"type":"PipeWire:Interface:Metadata","props":{{"metadata.name":"default"}},"metadata":[{{"key":"default.audio.sink","value":{{"name":"{sink}"}}}},{{"key":"default.audio.source","value":{{"name":"alsa.dmic"}}}}]}}"#),
        format!(r#"{{"id":30,"type":"PipeWire:Interface:Device","info":{{"props":{{"media.class":"Audio/Device","device.bus":"pci","device.form-factor":"internal"}},"params":{{"Route":[{routes}],"EnumRoute":[{routes}]}}}}}}"#),
        node(10, "alsa.speaker", &format!("{full} Speaker"), "Audio/Sink", Some(0.7), view == "muted", &part(1)),
    ];
    for n in 1..=3 {
        objects.push(node(10 + n, &format!("alsa.hdmi{n}"), &format!("{full} HDMI / DisplayPort {n} Output"), "Audio/Sink", Some(1.0), false, &part(1 + n)));
    }
    if view != "quiet" {
        let level = (view != "silent").then_some(1.0);
        objects.push(node(20, "alsa.dmic", &format!("{full} Digital Microphone"), "Audio/Source", level, false, &part(6)));
        objects.push(node(21, "alsa.mic", &format!("{full} Stereo Microphone"), "Audio/Source", Some(1.0), view == "mic", &part(7)));
    }
    if view == "buds" {
        objects.push(node(40, "bluez_output.buds", "Mullai Buds", "Audio/Sink", Some(0.4), false,
                          r#","device.bus":"bluetooth","device.form-factor":"headphone","audio.channels":2,"audio.position":"FL,FR""#));
    }
    if matches!(view, "apps" | "muted") {
        objects.push(node(50, "ff", "ff", "Stream/Output/Audio", Some(0.6), false, r#","application.name":"Firefox""#));
        objects.push(link(50, 10));
    }
    if view == "muted" {
        objects.push(node(51, "chat", "chat", "Stream/Output/Audio", Some(0.8), true, r#","application.name":"Sangam Chat""#));
        objects.push(link(51, 10));
    }
    graph::parse(&format!("[{}]", objects.join(",")))
}

impl SoundBackend for Sound {
    fn read(&self) -> Result<Graph, String> {
        self.graph()
    }
    fn device(&self, _: Direction, _: &str, _: Change) -> Result<Graph, String> {
        Err("preview".into())
    }
    fn stream(&self, _: u64, _: Change) -> Result<Graph, String> {
        Err("preview".into())
    }
    fn test(&self, _: &str) -> Result<(), String> {
        Err("preview".into())
    }
}

/// One touchpad that counts this many fingers, and what was asked of it.
pub struct Touchpad {
    fingers: u8,
    pub kwinrc: std::sync::Mutex<String>,
    pub pad: std::sync::Mutex<Option<TouchpadPad>>,
    pub calls: std::sync::Mutex<Vec<String>>,
}

impl Touchpad {
    pub fn new(fingers: u8) -> Touchpad {
        let pad = TouchpadPad {
            id: "event5".into(), name: "ELAN2204:00 04F3:3109 Touchpad".into(), natural: Some(true), tap: Some(true), speed: 1.0,
            natural_default: true, tap_default: true,
        };
        Touchpad { fingers, kwinrc: Default::default(), pad: std::sync::Mutex::new(Some(pad)), calls: Default::default() }
    }
}

impl TouchpadBackend for Touchpad {
    fn hardware(&self) -> String {
        let keys = ["0", "420", "2420", "6420", "e420", "e520"][usize::from(self.fingers)];
        if self.fingers == 0 {
            return String::new();
        }
        format!("N: Name=\"ELAN2204:00 04F3:3109 Touchpad\"\nB: PROP=5\nB: KEY={keys} 10000 0 0 0 0\nB: ABS=260800000000003\n")
    }
    fn kwinrc(&self) -> String {
        self.kwinrc.lock().unwrap().clone()
    }
    /// Does what kwriteconfig6 does to one key of the group.
    fn write(&self, args: &[String]) -> bool {
        self.calls.lock().unwrap().push(args[5..].join(" "));
        let mut text = self.kwinrc.lock().unwrap();
        let mut lines: Vec<String> = text.lines().filter(|l| !l.starts_with(&format!("{}=", args[6])) && *l != "[NizhoGestures]").map(String::from).collect();
        if args[7] != "--delete" {
            lines.push(format!("{}={}", args[6], args[7]));
        }
        *text = format!("[NizhoGestures]\n{}\n", lines.join("\n"));
        true
    }
    fn pads(&self) -> Result<Vec<TouchpadPad>, String> {
        self.pad.lock().unwrap().clone().map(|p| vec![p]).ok_or("no answer".into())
    }
    fn set(&self, _: &TouchpadPad, what: Setting) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("{what:?}"));
        let mut pad = self.pad.lock().unwrap();
        let pad = pad.as_mut().ok_or("no answer")?;
        match what {
            Setting::Natural(on) => pad.natural = Some(on),
            Setting::Tap(on) => pad.tap = Some(on),
            Setting::Speed(by) => pad.speed = by,
            Setting::Default => (pad.natural, pad.tap, pad.speed) = (Some(true), Some(true), 1.0),
        }
        Ok(())
    }
    fn plasma(&self, _: &str) -> bool {
        true
    }
}

pub struct Privacy {
    view: String,
    /// The events keep their times, as in a real log.
    started: u64,
}

impl Privacy {
    /// `good`, `quiet` (an empty log), `attention`, `paused`, `stale` or `unavailable`.
    pub fn new(view: &str) -> Privacy {
        Privacy { view: view.into(), started: now_secs() }
    }

    fn state(&self) -> DashboardState {
        if self.view == "unavailable" {
            return DashboardState::default();
        }
        let dns_status = match self.view.as_str() {
            "attention" => DnsStatus::Plaintext,
            "paused" => DnsStatus::PausedForSignIn,
            _ => DnsStatus::Encrypted,
        };
        DashboardState {
            available: true,
            dns_status,
            mac_randomization: true,
            hostname_privacy: true,
            ipv6_privacy: true,
            firewall: true,
            phone_link_at_home: true,
            sandbox_status: SandboxStatus::Active,
            browser_sandbox: BrowserSandbox::Persistent,
            last_check: now_secs() - if self.view == "stale" { 600 } else { 12 },
            ..Default::default()
        }
    }
}

impl PrivacyBackend for Privacy {
    fn watch(&self, to: Sender<StateUpdate>) {
        let _ = to.send(StateUpdate::Full(Box::new(self.state())));
    }
    fn reapply(&self, to: Sender<StateUpdate>) {
        let _ = to.send(StateUpdate::EnforceResult(Err("this is a preview".into())));
    }
    fn networks(&self) -> Nets {
        Nets { list: vec![Net { dev: "wlan0".into(), name: "Home-5G".into(), uuid: "u1".into(), main: true, open: Some(false) }], server: "dns.quad9.net".into(), ..Default::default() }
    }
    fn use_temporary_addresses(&self, _: &Net) -> Result<(), String> {
        Ok(())
    }
    fn choose_again(&self, _: &str, _: Option<&Net>) -> Result<(), String> {
        Ok(())
    }
    fn keep_open(&self, _: &[String]) -> Result<(), String> {
        Err("preview".into())
    }
    fn close_ports(&self) -> Result<(), String> {
        Err("preview".into())
    }
    fn open_ports(&self) -> Result<(), String> {
        Err("preview".into())
    }
    fn forget_choice(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn use_default_name(&self) -> Result<(), String> {
        Ok(())
    }
    fn choose_dns(&self, _: DnsMode, _: &Net) -> Result<(), String> {
        Err("This is a preview.".into())
    }
    fn values(&self, key: &str) -> Vec<(String, String)> {
        let lines: &[(&str, &str)] = match key {
            "dns" => &[("Server Nizho sets", "dns.quad9.net"), ("Protocol Nizho sets", "DNS over TLS"), ("Connection in use", "Home-5G"), ("Networks allowed to use unencrypted DNS", "None")],
            "mac" => &[("Wi-Fi, address in use", "02:00:5E:10:20:30"), ("Wi-Fi, the card's own", "00:00:5E:00:53:01")],
            "hostname" => &[("Saved name", "nizho"), ("Name in use", "nizho")],
            "ipv6" => &[("Default for new connections", "Temporary address preferred"), ("Wi-Fi (wlan0)", "Temporary address present")],
            _ => &[],
        };
        lines.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect()
    }
    fn events(&self) -> Result<Vec<LogEvent>, String> {
        if self.view == "quiet" {
            return Ok(Vec::new());
        }
        let now = self.started;
        Ok([
            (86_400 + 300, "system", "started", "Nizho privacy daemon started"),
            (86_400 + 240, "mac", "recovered", "Setting confirmed after applying it again"),
            (900, "system", "ready", "All settings confirmed"),
            (600, "dns", "drift", "Setting could not be confirmed; trying again"),
            (540, "dns", "recovered", "Setting confirmed again"),
        ]
        .iter()
        .filter_map(|(ago, cat, ev, msg)| parse_log_line(&format!(r#"{{"ts":{},"cat":"{cat}","ev":"{ev}","msg":"{msg}"}}"#, now - ago)))
        .collect())
    }
    fn apps(&self) -> Arc<dyn AppsBackend> {
        Arc::new(Apps::new(if self.view == "unavailable" { "none" } else { "apps" }))
    }
}

/// Apps that do not exist.
pub struct Apps {
    view: String,
}

impl Apps {
    /// `apps`, `none` or `unreadable`.
    pub fn new(view: &str) -> Apps {
        Apps { view: view.into() }
    }

    fn app(&self, id: &str, name: &str, context: Option<&str>, changed: Option<bool>) -> App {
        App {
            id: id.into(),
            name: name.into(),
            permissions: context.map(|c| format!("[Context]\n{c}\n")),
            changed,
        }
    }
}

impl AppsBackend for Apps {
    fn list(&self) -> Result<Vec<App>, String> {
        match self.view.as_str() {
            "unreadable" => Err("no answer".into()),
            "none" => Ok(Vec::new()),
            _ => Ok(vec![
                self.app("in.example.lipi", "Lipi Notes", Some("filesystems=xdg-documents;"), Some(true)),
                self.app("in.example.kural", "Kural Player", Some("sockets=pulseaudio;\nfilesystems=xdg-music;"), Some(false)),
                self.app("in.example.vaanam", "Vaanam Weather", Some("shared=network;"), Some(false)),
                self.app("in.example.padam", "Padam Editor", Some("shared=network;\nfilesystems=xdg-pictures;"), Some(true)),
                self.app("in.example.sangam", "Sangam Chat", Some("shared=network;\nsockets=pulseaudio;\ndevices=all;"), Some(false)),
                self.app("in.example.nila", "நிலா குறிப்பேடு", None, None),
            ]),
        }
    }
    fn read(&self, id: &str, name: &str) -> App {
        self.list().ok().and_then(|apps| apps.into_iter().find(|a| a.id == id)).unwrap_or_else(|| self.app(id, name, None, None))
    }
    fn change(&self, _: &str, _: Option<&str>) -> Result<(), String> {
        Err("preview".into())
    }
    fn kept(&self, _: &str) -> Option<String> {
        None
    }
    fn put_back(&self, _: &str, _: &str) -> Result<(), String> {
        Err("preview".into())
    }
}

pub struct Health {
    view: String,
}

impl Health {
    /// `good`, `estimate`, `no-sensor` (nothing tells the temperature) or `unavailable`.
    pub fn new(view: &str) -> Health {
        Health { view: view.into() }
    }
}

impl HealthBackend for Health {
    fn watch(&self, to: Sender<StateUpdate>) {
        let estimate = (self.view == "estimate").then(|| ("memory pressure".to_string(), 0.6));
        let reliability = if self.view == "unavailable" {
            ReliabilityState::default()
        } else {
            ReliabilityState {
                available: true,
                health: if estimate.is_some() { "WARN" } else { "OK" }.into(),
                summary: if estimate.is_some() { "Memory use is high." } else { "No monitored check needs attention." }.into(),
                cpu_util: 7.0,
                mem_pct: if estimate.is_some() { 86.0 } else { 41.0 },
                temp_max: if self.view == "no-sensor" { f64::NAN } else { 48.0 },
                prediction: estimate,
                sampled_at: now_secs() - 4,
            }
        };
        let _ = to.send(StateUpdate::Full(Box::new(DashboardState { available: true, reliability, ..Default::default() })));
    }
}

/// A network that does not exist, with a password that opens nothing.
pub struct Share;

impl Share {
    pub fn network(view: &str) -> Network {
        let name = if view == "long" { "மலர் இல்லம் மாடி வீடு 5G" } else { "Home-5G" };
        let security = if view == "open" { Security::Open } else { Security::Wpa };
        Network { uuid: view.into(), name: name.into(), security, hidden: false }
    }
}

impl ShareBackend for Share {
    fn password(&self, uuid: &str) -> Result<Secret, String> {
        if uuid == "refused" {
            return Err("No saved password could be read".into());
        }
        Ok(Secret::new("blue7lotus2pond".into()))
    }
}
