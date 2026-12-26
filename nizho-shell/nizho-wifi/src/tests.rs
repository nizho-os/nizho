use super::*;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

fn network(ssid: &str, signal: u8, security: Security, in_use: bool, saved: bool) -> Network {
    Network { ssid: ssid.as_bytes().to_vec(), name: ssid.into(), signal, security, in_use, saved: saved.then(|| "/p".into()) }
}

#[test]
fn the_access_point_flags_say_what_to_ask_for() {
    assert_eq!(classify(0, 0, 0), Security::Open);
    assert_eq!(classify(1, 0, 0), Security::Wep);
    assert_eq!(classify(1, 0, 0x188), Security::Psk);
    assert_eq!(classify(1, 0, 0x100 | 0x400 | 0x88), Security::Psk); // WPA2 and WPA3 together
    assert_eq!(classify(1, 0, 0x400 | 0x88), Security::Sae);
    assert_eq!(classify(1, 0, 0x200 | 0x88), Security::Enterprise);
    assert_eq!(classify(1, 0, 0x2000), Security::Enterprise);
    assert_eq!(classify(1, 0, 0x800), Security::Owe);
}

#[test]
fn one_row_per_network_with_the_used_and_saved_ones_first() {
    let out = arrange(vec![
        network("b", 90, Security::Psk, false, false),
        network("a", 40, Security::Psk, false, true),
        network("c", 20, Security::Psk, true, true),
        network("c", 99, Security::Psk, false, true),
        network("", 100, Security::Open, false, false),
    ]);
    let seen: Vec<(&str, u8)> = out.iter().map(|n| (n.name.as_str(), n.signal)).collect();
    assert_eq!(seen, [("c", 20), ("a", 40), ("b", 90)]);
}

#[test]
fn names_that_look_alike_can_be_told_apart() {
    let open = Security::Open;
    let names = |networks: &[Network]| shown_names(networks);
    // The saved one keeps its name, whatever the stranger's signal is; one name with two kinds of
    // security is one name.
    let (mine, twin) = (network("Cafe", 40, Security::Psk, false, true), network("Ca\u{3164}fe", 90, open, false, false));
    let also = network("Cafe", 30, open, false, false);
    assert_eq!(names(&[mine.clone(), twin.clone(), also.clone()]), ["Cafe", "Cafe (2)", "Cafe"]);
    assert_eq!(names(&[twin.clone(), also, mine]), ["Cafe (2)", "Cafe", "Cafe"]);
    // Two strangers do not swap when their place in the list does.
    let other = network("Cafe\n", 50, open, false, false);
    assert_eq!(names(&[twin.clone(), other.clone()]), ["Cafe (2)", "Cafe"]);
    assert_eq!(names(&[other, twin]), ["Cafe", "Cafe (2)"]);
    // A joiner, a variation sign, U+034F, a no-break space, two spaces.
    let home = network("My Cafe", 40, Security::Psk, false, true);
    for other in ["My Ca\u{200d}fe", "My Cafe\u{fe0f}", "My Ca\u{34f}fe", "My\u{a0}Cafe", "My  Cafe"] {
        let shown = names(&[network(other, 90, open, false, false), home.clone()]);
        assert_eq!(shown[1], "My Cafe");
        assert!(shown[0].ends_with(" (2)"), "{shown:?}");
    }
    assert_eq!(names(&[network("MyCafe", 9, open, false, false), home])[0], "MyCafe");
    assert_eq!(names(&[network("\u{200d}", 9, open, false, false), network("\n", 8, open, false, false)]), ["Unnamed network (2)", "Unnamed network"]);
}

fn peap(domain: &str, ca: Option<&str>) -> Enterprise {
    Enterprise { method: Method::Peap, identity: "student".into(), password: "pw".into(), domain: domain.into(),
                 ca_file: ca.map(Into::into), client_cert: None, client_key: None, key_password: String::new() }
}

#[test]
fn connect_stays_off_until_what_is_needed_is_there() {
    let pw = |p: &str| Secret::Password(p.into());
    assert!(missing(b"n", Security::Psk, &pw("short")).is_some());
    assert_eq!(missing(b"n", Security::Psk, &pw("long enough")), None);
    assert_eq!(missing(b"n", Security::Psk, &pw(&"a".repeat(64))), None);
    assert!(missing(b"n", Security::Psk, &pw(&"z".repeat(64))).is_some());
    assert_eq!(missing(b"n", Security::Sae, &pw("x")), None);
    assert!(missing(b"", Security::Open, &Secret::None).is_some());
    assert!(missing(&[b'a'; 33], Security::Open, &Secret::None).is_some());
    let mut e = peap("", None);
    assert_eq!(missing(b"n", Security::Enterprise, &Secret::Enterprise(e.clone())), None);
    e.identity.clear();
    assert!(missing(b"n", Security::Enterprise, &Secret::Enterprise(e.clone())).is_some());
    let mut tls = peap("", None);
    tls.method = Method::Tls;
    assert!(missing(b"n", Security::Enterprise, &Secret::Enterprise(tls)).is_some());
}

fn get<'a>(s: &'a Settings, group: &str, key: &str) -> Option<&'a Value<'static>> {
    s.get(group).and_then(|g| g.get(key))
}

#[test]
fn an_enterprise_profile_checks_the_server_whenever_it_can() {
    let build = |e: Enterprise| settings(b"college", Security::Enterprise, &Secret::Enterprise(e), false);
    // Neither: the dialog warns, and nothing claims a check.
    assert!(peap("", None).unverified());
    let s = build(peap("", None));
    assert!(get(&s, "802-1x", "system-ca-certs").is_none() && get(&s, "802-1x", "ca-cert").is_none());
    assert_eq!(get(&s, "802-11-wireless-security", "key-mgmt"), Some(&Value::from("wpa-eap")));
    assert_eq!(get(&s, "802-1x", "phase2-auth"), Some(&Value::from("mschapv2")));
    // A server name: checked against the public authorities.
    assert!(!peap("example.edu", None).unverified());
    let s = build(peap(" example.edu ", None));
    assert_eq!(get(&s, "802-1x", "domain-suffix-match"), Some(&Value::from("example.edu")));
    assert_eq!(get(&s, "802-1x", "system-ca-certs"), Some(&Value::from(true)));
    // A certificate file: that one, not the public list.
    let s = build(peap("", Some("/home/u/ca.pem")));
    assert_eq!(get(&s, "802-1x", "ca-cert"), Some(&Value::from(b"file:///home/u/ca.pem\0".to_vec())));
    assert!(get(&s, "802-1x", "system-ca-certs").is_none());

    let mut tls = peap("example.edu", None);
    tls.method = Method::Tls;
    tls.client_cert = Some("/c.pem".into());
    tls.client_key = Some("/k.pem".into());
    let s = build(tls);
    assert!(get(&s, "802-1x", "password").is_none() && get(&s, "802-1x", "private-key").is_some());
    assert_eq!(get(&s, "802-1x", "private-key-password-flags"), Some(&Value::from(4u32)));
}

#[test]
fn personal_hidden_and_open_profiles() {
    let pw = Secret::Password("secret-pass".into());
    let s = settings(b"home", Security::Psk, &pw, true);
    assert_eq!(get(&s, "802-11-wireless", "hidden"), Some(&Value::from(true)));
    assert_eq!(get(&s, "802-11-wireless-security", "psk"), Some(&Value::from("secret-pass")));
    assert_eq!(get(&s, "802-11-wireless-security", "key-mgmt"), Some(&Value::from("wpa-psk")));
    let s = settings(b"home", Security::Sae, &pw, false);
    assert_eq!(get(&s, "802-11-wireless-security", "key-mgmt"), Some(&Value::from("sae")));
    assert!(get(&s, "802-11-wireless", "hidden").is_none());
    let s = settings(b"cafe", Security::Open, &Secret::None, false);
    assert!(!s.contains_key("802-11-wireless-security"));
    // The default made-up address is left to NetworkManager.
    assert!(get(&s, "802-11-wireless", "cloned-mac-address").is_none());
}

