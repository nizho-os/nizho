//! The hotspot service against a stand-in NetworkManager and logind on a private bus.
//!
//! Nothing here reaches this computer's real buses or network: the bus is a `dbus-daemon` this
//! test starts on a socket of its own below /tmp, with an environment of its own, and the
//! blocked-list helper and the device count are closures.

use nizho_hotspot::clock::Clock;
use nizho_hotspot::devices::Joined;
use nizho_hotspot::service::{run, Deps, BUS_NAME, PATH};
use nizho_shell_common::bus::answers;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{interface, Connection, Proxy};

#[path = "../examples/made_up.rs"]
#[allow(dead_code)]
mod made_up;

// --- a private bus ---------------------------------------------------------------------------

struct Bus { child: Child, address: String, dir: PathBuf }

impl Bus {
    fn start(tag: &str) -> Bus {
        let dir = PathBuf::from(format!("/tmp/nizho-hotspot-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("run")).unwrap();
        let mut child = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1", &format!("--address=unix:tmpdir={}", dir.display())])
            .env_clear().env("PATH", "/usr/bin:/bin").env("XDG_RUNTIME_DIR", dir.join("run")).env("HOME", &dir)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("dbus-daemon");
        let mut address = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut address).unwrap();
        let address = address.trim().to_string();
        assert!(address.starts_with("unix:") && address.contains(&*dir.to_string_lossy()), "a private socket: {address}");
        Bus { child, address, dir }
    }
    async fn connect(&self) -> Connection {
        zbus::connection::Builder::address(self.address.as_str()).unwrap().build().await.unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// --- the stand-in NetworkManager and logind ---------------------------------------------------

#[derive(Default)]
struct World {
    calls: Vec<String>,
    settings: Vec<HashMap<String, HashMap<String, String>>>,
    options: Vec<HashMap<String, String>>,
    /// What the Wi-Fi card is on: the active-connection path, or "/".
    device_active: String,
    /// active path -> state
    active: HashMap<String, u32>,
    fail_add: Option<(String, String)>,
    never_comes_up: bool,
    cannot_ap: bool,
    no_wifi: bool,
    /// How long a connection stays "deactivating" after it was told to stop.
    lingers: Duration,
    /// 802-11-wireless.mode of the profile the card was on before; None when the profile has none.
    earlier_mode: Option<String>,
    /// What the hotspot's state was each time the blocked-list helper ran.
    hotspot_at_apply: Vec<bool>,
    sleep_holds: Vec<std::os::fd::OwnedFd>,
    next: u32,
    wifi_off: bool,
    /// The cable: None unplugged, else (Driver, Ip4Connectivity).
    cable: Option<(String, u32)>,
    /// The name of the Wi-Fi network the card is on, as raw bytes; empty: on none.
    ssid: Vec<u8>,
}

type Shared = Arc<Mutex<World>>;

fn show(v: &Value<'_>) -> String {
    match v {
        Value::Str(s) => format!("s:{s}"),
        Value::Bool(b) => format!("b:{b}"),
        Value::I32(i) => format!("i:{i}"),
        Value::U32(u) => format!("u:{u}"),
        Value::Array(a) => {
            let items: Vec<String> = a.iter().map(|x| match x { Value::U8(b) => format!("{b:02x}"), other => show(other) }).collect();
            format!("{}[{}]", a.element_signature(), items.join(","))
        }
        Value::Value(inner) => show(inner),
        other => format!("?{other:?}"),
    }
}

struct Manager(Shared);

#[interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        ["/org/freedesktop/NetworkManager/Devices/1", "/org/freedesktop/NetworkManager/Devices/2"]
            .iter().map(|p| ObjectPath::try_from(*p).unwrap().into()).collect()
    }

    async fn add_and_activate_connection2(
        &self, settings: HashMap<String, HashMap<String, OwnedValue>>, device: OwnedObjectPath, specific: OwnedObjectPath,
        options: HashMap<String, OwnedValue>, #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> zbus::fdo::Result<(OwnedObjectPath, OwnedObjectPath, HashMap<String, OwnedValue>)> {
        let path = {
            let mut w = self.0.lock().unwrap();
            w.calls.push(format!("AddAndActivateConnection2 {} {}", device.as_str(), specific.as_str()));
            w.settings.push(settings.iter().map(|(g, kv)| (g.clone(), kv.iter().map(|(k, v)| (k.clone(), show(v))).collect())).collect());
            w.options.push(options.iter().map(|(k, v)| (k.clone(), show(v))).collect());
            if let Some((_name, message)) = w.fail_add.clone() { return Err(zbus::fdo::Error::Failed(message)); }
            w.next += 1;
            let path = format!("/org/freedesktop/NetworkManager/ActiveConnection/{}", w.next);
            let state = if w.never_comes_up { 1 } else { 2 };
            w.active.insert(path.clone(), state);
            w.device_active = path.clone();
            path
        };
        server.at(path.as_str(), Active { world: self.0.clone(), path: path.clone(), settings: "/org/freedesktop/NetworkManager/Settings/77".into(), kind: "802-11-wireless".into() }).await.unwrap();
        let o = |s: &str| OwnedObjectPath::try_from(s.to_string()).unwrap();
        Ok((o("/org/freedesktop/NetworkManager/Settings/77"), o(&path), HashMap::new()))
    }

    async fn deactivate_connection(&self, active: OwnedObjectPath, #[zbus(object_server)] server: &zbus::ObjectServer) -> zbus::fdo::Result<()> {
        let lingers = {
            let mut w = self.0.lock().unwrap();
            w.calls.push(format!("DeactivateConnection {}", active.as_str()));
            match w.active.get_mut(active.as_str()) {
                None => return Err(zbus::fdo::Error::Failed("not active".into())),
                Some(state) => *state = 3, // deactivating: still there, the card still an access point
            }
            w.lingers
        };
        let (world, path, server) = (self.0.clone(), active.to_string(), server.clone());
        let finish = async move {
            tokio::time::sleep(lingers).await;
            { let mut w = world.lock().unwrap(); w.active.remove(&path); w.device_active = "/".into(); }
            let _ = server.remove::<Active, _>(path.as_str()).await;
        };
        if lingers.is_zero() { finish.await } else { tokio::spawn(finish); }
        Ok(())
    }

    #[zbus(property)]
    fn wireless_enabled(&self) -> bool { !self.0.lock().unwrap().wifi_off }

    fn activate_connection(&self, settings: OwnedObjectPath, device: OwnedObjectPath, specific: OwnedObjectPath) -> OwnedObjectPath {
        self.0.lock().unwrap().calls.push(format!("ActivateConnection {} {} {}", settings.as_str(), device.as_str(), specific.as_str()));
        OwnedObjectPath::try_from("/org/freedesktop/NetworkManager/ActiveConnection/900").unwrap()
    }
}

struct Dev { world: Shared, wifi: bool }

#[interface(name = "org.freedesktop.NetworkManager.Device")]
impl Dev {
    #[zbus(property)]
    fn device_type(&self) -> u32 { if self.wifi && !self.world.lock().unwrap().no_wifi { 2 } else { 1 } }
    #[zbus(property)]
    fn state(&self) -> u32 {
        let w = self.world.lock().unwrap();
        if if self.wifi { !w.ssid.is_empty() } else { w.cable.is_some() } { 100 } else { 30 }
    }
    #[zbus(property)]
    fn driver(&self) -> String { self.world.lock().unwrap().cable.clone().map(|c| c.0).unwrap_or_default() }
    #[zbus(property)]
    fn ip4_connectivity(&self) -> u32 { self.world.lock().unwrap().cable.clone().map(|c| c.1).unwrap_or(1) }
    #[zbus(property)]
    fn interface(&self) -> String { if self.wifi { "wlan0".into() } else { "eth0".into() } }
    #[zbus(property)]
    fn active_connection(&self) -> OwnedObjectPath {
        let p = if self.wifi { self.world.lock().unwrap().device_active.clone() } else { "/".into() };
        OwnedObjectPath::try_from(p).unwrap()
    }
}

struct Wireless(Shared);

#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    #[zbus(property)]
    fn wireless_capabilities(&self) -> u32 { if self.0.lock().unwrap().cannot_ap { 0x3f } else { 0x7f } }
    #[zbus(property)]
    fn mode(&self) -> u32 { 2 }
    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(if self.0.lock().unwrap().ssid.is_empty() { "/" } else { ACCESS_POINT }).unwrap()
    }
}

