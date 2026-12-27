//! BlueZ over D-Bus: what it knows, what we ask it to do, and the words for each failure.
//! Nothing here touches the screen. Every call blocks, so the window runs them on a worker.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zbus::blocking::{connection::Builder, fdo::ObjectManagerProxy, Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";
const AGENT_PATH: &str = "/org/nizho/bluetooth/agent";

pub type Objects = HashMap<OwnedObjectPath, HashMap<zbus::names::OwnedInterfaceName, HashMap<String, OwnedValue>>>;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Adapter {
    pub path: String,
    pub powered: bool,
    pub discovering: bool,
    /// The name other devices see. Empty when not reported.
    pub name: String,
    /// Empty when not reported.
    pub address: String,
    /// Whether other devices find this computer when they search. None when not reported.
    pub discoverable: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Device {
    pub path: String,
    pub address: String,
    pub name: String,
    pub icon: String,
    pub paired: bool,
    pub connected: bool,
    /// Per cent, from devices that report it while connected.
    pub battery: Option<u8>,
    /// Whether it may connect again without a question. None when not reported.
    pub trusted: Option<bool>,
    /// The services it says it has, as BlueZ lists them.
    pub services: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    pub adapter: Option<Adapter>,
    pub devices: Vec<Device>,
}

fn text(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    props.get(key).and_then(|v| <&str>::try_from(v).ok()).map(str::to_owned)
}

fn flag(props: &HashMap<String, OwnedValue>, key: &str) -> bool {
    props.get(key).and_then(|v| bool::try_from(v).ok()).unwrap_or(false)
}

/// The first adapter and its devices. A device that has not said its name is left out unless it is
/// already paired: a list of bare addresses is no help in choosing.
pub fn parse_objects(objects: &Objects) -> Snapshot {
    let mut paths: Vec<&OwnedObjectPath> = objects.keys().collect();
    paths.sort_by(|a, b| a.as_str().cmp(b.as_str()));

    let iface = |path: &OwnedObjectPath, name: &str| {
        objects.get(path).and_then(|m| m.iter().find(|(k, _)| k.as_str() == name).map(|(_, v)| v))
    };
    let adapter = paths.iter().find_map(|p| {
        iface(p, ADAPTER).map(|a| Adapter {
            path: p.as_str().into(), powered: flag(a, "Powered"), discovering: flag(a, "Discovering"),
            name: text(a, "Alias").unwrap_or_default(), address: text(a, "Address").unwrap_or_default(),
            discoverable: a.get("Discoverable").and_then(|v| bool::try_from(v).ok()),
        })
    });
    let Some(adapter) = adapter else { return Snapshot::default() };

    let devices = paths.iter().filter_map(|p| {
        let d = iface(p, DEVICE)?;
        if !p.as_str().starts_with(&format!("{}/", adapter.path)) { return None; }
        let paired = flag(d, "Paired");
        let name = text(d, "Name");
        if name.is_none() && !paired { return None; }
        let address = text(d, "Address").unwrap_or_default();
        let name = text(d, "Alias").or(name).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| address.clone());
        Some(Device { path: p.as_str().into(), address, name, icon: text(d, "Icon").unwrap_or_default(), paired, connected: flag(d, "Connected"),
            battery: iface(p, BATTERY).and_then(|b| b.get("Percentage")).and_then(|v| u8::try_from(v).ok()).filter(|n| *n <= 100),
            trusted: d.get("Trusted").and_then(|v| bool::try_from(v).ok()),
            services: d.get("UUIDs").and_then(|v| v.try_clone().ok()).and_then(|v| Vec::<String>::try_from(v).ok()).unwrap_or_default() })
    }).collect();

    Snapshot { adapter: Some(adapter), devices }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step { Power, Search, Pair, Connect, Disconnect, Forget }

/// A D-Bus failure: the error's name and BlueZ's own short reason.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Failure {
    pub name: String,
    pub detail: String,
}

