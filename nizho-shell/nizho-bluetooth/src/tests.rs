use super::*;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use zbus::object_server::SignalEmitter;

#[test]
fn codes_and_pins_are_checked_before_they_are_sent() {
    assert_eq!(passkey_text(42), "000042");
    assert_eq!(valid_passkey(" 012345 "), Some(12345));
    for bad in ["", "1234567", "12a4", "-1"] { assert_eq!(valid_passkey(bad), None, "{bad}"); }
    assert!(valid_pin("0000") && valid_pin("A1b2C3d4E5f6G7h8"));
    for bad in ["", "12 34", "12345678901234567", "12\n"] { assert!(!valid_pin(bad), "{bad:?}"); }
}

#[test]
fn each_failure_has_its_own_plain_words() {
    let f = |name: &str, detail: &str| Failure { name: format!("org.bluez.Error.{name}"), detail: detail.into() };
    assert_eq!(explain(Step::Pair, &f("ConnectionAttemptFailed", "Page Timeout")), NOT_ANSWERING);
    assert_eq!(explain(Step::Connect, &f("Failed", "br-connection-page-timeout")), NOT_ANSWERING);
    assert_eq!(explain(Step::Connect, &f("Failed", "br-connection-refused")), TAKEN);
    assert_eq!(explain(Step::Connect, &f("Failed", "br-connection-busy")), TAKEN);
    assert!(explain(Step::Pair, &f("AuthenticationFailed", "")).contains("code was not accepted"));
    assert!(explain(Step::Pair, &f("AuthenticationTimeout", "")).contains("ran out of time"));
    assert!(explain(Step::Pair, &f("AuthenticationRejected", "")).contains("turned the pairing down"));
    assert!(explain(Step::Pair, &f("NotReady", "")).contains("Bluetooth is off"));
    assert!(explain(Step::Connect, &f("Failed", "br-connection-profile-unavailable")).contains("nothing this computer can connect to"));
    let gone = Failure { name: "org.freedesktop.DBus.Error.UnknownObject".into(), detail: String::new() };
    assert!(explain(Step::Pair, &gone).contains("no longer in view"));
    let none = Failure { name: "org.freedesktop.DBus.Error.ServiceUnknown".into(), detail: String::new() };
    assert!(explain(Step::Search, &none).contains("isn't running"));
    assert!(explain(Step::Power, &f("Failed", "")).contains("airplane mode"));
}

fn value(v: impl Into<zbus::zvariant::Value<'static>>) -> OwnedValue {
    OwnedValue::try_from(v.into()).unwrap()
}

#[test]
fn unnamed_strangers_and_other_adapters_are_left_out() {
    let path = |p: &str| OwnedObjectPath::try_from(p).unwrap();
    let iface = |n: &'static str| zbus::names::OwnedInterfaceName::try_from(n).unwrap();
    let mut objects = Objects::new();
    objects.insert(path("/org/bluez/hci0"), HashMap::from([(iface(ADAPTER), HashMap::from([("Powered".to_string(), value(true))]))]));
    let mut add = |p: &str, props: Vec<(&str, OwnedValue)>| {
        objects.insert(path(p), HashMap::from([(iface(DEVICE), props.into_iter().map(|(k, v)| (k.to_string(), v)).collect())]));
    };
    add("/org/bluez/hci0/dev_1", vec![("Name", value("Test Buds")), ("Alias", value("My Buds")), ("Address", value("00:00:00:00:00:01"))]);
    add("/org/bluez/hci0/dev_2", vec![("Alias", value("00-00-00-00-00-02")), ("Address", value("00:00:00:00:00:02"))]);
    add("/org/bluez/hci0/dev_3", vec![("Paired", value(true)), ("Address", value("00:00:00:00:00:03")), ("Trusted", value(true)), ("UUIDs", value(vec!["0000110b-0000-1000-8000-00805f9b34fb".to_string()]))]);
    add("/org/bluez/hci1/dev_4", vec![("Name", value("Elsewhere"))]);
    // A property of the wrong type is read as missing, not trusted.
    add("/org/bluez/hci0/dev_5", vec![("Name", value(7u32))]);
    objects.get_mut(&path("/org/bluez/hci0/dev_1")).unwrap().insert(iface(BATTERY), HashMap::from([("Percentage".to_string(), value(80u8))]));
    let snap = parse_objects(&objects);
    let adapter = snap.adapter.unwrap();
    assert!(adapter.powered && adapter.discoverable.is_none() && adapter.name.is_empty());
    assert_eq!(snap.devices.iter().map(|d| d.battery).collect::<Vec<_>>(), [Some(80), None]);
    assert_eq!(snap.devices.iter().map(|d| (d.trusted, d.services.len())).collect::<Vec<_>>(), [(None, 0), (Some(true), 1)]);
    let names: Vec<&str> = snap.devices.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["My Buds", "00:00:00:00:00:03"]);
    assert_eq!(parse_objects(&Objects::new()), Snapshot::default());
}