#[test]
fn device_states_become_one_plain_outcome() {
    let run = |sent: bool, states: &[(u32, u32)]| {
        let (mut w, mut old) = (Watch::new(sent), 30);
        states.iter().find_map(|&(s, r)| w.feed(s, std::mem::replace(&mut old, s), r))
    };
    // Leaving the old network first must not count against the new one.
    assert_eq!(run(true, &[(110, 60), (30, 60), (40, 0), (50, 0), (70, 0), (100, 0)]), Some(Outcome::Connected));
    // Every join with a password is asked for it once, with reason 0. That ends nothing, and
    // neither does our own limit while NetworkManager still looks for a link and an address.
    assert!(NEW_WAIT > Duration::from_secs(25 + 45));
    assert_eq!(run(true, ASKED), None);
    assert_eq!(run(true, &[ASKED, UP].concat()), Some(Outcome::Connected));
    assert_eq!(run(true, &[ASKED, REFUSED].concat()), Some(Outcome::NotAccepted));
    // 25 s without a link says nothing about the password, for a shared one or a user name.
    assert_eq!(run(true, &[ASKED, TIMED_OUT].concat()), Some(Outcome::Failed));
    assert_eq!(run(true, &[ASKED, NOT_FOUND].concat()), Some(Outcome::Failed));
    assert_eq!(run(false, &[ASKED, NOT_FOUND].concat()), Some(Outcome::NoAnswer));
    // The end of our own last attempt can arrive after the next one was asked for.
    assert_eq!(run(true, &[DELETED, ASKED, UP].concat()), Some(Outcome::Connected));
    assert_eq!(run(true, &[&[(60, 8), (40, 0), (50, 0)], DELETED, ASKED, UP].concat()), Some(Outcome::Connected));
    assert_eq!(run(true, &[&[(60, 8)], GIVEN_UP, ASKED, UP].concat()), Some(Outcome::Connected));
    // A certificate without a password is first asked about when the time is up.
    assert_eq!(run(true, &[(40, 0), (50, 0), (60, 0), (120, 7)]), Some(Outcome::Failed));

    // A saved profile may be asked for its password; only giving up is a failure.
    assert_eq!(run(false, ASKED), None);
    assert_eq!(run(false, &[ASKED, REFUSED].concat()), None);
    assert_eq!(run(false, &[ASKED, REFUSED, GIVEN_UP].concat()), Some(Outcome::NotAccepted));
    // Refused, another one typed, connected.
    assert_eq!(run(false, &[ASKED, &[(60, 8), (40, 0), (50, 0), (70, 0), (100, 0)]].concat()), Some(Outcome::Connected));
    // Refused, another one typed, then no link: the last try says nothing about the password.
    assert_eq!(run(false, &[ASKED, &[(60, 8), (40, 0), (50, 0), (60, 0), (120, 7)]].concat()), Some(Outcome::Failed));
    // The desktop's box was closed, or the network has no password (Enhanced Open) and timed out.
    assert_eq!(run(false, &[(40, 0), (50, 0), (60, 0), (120, 7)]), Some(Outcome::Failed));
    // A weak signal: three tries of 25 s with the stored password, then NetworkManager gives up.
    assert_eq!(run(false, &[ASKED, &[(60, 0), (40, 0), (50, 0), (60, 0), (40, 0), (50, 0), (120, 7)]].concat()), Some(Outcome::Failed));

    assert_eq!(run(true, &[(40, 0), (50, 0), (120, 11)]), Some(Outcome::NoAnswer));
    assert_eq!(run(true, &[(40, 0), (70, 0), (120, 5)]), Some(Outcome::NoAddress));
    assert_eq!(run(true, &[(40, 0), (70, 0), (30, 17)]), Some(Outcome::NoAddress));
    assert_eq!(run(true, &[(120, 53)]), Some(Outcome::NoAnswer));
    assert_eq!(run(true, &[(40, 0), (120, 999)]), Some(Outcome::Failed));
}

#[test]
fn each_outcome_has_its_own_words() {
    let all = [Outcome::Connected, Outcome::SignIn, Outcome::NotAccepted, Outcome::NoAnswer, Outcome::NoAddress, Outcome::NotAllowed, Outcome::Failed];
    let words: std::collections::HashSet<_> = all.iter().map(|o| explain(*o, Security::Psk)).collect();
    assert_eq!(words.len(), all.len());
    assert!(explain(Outcome::NotAccepted, Security::Enterprise).contains("user name"));
}

#[test]
fn only_web_addresses_are_opened() {
    assert_eq!(sign_in_uri("http://fedoraproject.org/static/hotspot.txt").as_deref(), Some("http://fedoraproject.org/static/hotspot.txt"));
    for bad in ["", "file:///etc/passwd", "javascript:alert(1)", "--help", "http://a b", "https://a\n"] {
        assert!(sign_in_uri(bad).is_none(), "{bad:?}");
    }
}

#[test]
fn signal_words_follow_the_bar_bands() {
    assert_eq!(signal_words(100), "Signal strength: excellent");
    assert_eq!(signal_words(75), "Signal strength: excellent");
    assert_eq!(signal_words(74), "Signal strength: good");
    assert_eq!(signal_words(25), "Signal strength: fair");
    assert_eq!(signal_words(24), "Signal strength: weak");
    assert_eq!(signal_words(0), "Signal strength: weak");
}

// ── a fake NetworkManager on a private bus ──────────────────────────────────

struct PrivateBus { daemon: Child, address: String, dir: std::path::PathBuf }

impl PrivateBus {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("nizho-fake-bus-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("bus.conf");
        // No service directories: nothing on the private bus can start another program.
        std::fs::write(&config, format!(
            "<busconfig><type>session</type><listen>unix:dir={}</listen><auth>EXTERNAL</auth>\
             <policy context=\"default\"><allow send_destination=\"*\"/><allow receive_sender=\"*\"/><allow own=\"*\"/></policy></busconfig>\n",
            dir.display())).unwrap();
        let mut daemon = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display())).args(["--nofork", "--print-address=1"])
            .stdout(Stdio::piped()).spawn().expect("dbus-daemon");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
        Self { daemon, address: address.trim().to_string(), dir }
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

type Saved = HashMap<String, HashMap<String, OwnedValue>>;

#[derive(Default)]
struct World {
    log: Vec<String>,
    profiles: Vec<(String, Saved)>,
    next: u32,
    connectivity: u32,
    /// What was found through the Wi-Fi card alone, IPv4 and IPv6. None: the same as `connectivity`.
    card: Option<(u32, u32)>,
    /// The NMDeviceState it was left in (0: nothing was played yet).
    device: u32,
    state: u32,
    /// NetworkManager's own connectivity check is switched off.
    unchecked: bool,
    /// The primary connection's object; empty stands for "/".
    primary: String,
    /// How long each of these answers takes.
    slow: Duration,
    /// Wi-Fi switched off, by the setting or by the computer's own switch.
    radio_off: bool,
    switch_off: bool,
    no_card: bool,
    /// How often CheckConnectivity was asked, and at which time a sign-in counts as done (0: never).
    checks: u32,
    /// CheckConnectivity ends with an error.
    check_fails: bool,
    signed_at: u32,
    /// An active connection that is not the primary one: its NMActiveConnectionState (0: none).
    joined: u32,
    /// The check at which the network turns out to want a sign-in (0: never).
    portal_at: u32,
    /// How long CheckConnectivity, a profile's Save and the answer to a join take.
    check_takes: Duration,
    save_takes: Duration,
    answer_takes: Duration,
    /// When the device last came up.
    up: Option<Instant>,
}

/// Waits without holding up the fake's other answers.
async fn pause(time: Duration) {
    let until = Instant::now() + time;
    std::future::poll_fn(|context| {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() { return std::task::Poll::Ready(()); }
        let waker = context.waker().clone();
        std::thread::spawn(move || { std::thread::sleep(left); waker.wake(); });
        std::task::Poll::Pending
    }).await
}
type Shared = Arc<Mutex<World>>;

const DEV: &str = "/org/freedesktop/NetworkManager/Devices/1";
const CABLE: &str = "/org/freedesktop/NetworkManager/Devices/2";
const ACTIVE_1: &str = "/org/freedesktop/NetworkManager/ActiveConnection/1";
const APS: [(&str, u32, u32, u8); 6] = [
    ("Test Home", 1, 0x188, 90),
    ("Test College", 1, 0x288, 70),
    ("Test Cafe", 0, 0, 55),
    ("Test Portal", 0, 0, 45),
    ("Test NoAddress", 1, 0x188, 35),
    ("Test Silent", 1, 0x188, 15),
];