impl From<zbus::Error> for Failure {
    fn from(e: zbus::Error) -> Self {
        match e {
            zbus::Error::MethodError(name, detail, _) => Failure { name: name.to_string(), detail: detail.unwrap_or_default() },
            zbus::Error::InputOutput(io) if io.kind() == std::io::ErrorKind::TimedOut => {
                Failure { name: "org.freedesktop.DBus.Error.NoReply".into(), detail: String::new() }
            }
            other => Failure { name: String::new(), detail: other.to_string() },
        }
    }
}

const NOT_ANSWERING: &str = "The device did not answer. Put it in pairing mode, keep it close and try again.";
const TAKEN: &str = "The device refused the connection. It may be connected to another phone or computer. Disconnect it there and try again.";

/// Plain words for what went wrong. BlueZ does not say why a device stayed silent, so those
/// messages give what to check rather than a cause.
pub fn explain(step: Step, f: &Failure) -> &'static str {
    let kind = f.name.rsplit('.').next().unwrap_or("");
    let detail = f.detail.to_ascii_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| detail.contains(w));
    if f.name == "org.freedesktop.DBus.Error.ServiceUnknown" {
        return "Bluetooth isn't running on this computer.";
    }
    match (step, kind) {
        (Step::Power, _) => "Bluetooth could not be switched. A hardware switch or airplane mode may be blocking it.",
        (_, "NotReady") => "Bluetooth is off. Turn it on and try again.",
        (_, "InProgress") => "Bluetooth is still busy with the last request. Wait a moment and try again.",
        (_, "UnknownObject" | "DoesNotExist") => "The device is no longer in view. Search again.",
        (Step::Search, _) => "Could not search for devices. Turn Bluetooth off and on, then try again.",
        (Step::Forget, _) => "Could not forget this device. Try again.",
        (Step::Disconnect, _) => "Could not disconnect this device. Try again.",
        (Step::Pair, "AuthenticationFailed") => "The code was not accepted. Start pairing again.",
        (Step::Pair, "AuthenticationCanceled") => "Pairing was cancelled before it finished.",
        (Step::Pair, "AuthenticationRejected") => "The device turned the pairing down. Put it in pairing mode and try again.",
        (Step::Pair, "AuthenticationTimeout") => "The pairing ran out of time. Try again and answer on both devices.",
        (_, "NoReply") => NOT_ANSWERING,
        _ if says(&["refused", "busy", "limited"]) => TAKEN,
        _ if says(&["timeout", "timed out", "host is down", "host-down", "create-socket", "abort", "no route"])
            || kind == "ConnectionAttemptFailed" => NOT_ANSWERING,
        _ if says(&["profile-unavailable", "profile unavailable", "not available"]) => {
            "The device has nothing this computer can connect to right now. Check that it is on and not in use elsewhere."
        }
        (Step::Pair, _) => "Pairing did not work. Put the device in pairing mode and try again.",
        (Step::Connect, _) => "Could not connect. Check that the device is on, close by and not in use elsewhere.",
    }
}

/// A question or a notice from BlueZ during pairing.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Does the device show this code?
    Confirm(String),
    /// Type the device's PIN here.
    Pin,
    /// Type the six-digit code the device shows here.
    Passkey,
    /// Type this code on the device (a keyboard). `typed` counts the keys pressed so far.
    Show { code: String, typed: u16 },
    /// BlueZ gave up: close whatever is open.
    Cancelled,
}

pub struct Request {
    pub ask: Ask,
    /// Where the answer goes. None for notices.
    pub reply: Option<async_channel::Sender<Option<String>>>,
}

pub fn passkey_text(passkey: u32) -> String {
    format!("{passkey:06}")
}

/// What the user typed, if BlueZ can take it.
pub fn valid_passkey(text: &str) -> Option<u32> {
    let t = text.trim();
    (!t.is_empty() && t.len() <= 6 && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse().ok()).flatten()
}

pub fn valid_pin(text: &str) -> bool {
    (1..=16).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic())
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
pub enum AgentError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
}

/// Answers BlueZ only about the device the user just asked to pair; everything else is turned down.
struct Agent {
    ui: async_channel::Sender<Request>,
    pairing: Arc<Mutex<Option<String>>>,
}

fn rejected() -> AgentError {
    AgentError::Rejected("not accepted".into())
}

