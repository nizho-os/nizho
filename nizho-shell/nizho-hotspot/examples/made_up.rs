//! `org.nizho.Hotspot` with made-up data, to build and draw pages against without a Wi-Fi card, a
//! phone or root. Nothing here reaches NetworkManager or the real helper; it is not in the image.
//!
//!     cargo run -p nizho-hotspot --example made_up -- devices
//!
//! It refuses to run on the bus of a signed-in desktop. Start a private one:
//!     dbus-run-session -- sh -c 'made_up devices & qml6 page.qml'
//!
//! Every name, address and password below is invented.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::Value;
use zbus::Connection;

const PATH: &str = "/org/nizho/Hotspot";
type Row = HashMap<&'static str, Value<'static>>;

/// One for each state in the designer's brief.
pub const SCENARIOS: [&str; 16] = ["off", "off-on-wifi", "off-meeting", "wifi-off", "no-card", "cannot-share", "starting", "on", "on-no-internet",
                                   "devices", "many", "blocked", "still-joined", "block-failed", "failed", "no-service"];

#[derive(Clone)]
struct Device { address: &'static str, ip: &'static str, name: String, renamed: bool, seconds: u32, when: u64 }

#[derive(Clone)]
pub struct Scenario {
    state: &'static str, off_reason: &'static str, last_error: &'static str,
    can: &'static str, wifi: &'static str, internet: &'static str, meeting: bool,
    name: String, password: String, auto_off: u32,
    devices: Vec<Device>, blocked: Vec<Device>,
    /// `Block` says the device is still joined, or puts it on the list and fails; `TurnOn` ends with this error.
    still_joined: bool, block_fails: bool, start_fails: Option<&'static str>,
}

fn device(n: usize) -> Device {
    const ALL: [(&str, &str, &str, u32); 6] = [
        ("02:00:00:00:10:01", "10.42.0.23", "Kurinji-phone", 745), ("02:00:00:00:10:02", "10.42.0.31", "Marutham-tab", 490),
        ("02:00:00:00:10:03", "10.42.0.57", "", 130), ("02:00:00:00:10:04", "10.42.0.64", "Neithal-laptop", 125),
        ("02:00:00:00:10:05", "10.42.0.70", "Mullai-phone", 65), ("02:00:00:00:10:06", "", "", 2)];
    let (address, ip, name, seconds) = ALL[n];
    Device { address, ip, name: name.into(), renamed: n == 1, seconds, when: 0 }
}

impl Scenario {
    pub fn named(name: &str) -> Option<Scenario> {
        let off = Scenario {
            state: "off", off_reason: "", last_error: "", can: "yes", wifi: "", internet: "cable", meeting: false,
            name: "Nizho-4821".into(), password: "kpwm-hdqt-7e4n".into(), auto_off: 10, devices: vec![], blocked: vec![], still_joined: false, block_fails: false, start_fails: None,
        };
        let on = Scenario { state: "on", ..off.clone() };
        let blocked = vec![Device { address: "02:00:00:00:20:01", ip: "", name: "Palai-phone".into(), renamed: false, seconds: 0, when: 1_798_115_520 },
                           Device { address: "02:00:00:00:20:02", ip: "", name: String::new(), renamed: false, seconds: 0, when: 0 }];
        Some(match name {
            "off" => off,
            "off-on-wifi" => Scenario { wifi: "Kaveri-5G", internet: "none", ..off },
            "off-meeting" => Scenario { wifi: "Kaveri-5G", internet: "none", meeting: true, ..off },
            "wifi-off" => Scenario { can: "wifi-off", start_fails: Some("WifiOff"), ..off },
            "no-card" => Scenario { can: "no-card", start_fails: Some("NoCard"), ..off },
            "cannot-share" => Scenario { can: "cannot-share", wifi: "Kaveri-5G", internet: "none", start_fails: Some("CannotShare"), ..off },
            "no-service" => Scenario { can: "no-service", internet: "none", start_fails: Some("NetworkService"), ..off },
            "starting" => Scenario { state: "starting", ..off },
            "on" => on,
            "on-no-internet" => Scenario { internet: "none", ..on },
            "devices" => Scenario { devices: (0..3).map(device).collect(), blocked, ..on },
            "many" => Scenario { devices: (0..6).map(device).collect(), blocked, ..on },
            "blocked" => Scenario { internet: "none", blocked, ..on },
            "still-joined" => Scenario { devices: (0..3).map(device).collect(), still_joined: true, ..on },
            "block-failed" => Scenario { devices: (0..3).map(device).collect(), still_joined: true, block_fails: true, ..on },
            "failed" => Scenario { wifi: "Kaveri-5G", off_reason: "failed", last_error: "DidNotStart", start_fails: Some("DidNotStart"), ..off },
            _ => return None,
        })
    }
}