const ACCESS_POINT: &str = "/org/freedesktop/NetworkManager/AccessPoint/1";
struct Point(Shared);

#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl Point {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> { self.0.lock().unwrap().ssid.clone() }
}

struct Active { world: Shared, path: String, settings: String, kind: String }

#[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl Active {
    #[zbus(property)]
    fn state(&self) -> u32 { self.world.lock().unwrap().active.get(&self.path).copied().unwrap_or(4) }
    #[zbus(property)]
    fn connection(&self) -> OwnedObjectPath { OwnedObjectPath::try_from(self.settings.clone()).unwrap() }
    #[zbus(property, name = "Type")]
    fn kind(&self) -> String { self.kind.clone() }
    #[zbus(signal, name = "StateChanged")]
    async fn ended(emitter: &SignalEmitter<'_>, state: u32, reason: u32) -> zbus::Result<()>;
}

struct Stored(Shared);

#[interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
impl Stored {
    fn get_settings(&self) -> HashMap<String, HashMap<String, OwnedValue>> {
        let mut wifi = HashMap::new();
        if let Some(mode) = self.0.lock().unwrap().earlier_mode.clone() {
            wifi.insert("mode".to_string(), OwnedValue::try_from(Value::from(mode)).unwrap());
        }
        HashMap::from([("802-11-wireless".to_string(), wifi)])
    }
}

struct Logind(Shared);

