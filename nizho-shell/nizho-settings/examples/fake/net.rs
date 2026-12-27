//! Made-up Wi-Fi networks and Bluetooth devices for the tests. Nothing here
//! reads or changes anything on the computer.

use crate::bluetooth::{Backend as BluetoothBackend, Ops};
use crate::home::{Address, Marked, May};
use crate::wifi::{Backend as WifiBackend, Read, Saved};
use nizho_bluetooth::bluez::{Adapter, Ask, Device, Paired, Request, Snapshot};
use nizho_dashboard::state::{DashboardState, StateUpdate};
use nizho_shell_common::{BrowserSandbox, DnsStatus, SandboxStatus};
use nizho_wifi::nm::{Link, Listing, Network, Outcome, Secret, Security};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What was asked of a stand-in, in order.
pub type Calls = Arc<Mutex<Vec<String>>>;

/// A privacy service that just found everything in place.
pub fn state() -> DashboardState {
    DashboardState {
        available: true, dns_status: DnsStatus::Encrypted, mac_randomization: true, hostname_privacy: true,
        ipv6_privacy: true, firewall: true, sandbox_status: SandboxStatus::Active, browser_sandbox: BrowserSandbox::Persistent,
        last_check: nizho_dashboard::checks::now_secs().saturating_sub(12), phone_link_at_home: true, ..Default::default()
    }
}

pub struct Wifi {
    view: String,
    pub calls: Calls,
    pub outcome: Mutex<Outcome>,
    /// The network in use, when it is not the first one.
    pub used: Mutex<Option<&'static str>>,
    /// How long a reading with a scan, storing a network and the sign-in question take.
    pub slow: Mutex<Duration>,
    /// How long saving a choice takes, as it does while a password is asked for, and why it fails.
    pub saving: Mutex<Duration>,
    pub refused: Mutex<Option<&'static str>>,
    /// Whether "Home-5G" is saved as home, and whether the running connection counts as home.
    pub home: Mutex<(bool, Option<bool>)>,
    /// "Home-5G" is saved with, and uses, the real address; the cable is saved with it, and is in use.
    pub real: Mutex<(bool, bool)>,
    pub cable: Mutex<(bool, bool)>,
    /// How marking a network ends when it is not refused.
    pub marked: Mutex<Marked>,
    /// The kind of security the made-up "Hostel Block C" has now: another router can take its name.
    pub twin: Mutex<Option<Security>>,
    /// A stranger's network with this name is in range, too.
    pub stranger: Mutex<Option<&'static str>>,
    /// The network in use wants a sign-in.
    pub portal: std::sync::atomic::AtomicBool,
    /// NetworkManager says that the network in use has no internet. `asked` counts the checks.
    pub dead: std::sync::atomic::AtomicBool,
    pub asked: std::sync::atomic::AtomicU32,
    /// The line is back, and NetworkManager finds out only when it is asked to look.
    pub back: std::sync::atomic::AtomicBool,
    /// NetworkManager gives no answer when it is asked to look.
    pub mute: std::sync::atomic::AtomicBool,
    /// Says that another program changed the connection. None while nobody listens.
    pub tell: Mutex<Option<std::sync::mpsc::Sender<()>>>,
}

impl Wifi {
    /// `wifi`, `off`, `no-adapter`, `unreadable` or `portal`.
    pub fn new(view: &str) -> Wifi {
        Wifi { view: view.into(), calls: Calls::default(), outcome: Mutex::new(Outcome::Connected), used: Mutex::default(), slow: Mutex::default(), saving: Mutex::default(), refused: Mutex::default(), home: Mutex::new((true, None)), real: Mutex::default(), cable: Mutex::default(), marked: Mutex::new(Marked::Now), twin: Mutex::default(), stranger: Mutex::default(), portal: Default::default(), dead: Default::default(), asked: Default::default(), mute: Default::default(), back: Default::default(), tell: Mutex::default() }
    }

    fn wait(&self) {
        let slow = *self.slow.lock().unwrap();
        std::thread::sleep(slow);
    }