fn ap_path(i: usize) -> OwnedObjectPath {
    ObjectPath::try_from(format!("{NM_PATH}/AccessPoint/{i}")).unwrap().into()
}

fn text(s: &Saved, group: &str, key: &str) -> String {
    s.get(group).and_then(|g| g.get(key)).and_then(|v| <&str>::try_from(v).ok()).unwrap_or_default().to_string()
}

fn ssid_of(s: &Saved) -> String {
    let bytes = s.get("802-11-wireless").and_then(|g| g.get("ssid")).and_then(|v| v.try_clone().ok()).and_then(|v| Vec::<u8>::try_from(v).ok());
    String::from_utf8(bytes.unwrap_or_default()).unwrap()
}

// What a real device sends (state, reason), from nm-device-wifi.c of NetworkManager 1.56.1. ASKED,
// UP and DELETED are also what a laptop logged on 25 Dec 2026 (WPA2, right password).
/// act_stage2_config -> handle_auth_or_fail, then wifi_secrets_cb starts again with the stored one.
const ASKED: &[(u32, u32)] = &[(40, 0), (50, 0), (60, 0), (40, 0), (50, 0)];
/// handle_8021x_or_psk_auth_fail or supplicant_iface_notify_wpa_psk_mismatch_cb. The desktop's box
/// is asked for another password, and nothing more comes until somebody answers it.
const REFUSED: &[(u32, u32)] = &[(60, 8)];
/// supplicant_connection_timeout_cb -> handle_auth_or_fail: the network was reached, no link in 25 s.
const TIMED_OUT: &[(u32, u32)] = &[(60, 0)];
/// The same function when the network was never reached, or turned a WPA3 password down: that happens
/// before the state from which NetworkManager counts it as found (supplicant_iface_state).
const NOT_FOUND: &[(u32, u32)] = &[(120, 53), (30, 0)];
/// wifi_secrets_cb: the box was closed, or there is none.
const GIVEN_UP: &[(u32, u32)] = &[(120, 7), (30, 0)];
/// The profile was deleted while the device was still using it.
const DELETED: &[(u32, u32)] = &[(110, 38), (30, 38)];
const LEAVING: &[(u32, u32)] = &[(110, 60), (30, 60)];
const UP: &[(u32, u32)] = &[(70, 0), (80, 0), (90, 0), (100, 0)];