impl Agent {
    fn expect(&self, device: &ObjectPath<'_>) -> Result<(), AgentError> {
        let want = self.pairing.lock().unwrap_or_else(|e| e.into_inner());
        if want.as_deref() == Some(device.as_str()) { Ok(()) } else { Err(rejected()) }
    }

    async fn ask(&self, ask: Ask) -> Result<String, AgentError> {
        let (tx, rx) = async_channel::bounded(1);
        self.ui.send(Request { ask, reply: Some(tx) }).await.map_err(|_| rejected())?;
        rx.recv().await.ok().flatten().ok_or_else(rejected)
    }

    async fn tell(&self, ask: Ask) {
        let _ = self.ui.send(Request { ask, reply: None }).await;
    }
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    async fn release(&self) {}

    async fn request_pin_code(&self, device: ObjectPath<'_>) -> Result<String, AgentError> {
        self.expect(&device)?;
        let pin = self.ask(Ask::Pin).await?;
        if valid_pin(&pin) { Ok(pin) } else { Err(rejected()) }
    }

    async fn display_pin_code(&self, device: ObjectPath<'_>, pincode: String) -> Result<(), AgentError> {
        self.expect(&device)?;
        self.tell(Ask::Show { code: pincode, typed: 0 }).await;
        Ok(())
    }

    async fn request_passkey(&self, device: ObjectPath<'_>) -> Result<u32, AgentError> {
        self.expect(&device)?;
        let text = self.ask(Ask::Passkey).await?;
        valid_passkey(&text).ok_or_else(rejected)
    }

    async fn display_passkey(&self, device: ObjectPath<'_>, passkey: u32, entered: u16) -> Result<(), AgentError> {
        self.expect(&device)?;
        self.tell(Ask::Show { code: passkey_text(passkey), typed: entered }).await;
        Ok(())
    }

    async fn request_confirmation(&self, device: ObjectPath<'_>, passkey: u32) -> Result<(), AgentError> {
        self.expect(&device)?;
        self.ask(Ask::Confirm(passkey_text(passkey))).await.map(|_| ())
    }

    // The user pressed Pair on this device, so these need no second question.
    async fn request_authorization(&self, device: ObjectPath<'_>) -> Result<(), AgentError> {
        self.expect(&device)
    }

    async fn authorize_service(&self, device: ObjectPath<'_>, _uuid: String) -> Result<(), AgentError> {
        self.expect(&device)
    }

    async fn cancel(&self) {
        self.tell(Ask::Cancelled).await;
    }
}

#[derive(Debug, PartialEq)]
pub enum Paired {
    Connected,
    /// Paired and remembered, but the connection did not come up.
    NotConnected(&'static str),
}

#[derive(Clone)]
pub struct Bluez {
    conn: Connection,
    pairing: Arc<Mutex<Option<String>>>,
}

impl Bluez {
    /// Connects to the system bus and registers the pairing agent. Questions arrive on `ui`.
    pub fn start(ui: async_channel::Sender<Request>) -> Result<Self, Failure> {
        Self::start_on(Builder::system()?, ui)
    }

    /// The same on any bus, so tests can use a private one with a fake BlueZ.
    #[doc(hidden)]
    pub fn start_on(bus: Builder<'_>, ui: async_channel::Sender<Request>) -> Result<Self, Failure> {
        let pairing = Arc::new(Mutex::new(None));
        let conn = bus
            // BlueZ gives a pairing about a minute; this only ends a call that never returns.
            .method_timeout(Duration::from_secs(120))
            .serve_at(AGENT_PATH, Agent { ui, pairing: pairing.clone() })?
            .build()?;
        let bluez = Self { conn, pairing };
        // With no bluetoothd there is nothing to register with; the window says so from snapshot().
        let _ = bluez.register_agent();
        Ok(bluez)
    }

    fn proxy<'a>(&self, path: &'a str, iface: &'static str) -> Result<Proxy<'a>, Failure> {
        Ok(zbus::blocking::proxy::Builder::new(&self.conn)
            .destination(BLUEZ)?
            .path(path)?
            .interface(iface)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()?)
    }