    fn network(name: &str, signal: u8, security: Security, in_use: bool, saved: Option<&str>) -> Network {
        Network { ssid: name.as_bytes().to_vec(), name: name.into(), signal, security, in_use, saved: saved.map(Into::into) }
    }

    pub fn read_now(&self) -> Read {
        let off = self.view == "off";
        let mut networks = if off { Vec::new() } else { vec![
            Self::network("Home-5G", 82, Security::Psk, true, Some("/p/1")),
            Self::network("Banyan-5G", 74, Security::Psk, false, Some("/p/2")),
            Self::network("Filter Kaapi Guest", 68, Security::Open, false, None),
            Self::network("Hostel Block C", 52, Security::Psk, false, None),
            Self::network("Vaigai College", 40, Security::Enterprise, false, None),
            Self::network("Print room", 20, Security::Psk, false, None),
        ] };
        if let Some(used) = *self.used.lock().unwrap() {
            networks.iter_mut().for_each(|n| n.in_use = n.name == used);
        }
        if let Some(kind) = *self.twin.lock().unwrap() {
            networks.iter_mut().filter(|n| n.name == "Hostel Block C").for_each(|n| n.security = kind);
        }
        if let Some(name) = *self.stranger.lock().unwrap() {
            networks.push(Self::network(name, 30, Security::Open, false, None));
        }
        let portal = self.view == "portal" || self.portal.load(std::sync::atomic::Ordering::SeqCst);
        let (home, counts) = *self.home.lock().unwrap();
        let (real, cable) = (*self.real.lock().unwrap(), *self.cable.lock().unwrap());
        let address = |real: bool| Some(if real { Address::Real } else { Address::MadeUp });
        let saved = |uuid: &str, name: &str, wired: bool, home: bool, active: bool| Saved {
            uuid: uuid.into(), name: name.into(), wired, home, active, may: if name == "Old Library" { May::Removed } else { May::Yes }, counts: None, address: Some(Address::MadeUp), profile: Some(format!("/p/{uuid}")),
        };
        Read {
            listing: (self.view != "no-adapter").then(|| Listing { networks, wifi_off: off, portal, no_internet: self.dead.load(std::sync::atomic::Ordering::SeqCst) }),
            saved: (self.view != "nosaved").then(|| vec![
                Saved { counts, address: address(real.0), ..saved("1", "Home-5G", false, home, !off) },
                saved("2", "Banyan-5G", false, false, false),
                Saved { address: address(cable.0), ..saved("3", "Wired connection 1", true, false, cable.1) },
                saved("4", "Old Library", false, false, false),
            ]),
            ids: HashMap::from([("/p/1".into(), "1".into()), ("/p/2".into(), "2".into())]),
            link: (!off).then(|| Link {
                frequency: Some(5220), bitrate: Some(433300), used_address: Some(if real.1 { "00:00:5E:00:53:01" } else { "6E:41:0B:9C:52:D7" }.into()),
                card_address: Some("00:00:5E:00:53:01".into()), interface: Some("wlan0".into()), ipv4: Some("192.0.2.24".into()), router: Some("192.0.2.1".into()),
            }),
        }
    }

    fn note(&self, what: String) {
        self.calls.lock().unwrap().push(what);
    }

    fn saved(&self) -> Result<(), String> {
        let saving = *self.saving.lock().unwrap();
        std::thread::sleep(saving);
        self.refused.lock().unwrap().map_or(Ok(()), |why| Err(why.into()))
    }
}