/// The states a real device goes through. The right password is "right-pass".
async fn play(conn: &zbus::Connection, world: &Shared, profile: &Saved) {
    // NIZHO_FAKE_JOIN_SECS: a join that takes a while, for serve_fake.
    if let Some(secs) = std::env::var("NIZHO_FAKE_JOIN_SECS").ok().and_then(|v| v.parse().ok()) {
        std::thread::sleep(Duration::from_secs(secs));
    }
    let ssid = ssid_of(profile);
    let sent = if profile.contains_key("802-1x") { text(profile, "802-1x", "password") } else { text(profile, "802-11-wireless-security", "psk") };
    let secured = profile.contains_key("802-11-wireless-security");
    // A refused user name looks like a time-out: need_new_8021x_secrets speaks up only for a
    // password that is never stored.
    let then = match ssid.as_str() {
        "Test Silent" => NOT_FOUND,
        _ if profile.contains_key("802-1x") && sent != "right-pass" => TIMED_OUT,
        _ if secured && sent != "right-pass" => REFUSED,
        "Test NoAddress" => &[(70, 0), (120, 5), (30, 0)],
        "Test Weak" => TIMED_OUT,
        _ => UP,
    };
    let mut old = world.lock().unwrap().device;
    // An attempt whose profile was deleted ends while the next one is asked for.
    let left = match old { 30 => &[], 60 => DELETED, _ => LEAVING };
    let states = &[left, if secured { ASKED } else { &[(40, 0), (50, 0)] }, then].concat();
    // NIZHO_FAKE_JOINED: what a join ends up with, for serve_fake: 3 limited, 1 none.
    let joined = std::env::var("NIZHO_FAKE_JOINED").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    world.lock().unwrap().connectivity = if ssid == "Test Portal" { 2 } else { joined };
    for &(state, reason) in states {
        {
            let mut w = world.lock().unwrap();
            w.device = state;
            if state == 100 { w.up = Some(Instant::now()); }
        }
        conn.emit_signal(None::<&str>, DEV, DEVICE, "StateChanged", &(state, old, reason)).await.unwrap();
        old = state;
    }
    // serve_fake also says what a real NetworkManager would now report: online after a join, offline after a failed one.
    if SERVING.load(std::sync::atomic::Ordering::Relaxed) {
        // Served as offline, there is no active connection yet.
        conn.object_server().at(ACTIVE_1, FakeActive { kind: "802-11-wireless", vpn: false, device: DEV, world: world.clone() }).await.unwrap();
        {
            let mut w = world.lock().unwrap();
            if states.last().is_some_and(|s| s.0 == 100) {
                w.primary = ACTIVE_1.into();
                OFFLINE.store(false, std::sync::atomic::Ordering::Relaxed);
                if let Some(at) = listed().and_then(|aps| aps.iter().position(|ap| ap.0 == ssid)) {
                    ON_AP.store(at, std::sync::atomic::Ordering::Relaxed);
                }
            } else {
                w.connectivity = 1;
            }
        }
        let none: (HashMap<&str, Value>, Vec<&str>) = Default::default();
        conn.emit_signal(None::<&str>, NM_PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", &(NM, none.0, none.1)).await.unwrap();
    }
}
/// The access point in use.
static ON_AP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(2);
static SERVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static OFFLINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static NONE_IN_RANGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct FakeManager(Shared);

#[zbus::interface(name = "org.freedesktop.NetworkManager")]
impl FakeManager {
    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        let device = if self.0.lock().unwrap().no_card { CABLE } else { DEV };
        vec![ObjectPath::try_from(device).unwrap().into()]
    }
    #[zbus(property)]
    fn wireless_enabled(&self) -> bool { !self.0.lock().unwrap().radio_off }
    #[zbus(property)]
    fn set_wireless_enabled(&mut self, on: bool) {
        let mut w = self.0.lock().unwrap();
        w.log.push(format!("radio {on}"));
        w.radio_off = !on;
    }
    #[zbus(property)]
    fn wireless_hardware_enabled(&self) -> bool { !self.0.lock().unwrap().switch_off }
    #[zbus(property)]
    fn connectivity(&self) -> u32 {
        let (slow, is) = { let w = self.0.lock().unwrap(); (w.slow, w.connectivity) };
        std::thread::sleep(slow);
        is
    }
    #[zbus(property)]
    fn state(&self) -> u32 { self.0.lock().unwrap().state }
    #[zbus(property)]
    fn connectivity_check_available(&self) -> bool { true }
    #[zbus(property)]
    fn connectivity_check_enabled(&self) -> bool { !self.0.lock().unwrap().unchecked }
    #[zbus(property)]
    fn primary_connection(&self) -> OwnedObjectPath {
        let (slow, path) = { let w = self.0.lock().unwrap(); (w.slow, w.primary.clone()) };
        std::thread::sleep(slow);
        ObjectPath::try_from(if path.is_empty() { "/".to_string() } else { path }).unwrap().into()
    }
    #[zbus(property)]
    fn active_connections(&self) -> Vec<OwnedObjectPath> {
        let w = self.0.lock().unwrap();
        let there = w.joined != 0 || !w.primary.is_empty();
        if there { vec![ObjectPath::try_from(ACTIVE_1).unwrap().into()] } else { Vec::new() }
    }
    #[zbus(property)]
    fn connectivity_check_uri(&self) -> String { "http://check.example/hotspot.txt".into() }
    async fn check_connectivity(&self, #[zbus(connection)] conn: &zbus::Connection) -> zbus::fdo::Result<u32> {
        let (takes, fails) = { let w = self.0.lock().unwrap(); (w.check_takes, w.check_fails) };
        if fails { return Err(zbus::fdo::Error::Failed("no".into())); }
        pause(takes).await;
        let (signed, is) = {
            let mut w = self.0.lock().unwrap();
            w.checks += 1;
            let signed = w.checks == w.signed_at;
            if signed { w.connectivity = 4; }
            let portal = w.checks == w.portal_at;
            if portal { w.connectivity = 2; }
            (signed || portal, w.connectivity)
        };
        if signed {
            let none: (HashMap<&str, Value>, Vec<&str>) = Default::default();
            conn.emit_signal(None::<&str>, NM_PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", &(NM, none.0, none.1)).await.unwrap();
            let found = HashMap::from([("Ip4Connectivity", Value::from(is))]);
            conn.emit_signal(None::<&str>, DEV, "org.freedesktop.DBus.Properties", "PropertiesChanged", &(DEVICE, found, Vec::<&str>::new())).await.unwrap();
        }
        Ok(is)
    }

    #[zbus(name = "AddAndActivateConnection2")]
    async fn add_and_activate(
        &self,
        profile: Saved,
        _device: OwnedObjectPath,
        _specific: OwnedObjectPath,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> (OwnedObjectPath, OwnedObjectPath, HashMap<String, OwnedValue>) {
        let path = {
            let mut w = self.0.lock().unwrap();
            w.next += 1;
            let persist = options.get("persist").and_then(|v| <&str>::try_from(v).ok()).unwrap_or("").to_string();
            w.log.push(format!("add {} {persist}", ssid_of(&profile)));
            format!("{SETTINGS_PATH}/new{}", w.next)
        };
        server.at(path.as_str(), FakeProfile(self.0.clone(), path.clone())).await.unwrap();
        let copy = profile.iter().map(|(k, v)| (k.clone(), v.iter().map(|(a, b)| (a.clone(), b.try_clone().unwrap())).collect())).collect();
        self.0.lock().unwrap().profiles.push((path.clone(), copy));
        play(conn, &self.0, &profile).await;
        let late = self.0.lock().unwrap().answer_takes;
        pause(late).await;
        let path: OwnedObjectPath = ObjectPath::try_from(path).unwrap().into();
        (path.clone(), path, HashMap::new())
    }

    async fn activate_connection(
        &self,
        connection: OwnedObjectPath,
        _device: OwnedObjectPath,
        _specific: OwnedObjectPath,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> OwnedObjectPath {
        let profile: Saved = {
            let mut w = self.0.lock().unwrap();
            w.log.push("activate".into());
            w.profiles.iter().find(|(p, _)| p == connection.as_str()).unwrap().1.iter()
                .map(|(k, v)| (k.clone(), v.iter().map(|(a, b)| (a.clone(), b.try_clone().unwrap())).collect())).collect()
        };
        play(conn, &self.0, &profile).await;
        let late = self.0.lock().unwrap().answer_takes;
        pause(late).await;
        connection
    }

    fn deactivate_connection(&self, _active: OwnedObjectPath) {
        self.0.lock().unwrap().log.push("deactivate".into());
    }
}

struct FakeSettings(Shared);

#[zbus::interface(name = "org.freedesktop.NetworkManager.Settings")]
impl FakeSettings {
    fn list_connections(&self) -> Vec<OwnedObjectPath> {
        self.0.lock().unwrap().profiles.iter().map(|(p, _)| ObjectPath::try_from(p.clone()).unwrap().into()).collect()
    }
}

struct FakeProfile(Shared, String);

#[zbus::interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
impl FakeProfile {
    fn get_settings(&self) -> Saved {
        let w = self.0.lock().unwrap();
        let Some((_, s)) = w.profiles.iter().find(|(p, _)| *p == self.1) else { return Saved::new() };
        // Real NetworkManager leaves the secrets out of this answer.
        s.iter().map(|(k, v)| (k.clone(), v.iter().filter(|(a, _)| *a != "psk" && *a != "password")
            .map(|(a, b)| (a.clone(), b.try_clone().unwrap())).collect())).collect()
    }
    async fn save(&self) {
        let takes = self.0.lock().unwrap().save_takes;
        pause(takes).await;
        self.0.lock().unwrap().log.push(format!("save {}", self.1));
        if SERVING.load(std::sync::atomic::Ordering::Relaxed) { println!("SAVED {}", self.1); }
    }
    fn delete(&self) {
        let mut w = self.0.lock().unwrap();
        w.log.push(format!("delete {}", self.1));
        w.profiles.retain(|(p, _)| *p != self.1);
    }
}

struct FakeDevice(u32, Shared);

#[zbus::interface(name = "org.freedesktop.NetworkManager.Device")]
impl FakeDevice {
    #[zbus(property)]
    fn device_type(&self) -> u32 { self.0 }
    #[zbus(property)]
    fn state(&self) -> u32 { match self.1.lock().unwrap().device { 0 => 100, state => state } }
    #[zbus(property)]
    fn active_connection(&self) -> OwnedObjectPath { ObjectPath::try_from(format!("{NM_PATH}/ActiveConnection/1")).unwrap().into() }
    #[zbus(property)]
    fn ip4_connectivity(&self) -> u32 { let w = self.1.lock().unwrap(); w.card.map_or(w.connectivity, |c| c.0) }
    #[zbus(property)]
    fn ip6_connectivity(&self) -> u32 { let w = self.1.lock().unwrap(); w.card.map_or(w.connectivity, |c| c.1) }
    #[zbus(property)]
    fn interface(&self) -> String { "wlan0".into() }
    #[zbus(property, name = "Ip4Config")]
    fn ip4(&self) -> OwnedObjectPath { ObjectPath::try_from(format!("{NM_PATH}/IP4Config/1")).unwrap().into() }
}

struct FakeActive { kind: &'static str, vpn: bool, device: &'static str, world: Shared }

#[zbus::interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl FakeActive {
    #[zbus(property, name = "Type")]
    fn kind(&self) -> String { self.kind.into() }
    #[zbus(property)]
    fn vpn(&self) -> bool { self.vpn }
    #[zbus(property)]
    fn state(&self) -> u32 { match self.world.lock().unwrap().joined { 0 => 2, state => state } }
    #[zbus(property)]
    fn devices(&self) -> Vec<OwnedObjectPath> { vec![ObjectPath::try_from(self.device).unwrap().into()] }
}

/// Makes this the connection in use.
fn use_connection(fake: &zbus::blocking::Connection, world: &Shared, connectivity: u32, kind: &'static str, vpn: bool, device: &'static str) {
    fake.object_server().remove::<FakeActive, _>(ACTIVE_1).ok();
    fake.object_server().at(ACTIVE_1, FakeActive { kind, vpn, device, world: world.clone() }).unwrap();
    let mut w = world.lock().unwrap();
    (w.connectivity, w.primary) = (connectivity, ACTIVE_1.into());
}

/// The situations serve_fake can show: wifi, cable, vpn, signin, limited, offline.
fn use_net(fake: &zbus::blocking::Connection, world: &Shared, net: &str) {
    match net {
        "wifi" => use_connection(fake, world, 4, "802-11-wireless", false, DEV),
        "cable" => use_connection(fake, world, 4, "802-3-ethernet", false, CABLE),
        "vpn" => use_connection(fake, world, 4, "vpn", true, CABLE),
        "signin" => use_connection(fake, world, 2, "802-11-wireless", false, DEV),
        "limited" => use_connection(fake, world, 3, "802-11-wireless", false, DEV),
        "offline" => {
            let mut w = world.lock().unwrap();
            (w.connectivity, w.primary) = (1, String::new());
        }
        _ => panic!("NIZHO_FAKE_NET: {net}"),
    }
}

fn words_of(bus: &PrivateBus) -> (InUse, String) {
    let now = Nm::on(&bus.address).in_use().unwrap();
    let words = status_words(&now);
    (now, words)
}

struct FakeIp;

#[zbus::interface(name = "org.freedesktop.NetworkManager.IP4Config")]
impl FakeIp {
    #[zbus(property)]
    fn address_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        vec![HashMap::from([("address".to_string(), Value::from("192.0.2.24").try_to_owned().unwrap()), ("prefix".to_string(), Value::from(24u32).try_to_owned().unwrap())])]
    }
    #[zbus(property)]
    fn gateway(&self) -> String { String::new() }
}

struct FakeWireless(i64);

#[zbus::interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl FakeWireless {
    #[zbus(property)]
    fn last_scan(&self) -> i64 { self.0 }
    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        // serve_fake offline: no access point is in use.
        if OFFLINE.load(std::sync::atomic::Ordering::Relaxed) { return ObjectPath::try_from("/").unwrap().into(); }
        ap_path(ON_AP.load(std::sync::atomic::Ordering::Relaxed))
    }
    #[zbus(property)]
    fn bitrate(&self) -> u32 { 433300 }
    #[zbus(property)]
    fn hw_address(&self) -> String { "02:00:00:00:00:01".into() }
    fn request_scan(&mut self, _options: HashMap<String, OwnedValue>) { self.0 += 1; }
    fn get_all_access_points(&self) -> Vec<OwnedObjectPath> {
        if NONE_IN_RANGE.load(std::sync::atomic::Ordering::Relaxed) { return Vec::new(); }
        (0..listed().map_or(APS.len(), |l| l.len())).map(ap_path).collect()
    }
}