// ── a fake BlueZ on a private bus ───────────────────────────────────────────

pub struct PrivateBus {
    daemon: Child,
    pub address: String,
    dir: std::path::PathBuf,
}

impl PrivateBus {
    pub fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("nizho-fake-bus-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("bus.conf");
        std::fs::write(&config, format!(
            "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\" \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n\
             <busconfig><type>session</type><listen>unix:dir={}</listen><auth>EXTERNAL</auth>\
             <policy context=\"default\"><allow send_destination=\"*\"/><allow receive_sender=\"*\"/><allow own=\"*\"/></policy></busconfig>\n",
            dir.display())).unwrap();
        let mut daemon = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display())).args(["--nofork", "--print-address=1"])
            .stdout(Stdio::piped()).spawn().expect("dbus-daemon");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
        Self { daemon, address: address.trim().to_string(), dir }
    }

    fn builder(&self) -> Builder<'static> {
        Builder::address(self.address.as_str()).unwrap()
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum FakeError {
    #[zbus(error)]
    ZBus(zbus::Error),
    AuthenticationFailed(String),
    AuthenticationCanceled(String),
    ConnectionAttemptFailed(String),
    Failed(String),
}

#[derive(Default, Debug)]
struct Log(Vec<String>);
type Shared = Arc<Mutex<Log>>;

fn note(log: &Shared, what: &str) {
    log.lock().unwrap().0.push(what.to_string());
}

struct FakeManager(Shared);

#[zbus::interface(name = "org.bluez.AgentManager1")]
impl FakeManager {
    fn register_agent(&self, _agent: ObjectPath<'_>, capability: String) {
        note(&self.0, &format!("agent {capability}"));
    }
}

struct FakeAdapter { powered: bool, discovering: bool, log: Shared }

#[zbus::interface(name = "org.bluez.Adapter1")]
impl FakeAdapter {
    #[zbus(property)]
    fn powered(&self) -> bool { self.powered }
    #[zbus(property)]
    fn set_powered(&mut self, on: bool) { self.powered = on; note(&self.log, &format!("powered {on}")); }
    #[zbus(property)]
    fn discovering(&self) -> bool { self.discovering }
    fn start_discovery(&mut self) { self.discovering = true; note(&self.log, "search on"); }
    fn stop_discovery(&mut self) { self.discovering = false; note(&self.log, "search off"); }
    fn remove_device(&self, device: ObjectPath<'_>) { note(&self.log, &format!("forget {device}")); }
}

/// How this fake device behaves when paired: "confirm", "keyboard", "pin", "silent", "busy".
struct FakeDevice { how: &'static str, paired: bool, trusted: bool, connected: bool, log: Shared }

#[zbus::interface(name = "org.bluez.Device1")]
impl FakeDevice {
    #[zbus(property)]
    fn name(&self) -> String { format!("Test {}", self.how) }
    #[zbus(property)]
    fn address(&self) -> String { "00:00:00:00:00:01".into() }
    #[zbus(property)]
    fn paired(&self) -> bool { self.paired }
    #[zbus(property)]
    fn connected(&self) -> bool { self.connected }
    #[zbus(property)]
    fn trusted(&self) -> bool { self.trusted }
    #[zbus(property)]
    fn set_trusted(&mut self, on: bool) { self.trusted = on; note(&self.log, "trusted"); }