impl WifiBackend for Wifi {
    fn read(&self) -> Result<Read, ()> {
        self.note("read".into());
        self.wait();
        if self.view == "unreadable" { Err(()) } else { Ok(self.read_now()) }
    }
    fn look(&self) -> Result<Read, ()> {
        if self.view == "unreadable" { Err(()) } else { Ok(Read { saved: None, ..self.read_now() }) }
    }
    fn settled(&self) {
        self.wait();
    }
    fn wants_sign_in(&self) -> Option<bool> {
        self.wait();
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.back.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.dead.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        (!self.mute.load(std::sync::atomic::Ordering::SeqCst)).then(|| self.portal.load(std::sync::atomic::Ordering::SeqCst))
    }
    fn changes(&self, to: std::sync::mpsc::Sender<()>) -> Option<Box<dyn Send>> {
        self.tell.lock().unwrap().replace(to);
        Some(Box::new(()))
    }
    fn set_wireless(&self, on: bool) -> Result<(), String> {
        self.note(format!("wireless {on}"));
        Ok(())
    }
    fn join(&self, network: &Network, secret: &Secret, hidden: bool) -> Outcome {
        let kind = match secret { Secret::None => "none", Secret::Password(_) => "password", Secret::Enterprise(_) => "enterprise" };
        self.note(format!("join {} {kind} {hidden}", network.name));
        *self.outcome.lock().unwrap()
    }
    fn connect_saved(&self, profile: &str) -> Outcome {
        self.note(format!("connect {profile}"));
        *self.outcome.lock().unwrap()
    }
    fn disconnect(&self) -> Result<(), String> {
        self.note("disconnect".into());
        Ok(())
    }
    fn forget(&self, profile: &str) -> Result<(), String> {
        self.note(format!("forget {profile}"));
        Ok(())
    }
    fn set_home(&self, uuid: &str, on: bool) -> Result<Marked, String> {
        self.note(format!("home {uuid} {on}"));
        self.saved()?;
        Ok(self.marked.lock().unwrap().clone())
    }
    fn set_real_address(&self, uuid: &str, wired: bool, real: bool) -> Result<(), String> {
        self.note(format!("real {uuid} {wired} {real}"));
        self.saved()
    }
    fn open_sign_in(&self) -> bool {
        self.note("sign in".into());
        false
    }
    fn watch(&self, to: std::sync::mpsc::Sender<StateUpdate>) {
        let _ = to.send(StateUpdate::Full(Box::new(state())));
    }
}

pub struct Bluetooth {
    view: String,
    pub calls: Calls,
    /// What BlueZ asks when pairing starts.
    pub question: Mutex<Option<Ask>>,
    pub fail: Mutex<Option<&'static str>>,
    /// The search takes a second to start.
    pub slow_search: std::sync::atomic::AtomicBool,
    asks: Mutex<Option<async_channel::Sender<Request>>>,
    pub answered: Arc<Mutex<Vec<Option<String>>>>,
}

impl Bluetooth {
    /// `devices`, `empty`, `off`, `no-adapter` or `unreadable`; for pictures the devices of the
    /// approved ones: `drawn`, `drawn-new` (nothing paired), `drawn-off`, `drawn-none` (nothing
    /// nearby) or `drawn-silent` (a device that does not answer).
    pub fn new(view: &str) -> Bluetooth {
        Bluetooth { view: view.into(), calls: Calls::default(), question: Mutex::new(None), fail: Mutex::new(None), slow_search: Default::default(), asks: Mutex::new(None), answered: Arc::default() }
    }

    fn note(&self, what: &str) -> Result<(), &'static str> {
        self.calls.lock().unwrap().push(what.into());
        match *self.fail.lock().unwrap() {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }
}

/// The page holds its stand-in and the test holds it too, to read what was asked.
pub struct Shared(pub Arc<Bluetooth>);

impl BluetoothBackend for Shared {
    fn open(&self, asks: async_channel::Sender<Request>) -> Result<Arc<dyn Ops>, &'static str> {
        *self.0.asks.lock().unwrap() = Some(asks);
        Ok(self.0.clone())
    }
}

impl BluetoothBackend for Bluetooth {
    fn open(&self, _: async_channel::Sender<Request>) -> Result<Arc<dyn Ops>, &'static str> {
        Ok(Arc::new(Bluetooth::new(&self.view)))
    }
}