struct FakeAp(usize);

/// NIZHO_FAKE_APS: the networks serve_fake lists instead of APS, as "name:psk|open|eap:strength,...".
fn listed() -> Option<Vec<(String, u32, u32, u8)>> {
    let names = std::env::var("NIZHO_FAKE_APS").ok()?;
    Some(names.split(',').filter(|one| !one.is_empty()).map(|one| {
        let mut part = one.rsplitn(3, ':');
        let (strength, kind, name) = (part.next().unwrap(), part.next().unwrap(), part.next().unwrap());
        let (flags, rsn) = match kind { "open" => (0, 0), "eap" => (1, 0x288), _ => (1, 0x188) };
        (name.to_string(), flags, rsn, strength.parse().unwrap())
    }).collect())
}

struct FakeListAp(String, u32, u32, u8);

#[zbus::interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl FakeListAp {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> { self.0.as_bytes().to_vec() }
    #[zbus(property)]
    fn flags(&self) -> u32 { self.1 }
    #[zbus(property)]
    fn wpa_flags(&self) -> u32 { 0 }
    #[zbus(property)]
    fn rsn_flags(&self) -> u32 { self.2 }
    #[zbus(property)]
    fn strength(&self) -> u8 { self.3 }
    #[zbus(property)]
    fn frequency(&self) -> u32 { 5220 }
}

#[zbus::interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl FakeAp {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> { APS[self.0].0.as_bytes().to_vec() }
    #[zbus(property)]
    fn flags(&self) -> u32 { APS[self.0].1 }
    #[zbus(property)]
    fn wpa_flags(&self) -> u32 { 0 }
    #[zbus(property)]
    fn rsn_flags(&self) -> u32 { APS[self.0].2 }
    #[zbus(property)]
    fn strength(&self) -> u8 { APS[self.0].3 }
    #[zbus(property)]
    fn frequency(&self) -> u32 { 5220 }
}

fn fake_nm(bus: &PrivateBus, world: &Shared) -> zbus::blocking::Connection {
    let mut b = Builder::address(bus.address.as_str()).unwrap()
        .serve_at(NM_PATH, FakeManager(world.clone())).unwrap()
        .serve_at(SETTINGS_PATH, FakeSettings(world.clone())).unwrap()
        .serve_at(DEV, FakeDevice(2, world.clone())).unwrap()
        .serve_at(CABLE, FakeDevice(1, world.clone())).unwrap()
        .serve_at(DEV, FakeWireless(1)).unwrap()
        .serve_at(format!("{NM_PATH}/IP4Config/1"), FakeIp).unwrap();
    for i in 0..APS.len() { b = b.serve_at(ap_path(i), FakeAp(i)).unwrap(); }
    b.name(NM).unwrap().build().unwrap()
}

#[test]
fn a_radio_that_is_off_is_not_an_empty_list() {
    let bus = PrivateBus::new("radio");
    let world: Shared = Default::default();
    let _fake = fake_nm(&bus, &world);
    let nm = Nm::on(&bus.address);
    let off = || nm.list().unwrap().map(|l| l.wifi_off);
    assert_eq!(off(), Some(false));
    world.lock().unwrap().radio_off = true;
    assert_eq!(off(), Some(true));
    nm.set_wireless(true).unwrap();
    assert_eq!((off(), world.lock().unwrap().log.clone()), (Some(false), vec!["radio true".to_string()]));
    // Held off by a key or a switch: the setting is on and the radio is not.
    world.lock().unwrap().switch_off = true;
    assert_eq!(off(), Some(true));
    // Turning on is accepted all the same, and changes nothing: the window then says it could not.
    nm.set_wireless(true).unwrap();
    assert_eq!(off(), Some(true));
    world.lock().unwrap().no_card = true;
    assert_eq!(off(), None);
}

#[test]
fn asking_for_a_new_check_reaches_networkmanager() {
    let bus = PrivateBus::new("check");
    let world: Shared = Default::default();
    let _fake = fake_nm(&bus, &world);
    let nm = Nm::on(&bus.address);
    assert_eq!(nm.check_connectivity(), Some(false));
    assert_eq!(world.lock().unwrap().checks, 1);
    // An error is no answer.
    world.lock().unwrap().check_fails = true;
    assert_eq!(nm.check_connectivity(), None);
    world.lock().unwrap().check_fails = false;
    // A web page that wants a sign-in is what it says yes to.
    for (is, wanted) in [(1, false), (2, true), (3, false), (4, false)] {
        world.lock().unwrap().connectivity = is;
        assert_eq!(nm.check_connectivity(), Some(wanted), "{is}");
    }
}

/// With a cable or a VPN as the way out the computer's answer is about that, not about the Wi-Fi
/// network under whose name it would be shown.
#[test]
fn a_sign_in_is_asked_of_the_wifi_card_and_not_of_the_whole_computer() {
    let bus = PrivateBus::new("card");
    let world: Shared = Default::default();
    let _fake = fake_nm(&bus, &world);
    let nm = Nm::on(&bus.address);
    // (the computer, the card by IPv4 and IPv6, whether this network wants a sign-in)
    for (all, card, wanted) in [(2, (4, 4), false), (4, (2, 1), true), (2, (2, 4), false), (4, (2, 3), true), (2, (0, 0), false)] {
        let mut w = world.lock().unwrap();
        (w.connectivity, w.card) = (all, Some(card));
        drop(w);
        assert_eq!(nm.check_connectivity(), Some(wanted), "{all} {card:?}");
        assert_eq!(nm.list_now().unwrap().unwrap().portal, wanted, "{all} {card:?}");
    }
    // Not connected any more: what was found before is not said.
    world.lock().unwrap().card = Some((2, 2));
    world.lock().unwrap().device = 30;
    assert!(!nm.list_now().unwrap().unwrap().portal);
}

#[test]
fn no_internet_is_said_only_after_a_check_that_found_none() {
    let bus = PrivateBus::new("dead");
    let world: Shared = Default::default();
    let _fake = fake_nm(&bus, &world);
    let nm = Nm::on(&bus.address);
    // The computer is online by a cable all the time.
    world.lock().unwrap().connectivity = 4;
    let said = |card, unchecked, device| {
        let mut w = world.lock().unwrap();
        (w.card, w.unchecked, w.device) = (Some(card), unchecked, device);
        drop(w);
        nm.list_now().unwrap().unwrap().no_internet
    };
    assert!(said((3, 1), false, 100) && said((1, 0), false, 100));
    // Online by one of the two, a sign-in, or not looked at yet.
    assert!(!said((3, 4), false, 100) && !said((2, 1), false, 100) && !said((0, 0), false, 100));
    // The check is switched off, or the network is not up.
    assert!(!said((3, 3), true, 100) && !said((3, 3), false, 70));
}

#[test]
fn a_frequency_becomes_its_band_and_channel() {
    assert_eq!([2412, 2437, 2484, 5180, 5220, 5745, 5955].map(channel), [
        Some(("2.4 GHz", 1)), Some(("2.4 GHz", 6)), Some(("2.4 GHz", 14)), Some(("5 GHz", 36)), Some(("5 GHz", 44)), Some(("5 GHz", 149)), Some(("6 GHz", 1)),
    ]);
    assert_eq!(channel(0), None);
}