    async fn pair(
        &mut self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(signal_emitter)] signals: SignalEmitter<'_>,
    ) -> Result<(), FakeError> {
        let caller = header.sender().unwrap().to_owned();
        let me = ObjectPath::try_from(header.path().unwrap().to_string()).unwrap();
        let agent = zbus::Proxy::new(conn, caller, AGENT_PATH, "org.bluez.Agent1").await?;
        let refused = |_| FakeError::AuthenticationCanceled("refused".into());
        match self.how {
            "confirm" => agent.call::<_, _, ()>("RequestConfirmation", &(&me, 123456u32)).await.map_err(refused)?,
            "keyboard" => {
                for typed in 0..=6u16 {
                    agent.call::<_, _, ()>("DisplayPasskey", &(&me, 4321u32, typed)).await.map_err(refused)?;
                }
            }
            "pin" => {
                let pin: String = agent.call("RequestPinCode", &(&me,)).await.map_err(refused)?;
                if pin != "0000" { return Err(FakeError::AuthenticationFailed("Authentication Failed".into())); }
            }
            "silent" => return Err(FakeError::ConnectionAttemptFailed("Page Timeout".into())),
            _ => {}
        }
        self.paired = true;
        self.paired_changed(&signals).await?;
        note(&self.log, "paired");
        Ok(())
    }

    fn connect(&mut self) -> Result<(), FakeError> {
        if self.how == "busy" { return Err(FakeError::Failed("br-connection-refused".into())); }
        self.connected = true;
        note(&self.log, "connected");
        Ok(())
    }

    fn disconnect(&mut self) { self.connected = false; note(&self.log, "disconnected"); }
}

const HCI: &str = "/org/bluez/hci0";

fn fake_bluez(bus: &PrivateBus, hows: &[&'static str], log: &Shared) -> Connection {
    let mut b = bus.builder()
        .serve_at("/", zbus::fdo::ObjectManager).unwrap()
        .serve_at("/org/bluez", FakeManager(log.clone())).unwrap()
        .serve_at(HCI, FakeAdapter { powered: true, discovering: false, log: log.clone() }).unwrap();
    for how in hows {
        let paired = *how == "known";
        b = b.serve_at(format!("{HCI}/dev_{how}"), FakeDevice { how, paired, trusted: paired, connected: false, log: log.clone() }).unwrap();
    }
    b.name(BLUEZ).unwrap().build().unwrap()
}

/// Answers each question from the window's side, and remembers what was asked.
fn answering(rx: async_channel::Receiver<Request>, answer: Option<&'static str>) -> Arc<Mutex<Vec<Ask>>> {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    std::thread::spawn(move || {
        while let Ok(request) = rx.recv_blocking() {
            seen.lock().unwrap().push(request.ask);
            if let Some(reply) = request.reply { let _ = reply.try_send(answer.map(str::to_owned)); }
        }
    });
    asked
}