#[interface(name = "org.freedesktop.login1.Manager")]
impl Logind {
    fn inhibit(&self, what: &str, who: &str, _why: &str, mode: &str) -> zbus::fdo::Result<zbus::zvariant::OwnedFd> {
        let (read, write) = std::io::pipe().map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        let mut w = self.0.lock().unwrap();
        w.calls.push(format!("Inhibit {what} {who} {mode}"));
        w.sleep_holds.push(read.into());
        Ok(std::os::fd::OwnedFd::from(write).into())
    }
    #[zbus(signal)]
    async fn prepare_for_sleep(emitter: &SignalEmitter<'_>, start: bool) -> zbus::Result<()>;
}

/// Whether the hold the service took has been let go (its end of the pipe is closed).
fn hold_released(world: &Shared) -> bool {
    let w = world.lock().unwrap();
    let Some(fd) = w.sleep_holds.last() else { return false };
    let mut file = std::fs::File::from(fd.try_clone().unwrap());
    use std::os::fd::AsRawFd;
    unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
    matches!(file.read(&mut [0u8; 1]), Ok(0))
}

/// Sleep is held until the rules are gone too, and that is a moment after the state says "off".
async fn let_go(world: &Shared) -> bool {
    for _ in 0..200 {
        if hold_released(world) { return true; }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

// --- a clock the test moves -------------------------------------------------------------------

#[derive(Clone)]
struct TestClock(Arc<AtomicU64>);

impl TestClock {
    fn advance(&self, seconds: u64) { self.0.fetch_add(seconds * 1000, Ordering::SeqCst); }
}

impl Clock for TestClock {
    fn now(&self) -> Duration { Duration::from_millis(self.0.load(Ordering::SeqCst)) }
    async fn sleep(&self, time: Duration) {
        let until = self.now() + time;
        while self.now() < until { tokio::time::sleep(Duration::from_millis(2)).await; }
    }
}

// --- one test's set-up ------------------------------------------------------------------------

struct Rig {
    bus: Bus,
    world: Shared,
    fake: Connection,
    client: Connection,
    clock: TestClock,
    devices: Arc<Mutex<Option<usize>>>,
    /// The root helper: what was asked, and what it answers per verb (exit code, output).
    asked: Arc<Mutex<Vec<String>>>,
    answers: Arc<Mutex<HashMap<String, Option<(i32, String)>>>>,
    helper_takes: Arc<Mutex<Duration>>,
    apply_ok: Arc<Mutex<bool>>,
    /// Whether the rules are still in the kernel.
    held: Arc<Mutex<bool>>,
    applies: Arc<AtomicUsize>,
    counted: Arc<Mutex<Vec<String>>>,
    service: Option<tokio::task::JoinHandle<Result<(), nizho_hotspot::Error>>>,
}

const HOME_WIFI: &str = "/org/freedesktop/NetworkManager/ActiveConnection/5";

impl Rig {
    async fn new(tag: &str) -> Rig {
        let bus = Bus::start(tag);
        let world: Shared = Arc::new(Mutex::new(World { device_active: HOME_WIFI.into(), next: 10, ..Default::default() }));
        world.lock().unwrap().active.insert(HOME_WIFI.into(), 2);
        let fake = bus.connect().await;
        let server = fake.object_server();
        server.at("/org/freedesktop/NetworkManager", Manager(world.clone())).await.unwrap();
        for (n, wifi) in [(1, false), (2, true)] {
            let path = format!("/org/freedesktop/NetworkManager/Devices/{n}");
            server.at(path.as_str(), Dev { world: world.clone(), wifi }).await.unwrap();
            server.at(path.as_str(), Wireless(world.clone())).await.unwrap();
        }
        server.at(HOME_WIFI, Active { world: world.clone(), path: HOME_WIFI.into(), settings: "/org/freedesktop/NetworkManager/Settings/3".into(), kind: "802-11-wireless".into() }).await.unwrap();
        server.at("/org/freedesktop/NetworkManager/Settings/3", Stored(world.clone())).await.unwrap();
        server.at("/org/freedesktop/login1", Logind(world.clone())).await.unwrap();
        server.at(ACCESS_POINT, Point(world.clone())).await.unwrap();
        answers(&fake).await.unwrap();
        fake.request_name("org.freedesktop.NetworkManager").await.unwrap();
        fake.request_name("org.freedesktop.login1").await.unwrap();
        let client = bus.connect().await;
        Rig {
            bus, world, fake, client, clock: TestClock(Arc::new(AtomicU64::new(1_000_000))), devices: Arc::new(Mutex::new(Some(0))),
            apply_ok: Arc::new(Mutex::new(true)), held: Arc::new(Mutex::new(true)), applies: Arc::new(AtomicUsize::new(0)), counted: Default::default(), service: None,
            asked: Default::default(), answers: Default::default(), helper_takes: Default::default(),
        }
    }

    fn config(&self) -> PathBuf { self.bus.dir.join("config/nizho/hotspot.conf") }
    fn book(&self) -> PathBuf { self.bus.dir.join("config/nizho/hotspot-devices") }
    fn blocked(&self) -> PathBuf { self.bus.dir.join("hotspot-blocked") }

    async fn start_service(&mut self) {
        let (session, system) = (self.bus.connect().await, self.bus.connect().await);
        let (devices, ok, applies, counted) = (self.devices.clone(), self.apply_ok.clone(), self.applies.clone(), self.counted.clone());
        let (asked, answers, takes) = (self.asked.clone(), self.answers.clone(), self.helper_takes.clone());
        let (world, held) = (self.world.clone(), self.held.clone());
        let deps = Deps {
            clock: self.clock.clone(),
            joined: Arc::new(move |iface: &str| {
                counted.lock().unwrap().push(iface.to_string());
                let n = (*devices.lock().unwrap())?;
                Some((0..n).map(|i| Joined { address: format!("02:00:00:00:00:{:02x}", i + 1), seconds: 60 * (n - i) as u32 }).collect())
            }),
            helper: Arc::new(move |args: &[&str]| {
                asked.lock().unwrap().push(args.join(" "));
                std::thread::sleep(*takes.lock().unwrap());
                answers.lock().unwrap().get(args[0]).cloned().unwrap_or(Some((0, String::new())))
            }),
            apply: Arc::new(move || {
                applies.fetch_add(1, Ordering::SeqCst);
                let mut w = world.lock().unwrap();
                let up = w.active.keys().any(|p| p != HOME_WIFI);
                w.hotspot_at_apply.push(up);
                *ok.lock().unwrap()
            }),
            config: self.config(), book: self.book(), user: "tester".into(), blocked: self.blocked(), held: Arc::new(move || *held.lock().unwrap()), exit_after: Duration::from_secs(5),
        };
        self.service = Some(tokio::spawn(run(session, system, deps)));
        for _ in 0..500 {
            if self.owner().await { return; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the service did not appear on the bus");
    }

    async fn owner(&self) -> bool {
        zbus::fdo::DBusProxy::new(&self.client).await.unwrap().name_has_owner(BUS_NAME.try_into().unwrap()).await.unwrap()
    }

    async fn proxy(&self) -> Proxy<'static> { Proxy::new(&self.client, BUS_NAME, PATH, "org.nizho.Hotspot1").await.unwrap() }

    async fn prop(&self, name: &str) -> String {
        let p = Proxy::new(&self.client, BUS_NAME, PATH, "org.freedesktop.DBus.Properties").await.unwrap();
        let v: OwnedValue = p.call("Get", &("org.nizho.Hotspot1", name)).await.unwrap();
        match &*v { Value::Str(s) => s.to_string(), Value::U32(u) => u.to_string(), other => panic!("{other:?}") }
    }

    fn answer(&self, verb: &str, code: i32, out: &str) { self.answers.lock().unwrap().insert(verb.into(), Some((code, out.into()))); }
    async fn rows(&self, method: &str) -> Vec<HashMap<String, String>> {
        let rows: Vec<HashMap<String, OwnedValue>> = self.proxy().await.call(method, &()).await.unwrap();
        rows.into_iter().map(plain_row).collect()
    }
    /// The word of the error a call ends with; "" when it works.
    async fn error(&self, method: &str, args: &[&str]) -> String {
        let p = self.proxy().await;
        let reply = match args {
            [] => p.call_method(method, &()).await,
            [a] => p.call_method(method, &(a,)).await,
            [a, b] => p.call_method(method, &(a, b)).await,
            _ => unreachable!(),
        };
        match reply {
            Ok(_) => String::new(),
            Err(zbus::Error::MethodError(name, text, _)) => {
                assert!(text.is_some_and(|t| t.ends_with('.')), "a sentence comes with it");
                name.strip_prefix("org.nizho.Hotspot1.Error.").unwrap_or_else(|| panic!("{name}")).to_string()
            }
            Err(e) => panic!("{e}"),
        }
    }
    async fn code(&self) -> zbus::Result<String> { self.proxy().await.call("GetJoinCode", &()).await }
    async fn on(&self) -> zbus::Result<()> { self.proxy().await.call("TurnOn", &()).await }
    async fn off(&self) -> zbus::Result<()> { self.proxy().await.call("TurnOff", &()).await }

    /// Move the clock in steps and give the service real time to act on each.
    async fn pass(&self, seconds: u64) {
        let mut left = seconds;
        while left > 0 {
            let step = left.min(10);
            self.clock.advance(step);
            left -= step;
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    async fn state_becomes(&self, want: &str) -> bool {
        for _ in 0..300 {
            if !self.owner().await { return want == "gone"; }
            if self.prop("State").await == want { return true; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    async fn exited(&mut self) -> bool {
        let Some(mut task) = self.service.take() else { return true };
        // The clock goes on, as a real one does. Standing still it could have been moved just before the service
        // looked at it, and then its last seconds would never pass.
        for _ in 0..200 {
            match tokio::time::timeout(Duration::from_millis(25), &mut task).await {
                Ok(result) => { result.unwrap().unwrap(); return !self.owner().await }
                Err(_) => self.clock.advance(1),
            }
        }
        false
    }

    fn calls(&self) -> Vec<String> { self.world.lock().unwrap().calls.clone() }
    fn hotspot_up(&self) -> bool { self.world.lock().unwrap().active.keys().any(|p| p != HOME_WIFI) }
}

fn plain_row(row: HashMap<String, OwnedValue>) -> HashMap<String, String> {
    row.into_iter().map(|(k, v)| (k, match &*v {
        Value::Str(s) => s.to_string(), Value::Bool(b) => b.to_string(), Value::U32(n) => n.to_string(), Value::U64(n) => n.to_string(),
        other => panic!("{other:?}"),
    })).collect()
}

fn rt() -> tokio::runtime::Runtime { tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap() }

/// Run a test, and fail it when it does not end: an answer that never comes would hold the whole run.
fn limited(test: impl std::future::Future<Output = ()>) {
    rt().block_on(async { tokio::time::timeout(Duration::from_secs(60), test).await.expect("the test ends within a minute") });
}

fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> { pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }

// --- the tests --------------------------------------------------------------------------------

#[test]
fn exact_settings_and_the_way_back_to_wifi() {
    limited(async {
        let mut rig = Rig::new("settings").await;
        std::fs::create_dir_all(rig.config().parent().unwrap()).unwrap();
        std::fs::write(rig.config(), "name=Nizho-4821\npassword=abcd-efgh-jkmn\nauto_off=10\n").unwrap();
        rig.start_service().await;
        assert_eq!(rig.prop("State").await, "off");
        rig.on().await.unwrap();
        assert_eq!(rig.prop("State").await, "on");
        assert_eq!(rig.prop("Name").await, "Nizho-4821");
        assert_eq!(rig.code().await.unwrap(), "WIFI:T:WPA;S:Nizho-4821;P:abcd-efgh-jkmn;;");
        assert_eq!(rig.prop("AutoOffMinutes").await, "10");

        let (settings, options) = { let w = rig.world.lock().unwrap(); (w.settings.clone(), w.options.clone()) };
        assert_eq!(settings.len(), 1);
        let mut s = settings[0].clone();
        let uuid = s.get_mut("connection").unwrap().remove("uuid").unwrap();
        assert!(uuid.len() == 38 && uuid.starts_with("s:"), "{uuid}");
        let want: HashMap<String, HashMap<String, String>> = [
            ("connection", map(&[("id", "s:Nizho Hotspot"), ("type", "s:802-11-wireless"), ("autoconnect", "b:false"),
                                 ("permissions", "s[s:user:tester:]")])),
            ("802-11-wireless", map(&[("ssid", "y[4e,69,7a,68,6f,2d,34,38,32,31]"), ("mode", "s:ap"), ("band", "s:bg"), ("ap-isolation", "i:1")])),
            ("802-11-wireless-security", map(&[("key-mgmt", "s:wpa-psk"), ("proto", "s[s:rsn]"), ("pairwise", "s[s:ccmp]"), ("group", "s[s:ccmp]"),
                                               ("pmf", "i:1"), ("psk", "s:abcd-efgh-jkmn")])),
            ("ipv4", map(&[("method", "s:shared")])),
            ("ipv6", map(&[("method", "s:disabled")])),
        ].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        assert_eq!(s, want, "exactly these settings, nothing more");
        assert_eq!(options[0], map(&[("persist", "s:volatile"), ("bind-activation", "s:dbus-client")]));
        assert_eq!(rig.calls(), ["AddAndActivateConnection2 /org/freedesktop/NetworkManager/Devices/2 /", "Inhibit sleep Nizho Hotspot delay"]);
        assert_eq!(rig.applies.load(Ordering::SeqCst), 1, "the blocked list is loaded once the hotspot is up");
        assert_eq!(rig.world.lock().unwrap().hotspot_at_apply, [true]);

        rig.on().await.unwrap();
        assert_eq!(rig.world.lock().unwrap().settings.len(), 1, "turning on twice starts one hotspot");

        rig.off().await.unwrap();
        assert_eq!(rig.prop("State").await, "off");
        assert_eq!(rig.prop("OffReason").await, "user");
        assert!(!rig.hotspot_up());
        assert_eq!(&rig.calls()[2..], [
            "DeactivateConnection /org/freedesktop/NetworkManager/ActiveConnection/11",
            "ActivateConnection /org/freedesktop/NetworkManager/Settings/3 /org/freedesktop/NetworkManager/Devices/2 /",
        ], "down, then back to the Wi-Fi it was on before");
        assert!(let_go(&rig.world).await);
        assert_eq!(rig.applies.load(Ordering::SeqCst), 2, "and the helper is run again to take the rules off the card");

        // No process when off: the loop ends by itself and the name is free.
        rig.pass(6).await;
        assert!(rig.exited().await, "the service leaves once the hotspot is off");
        drop(rig.fake.clone());
    });
}

#[test]
fn turns_itself_off_after_each_choice_and_never() {
    limited(async {
        for minutes in [5u64, 10, 30, 60] {
            let mut rig = Rig::new(&format!("auto{minutes}")).await;
            rig.start_service().await;
            rig.proxy().await.call::<_, _, ()>("SetAutoOff", &(minutes as u32,)).await.unwrap();
            assert!(std::fs::read_to_string(rig.config()).unwrap().contains(&format!("auto_off={minutes}\n")));
            rig.on().await.unwrap();
            rig.pass(minutes * 60 - 20).await;
            assert_eq!(rig.prop("State").await, "on", "{minutes} minutes: still on 20 seconds before");
            assert!(rig.hotspot_up());
            rig.pass(40).await;
            assert!(rig.state_becomes("off").await || !rig.owner().await, "{minutes} minutes: off");
            assert!(!rig.hotspot_up());
            assert!(rig.calls().iter().any(|c| c.starts_with("ActivateConnection /org/freedesktop/NetworkManager/Settings/3 ")), "back to Wi-Fi");
            assert!(rig.counted.lock().unwrap().iter().all(|i| i == "wlan0"));
            rig.pass(10).await;
            assert!(rig.exited().await);
        }
        let mut rig = Rig::new("never").await;
        rig.start_service().await;
        rig.proxy().await.call::<_, _, ()>("SetAutoOff", &(0u32,)).await.unwrap();
        rig.on().await.unwrap();
        for _ in 0..72 { rig.clock.advance(300); tokio::time::sleep(Duration::from_millis(40)).await; }
        assert_eq!(rig.prop("State").await, "on", "never: on after six hours with nobody joined");
        for bad in [1u32, 7, 61, u32::MAX] {
            let e = rig.proxy().await.call::<_, _, ()>("SetAutoOff", &(bad,)).await.unwrap_err();
            assert!(e.to_string().contains("Choose 5, 10, 30 or 60 minutes, or never."), "{e}");
        }
        assert_eq!(rig.prop("AutoOffMinutes").await, "0");
        rig.off().await.unwrap();
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn a_joined_device_keeps_it_on_and_time_asleep_counts() {
    limited(async {
        let mut rig = Rig::new("joined").await;
        rig.start_service().await;
        rig.proxy().await.call::<_, _, ()>("SetAutoOff", &(5u32,)).await.unwrap();
        rig.on().await.unwrap();
        *rig.devices.lock().unwrap() = Some(1);
        for _ in 0..120 { rig.clock.advance(30); tokio::time::sleep(Duration::from_millis(25)).await; }
        assert_eq!(rig.prop("State").await, "on", "a device is joined: stays on");
        *rig.devices.lock().unwrap() = Some(0);
        rig.pass(280).await;
        assert_eq!(rig.prop("State").await, "on");
        // The clock is the one that counts sleep: one jump of two hours, as after waking.
        rig.clock.advance(7200);
        assert!(rig.state_becomes("off").await || !rig.owner().await);
        assert!(!rig.hotspot_up());
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn off_before_sleep_and_stays_off() {
    limited(async {
        let mut rig = Rig::new("sleep").await;
        rig.start_service().await;
        rig.on().await.unwrap();
        assert!(!hold_released(&rig.world), "sleep is held back while the hotspot is on");
        let emitter = SignalEmitter::new(&rig.fake, "/org/freedesktop/login1").unwrap();
        Logind::prepare_for_sleep(&emitter, true).await.unwrap();
        assert!(rig.state_becomes("off").await || !rig.owner().await);
        assert!(!rig.hotspot_up());
        assert!(let_go(&rig.world).await, "and let go once it is off");
        assert!(!rig.calls().iter().any(|c| c.starts_with("ActivateConnection")), "nothing is started on the way into sleep");
        Logind::prepare_for_sleep(&emitter, false).await.unwrap();
        rig.pass(10).await;
        assert!(rig.exited().await);
        assert!(!rig.hotspot_up(), "still off after waking");
        assert_eq!(rig.world.lock().unwrap().settings.len(), 1);
    });
}

#[test]
fn hotspot_ended_from_outside() {
    limited(async {
        let mut rig = Rig::new("ended").await;
        rig.start_service().await;
        rig.on().await.unwrap();
        // NetworkManager or wpa_supplicant restarted, or somebody turned it off elsewhere.
        { let mut w = rig.world.lock().unwrap(); w.active.retain(|p, _| p == HOME_WIFI); }
        rig.pass(40).await;
        assert!(rig.state_becomes("off").await || !rig.owner().await);
        assert!(!rig.calls().iter().any(|c| c.starts_with("ActivateConnection")), "the service does not fight whoever ended it");
        assert!(let_go(&rig.world).await);
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn blocked_list_that_cannot_be_loaded_stops_the_start() {
    limited(async {
        let mut rig = Rig::new("blocked").await;
        rig.start_service().await;
        *rig.apply_ok.lock().unwrap() = false;
        // Nothing on the list: the helper failing does not matter.
        rig.on().await.unwrap();
        rig.off().await.unwrap();
        std::fs::write(rig.blocked(), "02:00:00:00:00:0a\n").unwrap();
        let before = rig.world.lock().unwrap().settings.len();
        let e = rig.on().await.unwrap_err();
        assert!(e.to_string().contains("The list of blocked devices could not be loaded, so the hotspot was turned off again."), "{e}");
        assert_eq!(rig.world.lock().unwrap().settings.len(), before + 1);
        assert!(!rig.hotspot_up(), "it does not stay on with blocked devices let in");
        assert_eq!(rig.prop("State").await, "off");
        assert_eq!(rig.prop("OffReason").await, "failed");
        *rig.apply_ok.lock().unwrap() = true;
        rig.on().await.unwrap();
        rig.off().await.unwrap();
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn failures_leave_it_off_and_say_nothing_of_the_password() {
    limited(async {
        let mut rig = Rig::new("fail").await;
        std::fs::create_dir_all(rig.config().parent().unwrap()).unwrap();
        std::fs::write(rig.config(), "name=Nizho-4821\npassword=s3cret-s3cret\nauto_off=10\n").unwrap();
        rig.start_service().await;

        // NetworkManager refuses and repeats the password in its message.
        rig.world.lock().unwrap().fail_add = Some(("x".into(), "802-11-wireless-security.psk: 's3cret-s3cret' is not valid".into()));
        let e = rig.on().await.unwrap_err();
        let text = format!("{e} {e:?}");
        assert!(!text.contains("s3cret"), "{text}");
        assert!(text.contains("The network service did not start the hotspot (starting the hotspot: "), "{text}");
        assert_eq!(rig.prop("State").await, "off");
        assert!(rig.calls().iter().any(|c| c.starts_with("ActivateConnection /org/freedesktop/NetworkManager/Settings/3 ")), "back to Wi-Fi after a failed start");
        rig.world.lock().unwrap().fail_add = None;

        rig.world.lock().unwrap().cannot_ap = true;
        assert!(rig.on().await.unwrap_err().to_string().contains("This Wi-Fi card can't make a hotspot."));
        rig.world.lock().unwrap().cannot_ap = false;
        rig.world.lock().unwrap().no_wifi = true;
        assert!(rig.on().await.unwrap_err().to_string().contains("This computer has no Wi-Fi card."));
        rig.world.lock().unwrap().no_wifi = false;
        assert!(!rig.hotspot_up());
        assert_eq!(rig.prop("State").await, "off");
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn first_start_makes_a_name_and_password_and_keeps_them() {
    limited(async {
        let mut rig = Rig::new("first").await;
        rig.start_service().await;
        rig.on().await.unwrap();
        let (name, code) = (rig.prop("Name").await, rig.code().await.unwrap());
        assert!(name.starts_with("Nizho-") && name.len() == 10, "{name}");
        let psk = rig.world.lock().unwrap().settings[0]["802-11-wireless-security"]["psk"].clone();
        assert_eq!(psk.len(), 16, "s: and 14 characters");
        assert_eq!(code, format!("WIFI:T:WPA;S:{name};P:{};;", &psk[2..]));
        rig.off().await.unwrap();
        rig.on().await.unwrap();
        assert_eq!(rig.world.lock().unwrap().settings[1]["802-11-wireless-security"]["psk"], psk, "the same password the second time");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(rig.config()).unwrap().permissions().mode() & 0o777, 0o600);
        rig.off().await.unwrap();
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

// --- the review of 23 December --------------------------------------------------------------

/// M1b: the helper is only run when the connection is really gone, however long NetworkManager takes.
#[test]
fn m1_rules_are_removed_only_after_the_hotspot_is_really_down() {
    limited(async {
        let mut rig = Rig::new("m1b").await;
        rig.world.lock().unwrap().lingers = Duration::from_millis(700);
        rig.start_service().await;
        rig.on().await.unwrap();
        rig.off().await.unwrap();
        for _ in 0..300 { if rig.applies.load(Ordering::SeqCst) >= 2 { break; } tokio::time::sleep(Duration::from_millis(10)).await; }
        assert_eq!(rig.world.lock().unwrap().hotspot_at_apply, [true, false],
                   "up when the list was loaded, gone when the helper was asked to take the rules away");
        // The same for auto-off and for a start that failed.
        rig.proxy().await.call::<_, _, ()>("SetAutoOff", &(5u32,)).await.unwrap();
        rig.on().await.unwrap();
        rig.pass(320).await;
        assert!(rig.state_becomes("off").await);
        for _ in 0..300 { if rig.applies.load(Ordering::SeqCst) >= 4 { break; } tokio::time::sleep(Duration::from_millis(10)).await; }
        assert_eq!(rig.world.lock().unwrap().hotspot_at_apply, [true, false, true, false]);
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

/// M2: the profile is this user's own (see `exact_settings_and_the_way_back_to_wifi` for the whole of it).
#[test]
fn m2_profile_belongs_to_the_user() {
    limited(async {
        let mut rig = Rig::new("m2").await;
        rig.start_service().await;
        rig.on().await.unwrap();
        assert_eq!(rig.world.lock().unwrap().settings[0]["connection"]["permissions"], "s[s:user:tester:]");
        rig.off().await.unwrap();
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

/// M6: turning off goes back to an ordinary Wi-Fi network, never to another hotspot.
#[test]
fn m6_another_hotspot_is_never_started() {
    limited(async {
        for (mode, back) in [(Some("ap"), false), (Some("adhoc"), false), (Some("mesh"), false), (Some("infrastructure"), true), (None, true)] {
            let mut rig = Rig::new("m6").await;
            rig.world.lock().unwrap().earlier_mode = mode.map(String::from);
            rig.start_service().await;
            rig.on().await.unwrap();
            rig.off().await.unwrap();
            let went_back = rig.calls().iter().any(|c| c.starts_with("ActivateConnection"));
            assert_eq!(went_back, back, "the card was on a profile with mode {mode:?} before");
            assert_eq!(rig.calls().iter().filter(|c| c.starts_with("DeactivateConnection")).count(), 1, "only our own connection is taken down");
            rig.pass(10).await;
            assert!(rig.exited().await);
        }
    });
}

/// L2: asking again and again does not push the next check back.
#[test]
fn l2_requests_do_not_hold_off_the_auto_off() {
    limited(async {
        let mut rig = Rig::new("l2").await;
        rig.start_service().await;
        rig.proxy().await.call::<_, _, ()>("SetAutoOff", &(5u32,)).await.unwrap();
        rig.on().await.unwrap();
        for _ in 0..21 {
            rig.pass(20).await;
            if rig.owner().await && rig.prop("State").await == "on" { rig.on().await.unwrap(); }
        }
        assert!(!rig.hotspot_up(), "off after five minutes with nobody joined, although TurnOn was called every 20 seconds");
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

// --- what the button and the Settings page use ------------------------------------------------

#[test]
fn devices_and_the_helper_is_only_started_when_something_is_new() {
    limited(async {
        let mut rig = Rig::new("devices").await;
        rig.start_service().await;
        assert!(rig.rows("GetDevices").await.is_empty(), "off: none, and no error");
        rig.on().await.unwrap();
        assert!(rig.rows("GetDevices").await.is_empty());
        assert!(rig.asked.lock().unwrap().is_empty(), "nobody joined: the root helper is not started");

        *rig.devices.lock().unwrap() = Some(2);
        rig.answer("names", 0, "02:00:00:00:00:01\t10.42.0.23\tKurinji-phone\n02:00:00:00:00:02\t10.42.0.31\t\n");
        let want = |i: usize, ip: &str, name: &str, s: &str| map(&[("address", &format!("02:00:00:00:00:0{i}")), ("ip", ip), ("name", name), ("renamed", "false"), ("seconds", s), ("stopped", "false")]);
        for _ in 0..5 { assert_eq!(rig.rows("GetDevices").await, [want(1, "10.42.0.23", "Kurinji-phone", "120"), want(2, "10.42.0.31", "", "60")]); }
        assert_eq!(*rig.asked.lock().unwrap(), ["names"], "five looks, one start of the root helper");

        // A third one that has no address yet: shown at once, asked for again only after some seconds.
        *rig.devices.lock().unwrap() = Some(3);
        for _ in 0..5 { assert_eq!(rig.rows("GetDevices").await[2], want(3, "", "", "60")); }
        assert_eq!(rig.asked.lock().unwrap().len(), 2);

        // The helper failing leaves the list itself right.
        rig.answer("names", 1, "");
        *rig.devices.lock().unwrap() = Some(4);
        assert_eq!(rig.rows("GetDevices").await.len(), 4);
        *rig.devices.lock().unwrap() = None;
        assert_eq!(rig.error("GetDevices", &[]).await, "Devices", "could not be read is not the same as none");
        *rig.devices.lock().unwrap() = Some(200);
        assert_eq!(rig.rows("GetDevices").await.len(), 64);
        rig.off().await.unwrap();
        assert!(rig.rows("GetDevices").await.is_empty());
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn block_unblock_and_what_each_answer_means() {
    limited(async {
        let mut rig = Rig::new("block").await;
        rig.start_service().await;
        rig.on().await.unwrap();
        *rig.devices.lock().unwrap() = Some(2);
        rig.answer("names", 0, "02:00:00:00:00:01\t10.42.0.23\tKurinji-phone\n02:00:00:00:00:02\t10.42.0.31\t\n");
        rig.rows("GetDevices").await;
        let word = |method: &'static str, a: &'static str| { let p = rig.proxy(); async move { p.await.call::<_, _, String>(method, &(a,)).await.unwrap() } };

        assert_eq!(word("Block", "02:00:00:00:00:01").await, "gone");
        std::fs::write(rig.blocked(), "02:00:00:00:00:77\n02:00:00:00:00:01\n").unwrap(); // as the helper does; :77 by another account
        let blocked = rig.rows("GetBlocked").await;
        assert_eq!((blocked.len(), blocked[0]["address"].as_str(), blocked[0]["name"].as_str(), blocked[1]["name"].as_str(), blocked[1]["when"].as_str()),
                   (2, "02:00:00:00:00:01", "Kurinji-phone", "", "0"));
        assert!(blocked[0]["when"].parse::<u64>().unwrap() > 1_700_000_000);
        rig.answer("block", 4, "");
        assert_eq!(word("Block", "02:00:00:00:00:02").await, "traffic-stopped");
        for (code, out, name) in [(3, "not-on\n", "NotOn"), (3, "not-joined\n", "NotJoined"), (3, "list-full\n", "ListFull"),
                                  (3, "own-network\n", "OwnNetwork"), (3, "", "BlockFailed"), (1, "", "BlockFailed"), (2, "", "BlockFailed"),
                                  (126, "", "NotAllowed"), (127, "", "NotAllowed")] {
            rig.answer("block", code, out);
            assert_eq!(rig.error("Block", &["02:00:00:00:00:02"]).await, name, "{code} {out:?}");
        }
        rig.answers.lock().unwrap().insert("block".into(), None);
        assert_eq!(rig.error("Block", &["02:00:00:00:00:02"]).await, "BlockFailed", "no answer in time");
        let before = rig.asked.lock().unwrap().len();
        for bad in ["", "x; reboot", "01:00:00:00:00:01", "02:00:00:00:00:01 names"] {
            assert_eq!(rig.error("Block", &[bad]).await, "BadAddress");
            assert_eq!(rig.error("Unblock", &[bad]).await, "BadAddress");
        }
        assert_eq!(rig.asked.lock().unwrap().len(), before, "a text that is no address never reaches the root helper");

        // The user's own name, also for a blocked one; taken away with "".
        let rename = |a: &'static str, n: &'static str| { let p = rig.proxy(); async move { p.await.call::<_, _, ()>("RenameDevice", &(a, n)).await } };
        rename("02:00:00:00:00:02", "Amma's tablet").await.unwrap();
        rename("02:00:00:00:00:01", "அண்ணன்").await.unwrap();
        let d = rig.rows("GetDevices").await;
        assert_eq!((d[1]["name"].as_str(), d[1]["renamed"].as_str()), ("Amma's tablet", "true"));
        assert_eq!(rig.rows("GetBlocked").await[0]["name"], "அண்ணன்");
        rename("02:00:00:00:00:01", "").await.unwrap();
        assert_eq!(rig.rows("GetBlocked").await[0]["name"], "Kurinji-phone", "its own name again");
        assert_eq!(rig.error("RenameDevice", &["02:00:00:00:00:02", "a\tb"]).await, "BadName");
        assert_eq!(rig.error("RenameDevice", &["02:00:00:00:00:02", &"x".repeat(33)]).await, "BadName");
        assert_eq!(rig.error("RenameDevice", &["02:00:00:00:00:99", "x"]).await, "NotJoined");

        // Unblocking works with the hotspot off as well.
        rig.off().await.unwrap();
        assert_eq!(rig.rows("GetBlocked").await.len(), 2);
        assert_eq!(word("Unblock", "02:00:00:00:00:01").await, "done");
        rig.answer("unblock", 4, "");
        assert_eq!(word("Unblock", "02:00:00:00:00:77").await, "after-restart");
        rig.answer("unblock", 3, "not-on-list\n");
        assert_eq!(rig.error("Unblock", &["02:00:00:00:00:77"]).await, "NotBlocked");
        assert!(!std::fs::read_to_string(rig.book()).unwrap().contains("Kurinji"), "an unblocked device leaves no name behind");
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn the_program_stays_while_a_call_is_being_answered() {
    limited(async {
        let mut rig = Rig::new("busy").await;
        rig.start_service().await;
        *rig.helper_takes.lock().unwrap() = Duration::from_millis(700);
        let p = rig.proxy().await;
        let call = tokio::spawn(async move { p.call::<_, _, String>("Unblock", &("02:00:00:00:00:01",)).await });
        for _ in 0..200 { if !rig.asked.lock().unwrap().is_empty() { break; } tokio::time::sleep(Duration::from_millis(5)).await; }
        rig.pass(60).await; // twelve times as long as it waits when nobody asks
        assert_eq!(call.await.unwrap().unwrap(), "done");
        assert!(rig.owner().await);
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn a_new_name_or_password_starts_the_hotspot_again() {
    limited(async {
        let mut rig = Rig::new("change").await;
        std::fs::create_dir_all(rig.config().parent().unwrap()).unwrap();
        std::fs::write(rig.config(), "name=Nizho-4821\npassword=abcd-efgh-jkmn\nauto_off=10\n").unwrap();
        rig.start_service().await;
        let get = || async { rig.proxy().await.call::<_, _, String>("GetPassword", &()).await.unwrap() };
        assert_eq!(get().await, "abcd-efgh-jkmn", "also while off, for the eye button");
        rig.proxy().await.call::<_, _, ()>("SetName", &("Study room",)).await.unwrap();
        assert_eq!(rig.prop("Name").await, "Study room");
        assert!(rig.calls().is_empty(), "off: only saved");

        rig.on().await.unwrap();
        rig.proxy().await.call::<_, _, ()>("NewPassword", &()).await.unwrap();
        let new = get().await;
        assert!(new.len() == 14 && new != "abcd-efgh-jkmn");
        assert_eq!(rig.prop("State").await, "on");
        assert_eq!(rig.code().await.unwrap(), format!("WIFI:T:WPA;S:Study room;P:{new};;"), "the code on screen is the new one");
        {
            let w = rig.world.lock().unwrap();
            assert_eq!(w.settings.len(), 2);
            assert_eq!(w.settings[1]["802-11-wireless-security"]["psk"], format!("s:{new}"));
            assert_eq!(w.hotspot_at_apply, [true, true], "the blocked list is loaded on the new start too");
            assert_eq!(w.active.keys().filter(|p| *p != HOME_WIFI).count(), 1, "the old one is down");
            assert!(!w.calls.iter().any(|c| c.starts_with("ActivateConnection")), "no trip back to Wi-Fi in between");
        }
        rig.proxy().await.call::<_, _, ()>("SetPassword", &(new.as_str(),)).await.unwrap();
        assert_eq!(rig.world.lock().unwrap().settings.len(), 2, "the same password: nobody is thrown off");
        for bad in ["", "short12", "பாஸ்வேர்டு", &"x".repeat(64), "with\nbreak"] { assert_eq!(rig.error("SetPassword", &[bad]).await, "BadPassword"); }
        for bad in ["", " x", "a\nb", &"x".repeat(33)] { assert_eq!(rig.error("SetName", &[bad]).await, "BadName"); }
        assert_eq!(rig.prop("State").await, "on", "a bad value changes nothing");

        rig.off().await.unwrap();
        assert!(rig.calls().iter().any(|c| c.starts_with("ActivateConnection /org/freedesktop/NetworkManager/Settings/3 ")), "still back to the first Wi-Fi");

        // The start with the new value fails: off, with the reason, and back on Wi-Fi.
        rig.on().await.unwrap();
        rig.world.lock().unwrap().fail_add = Some(("x".into(), "psk other-password".into()));
        assert_eq!(rig.error("SetPassword", &["other-password"]).await, "NetworkService");
        assert_eq!((rig.prop("State").await, rig.prop("OffReason").await, rig.prop("LastError").await), ("off".into(), "failed".into(), "NetworkService".into()));
        assert_eq!(get().await, "other-password", "the choice is kept");
        assert!(!rig.hotspot_up());
        rig.world.lock().unwrap().fail_add = None;
        rig.on().await.unwrap();
        assert_eq!(rig.prop("LastError").await, "");
        rig.off().await.unwrap();
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn an_ending_elsewhere_shows_at_once() {
    limited(async {
        let mut rig = Rig::new("signal").await;
        rig.start_service().await;
        rig.on().await.unwrap();
        // Somebody else's connection changing state is not ours.
        let other = SignalEmitter::new(&rig.fake, HOME_WIFI).unwrap();
        Active::ended(&other, 4, 0).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(rig.prop("State").await, "on");
        let path = { let mut w = rig.world.lock().unwrap(); let p = w.active.keys().find(|p| *p != HOME_WIFI).unwrap().clone(); w.active.remove(&p); p };
        Active::ended(&SignalEmitter::new(&rig.fake, path).unwrap(), 4, 0).await.unwrap();
        assert!(rig.state_becomes("off").await, "without waiting for the next look, half a minute later");
        assert_eq!(rig.prop("OffReason").await, "ended");

        rig.on().await.unwrap();
        { let mut w = rig.world.lock().unwrap(); w.active.retain(|p, _| p == HOME_WIFI); }
        rig.fake.release_name("org.freedesktop.NetworkManager").await.unwrap();
        assert!(rig.state_becomes("off").await, "NetworkManager itself went away");
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn the_situation_before_turning_on() {
    limited(async {
        let mut rig = Rig::new("situation").await;
        rig.start_service().await;
        let ask = || async { plain_row(rig.proxy().await.call::<_, _, HashMap<String, OwnedValue>>("GetSituation", &()).await.unwrap()) };
        let want = |can: &str, wifi: &str, internet: &str| map(&[("can", can), ("wifi", wifi), ("internet", internet), ("meeting", "false")]);
        assert_eq!(ask().await, want("yes", "", "none"));
        rig.world.lock().unwrap().ssid = "Kaveri\u{202e}-5G\n".into();
        assert_eq!(ask().await, want("yes", "Kaveri-5G", "none"), "a network's name comes from a stranger");
        for (driver, reached, internet) in [("r8169", 4, "cable"), ("r8169", 0, "cable"), ("r8169", 2, "none"), ("r8169", 1, "none"), ("rndis_host", 4, "phone"), ("ipheth", 4, "phone")] {
            rig.world.lock().unwrap().cable = Some((driver.into(), reached));
            assert_eq!(ask().await, want("yes", "Kaveri-5G", internet), "{driver} {reached}");
        }
        rig.world.lock().unwrap().cable = None;
        rig.world.lock().unwrap().wifi_off = true;
        assert_eq!(ask().await["can"], "wifi-off");
        assert_eq!(rig.error("TurnOn", &[]).await, "WifiOff");
        assert_eq!((rig.prop("State").await, rig.prop("LastError").await), ("off".into(), "WifiOff".into()));
        rig.world.lock().unwrap().cannot_ap = true;
        assert_eq!(ask().await["can"], "cannot-share", "turning Wi-Fi on would not help this card");
        rig.world.lock().unwrap().no_wifi = true;
        assert_eq!(ask().await["can"], "no-card");
        rig.client.request_name("org.nizho.Meeting1").await.unwrap();
        assert_eq!(ask().await["meeting"], "true");
        rig.fake.release_name("org.freedesktop.NetworkManager").await.unwrap();
        assert_eq!(ask().await["can"], "no-service");
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

/// `stopped` in a device's row: only what this program has seen itself on this hotspot. A page may say that
/// traffic is stopped only then.
#[test]
fn a_device_is_called_stopped_only_when_that_was_seen() {
    limited(async {
        let mut rig = Rig::new("stopped").await;
        // :01 was blocked earlier, so the list loaded at the start stops it. It is still joined.
        std::fs::write(rig.blocked(), "02:00:00:00:00:01\n").unwrap();
        rig.start_service().await;
        rig.on().await.unwrap();
        *rig.devices.lock().unwrap() = Some(3);
        let known = || async { rig.rows("GetDevices").await.into_iter().map(|r| r.get("stopped").cloned().unwrap_or_default()).collect::<Vec<_>>().join(" ") };
        assert_eq!(known().await, "true false false");

        // The helper wrote the list and then could not load the rule, or did not answer: not known.
        std::fs::write(rig.blocked(), "02:00:00:00:00:01\n02:00:00:00:00:02\n").unwrap();
        rig.answer("block", 1, "");
        assert_eq!(rig.error("Block", &["02:00:00:00:00:02"]).await, "BlockFailed");
        assert_eq!(known().await, "true false false");
        rig.answer("block", 4, "");
        assert_eq!(rig.error("Block", &["02:00:00:00:00:02"]).await, "");
        assert_eq!(known().await, "true true false");
        // The rules were not renewed in time: not known. They are loaded again: known again.
        *rig.held.lock().unwrap() = false;
        assert_eq!(known().await, "false false false");
        *rig.held.lock().unwrap() = true;
        assert_eq!(known().await, "true true false");
        // Refused: nothing changed. Failed: not known any more.
        rig.answer("block", 126, "");
        assert_eq!(rig.error("Block", &["02:00:00:00:00:02"]).await, "NotAllowed");
        assert_eq!(known().await, "true true false");
        rig.answer("block", 1, "");
        assert_eq!(rig.error("Block", &["02:00:00:00:00:02"]).await, "BlockFailed");
        assert_eq!(known().await, "true false false");
        assert_eq!(rig.error("Unblock", &["02:00:00:00:00:01"]).await, "");
        assert_eq!(known().await, "false false false");

        // What was true of one hotspot is not said of the next.
        rig.answer("block", 4, "");
        assert_eq!(rig.error("Block", &["02:00:00:00:00:03"]).await, "");
        assert_eq!(known().await, "false false true");
        std::fs::write(rig.blocked(), "").unwrap();
        rig.off().await.unwrap();
        rig.on().await.unwrap();
        assert_eq!(known().await, "false false false");
        rig.off().await.unwrap();
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

/// The made-up service that pages are built against has the same methods and properties as the real one.
#[test]
fn the_made_up_service_has_the_same_shape() {
    limited(async {
        let mut rig = Rig::new("shape").await;
        rig.start_service().await;
        let read = |xml: String| {
            let from = xml.find("<interface name=\"org.nizho.Hotspot1\">").unwrap();
            let mut lines: Vec<String> = xml[from..from + xml[from..].find("</interface>").unwrap()].split("<!--").map(|p| p.split_once("-->").map_or(p, |x| x.1))
                .collect::<String>().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
            lines.sort();
            lines
        };
        let real = zbus::fdo::IntrospectableProxy::builder(&rig.client).destination(BUS_NAME).unwrap().path(PATH).unwrap().build().await.unwrap().introspect().await.unwrap();
        let other = rig.bus.connect().await;
        made_up::serve(&other, "devices", "org.nizho.Test.MadeUp").await.unwrap();
        let fake = zbus::fdo::IntrospectableProxy::builder(&rig.client).destination("org.nizho.Test.MadeUp").unwrap().path(PATH).unwrap().build().await.unwrap().introspect().await.unwrap();
        assert_eq!(read(fake), read(real));

        // Same keys in the rows, and only words the real service can say.
        rig.on().await.unwrap();
        *rig.devices.lock().unwrap() = Some(1);
        std::fs::write(rig.blocked(), "02:00:00:00:00:77\n").unwrap();
        let p = Proxy::new(&rig.client, "org.nizho.Test.MadeUp", PATH, "org.nizho.Hotspot1").await.unwrap();
        for method in ["GetDevices", "GetBlocked"] {
            let real: Vec<HashMap<String, OwnedValue>> = rig.proxy().await.call(method, &()).await.unwrap();
            let fake: Vec<HashMap<String, OwnedValue>> = p.call(method, &()).await.unwrap();
            let shape = |r: &HashMap<String, OwnedValue>| { let mut k: Vec<_> = r.iter().map(|(k, v)| format!("{k}:{}", v.value_signature())).collect(); k.sort(); k };
            assert!(!fake.is_empty());
            for row in &fake { assert_eq!(shape(row), shape(&real[0]), "{method}"); }
        }
        for name in made_up::SCENARIOS { assert!(made_up::Scenario::named(name).is_some(), "{name}"); }
        rig.off().await.unwrap();
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

/// The real program on the private bus: it offers the service, and with the hotspot off it is
/// gone a few seconds later. (Turning on is not tried here: the real program would call pkexec.)
#[test]
fn the_program_leaves_no_process_when_off() {
    limited(async {
        let rig = Rig::new("binary").await;
        let home = rig.bus.dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_nizho-hotspot"))
            .env_clear().env("DBUS_SESSION_BUS_ADDRESS", &rig.bus.address).env("DBUS_SYSTEM_BUS_ADDRESS", &rig.bus.address)
            .env("HOME", &home).env("XDG_RUNTIME_DIR", rig.bus.dir.join("run"))
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
        let mut seen = false;
        for _ in 0..300 {
            if rig.owner().await { seen = true; break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(seen, "the program offers org.nizho.Hotspot");
        assert_eq!(rig.prop("State").await, "off");
        assert!(rig.code().await.unwrap_err().to_string().contains("The hotspot is off."), "the code is not handed out while off");
        rig.off().await.unwrap();
        let started = std::time::Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() { break Some(s); }
            if started.elapsed() > Duration::from_secs(15) { break None; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        if status.is_none() { let _ = child.kill(); let _ = child.wait(); }
        assert_eq!(status.map(|s| s.code()), Some(Some(0)), "it exits by itself");
        assert!(!rig.owner().await);
        let mut err = String::new();
        child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
        assert_eq!(err, "", "nothing is logged");
        assert!(rig.calls().is_empty(), "NetworkManager was not touched");

        // With an argument it does nothing at all.
        let out = Command::new(env!("CARGO_BIN_EXE_nizho-hotspot")).arg("--password=x").env_clear().output().unwrap();
        assert_eq!(out.status.code(), Some(2));
    });
}