#[test]
fn the_link_holds_what_is_reported_and_nothing_else() {
    let bus = PrivateBus::new("link");
    let _fake = fake_nm(&bus, &Default::default());
    let link = Nm::on(&bus.address).link().unwrap();
    assert_eq!((link.frequency, link.bitrate, link.ipv4.as_deref()), (Some(5220), Some(433300), Some("192.0.2.24")));
    assert_eq!(link.used_address.as_deref(), Some("02:00:00:00:00:01"));
    assert_eq!(link.interface.as_deref(), Some("wlan0"));
    // The fake reports no router and no built-in address.
    assert_eq!((link.router, link.card_address), (None, None));
}

#[test]
fn only_connections_set_to_no_are_allowed_to_skip_encryption() {
    let bus = PrivateBus::new("dns");
    let world: Shared = Default::default();
    let _fake = fake_nm(&bus, &world);
    let value = |v: Value| v.try_to_owned().unwrap();
    for (i, (name, tls)) in [("Default", None), ("Cafe", Some(0)), ("Strict", Some(2))].into_iter().enumerate() {
        let mut connection = HashMap::from([("id".to_string(), value(Value::from(name)))]);
        if let Some(tls) = tls { connection.insert("dns-over-tls".into(), value(Value::from(tls))); }
        let path = format!("{SETTINGS_PATH}/{i}");
        world.lock().unwrap().profiles.push((path.clone(), HashMap::from([("connection".to_string(), connection)])));
        _fake.object_server().at(path.as_str(), FakeProfile(world.clone(), path.clone())).unwrap();
    }
    assert_eq!(Nm::on(&bus.address).unencrypted_dns(), Some(vec!["Cafe".to_string()]));
}

#[test]
fn listing_joining_saving_and_forgetting_against_a_fake() {
    let bus = PrivateBus::new("nm");
    let world: Shared = Default::default();
    let _fake = fake_nm(&bus, &world);
    let nm = Nm::on(&bus.address);
    let log = || std::mem::take(&mut world.lock().unwrap().log);
    let pw = |p: &str| Secret::Password(p.into());

    let found = nm.list().unwrap().unwrap();
    assert_eq!(found.networks.len(), 6);
    let by = |name: &str| found.networks.iter().find(|n| n.name == name).unwrap();
    assert!(by("Test Cafe").in_use && by("Test Cafe").security == Security::Open);
    assert_eq!(by("Test College").security, Security::Enterprise);
    assert!(by("Test Home").saved.is_none());

    // A wrong password leaves nothing saved behind.
    assert_eq!(nm.join(b"Test Home", Security::Psk, &pw("wrong-pass"), false, None), Outcome::NotAccepted);
    assert_eq!(log(), ["add Test Home memory".to_string(), format!("delete {SETTINGS_PATH}/new1")]);
    // The right one is written to disk only after it has connected.
    assert_eq!(nm.join(b"Test Home", Security::Psk, &pw("right-pass"), false, None), Outcome::Connected);
    nm.settled();
    assert_eq!(log(), ["add Test Home memory".to_string(), format!("save {SETTINGS_PATH}/new2")]);

    let found = nm.list().unwrap().unwrap();
    let saved = found.networks.iter().find(|n| n.name == "Test Home").unwrap().saved.clone().unwrap();

    // Replacing a password removes the old profile only once the new one works.
    assert_eq!(nm.join(b"Test Home", Security::Psk, &pw("wrong-pass"), false, Some(&saved)), Outcome::NotAccepted);
    assert!(!log().contains(&format!("delete {saved}")));
    assert_eq!(nm.join(b"Test Home", Security::Psk, &pw("right-pass"), false, Some(&saved)), Outcome::Connected);
    nm.settled();
    assert!(log().contains(&format!("delete {saved}")));

    assert_eq!(nm.join(b"Test NoAddress", Security::Psk, &pw("right-pass"), false, None), Outcome::NoAddress);
    assert_eq!(nm.join(b"Test Silent", Security::Psk, &pw("right-pass"), false, None), Outcome::Failed);
    assert_eq!(nm.join(b"Test Silent", Security::Open, &Secret::None, false, None), Outcome::NoAnswer);
    assert_eq!(nm.join(b"Test Portal", Security::Open, &Secret::None, false, None), Outcome::Connected);
    assert_eq!(nm.check_connectivity(), Some(true));
    assert!(nm.list().unwrap().unwrap().portal);
    assert_eq!(nm.sign_in_page().as_deref(), Some("http://check.example/hotspot.txt"));
    assert_eq!(nm.join(b"Test Weak", Security::Psk, &pw("right-pass"), false, None), Outcome::Failed);
    let mut college = peap("example.edu", None);
    assert_eq!(nm.join(b"Test College", Security::Enterprise, &Secret::Enterprise(college.clone()), false, None), Outcome::Failed);
    college.password = "right-pass".into();
    assert_eq!(nm.join(b"Test College", Security::Enterprise, &Secret::Enterprise(college), false, None), Outcome::Connected);

    let saved = nm.list().unwrap().unwrap().networks.into_iter().find(|n| n.name == "Test Portal").unwrap().saved.unwrap();
    log();
    // The fake forgets secrets the way NetworkManager does; an open network needs none.
    assert_eq!(nm.connect_saved(&saved), Outcome::Connected);
    nm.disconnect().unwrap();
    nm.forget(&saved).unwrap();
    assert_eq!(log(), ["activate".to_string(), "deactivate".into(), format!("delete {saved}")]);
}

/// The answer comes when the network is up, whatever NetworkManager still has to say.
fn said_at_once(tag: &str, slow: impl FnOnce(&mut World)) -> (PrivateBus, Shared, zbus::blocking::Connection) {
    let bus = PrivateBus::new(tag);
    let world: Shared = Default::default();
    let fake = fake_nm(&bus, &world);
    slow(&mut world.lock().unwrap());
    let outcome = Nm::on(&bus.address).join(b"Test Home", Security::Psk, &Secret::Password("right-pass".into()), false, None);
    let late = world.lock().unwrap().up.expect("up").elapsed();
    assert_eq!(outcome, Outcome::Connected);
    assert!(late < Duration::from_secs(1), "said {late:?} after the network was up");
    (bus, world, fake)
}

#[test]
fn a_slow_look_at_the_internet_does_not_hold_up_connected() {
    let (bus, _world, _fake) = said_at_once("slowcheck", |w| w.check_takes = Duration::from_secs(60));
    // Nor the list, which says so too.
    let from = Instant::now();
    assert!(Nm::on(&bus.address).list().unwrap().is_some());
    assert!(from.elapsed() < Duration::from_secs(1));
}

#[test]
fn storing_a_profile_does_not_hold_up_connected_and_can_be_waited_for() {
    let (bus, world, _fake) = said_at_once("slowsave", |w| w.save_takes = Duration::from_secs(3));
    let log = || std::mem::take(&mut world.lock().unwrap().log);
    assert_eq!(log(), ["add Test Home memory"]);
    let nm = Nm::on(&bus.address);
    nm.settled();
    assert_eq!(log(), [format!("save {SETTINGS_PATH}/new1")]);
    // The profile it replaces goes only after the new one is stored.
    let old = format!("{SETTINGS_PATH}/new1");
    assert_eq!(nm.join(b"Test Home", Security::Psk, &Secret::Password("right-pass".into()), false, Some(&old)), Outcome::Connected);
    nm.settled();
    assert_eq!(log(), ["add Test Home memory".to_string(), format!("save {SETTINGS_PATH}/new2"), format!("delete {old}")]);
}

#[test]
fn a_network_that_is_up_before_the_answer_is_connected_and_stored_when_it_comes() {
    let (bus, world, _fake) = said_at_once("lateanswer", |w| w.answer_takes = Duration::from_secs(3));
    let nm = Nm::on(&bus.address);
    nm.settled();
    assert_eq!(world.lock().unwrap().log, ["add Test Home memory".to_string(), format!("save {SETTINGS_PATH}/new1")]);
    // A refusal before the answer is still tidied up before it is said.
    assert_eq!(nm.join(b"Test Home", Security::Psk, &Secret::Password("wrong-pass".into()), false, None), Outcome::NotAccepted);
    assert_eq!(world.lock().unwrap().log.last(), Some(&format!("delete {SETTINGS_PATH}/new2")));
}