pub struct Refusal(String);

impl zbus::DBusError for Refusal {
    fn create_reply(&self, call: &zbus::message::Header<'_>) -> zbus::Result<zbus::Message> {
        zbus::Message::error(call, self.name())?.build(&("A made-up reason: the real service sends its own sentence.",))
    }
    fn name(&self) -> zbus::names::ErrorName<'_> { zbus::names::ErrorName::from_str_unchecked(&self.0) }
    fn description(&self) -> Option<&str> { None }
}

fn no<T>(word: &str) -> Result<T, Refusal> { Err(Refusal(format!("org.nizho.Hotspot1.Error.{word}"))) }

pub struct MadeUp(Arc<Mutex<Scenario>>);

impl MadeUp {
    async fn go(&self, to: &SignalEmitter<'_>, state: &'static str, reason: Option<&'static str>, error: &'static str) {
        { let mut s = self.0.lock().unwrap(); s.state = state; s.last_error = error; if let Some(r) = reason { s.off_reason = r; } }
        let _ = self.state_changed(to).await;
        let _ = self.off_reason_changed(to).await;
        let _ = self.last_error_changed(to).await;
    }
    async fn again(&self, to: &SignalEmitter<'_>) {
        if self.0.lock().unwrap().state != "on" { return; }
        self.go(to, "starting", None, "").await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        self.0.lock().unwrap().devices.clear();
        self.go(to, "on", None, "").await;
    }
}

