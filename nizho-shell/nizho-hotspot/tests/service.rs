//! The hotspot service against a stand-in NetworkManager and logind on a private bus.
//!
//! Nothing here reaches this computer's real buses or network: the bus is a `dbus-daemon` this
//! test starts on a socket of its own below /tmp, with an environment of its own, and the
//! blocked-list helper and the device count are closures.

use nizho_hotspot::clock::Clock;
use nizho_hotspot::service::{run, Deps, BUS_NAME, PATH};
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
    apply_ok: Arc<Mutex<bool>>,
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
        fake.request_name("org.freedesktop.NetworkManager").await.unwrap();
        fake.request_name("org.freedesktop.login1").await.unwrap();
        let client = bus.connect().await;
        Rig {
            bus, world, fake, client, clock: TestClock(Arc::new(AtomicU64::new(1_000_000))), devices: Arc::new(Mutex::new(Some(0))),
            apply_ok: Arc::new(Mutex::new(true)), applies: Arc::new(AtomicUsize::new(0)), counted: Default::default(), service: None,
        }
    }

    fn config(&self) -> PathBuf { self.bus.dir.join("config/nizho/hotspot.conf") }
    fn blocked(&self) -> PathBuf { self.bus.dir.join("hotspot-blocked") }

    async fn start_service(&mut self) {
        let (session, system) = (self.bus.connect().await, self.bus.connect().await);
        let (devices, ok, applies, counted) = (self.devices.clone(), self.apply_ok.clone(), self.applies.clone(), self.counted.clone());
        let world = self.world.clone();
        let deps = Deps {
            clock: self.clock.clone(),
            stations: Arc::new(move |iface: &str| { counted.lock().unwrap().push(iface.to_string()); *devices.lock().unwrap() }),
            apply: Arc::new(move || {
                applies.fetch_add(1, Ordering::SeqCst);
                let mut w = world.lock().unwrap();
                let up = w.active.keys().any(|p| p != HOME_WIFI);
                w.hotspot_at_apply.push(up);
                *ok.lock().unwrap()
            }),
            config: self.config(), user: "tester".into(), blocked: self.blocked(), exit_after: Duration::from_secs(5),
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

fn rt() -> tokio::runtime::Runtime { tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap() }

fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> { pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }

// --- the tests --------------------------------------------------------------------------------

#[test]
fn exact_settings_and_the_way_back_to_wifi() {
    rt().block_on(async {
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
        for _ in 0..200 { if hold_released(&rig.world) { break; } tokio::time::sleep(Duration::from_millis(10)).await; }
        assert_eq!(rig.applies.load(Ordering::SeqCst), 2, "and the helper is run again to take the rules off the card");
        assert!(hold_released(&rig.world));

        // No process when off: the loop ends by itself and the name is free.
        rig.pass(6).await;
        assert!(rig.exited().await, "the service leaves once the hotspot is off");
        drop(rig.fake.clone());
    });
}

#[test]
fn turns_itself_off_after_each_choice_and_never() {
    rt().block_on(async {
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
    rt().block_on(async {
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
    rt().block_on(async {
        let mut rig = Rig::new("sleep").await;
        rig.start_service().await;
        rig.on().await.unwrap();
        assert!(!hold_released(&rig.world), "sleep is held back while the hotspot is on");
        let emitter = SignalEmitter::new(&rig.fake, "/org/freedesktop/login1").unwrap();
        Logind::prepare_for_sleep(&emitter, true).await.unwrap();
        assert!(rig.state_becomes("off").await || !rig.owner().await);
        assert!(!rig.hotspot_up());
        assert!(hold_released(&rig.world), "and let go once it is off");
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
    rt().block_on(async {
        let mut rig = Rig::new("ended").await;
        rig.start_service().await;
        rig.on().await.unwrap();
        // NetworkManager or wpa_supplicant restarted, or somebody turned it off elsewhere.
        { let mut w = rig.world.lock().unwrap(); w.active.retain(|p, _| p == HOME_WIFI); }
        rig.pass(40).await;
        assert!(rig.state_becomes("off").await || !rig.owner().await);
        assert!(!rig.calls().iter().any(|c| c.starts_with("ActivateConnection")), "the service does not fight whoever ended it");
        assert!(hold_released(&rig.world));
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn blocked_list_that_cannot_be_loaded_stops_the_start() {
    rt().block_on(async {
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
    rt().block_on(async {
        let mut rig = Rig::new("fail").await;
        std::fs::create_dir_all(rig.config().parent().unwrap()).unwrap();
        std::fs::write(rig.config(), "name=Nizho-4821\npassword=s3cret-s3cret\nauto_off=10\n").unwrap();
        rig.start_service().await;

        // NetworkManager refuses and repeats the password in its message.
        rig.world.lock().unwrap().fail_add = Some(("x".into(), "802-11-wireless-security.psk: 's3cret-s3cret' is not valid".into()));
        let e = rig.on().await.unwrap_err();
        let text = format!("{e} {e:?}");
        assert!(!text.contains("s3cret"), "{text}");
        assert!(text.contains("The network service refused while starting the hotspot"), "{text}");
        assert_eq!(rig.prop("State").await, "off");
        assert!(rig.calls().iter().any(|c| c.starts_with("ActivateConnection /org/freedesktop/NetworkManager/Settings/3 ")), "back to Wi-Fi after a failed start");
        rig.world.lock().unwrap().fail_add = None;

        rig.world.lock().unwrap().cannot_ap = true;
        assert!(rig.on().await.unwrap_err().to_string().contains("This Wi-Fi adapter can't make a hotspot."));
        rig.world.lock().unwrap().cannot_ap = false;
        rig.world.lock().unwrap().no_wifi = true;
        assert!(rig.on().await.unwrap_err().to_string().contains("No Wi-Fi adapter was found."));
        rig.world.lock().unwrap().no_wifi = false;
        assert!(!rig.hotspot_up());
        assert_eq!(rig.prop("State").await, "off");
        rig.pass(10).await;
        assert!(rig.exited().await);
    });
}

#[test]
fn first_start_makes_a_name_and_password_and_keeps_them() {
    rt().block_on(async {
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
    rt().block_on(async {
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
    rt().block_on(async {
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
    rt().block_on(async {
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
    rt().block_on(async {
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

/// The real program on the private bus: it offers the service, and with the hotspot off it is
/// gone a few seconds later. (Turning on is not tried here: the real program would call pkexec.)
#[test]
fn the_program_leaves_no_process_when_off() {
    rt().block_on(async {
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