#[test]
fn a_change_made_elsewhere_is_told_until_nobody_listens() {
    let bus = PrivateBus::new("listen");
    let world: Shared = Default::default();
    let fake = fake_nm(&bus, &world);
    let (tell, heard) = mpsc::channel();
    let listening = Nm::on(&bus.address).listen(tell).unwrap();
    let state = |new: u32, old: u32| fake.emit_signal(None::<&str>, DEV, DEVICE, "StateChanged", &(new, old, 0u32)).unwrap();
    let property = |name: &str| {
        let changed: (HashMap<&str, Value>, Vec<&str>) = (HashMap::from([(name, Value::from(4u32))]), Vec::new());
        fake.emit_signal(None::<&str>, DEV, "org.freedesktop.DBus.Properties", "PropertiesChanged", &(DEVICE, changed.0, changed.1)).unwrap();
    };
    let wait = Duration::from_millis(500);
    // Left, gone, up, and something new about the internet; not the steps in between.
    for (new, old) in [(110, 100), (30, 110), (100, 90)] {
        state(new, old);
        assert!(heard.recv_timeout(wait).is_ok(), "{new}");
    }
    for name in ["Ip4Connectivity", "Ip6Connectivity"] {
        property(name);
        assert!(heard.recv_timeout(wait).is_ok(), "{name}");
    }
    for (new, old) in [(40, 30), (50, 40), (60, 50), (70, 50), (90, 80)] { state(new, old); }
    property("Interface");
    assert_eq!(heard.recv_timeout(wait), Err(mpsc::RecvTimeoutError::Timeout));
    // Both threads end with it.
    drop(listening);
    assert_eq!(heard.recv_timeout(wait), Err(mpsc::RecvTimeoutError::Disconnected));
}

#[test]
fn a_network_is_in_use_only_once_it_is_up_and_looking_starts_no_scan() {
    let bus = PrivateBus::new("notyet");
    let world: Shared = Default::default();
    let _fake = fake_nm(&bus, &world);
    let nm = Nm::on(&bus.address);
    let conn = nm.connection().unwrap();
    let wireless = Nm::proxy(&conn, DEV, WIRELESS).unwrap();
    let before: i64 = wireless.get_property("LastScan").unwrap();
    for (state, up) in [(50, false), (90, false), (100, true), (110, false)] {
        world.lock().unwrap().device = state;
        assert_eq!(nm.list_now().unwrap().unwrap().networks.iter().any(|n| n.in_use), up, "state {state}");
    }
    assert_eq!(wireless.get_property::<i64>("LastScan").unwrap(), before);
}

#[test]
fn no_network_service_is_an_error_not_a_crash() {
    let bus = PrivateBus::new("empty");
    let nm = Nm::on(&bus.address);
    assert!(nm.list().is_err());
    assert_eq!(nm.join(b"x", Security::Open, &Secret::None, false, None), Outcome::Failed);
    assert!(nm.forget("/org/x").is_err());
}

#[test]
fn the_connection_in_use_and_whether_it_reaches_the_internet() {
    let bus = PrivateBus::new("inuse");
    let world: Shared = Default::default();
    let fake = fake_nm(&bus, &world);
    let is = |online, via, words: &str| (InUse { online, via }, words.to_string());
    let cafe = || Some(Via::Wifi("Test Cafe".into()));

    use_net(&fake, &world, "wifi");
    assert_eq!(words_of(&bus), is(Online::Full, cafe(), "Connected to Test Cafe"));
    use_net(&fake, &world, "signin");
    assert_eq!(words_of(&bus), is(Online::SignIn, cafe(), "Sign-in needed"));
    use_net(&fake, &world, "limited");
    assert_eq!(words_of(&bus), is(Online::Limited, cafe(), "No internet found"));
    use_net(&fake, &world, "cable");
    assert_eq!(words_of(&bus), is(Online::Full, Some(Via::Cable), "Connected by cable"));
    // A VPN that lists the cable's device as its own is not a cable.
    use_net(&fake, &world, "vpn");
    assert_eq!(words_of(&bus), is(Online::Full, Some(Via::Other), "Connected"));
    use_connection(&fake, &world, 4, "wireguard", false, CABLE);
    assert_eq!(words_of(&bus), is(Online::Full, Some(Via::Other), "Connected"));
    // Called ethernet, on a device that is not one.
    use_connection(&fake, &world, 4, "802-3-ethernet", false, DEV);
    assert_eq!(words_of(&bus), is(Online::Full, Some(Via::Other), "Connected"));
    use_net(&fake, &world, "offline");
    assert_eq!(words_of(&bus), is(Online::Offline, None, "Not connected"));

    // Connectivity not known: the state decides.
    use_net(&fake, &world, "cable");
    for (state, online) in [(70, Online::Full), (60, Online::Limited), (50, Online::Limited), (20, Online::Offline)] {
        let mut w = world.lock().unwrap();
        (w.connectivity, w.state) = (0, state);
        drop(w);
        assert_eq!(words_of(&bus).0.online, online, "state {state}");
    }

    // With NetworkManager's own check off, its "full" is not passed on. What it did see still is.
    world.lock().unwrap().unchecked = true;
    use_net(&fake, &world, "wifi");
    assert_eq!(words_of(&bus), is(Online::Unchecked, cafe(), ""));
    use_net(&fake, &world, "signin");
    assert_eq!(words_of(&bus), is(Online::SignIn, cafe(), "Sign-in needed"));
    use_net(&fake, &world, "offline");
    assert_eq!(words_of(&bus), is(Online::Offline, None, "Not connected"));
    use_net(&fake, &world, "cable");
    (world.lock().unwrap().connectivity, world.lock().unwrap().state) = (0, 70);
    assert_eq!(words_of(&bus).0.online, Online::Unchecked);
    world.lock().unwrap().unchecked = false;

    // The primary connection went away before it could be read.
    use_net(&fake, &world, "wifi");
    world.lock().unwrap().primary = format!("{NM_PATH}/ActiveConnection/9");
    assert_eq!(words_of(&bus), is(Online::Full, Some(Via::Other), "Connected"));
}

struct FakeNamedAp(Vec<u8>);

#[zbus::interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl FakeNamedAp {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> { self.0.clone() }
}

#[test]
fn a_secret_cannot_be_printed() {
    let mut e = peap("example.edu", None);
    (e.identity, e.password, e.key_password) = ("someone".into(), "word-one".into(), "word-two".into());
    for secret in [Secret::Password("word-one".into()), Secret::Enterprise(e.clone())] {
        let said = format!("{secret:?} {e:?}");
        assert!(!said.contains("word-") && !said.contains("someone"), "{said}");
    }
}

#[test]
fn a_network_name_is_plain_text_on_one_line() {
    let bus = PrivateBus::new("name");
    let world: Shared = Default::default();
    let fake = fake_nm(&bus, &world);
    use_net(&fake, &world, "wifi");
    let said = |name: &str| {
        fake.object_server().remove::<FakeAp, _>(ap_path(2)).ok();
        fake.object_server().remove::<FakeNamedAp, _>(ap_path(2)).ok();
        fake.object_server().at(ap_path(2), FakeNamedAp(name.as_bytes().to_vec())).unwrap();
        words_of(&bus).1
    };
    assert_eq!(said("Free\nWi-Fi\t!"), "Connected to FreeWi-Fi!");
    // Characters that are not seen, or that turn the line around.
    let hidden = "\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069}\u{200e}\u{200f}\u{2060}\u{ad}";
    assert_eq!(said(&format!("Ca{hidden}fe")), "Connected to Cafe");
    assert_eq!(said(hidden), "Connected");
    assert_eq!(said(" \n "), "Connected");
    assert_eq!(said("\u{200d}\u{3164}"), "Connected");
    // The joiner a Tamil name needs stays.
    assert_eq!(said("மலர் இல்லம்\u{200d}"), "Connected to மலர் இல்லம்\u{200d}");
}