    fn register_agent(&self) -> Result<(), Failure> {
        let manager = self.proxy("/org/bluez", "org.bluez.AgentManager1")?;
        let path = ObjectPath::from_static_str_unchecked(AGENT_PATH);
        match manager.call::<_, _, ()>("RegisterAgent", &(path, "KeyboardDisplay")).map_err(Failure::from) {
            Err(f) if !f.name.ends_with("AlreadyExists") => Err(f),
            _ => Ok(()),
        }
    }

    pub fn snapshot(&self) -> Result<Snapshot, Failure> {
        let om = ObjectManagerProxy::builder(&self.conn).destination(BLUEZ)?.path("/")?.build()?;
        let objects = om.get_managed_objects().map_err(|e| Failure::from(zbus::Error::from(e)))?;
        Ok(parse_objects(&objects))
    }

    pub fn set_powered(&self, adapter: &str, on: bool) -> Result<(), Failure> {
        self.proxy(adapter, ADAPTER)?.set_property("Powered", on).map_err(|e| Failure::from(zbus::Error::from(e)))
    }

    /// Searching lasts until stop_discovery or until this program leaves the bus.
    pub fn start_discovery(&self, adapter: &str) -> Result<(), Failure> {
        // bluetoothd may have started after the window did.
        let _ = self.register_agent();
        Ok(self.proxy(adapter, ADAPTER)?.call("StartDiscovery", &())?)
    }

    pub fn stop_discovery(&self, adapter: &str) -> Result<(), Failure> {
        Ok(self.proxy(adapter, ADAPTER)?.call("StopDiscovery", &())?)
    }

    /// Pair (unless already paired), remember the device, then connect to it.
    pub fn pair(&self, device: &str) -> Result<Paired, &'static str> {
        let fail = |f: Failure| explain(Step::Pair, &f);
        let _ = self.register_agent();
        let proxy = self.proxy(device, DEVICE).map_err(fail)?;
        *self.pairing.lock().unwrap_or_else(|e| e.into_inner()) = Some(device.to_owned());
        let paired = proxy.call::<_, _, ()>("Pair", &()).map_err(Failure::from);
        let result = match paired {
            Err(f) if !f.name.ends_with("AlreadyExists") => {
                // A call that ran out of time would otherwise leave BlueZ still pairing.
                if f.name.ends_with("NoReply") { self.cancel_pairing(device); }
                Err(fail(f))
            }
            _ => match proxy.set_property("Trusted", true) {
                Err(e) => Ok(Paired::NotConnected(explain(Step::Connect, &Failure::from(zbus::Error::from(e))))),
                Ok(()) => Ok(match self.connect(device) {
                    Ok(()) => Paired::Connected,
                    Err(why) => Paired::NotConnected(why),
                }),
            },
        };
        *self.pairing.lock().unwrap_or_else(|e| e.into_inner()) = None;
        result
    }

    pub fn cancel_pairing(&self, device: &str) {
        if let Ok(p) = self.proxy(device, DEVICE) {
            let _ = p.call::<_, _, ()>("CancelPairing", &());
        }
    }

    pub fn connect(&self, device: &str) -> Result<(), &'static str> {
        let p = self.proxy(device, DEVICE).map_err(|f| explain(Step::Connect, &f))?;
        match p.call::<_, _, ()>("Connect", &()).map_err(Failure::from) {
            Err(f) if !f.name.ends_with("AlreadyConnected") => Err(explain(Step::Connect, &f)),
            _ => Ok(()),
        }
    }

    pub fn disconnect(&self, device: &str) -> Result<(), &'static str> {
        let p = self.proxy(device, DEVICE).map_err(|f| explain(Step::Disconnect, &f))?;
        p.call::<_, _, ()>("Disconnect", &()).map_err(|e| explain(Step::Disconnect, &e.into()))
    }

    pub fn forget(&self, adapter: &str, device: &str) -> Result<(), &'static str> {
        let go = || -> Result<(), Failure> {
            let path = ObjectPath::try_from(device).map_err(zbus::Error::from)?;
            Ok(self.proxy(adapter, ADAPTER)?.call("RemoveDevice", &(path,))?)
        };
        go().map_err(|f| explain(Step::Forget, &f))
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