impl Bluetooth {
    fn drawn(&self) -> Snapshot {
        let services = |short: &[&str]| short.iter().map(|s| format!("0000{s}-0000-1000-8000-00805f9b34fb")).collect();
        let device = |end: &str, name: &str, icon: &str, paired: bool, connected: bool, has: &[&str]| Device {
            path: format!("/org/bluez/hci0/dev_{end}"), address: format!("02:00:5E:10:23:{end}"), name: name.into(), icon: icon.into(),
            paired, connected, battery: (connected && icon.starts_with("audio")).then_some(80), trusted: Some(paired), services: services(has),
        };
        let mut devices = Vec::new();
        if self.view != "drawn-new" {
            devices.push(device("11", "Mullai Buds", "audio-headphones", true, self.view != "drawn-off", &["110b", "111e", "110c"]));
            devices.push(device("15", "Desk mouse", "input-mouse", true, false, &["1124"]));
        }
        if self.view != "drawn-off" && self.view != "drawn-none" {
            devices.push(device("07", "Hall TV", "video-display", false, false, &["110b"]));
            devices.push(device("02", "Study phone", "phone", false, false, &[]));
            devices.push(device("16", "Study keyboard", "input-keyboard", false, false, &[]));
        }
        Snapshot { adapter: Some(Adapter { path: "/org/bluez/hci0".into(), powered: self.view != "drawn-off", name: "nizho".into(),
            address: "02:00:5E:10:23:E1".into(), discoverable: Some(false), ..Adapter::default() }), devices }
    }
}

impl Ops for Bluetooth {
    fn snapshot(&self) -> Result<Snapshot, &'static str> {
        self.calls.lock().unwrap().push("snapshot".into());
        if self.view == "unreadable" {
            return Err("Bluetooth isn't running on this computer.");
        }
        let device = |n: u8, name: &str, icon: &str, paired: bool, connected: bool| Device {
            path: format!("/org/bluez/hci0/dev_{n}"), address: format!("00:00:5E:00:53:{n:02}"), name: name.into(), icon: icon.into(), paired, connected, battery: (connected && icon.starts_with("audio")).then_some(80), trusted: Some(paired), services: Vec::new(),
        };
        if self.view.starts_with("drawn") {
            return Ok(self.drawn());
        }
        let devices = if self.view == "devices" { vec![
            device(1, "Mullai Buds", "audio-headphones", true, true),
            device(2, "Desk mouse", "input-mouse", true, false),
            device(3, "Vaanam Speaker", "audio-card", false, false),
            device(4, "Study keyboard", "input-keyboard", false, false),
        ] } else { Vec::new() };
        let adapter = (self.view != "no-adapter").then(|| Adapter { path: "/org/bluez/hci0".into(), powered: self.view != "off", name: "nizho".into(), discoverable: Some(false), ..Adapter::default() });
        Ok(Snapshot { adapter, devices })
    }
    fn set_powered(&self, _: &str, on: bool) -> Result<(), &'static str> {
        self.note(if on { "power on" } else { "power off" })
    }
    fn start_discovery(&self, _: &str) -> Result<(), &'static str> {
        let done = self.note("search");
        if self.slow_search.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let _ = self.note("search started");
        }
        done
    }
    fn stop_discovery(&self, _: &str) {
        let _ = self.note("stop search");
    }
    fn pair(&self, device: &str) -> Result<Paired, &'static str> {
        self.note(&format!("pair {device}"))?;
        if self.view == "drawn-silent" {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
        let question = self.question.lock().unwrap().clone();
        if let Some(ask) = question {
            let (reply, answer) = async_channel::bounded(1);
            let asks = self.asks.lock().unwrap().clone().ok_or("no agent")?;
            asks.send_blocking(Request { ask, reply: Some(reply) }).map_err(|_| "no page")?;
            let answer = answer.recv_blocking().ok().flatten();
            self.answered.lock().unwrap().push(answer.clone());
            answer.ok_or("The device turned the pairing down. Put it in pairing mode and try again.")?;
        }
        Ok(Paired::Connected)
    }
    fn cancel_pairing(&self, _: &str) {
        let _ = self.note("cancel pairing");
    }
    fn connect(&self, device: &str) -> Result<(), &'static str> {
        self.note(&format!("connect {device}"))
    }
    fn disconnect(&self, device: &str) -> Result<(), &'static str> {
        self.note(&format!("disconnect {device}"))
    }
    fn forget(&self, _: &str, device: &str) -> Result<(), &'static str> {
        self.note(&format!("forget {device}"))
    }
}