#[zbus::interface(name = "org.nizho.Hotspot1")]
impl MadeUp {
    async fn turn_on(&self, #[zbus(signal_emitter)] to: SignalEmitter<'_>) -> Result<(), Refusal> {
        let fails = self.0.lock().unwrap().start_fails;
        if !matches!(fails, Some("WifiOff" | "NoCard" | "CannotShare")) {
            self.go(&to, "starting", None, "").await;
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        if let Some(word) = fails { self.go(&to, "off", Some("failed"), word).await; return no(word); }
        self.go(&to, "on", None, "").await;
        Ok(())
    }
    async fn turn_off(&self, #[zbus(signal_emitter)] to: SignalEmitter<'_>) -> Result<(), Refusal> {
        self.go(&to, "stopping", None, "").await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        self.go(&to, "off", Some("user"), "").await;
        Ok(())
    }
    async fn set_auto_off(&self, minutes: u32, #[zbus(signal_emitter)] to: SignalEmitter<'_>) -> Result<(), Refusal> {
        if ![0, 5, 10, 30, 60].contains(&minutes) { return no("BadChoice"); }
        self.0.lock().unwrap().auto_off = minutes;
        let _ = self.auto_off_minutes_changed(&to).await;
        Ok(())
    }
    async fn set_name(&self, name: String, #[zbus(signal_emitter)] to: SignalEmitter<'_>) -> Result<(), Refusal> {
        if name.is_empty() || name.len() > 32 || name.trim() != name { return no("BadName"); }
        self.0.lock().unwrap().name = name;
        let _ = self.name_changed(&to).await;
        self.again(&to).await;
        Ok(())
    }
    async fn set_password(&self, password: String, #[zbus(signal_emitter)] to: SignalEmitter<'_>) -> Result<(), Refusal> {
        if !(8..=63).contains(&password.len()) || !password.is_ascii() { return no("BadPassword"); }
        self.0.lock().unwrap().password = password;
        self.again(&to).await;
        Ok(())
    }
    async fn new_password(&self, #[zbus(signal_emitter)] to: SignalEmitter<'_>) -> Result<(), Refusal> {
        self.0.lock().unwrap().password = "made-upup-2222".into();
        self.again(&to).await;
        Ok(())
    }
    fn get_password(&self) -> String { self.0.lock().unwrap().password.clone() }
    fn get_join_code(&self) -> Result<String, Refusal> {
        let s = self.0.lock().unwrap();
        if s.state == "on" { Ok(format!("WIFI:T:WPA;S:{};P:{};;", s.name, s.password)) } else { no("NotOn") }
    }
    async fn get_situation(&self) -> Row {
        let s = self.0.lock().unwrap();
        HashMap::from([("can", s.can.into()), ("wifi", if s.state == "off" { s.wifi } else { "" }.into()), ("internet", s.internet.into()), ("meeting", s.meeting.into())])
    }
    async fn get_devices(&self) -> Result<Vec<Row>, Refusal> {
        let s = self.0.lock().unwrap();
        Ok(if s.state == "on" { s.devices.as_slice() } else { &[] }.iter().map(|d| HashMap::from([
            ("address", d.address.into()), ("ip", d.ip.into()), ("name", d.name.clone().into()), ("renamed", d.renamed.into()), ("seconds", d.seconds.into()),
            ("stopped", (!s.block_fails && s.blocked.iter().any(|b| b.address == d.address)).into())])).collect())
    }
    fn get_blocked(&self) -> Result<Vec<Row>, Refusal> {
        Ok(self.0.lock().unwrap().blocked.iter().map(|d| HashMap::from([
            ("address", d.address.into()), ("name", d.name.clone().into()), ("renamed", d.renamed.into()), ("when", d.when.into())])).collect())
    }
    async fn block(&self, address: String) -> Result<&'static str, Refusal> {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let mut s = self.0.lock().unwrap();
        let Some(i) = s.devices.iter().position(|d| d.address == address) else { return no("NotJoined") };
        let mut d = if s.still_joined { s.devices[i].clone() } else { s.devices.remove(i) };
        d.when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_secs()).unwrap_or(0);
        s.blocked.retain(|b| b.address != address);
        s.blocked.insert(0, d);
        if s.block_fails { return no("BlockFailed"); }
        Ok(if s.still_joined { "traffic-stopped" } else { "gone" })
    }
    async fn unblock(&self, address: String) -> Result<&'static str, Refusal> {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let mut s = self.0.lock().unwrap();
        let Some(i) = s.blocked.iter().position(|d| d.address == address) else { return no("NotBlocked") };
        s.blocked.remove(i);
        Ok("done")
    }
    async fn rename_device(&self, address: String, name: String) -> Result<(), Refusal> {
        if name.chars().count() > 32 { return no("BadName"); }
        let s = &mut *self.0.lock().unwrap();
        let Some(d) = s.devices.iter_mut().chain(s.blocked.iter_mut()).find(|d| d.address == address) else { return no("NotJoined") };
        d.renamed = !name.is_empty();
        d.name = name;
        Ok(())
    }
    #[zbus(property)]
    fn state(&self) -> String { self.0.lock().unwrap().state.into() }
    #[zbus(property)]
    fn name(&self) -> String { self.0.lock().unwrap().name.clone() }
    #[zbus(property)]
    fn auto_off_minutes(&self) -> u32 { self.0.lock().unwrap().auto_off }
    #[zbus(property)]
    fn off_reason(&self) -> String { self.0.lock().unwrap().off_reason.into() }
    #[zbus(property)]
    fn last_error(&self) -> String { self.0.lock().unwrap().last_error.into() }
}

pub async fn serve(bus: &Connection, scenario: &str, name: &str) -> zbus::Result<()> {
    let s = Scenario::named(scenario).ok_or(zbus::Error::Unsupported)?;
    bus.object_server().at(PATH, MadeUp(Arc::new(Mutex::new(s)))).await?;
    nizho_shell_common::bus::answers(bus).await?;
    bus.request_name(name).await
}

fn main() {
    let scenario = std::env::args().nth(1).unwrap_or_default();
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default();
    if Scenario::named(&scenario).is_none() { eprintln!("made_up SCENARIO, one of: {}", SCENARIOS.join(" ")); std::process::exit(2); }
    if address.is_empty() || address.contains("/run/user/") { eprintln!("made_up: only on a private bus (dbus-run-session), never the desktop's own"); std::process::exit(2); }
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio");
    runtime.block_on(async {
        let bus = Connection::session().await.expect("the private bus");
        serve(&bus, &scenario, "org.nizho.Hotspot").await.expect("org.nizho.Hotspot is taken");
        std::future::pending::<()>().await
    });
}