#[test]
fn pairing_against_a_fake_bluez() {
    let bus = PrivateBus::new("pair");
    let log: Shared = Default::default();
    let _fake = fake_bluez(&bus, &["confirm", "keyboard", "pin", "silent", "busy", "known"], &log);
    let dev = |how: &str| format!("{HCI}/dev_{how}");
    let start = |answer| {
        let (tx, rx) = async_channel::unbounded();
        (Bluez::start_on(bus.builder(), tx).unwrap(), answering(rx, answer))
    };

    let (bluez, asked) = start(Some("0000"));
    assert!(log.lock().unwrap().0.contains(&"agent KeyboardDisplay".to_string()));
    let snap = bluez.snapshot().unwrap();
    assert_eq!(snap.devices.len(), 6);
    assert!(snap.devices.iter().any(|d| d.paired && d.name == "Test known"));

    // Numbers compared, then paired, remembered and connected, in that order.
    log.lock().unwrap().0.clear();
    assert_eq!(bluez.pair(&dev("confirm")), Ok(Paired::Connected));
    let done: Vec<String> = log.lock().unwrap().0.iter().filter(|l| !l.starts_with("agent")).cloned().collect();
    assert_eq!(done, ["paired", "trusted", "connected"]);
    assert_eq!(asked.lock().unwrap().last(), Some(&Ask::Confirm("123456".into())));
    assert!(bluez.snapshot().unwrap().devices.iter().any(|d| d.path == dev("confirm") && d.paired && d.connected));

    assert_eq!(bluez.pair(&dev("keyboard")), Ok(Paired::Connected));
    assert_eq!(asked.lock().unwrap().last(), Some(&Ask::Show { code: "004321".into(), typed: 6 }));

    assert_eq!(bluez.pair(&dev("pin")), Ok(Paired::Connected));
    assert_eq!(bluez.pair(&dev("silent")), Err(NOT_ANSWERING));
    assert_eq!(bluez.pair(&dev("busy")), Ok(Paired::NotConnected(TAKEN)));

    bluez.set_powered(HCI, false).unwrap();
    bluez.start_discovery(HCI).unwrap();
    assert!(bluez.snapshot().unwrap().adapter.unwrap().discovering);
    bluez.stop_discovery(HCI).unwrap();
    bluez.disconnect(&dev("confirm")).unwrap();
    bluez.forget(HCI, &dev("known")).unwrap();
    let all = log.lock().unwrap().0.clone();
    for want in ["powered false", "search on", "search off", "disconnected", "forget /org/bluez/hci0/dev_known"] {
        assert!(all.iter().any(|l| l == want), "{want} missing from {all:?}");
    }
}

#[test]
fn a_refused_or_wrong_code_does_not_pair() {
    let bus = PrivateBus::new("refuse");
    let log: Shared = Default::default();
    let _fake = fake_bluez(&bus, &["confirm", "pin"], &log);
    let start = |answer| {
        let (tx, rx) = async_channel::unbounded();
        answering(rx, answer);
        Bluez::start_on(bus.builder(), tx).unwrap()
    };
    let no = start(None);
    assert_eq!(no.pair(&format!("{HCI}/dev_confirm")), Err("Pairing was cancelled before it finished."));
    let wrong = start(Some("9999"));
    assert_eq!(wrong.pair(&format!("{HCI}/dev_pin")), Err("The code was not accepted. Start pairing again."));
    assert!(!log.lock().unwrap().0.iter().any(|l| l == "paired" || l == "trusted"));
}

#[test]
fn the_agent_refuses_a_device_nobody_asked_to_pair() {
    let bus = PrivateBus::new("stranger");
    let log: Shared = Default::default();
    let fake = fake_bluez(&bus, &[], &log);
    let (tx, rx) = async_channel::unbounded();
    let asked = answering(rx, Some("0000"));
    let bluez = Bluez::start_on(bus.builder(), tx).unwrap();
    let ours = bluez.conn.unique_name().unwrap().to_string();
    let agent = Proxy::new(&fake, ours, AGENT_PATH, "org.bluez.Agent1").unwrap();
    let path = ObjectPath::try_from("/org/bluez/hci0/dev_x").unwrap();
    assert!(agent.call::<_, _, ()>("RequestAuthorization", &(&path,)).is_err());
    assert!(agent.call::<_, _, String>("RequestPinCode", &(&path,)).is_err());
    assert!(agent.call::<_, _, ()>("AuthorizeService", &(&path, "0000110b")).is_err());
    assert!(asked.lock().unwrap().is_empty());
}

/// Not a test: a fake BlueZ for looking at the window. Prints the bus address and waits.
/// `NIZHO_FAKE_SECS=60 cargo test -p nizho-bluetooth serve_fake -- --ignored --nocapture`
#[test]
#[ignore]
fn serve_fake() {
    let bus = PrivateBus::new("serve");
    let log: Shared = Default::default();
    let _fake = fake_bluez(&bus, &["confirm", "keyboard", "pin", "silent", "busy", "known"], &log);
    println!("FAKE_BUS={}", bus.address);
    let secs = std::env::var("NIZHO_FAKE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    std::thread::sleep(Duration::from_secs(secs));
}