#[test]
fn asking_what_is_in_use_starts_no_scan() {
    let bus = PrivateBus::new("noscan");
    let world: Shared = Default::default();
    let fake = fake_nm(&bus, &world);
    use_net(&fake, &world, "wifi");
    let conn = Nm::on(&bus.address).connection().unwrap();
    let wireless = Nm::proxy(&conn, DEV, WIRELESS).unwrap();
    let before: i64 = wireless.get_property("LastScan").unwrap();
    Nm::on(&bus.address).in_use().unwrap();
    assert_eq!(wireless.get_property::<i64>("LastScan").unwrap(), before);
}

#[test]
fn an_unknown_connection_is_an_error_and_comes_in_time() {
    // No NetworkManager at all.
    let bus = PrivateBus::new("absent");
    assert!(Nm::on(&bus.address).in_use().is_err());

    let limit = Duration::from_millis(500);
    let asked = |bus: &PrivateBus| {
        let from = Instant::now();
        let answer = Nm::on(&bus.address).in_use_within(limit);
        (answer, from.elapsed())
    };
    // One that owns the name and never answers.
    let bus = PrivateBus::new("silent");
    let _silent = Builder::address(bus.address.as_str()).unwrap().name(NM).unwrap().build().unwrap();
    let (answer, took) = asked(&bus);
    assert!(answer.is_err() && took >= limit && took < limit * 3, "{answer:?} after {took:?}");

    // Each answer is inside the limit, the two together are not.
    let bus = PrivateBus::new("slow");
    let world: Shared = Default::default();
    let fake = fake_nm(&bus, &world);
    use_net(&fake, &world, "cable");
    world.lock().unwrap().slow = Duration::from_millis(900);
    let from = Instant::now();
    let answer = Nm::on(&bus.address).in_use_within(Duration::from_secs(1));
    let took = from.elapsed();
    assert!(answer.is_err() && took < Duration::from_millis(1700), "{answer:?} after {took:?}");
}

/// "none" on a network that is joined is not "not connected".
#[test]
fn a_joined_network_that_leads_nowhere_is_not_called_not_connected() {
    let bus = PrivateBus::new("nowhere");
    let world: Shared = Default::default();
    let fake = fake_nm(&bus, &world);
    use_net(&fake, &world, "wifi");
    // NetworkManager: connectivity "none", and no primary connection.
    use_net(&fake, &world, "offline");
    let now = |joined: u32| {
        world.lock().unwrap().joined = joined;
        words_of(&bus)
    };
    let (there, words) = now(2);
    assert!(matches!(there.via, Some(Via::Wifi(_))), "{there:?}");
    assert_eq!((there.online, words.as_str()), (Online::Offline, "No internet found"));
    // "limited" without a default route is the same: joined, and named.
    use_net(&fake, &world, "limited");
    world.lock().unwrap().primary.clear();
    let (there, words) = now(2);
    assert_eq!((there.online, words.as_str()), (Online::Limited, "No internet found"));
    assert!(matches!(there.via, Some(Via::Wifi(_))));
    use_net(&fake, &world, "offline");
    // Still being joined, or nothing joined at all.
    for joined in [1, 0] {
        assert_eq!(now(joined).1, "Not connected");
    }
}

struct FakeNizhod(String);

#[zbus::interface(name = "org.nizho.nizhod")]
impl FakeNizhod {
    #[zbus(property)]
    fn dns_status(&self) -> String { self.0.clone() }
}

/// Not a test: a fake NetworkManager for looking at the window. Prints the bus address and waits.
#[test]
#[ignore]
fn serve_fake() {
    let bus = PrivateBus::new("serve");
    let world: Shared = Default::default();
    // One saved network, so Forget and the saved label show.
    let home = settings(b"Test Home", Security::Psk, &Secret::Password("right-pass".into()), false);
    let saved: Saved = home.into_iter().map(|(g, m)| (g.to_string(),
        m.into_iter().map(|(k, v)| (k.to_string(), OwnedValue::try_from(v).unwrap())).collect())).collect();
    let path = format!("{SETTINGS_PATH}/home");
    world.lock().unwrap().profiles.push((path.clone(), saved));
    let fake = fake_nm(&bus, &world);
    fake.object_server().at(path.as_str(), FakeProfile(world.clone(), path.clone())).unwrap();
    // wifi, cable, vpn, signin, limited or offline: what the window is told is in use.
    use_net(&fake, &world, &std::env::var("NIZHO_FAKE_NET").unwrap_or_else(|_| "wifi".into()));
    // Another name for the Wi-Fi network in use.
    if let Ok(name) = std::env::var("NIZHO_FAKE_SSID") {
        fake.object_server().remove::<FakeAp, _>(ap_path(2)).unwrap();
        fake.object_server().at(ap_path(2), FakeNamedAp(name.into_bytes())).unwrap();
    }
    if let Some(aps) = listed() {
        for i in 0..APS.len() {
            fake.object_server().remove::<FakeAp, _>(ap_path(i)).ok();
            fake.object_server().remove::<FakeNamedAp, _>(ap_path(i)).ok();
        }
        for (i, (name, flags, rsn, strength)) in aps.into_iter().enumerate() {
            fake.object_server().at(ap_path(i), FakeListAp(name, flags, rsn, strength)).unwrap();
        }
    }
    SERVING.store(true, std::sync::atomic::Ordering::Relaxed);
    // NIZHO_FAKE_UNCHECKED: NetworkManager's own connectivity check is off.
    world.lock().unwrap().unchecked = std::env::var_os("NIZHO_FAKE_UNCHECKED").is_some();
    // NIZHO_FAKE_SLOW_MS: how long it takes to say what the connection is.
    if let Some(ms) = std::env::var("NIZHO_FAKE_SLOW_MS").ok().and_then(|v| v.parse().ok()) {
        world.lock().unwrap().slow = Duration::from_millis(ms);
    }
    OFFLINE.store(std::env::var("NIZHO_FAKE_NET").is_ok_and(|net| net == "offline"), std::sync::atomic::Ordering::Relaxed);
    // NIZHO_FAKE_RADIO: off (the setting), switch (the computer's own switch), none (nothing in range), nocard.
    match std::env::var("NIZHO_FAKE_RADIO").as_deref() {
        Ok("off") => world.lock().unwrap().radio_off = true,
        Ok("switch") => world.lock().unwrap().switch_off = true,
        Ok("none") => NONE_IN_RANGE.store(true, std::sync::atomic::Ordering::Relaxed),
        Ok("nocard") => world.lock().unwrap().no_card = true,
        _ => {}
    }
    // NIZHO_FAKE_PORTAL_AT: the check at which a sign-in page shows.
    world.lock().unwrap().portal_at = std::env::var("NIZHO_FAKE_PORTAL_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    // NIZHO_FAKE_DNS: nizhod's DnsStatus beside the fake NetworkManager.
    let dns = std::env::var("NIZHO_FAKE_DNS").unwrap_or_else(|_| "Encrypted".into());
    fake.object_server().at("/org/nizho/nizhod", FakeNizhod(dns)).unwrap();
    fake.request_name("org.nizho.nizhod").unwrap();
    // NIZHO_FAKE_SIGNED_AT: the check at which a sign-in page counts as passed.
    world.lock().unwrap().signed_at = std::env::var("NIZHO_FAKE_SIGNED_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    println!("FAKE_BUS={}", bus.address);
    let mut secs: u64 = std::env::var("NIZHO_FAKE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    // NIZHO_FAKE_LATER="after:net": the connection changes, and NetworkManager says so.
    if let Ok(later) = std::env::var("NIZHO_FAKE_LATER") {
        let (after, net) = later.split_once(':').unwrap();
        let after: u64 = after.parse().unwrap();
        std::thread::sleep(Duration::from_secs(after));
        use_net(&fake, &world, net);
        let none: (HashMap<&str, Value>, Vec<&str>) = Default::default();
        fake.emit_signal(None::<&str>, NM_PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", &(NM, none.0, none.1)).unwrap();
        secs = secs.saturating_sub(after);
    }
    std::thread::sleep(Duration::from_secs(secs));
}
