//! NetworkManager over D-Bus: the networks in range, joining them, and the words for each outcome.
//! Nothing here touches the screen. Every call blocks, so the window runs them on a worker.
//!
//! Passwords travel only in D-Bus messages to NetworkManager, never on a command line (where any
//! program on the computer could read them with `ps`).
use std::collections::HashMap;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use zbus::blocking::{connection::Builder, proxy, Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const IP4: &str = "org.freedesktop.NetworkManager.IP4Config";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";

/// How long a new connection may take before we call it unanswered. NetworkManager itself stops
/// after 25 s without a link and 45 s without an address; ours must not run out before that.
const NEW_WAIT: Duration = Duration::from_secs(90);
/// A saved one may stop to ask for its password in the desktop's own box.
const SAVED_WAIT: Duration = Duration::from_secs(120);
/// All of `in_use` together may take this long: a window is waiting for it.
const IN_USE_WAIT: Duration = Duration::from_secs(5);

/// NMConnectivityState: a web page wants a sign-in.
const PORTAL: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Security {
    Open,
    /// Encrypted without a password (Enhanced Open).
    Owe,
    Wep,
    /// A shared password (WPA2, or WPA2 and WPA3).
    Psk,
    /// A shared password, WPA3 only.
    Sae,
    /// A user name of your own (802.1X).
    Enterprise,
}

/// NM80211ApFlags and NM80211ApSecurityFlags.
pub fn classify(flags: u32, wpa: u32, rsn: u32) -> Security {
    let all = wpa | rsn;
    if all & (0x200 | 0x2000) != 0 { Security::Enterprise }
    else if all & 0x100 != 0 { Security::Psk }
    else if all & 0x400 != 0 { Security::Sae }
    else if all & (0x800 | 0x1000) != 0 { Security::Owe }
    else if flags & 1 != 0 { Security::Wep }
    else { Security::Open }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Network {
    /// The name as bytes, which is what joining it needs.
    pub ssid: Vec<u8>,
    pub name: String,
    pub signal: u8,
    pub security: Security,
    pub in_use: bool,
    /// The saved profile for this name, if there is one.
    pub saved: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listing {
    pub networks: Vec<Network>,
    pub wifi_off: bool,
    /// The network in use wants a sign-in on a web page first. Asked of the Wi-Fi card itself: the
    /// computer as a whole can be online by a cable or a VPN, or that can be what wants a sign-in.
    pub portal: bool,
    /// NetworkManager checked through the Wi-Fi card and found no internet. It says so too for a
    /// moment before its first check of a new connection: ask `check_connectivity` first.
    pub no_internet: bool,
}

/// The connection in use, as NetworkManager and the card report it. What they do not
/// report is None.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Link {
    /// MHz.
    pub frequency: Option<u32>,
    /// kbit/s: the speed the card and the access point agreed on, not the internet's.
    pub bitrate: Option<u32>,
    /// The hardware address the network sees, and the one built into the card.
    pub used_address: Option<String>,
    pub card_address: Option<String>,
    /// The name programs use for the card: "wlan0".
    pub interface: Option<String>,
    pub ipv4: Option<String>,
    pub router: Option<String>,
}

/// What NetworkManager already knows about reaching the internet.
#[derive(Debug, Clone, PartialEq)]
pub enum Online {
    Full,
    SignIn,
    Limited,
    Offline,
    /// A connection is up, but NetworkManager's own check is off, so "full" would be a guess.
    Unchecked,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Via {
    /// The network's name.
    Wifi(String),
    Cable,
    /// A VPN, WireGuard, a bridge, a phone modem, or a connection that went away while being read.
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InUse {
    pub online: Online,
    /// What the primary connection goes through. None when there is no primary connection, unless
    /// a Wi-Fi network or a cable is joined that leads nowhere ("none").
    pub via: Option<Via>,
}

pub fn status_words(now: &InUse) -> String {
    match (&now.online, &now.via) {
        (Online::Full, Some(Via::Wifi(name))) => format!("Connected to {name}"),
        (Online::Full, Some(Via::Cable)) => "Connected by cable".into(),
        (Online::Full, _) => "Connected".into(),
        (Online::SignIn, _) => "Sign-in needed".into(),
        (Online::Limited, _) => "No internet found".into(),
        (Online::Offline, None) => "Not connected".into(),
        // Joined, and it leads nowhere.
        (Online::Offline, Some(_)) => "No internet found".into(),
        // Nothing was checked, so nothing is said.
        (Online::Unchecked, _) => String::new(),
    }
}

/// The band and the channel of a frequency in MHz (IEEE 802.11 channel numbers).
pub fn channel(mhz: u32) -> Option<(&'static str, u32)> {
    match mhz {
        2484 => Some(("2.4 GHz", 14)),
        2412..=2472 => Some(("2.4 GHz", (mhz - 2407) / 5)),
        5160..=5895 => Some(("5 GHz", (mhz - 5000) / 5)),
        5955..=7115 => Some(("6 GHz", (mhz - 5950) / 5)),
        _ => None,
    }
}

/// One row per name and kind of security: the access point in use, else the strongest. In use
/// first, then saved, then by signal.
pub fn arrange(mut seen: Vec<Network>) -> Vec<Network> {
    seen.retain(|n| !n.ssid.is_empty());
    seen.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.signal.cmp(&a.signal)));
    let mut have = std::collections::HashSet::new();
    seen.retain(|n| have.insert((n.ssid.clone(), n.security == Security::Enterprise, matches!(n.security, Security::Open | Security::Owe))));
    seen.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.saved.is_some().cmp(&a.saved.is_some())).then(b.signal.cmp(&a.signal)));
    seen
}

/// How a network's name is shown when nothing can be seen of it.
pub const UNNAMED: &str = "Unnamed network";

/// A name without what the eye does not see in it: joiners and variation signs, and which kind of
/// space, or how many. Letters of different alphabets that look the same stay different.
fn seen(name: &str) -> String {
    let bare: String = name.chars()
        .filter(|c| !matches!(c, '\u{034f}' | '\u{180b}'..='\u{180f}' | '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}'))
        .collect();
    bare.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The networks' names as they are shown, in the same order. Names that differ only by signs that
/// are not seen get a number; the one in use or saved keeps the plain name. Among strangers the
/// order of the real names decides, so that a changing signal does not swap two of them.
pub fn shown_names(networks: &[Network]) -> Vec<String> {
    let names: Vec<String> = networks.iter().map(|n| nizho_shell_common::plain_name(&n.name).unwrap_or_else(|| UNNAMED.into())).collect();
    let known = |ssid: &[u8]| networks.iter().any(|n| n.ssid == ssid && (n.in_use || n.saved.is_some()));
    networks.iter().zip(&names).map(|(network, name)| {
        let mut alike: Vec<&[u8]> = networks.iter().zip(&names).filter(|(_, other)| seen(other) == seen(name)).map(|(n, _)| n.ssid.as_slice()).collect();
        alike.sort_by_key(|ssid| (!known(ssid), *ssid));
        alike.dedup();
        match alike.iter().position(|ssid| *ssid == network.ssid.as_slice()) {
            None | Some(0) => name.clone(),
            Some(at) => format!("{name} ({})", at + 1),
        }
    }).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Method { Peap, Ttls, Tls }

#[derive(Clone, PartialEq)]
pub struct Enterprise {
    pub method: Method,
    pub identity: String,
    pub password: String,
    /// The sign-in server's name, or the end of it (NetworkManager's domain-suffix-match).
    pub domain: String,
    /// A certificate file from the network's owner. None means the public authorities this computer
    /// already has, which are only a check together with a server name.
    pub ca_file: Option<String>,
    pub client_cert: Option<String>,
    pub client_key: Option<String>,
    pub key_password: String,
}

impl Enterprise {
    /// Nothing tells this computer which sign-in server is the right one.
    pub fn unverified(&self) -> bool {
        self.domain.trim().is_empty() && self.ca_file.is_none()
    }
}

pub const WARN_PASSWORD: &str = "Without the server name or a certificate, a fake network with the same name could read your password.";
pub const WARN_CERTIFICATE: &str = "Without the server name or a certificate, this computer cannot tell a fake network with the same name from the real one.";

#[derive(Clone, PartialEq)]
pub enum Secret {
    None,
    Password(String),
    Enterprise(Enterprise),
}

// Written by hand: a password or a user name must not reach a log through `{:?}`.
impl std::fmt::Debug for Enterprise {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Enterprise").field("method", &self.method).finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Secret::None => f.write_str("None"),
            Secret::Password(_) => f.write_str("Password(..)"),
            Secret::Enterprise(e) => e.fmt(f),
        }
    }
}

/// Why the Connect button is not ready, or None when it is.
pub fn missing(name: &[u8], security: Security, secret: &Secret) -> Option<&'static str> {
    if name.is_empty() || name.len() > 32 { return Some("Type the network name (32 characters at most)."); }
    match (security, secret) {
        (Security::Open | Security::Owe, _) => None,
        (Security::Psk, Secret::Password(p)) => {
            let ok = (8..=63).contains(&p.len()) || (p.len() == 64 && p.bytes().all(|b| b.is_ascii_hexdigit()));
            (!ok).then_some("The password has 8 to 63 characters.")
        }
        (Security::Sae | Security::Wep, Secret::Password(p)) => p.is_empty().then_some("Type the password."),
        (Security::Enterprise, Secret::Enterprise(e)) => {
            if e.identity.is_empty() { return Some("Type your user name."); }
            match e.method {
                Method::Peap | Method::Ttls => e.password.is_empty().then_some("Type your password."),
                Method::Tls => (e.client_cert.is_none() || e.client_key.is_none())
                    .then_some("Choose your certificate and its private key."),
            }
        }
        _ => Some("Type the password."),
    }
}

pub type Settings = HashMap<&'static str, HashMap<&'static str, Value<'static>>>;

/// NetworkManager's way of naming a file: a byte string "file://…" ending in a zero byte.
fn file_value(path: &str) -> Value<'static> {
    let mut bytes = format!("file://{path}").into_bytes();
    bytes.push(0);
    Value::from(bytes)
}

/// The profile NetworkManager is asked to create. It fills in everything left out here, including
/// the made-up hardware address Nizho sets as the default.
pub fn settings(ssid: &[u8], security: Security, secret: &Secret, hidden: bool) -> Settings {
    let mut all = Settings::new();
    all.insert("connection", HashMap::from([
        ("id", Value::from(String::from_utf8_lossy(ssid).into_owned())),
        ("type", Value::from("802-11-wireless")),
    ]));
    let mut wifi = HashMap::from([("ssid", Value::from(ssid.to_vec()))]);
    if hidden { wifi.insert("hidden", Value::from(true)); }
    all.insert("802-11-wireless", wifi);

    let key_mgmt = match security {
        Security::Open => return all,
        Security::Owe => "owe",
        Security::Wep => "none",
        Security::Psk => "wpa-psk",
        Security::Sae => "sae",
        Security::Enterprise => "wpa-eap",
    };
    let mut lock = HashMap::from([("key-mgmt", Value::from(key_mgmt))]);
    match secret {
        Secret::Password(p) if security == Security::Wep => { lock.insert("wep-key0", Value::from(p.clone())); }
        Secret::Password(p) => { lock.insert("psk", Value::from(p.clone())); }
        _ => {}
    }
    all.insert("802-11-wireless-security", lock);

    if let Secret::Enterprise(e) = secret {
        let eap = match e.method { Method::Peap => "peap", Method::Ttls => "ttls", Method::Tls => "tls" };
        let mut x = HashMap::from([
            ("eap", Value::from(vec![eap.to_string()])),
            ("identity", Value::from(e.identity.clone())),
        ]);
        match e.method {
            Method::Peap => { x.insert("phase2-auth", Value::from("mschapv2")); }
            Method::Ttls => { x.insert("phase2-auth", Value::from("pap")); }
            Method::Tls => {
                if let Some(f) = &e.client_cert { x.insert("client-cert", file_value(f)); }
                if let Some(f) = &e.client_key { x.insert("private-key", file_value(f)); }
                if e.key_password.is_empty() {
                    x.insert("private-key-password-flags", Value::from(4u32)); // none needed
                } else {
                    x.insert("private-key-password", Value::from(e.key_password.clone()));
                }
            }
        }
        if e.method != Method::Tls { x.insert("password", Value::from(e.password.clone())); }
        let domain = e.domain.trim();
        if !domain.is_empty() { x.insert("domain-suffix-match", Value::from(domain.to_string())); }
        match &e.ca_file {
            Some(f) => { x.insert("ca-cert", file_value(f)); }
            // A server name means nothing unless the certificate carrying it is checked too.
            None if !domain.is_empty() => { x.insert("system-ca-certs", Value::from(true)); }
            None => {}
        }
        all.insert("802-1x", x);
    }
    all
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    Connected,
    /// Connected, but a web page wants a sign-in first.
    SignIn,
    NotAccepted,
    NoAnswer,
    NoAddress,
    NotAllowed,
    Failed,
}

pub fn explain(outcome: Outcome, security: Security) -> &'static str {
    match outcome {
        Outcome::Connected => "Connected.",
        Outcome::SignIn => "Connected, but this network needs you to sign in on a web page.",
        Outcome::NotAccepted if security == Security::Enterprise =>
            "The network did not accept the sign-in. Check the user name, password, server name and certificate.",
        Outcome::NotAccepted => "The password was not accepted.",
        Outcome::NoAnswer => "The network did not answer. Move closer and try again.",
        Outcome::NoAddress => "The network gave this computer no address, so it cannot be used. Try again, or restart the router.",
        Outcome::NotAllowed => "This account is not allowed to change network settings.",
        Outcome::Failed => "Could not connect to this network.",
    }
}

/// What an attempt waits for.
enum Heard {
    /// The device's StateChanged: NMDeviceState, the one before it, NMDeviceStateReason.
    State(u32, u32, u32),
    /// NetworkManager's answer to being asked for the connection.
    Asked(zbus::Result<String>),
}

/// What joins have left to do after they said "connected", with the bus each one is on.
static TIDYING: Mutex<Vec<(Option<String>, std::thread::JoinHandle<()>)>> = Mutex::new(Vec::new());

/// Said of a network that is up and leads nowhere.
pub const NO_INTERNET: &str = "Connected, but no internet was found.";

/// Follows the device's state changes for one attempt.
pub struct Watch {
    /// We sent the secrets ourselves, so there is nobody else to wait for once an attempt with
    /// them has ended. A saved profile may keep its password with the desktop, which may ask.
    secrets_sent: bool,
    started: bool,
    /// How often NetworkManager has asked for the secrets without a refusal.
    asked: u32,
    /// The network turned the password down and NetworkManager has not tried again since.
    refused: bool,
}

impl Watch {
    pub fn new(secrets_sent: bool) -> Self {
        Watch { secrets_sent, started: false, asked: 0, refused: false }
    }

    /// `state` and `old` are NMDeviceState, `reason` is NMDeviceStateReason.
    pub fn feed(&mut self, state: u32, old: u32, reason: u32) -> Option<Outcome> {
        // Changes before "prepare" belong to the connection being left, which may be our own last
        // attempt. So does a "prepare" that only goes on after a question.
        if state == 40 {
            self.started |= old != 60;
            self.refused = false;
        }
        match state {
            _ if !self.started && (state != 120 || old >= 40) => None,
            100 => Some(Outcome::Connected),
            // Reason 8: the network broke off while the password was checked.
            60 if reason == 8 => {
                self.refused = true;
                self.secrets_sent.then_some(Outcome::NotAccepted)
            }
            // Being asked is no refusal by itself: NetworkManager asks once on every join with a
            // password, reads the one it was given back from the profile and goes on. Asked again
            // means 25 s without a link, from a weak signal as well as from a wrong password.
            // (nm-device-wifi.c 1.56.1: act_stage2_config, supplicant_connection_timeout_cb.)
            60 => {
                self.asked += 1;
                (self.secrets_sent && self.asked > 1).then_some(Outcome::Failed)
            }
            20 | 30 | 120 => Some(match reason {
                // No secrets. Without a refusal before it, the tries ran out of time or the desktop's
                // box was closed.
                7 if self.refused => Outcome::NotAccepted,
                // "Not found" is also what a wrong WPA3 password ends in, so with one just typed it
                // cannot be said that nobody answered.
                53 if self.secrets_sent && self.asked > 0 => Outcome::Failed,
                8 | 10 | 11 | 53 => Outcome::NoAnswer,
                5 | 6 | 15 | 16 | 17 => Outcome::NoAddress,
                _ => Outcome::Failed,
            }),
            _ => None,
        }
    }
}

/// Only a web address is ever handed to the browser.
pub fn sign_in_uri(uri: &str) -> Option<String> {
    let ok = (uri.starts_with("http://") || uri.starts_with("https://")) && !uri.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then(|| uri.to_string())
}

fn words(e: &zbus::Error) -> Outcome {
    match e {
        zbus::Error::MethodError(name, _, _) if name.as_str().ends_with("PermissionDenied") || name.as_str().ends_with("AccessDenied") => Outcome::NotAllowed,
        _ => Outcome::Failed,
    }
}

/// Changes are told for as long as this is kept.
pub struct Listening(Option<Connection>);

impl Drop for Listening {
    fn drop(&mut self) {
        // Beside the window's thread: closing waits for the bus.
        let conn = self.0.take();
        std::thread::spawn(move || conn.map(Connection::close));
    }
}

#[derive(Clone)]
pub struct Nm {
    /// None means the system bus.
    bus: Option<String>,
}

impl Nm {
    pub fn system() -> Self {
        Nm { bus: None }
    }

    /// A bus other than the system's, for tests.
    #[doc(hidden)]
    pub fn on(address: &str) -> Self {
        Nm { bus: Some(address.into()) }
    }

    fn connection(&self) -> zbus::Result<Connection> {
        self.connection_within(Duration::from_secs(90))
    }

    /// `limit` is how long each call may take.
    fn connection_within(&self, limit: Duration) -> zbus::Result<Connection> {
        let builder = match &self.bus {
            Some(a) => Builder::address(a.as_str())?,
            None => Builder::system()?,
        };
        builder.method_timeout(limit).build()
    }

    fn proxy<'a>(conn: &Connection, path: &str, iface: &'static str) -> zbus::Result<Proxy<'a>> {
        proxy::Builder::new(conn)
            .destination(NM)?
            .path(path.to_owned())?
            .interface(iface)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
    }

    fn wifi_device(conn: &Connection) -> zbus::Result<Option<String>> {
        let manager = Self::proxy(conn, NM_PATH, NM)?;
        let devices: Vec<OwnedObjectPath> = manager.call("GetDevices", &())?;
        for path in devices {
            let kind: u32 = Self::proxy(conn, path.as_str(), DEVICE)?.get_property("DeviceType")?;
            if kind == 2 { return Ok(Some(path.as_str().into())); }
        }
        Ok(None)
    }

    /// Details of the Wi-Fi connection in use. None when there is none.
    pub fn link(&self) -> Option<Link> {
        let conn = self.connection().ok()?;
        let path = Self::wifi_device(&conn).ok()??;
        let wireless = Self::proxy(&conn, &path, WIRELESS).ok()?;
        let point: OwnedObjectPath = wireless.get_property("ActiveAccessPoint").ok()?;
        if point.as_str() == "/" { return None; }
        let text = |s: String| (!s.is_empty()).then_some(s);
        let number = |n: u32| (n > 0).then_some(n);
        let mut link = Link {
            frequency: Self::proxy(&conn, point.as_str(), AP).ok()?.get_property("Frequency").ok().and_then(number),
            bitrate: wireless.get_property("Bitrate").ok().and_then(number),
            used_address: wireless.get_property("HwAddress").ok().and_then(text),
            card_address: wireless.get_property("PermHwAddress").ok().and_then(text),
            ..Link::default()
        };
        let device = Self::proxy(&conn, &path, DEVICE).ok()?;
        link.interface = device.get_property("Interface").ok().and_then(text);
        let config = device.get_property::<OwnedObjectPath>("Ip4Config").ok().filter(|p| p.as_str() != "/");
        if let Some(ip) = config.and_then(|p| Self::proxy(&conn, p.as_str(), IP4).ok()) {
            let all: Vec<HashMap<String, OwnedValue>> = ip.get_property("AddressData").unwrap_or_default();
            link.ipv4 = all.first().and_then(|a| <&str>::try_from(a.get("address")?).ok().map(str::to_owned));
            link.router = ip.get_property("Gateway").ok().and_then(text);
        }
        Some(link)
    }

    /// Which connection is in use and whether it reaches the internet. Only reads: no scan and no
    /// new check. An error means "not known", never "offline".
    pub fn in_use(&self) -> zbus::Result<InUse> {
        self.in_use_within(IN_USE_WAIT)
    }

    fn in_use_within(&self, limit: Duration) -> zbus::Result<InUse> {
        let (tx, rx) = mpsc::channel();
        let nm = self.clone();
        // On a thread of its own, so that the limit is for all the calls together.
        std::thread::spawn(move || { let _ = tx.send(nm.read_in_use(limit)); });
        rx.recv_timeout(limit).unwrap_or_else(|_| Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into()))
    }

    fn read_in_use(&self, limit: Duration) -> zbus::Result<InUse> {
        let conn = self.connection_within(limit)?;
        let manager = Self::proxy(&conn, NM_PATH, NM)?;
        let mut online = match manager.get_property::<u32>("Connectivity")? {
            4 => Online::Full,
            3 => Online::Limited,
            2 => Online::SignIn,
            1 => Online::Offline,
            // Not known: NetworkManager's own state says how far it got.
            _ => match manager.get_property::<u32>("State")? {
                70 => Online::Full,
                50 | 60 => Online::Limited,
                _ => Online::Offline,
            },
        };
        // nizhod's rule (dns.rs): without NetworkManager's own check its "full" says nothing about the
        // internet. A property that cannot be read counts as on.
        let on = |name| manager.get_property::<bool>(name).unwrap_or(true);
        if online == Online::Full && !(on("ConnectivityCheckAvailable") && on("ConnectivityCheckEnabled")) {
            online = Online::Unchecked;
        }
        let primary: OwnedObjectPath = manager.get_property("PrimaryConnection")?;
        let mut via = (primary.as_str() != "/").then(|| Self::via(&conn, primary.as_str()).unwrap_or(Via::Other));
        // A network with no way out is never the primary connection, and it is still joined.
        if via.is_none() && matches!(online, Online::Offline | Online::Limited) {
            let all: Vec<OwnedObjectPath> = manager.get_property("ActiveConnections").unwrap_or_default();
            via = all.iter().find_map(|path| {
                let state: u32 = Self::proxy(&conn, path.as_str(), ACTIVE).ok()?.get_property("State").ok()?;
                // 2: activated, so not one that is still being tried.
                (state == 2).then(|| Self::via(&conn, path.as_str())).flatten()
            });
        }
        Ok(InUse { online, via })
    }

    /// None for everything that is neither a cable nor a named Wi-Fi network.
    fn via(conn: &Connection, active: &str) -> Option<Via> {
        let active = Self::proxy(conn, active, ACTIVE).ok()?;
        // The type comes first: a VPN can list the cable's device as its own.
        if active.get_property::<bool>("Vpn").ok()? { return None; }
        let kind: String = active.get_property("Type").ok()?;
        let devices: Vec<OwnedObjectPath> = active.get_property("Devices").ok()?;
        let device = devices.first()?.as_str();
        match kind.as_str() {
            "802-3-ethernet" => {
                let of: u32 = Self::proxy(conn, device, DEVICE).ok()?.get_property("DeviceType").ok()?;
                (of == 1).then_some(Via::Cable)
            }
            "802-11-wireless" => {
                let point: OwnedObjectPath = Self::proxy(conn, device, WIRELESS).ok()?.get_property("ActiveAccessPoint").ok()?;
                let ssid: Vec<u8> = Self::proxy(conn, point.as_str(), AP).ok()?.get_property("Ssid").ok()?;
                // Network names come from strangers.
                nizho_shell_common::plain_name(&String::from_utf8_lossy(&ssid)).map(Via::Wifi)
            }
            _ => None,
        }
    }

    /// Saved Wi-Fi profiles (not hotspots): name bytes and object path.
    fn saved(conn: &Connection) -> zbus::Result<Vec<(Vec<u8>, String)>> {
        let list: Vec<OwnedObjectPath> = Self::proxy(conn, SETTINGS_PATH, SETTINGS)?.call("ListConnections", &())?;
        Ok(list.iter().filter_map(|path| {
            // One unreadable profile (another account's, say) must not hide the rest.
            let all: HashMap<String, HashMap<String, OwnedValue>> =
                Self::proxy(conn, path.as_str(), PROFILE).ok()?.call("GetSettings", &()).ok()?;
            let wifi = all.get("802-11-wireless")?;
            if wifi.get("mode").and_then(|v| <&str>::try_from(v).ok()) == Some("ap") { return None; }
            let ssid = Vec::<u8>::try_from(wifi.get("ssid")?.try_clone().ok()?).ok()?;
            Some((ssid, path.as_str().to_string()))
        }).collect())
    }

    /// The saved connections whose own setting allows unencrypted DNS (`connection.dns-over-tls`
    /// is "no", which is what the privacy service counts as an exception). None when unread.
    pub fn unencrypted_dns(&self) -> Option<Vec<String>> {
        let conn = self.connection().ok()?;
        let list: Vec<OwnedObjectPath> = Self::proxy(&conn, SETTINGS_PATH, SETTINGS).ok()?.call("ListConnections", &()).ok()?;
        let mut out = Vec::new();
        for path in list {
            let all: HashMap<String, HashMap<String, OwnedValue>> =
                Self::proxy(&conn, path.as_str(), PROFILE).ok()?.call("GetSettings", &()).ok()?;
            let Some(connection) = all.get("connection") else { continue };
            if connection.get("dns-over-tls").and_then(|v| i32::try_from(v).ok()) == Some(0) {
                out.extend(connection.get("id").and_then(|v| <&str>::try_from(v).ok()).map(str::to_owned));
            }
        }
        Some(out)
    }

    /// The networks in range after a new scan. None when this computer has no Wi-Fi adapter.
    pub fn list(&self) -> zbus::Result<Option<Listing>> {
        self.listing(true)
    }

    /// The networks NetworkManager knows of already: no scan, so no wait for one.
    pub fn list_now(&self) -> zbus::Result<Option<Listing>> {
        self.listing(false)
    }

    /// What NetworkManager's last check found through this card alone (NMConnectivityState): the
    /// better of IPv4 and IPv6. 0: not known.
    fn reach(card: &Proxy) -> u32 {
        let of = |name| card.get_property::<u32>(name).unwrap_or(0);
        let found = [of("Ip4Connectivity"), of("Ip6Connectivity")];
        [4, PORTAL, 3, 1].into_iter().find(|state| found.contains(state)).unwrap_or(0)
    }

    fn listing(&self, scan: bool) -> zbus::Result<Option<Listing>> {
        let conn = self.connection()?;
        let manager = Self::proxy(&conn, NM_PATH, NM)?;
        let Some(device) = Self::wifi_device(&conn)? else { return Ok(None) };
        // A key or a switch on the computer can hold the radio off while the setting says on.
        if !manager.get_property::<bool>("WirelessEnabled")? || !manager.get_property::<bool>("WirelessHardwareEnabled").unwrap_or(true) {
            return Ok(Some(Listing { wifi_off: true, ..Default::default() }));
        }
        let wireless = Self::proxy(&conn, &device, WIRELESS)?;
        let before: i64 = wireless.get_property("LastScan").unwrap_or(-1);
        // A refused scan (one just ran) leaves the list NetworkManager already has.
        if scan && wireless.call::<_, _, ()>("RequestScan", &(HashMap::<&str, Value>::new(),)).is_ok() {
            let until = Instant::now() + Duration::from_secs(8);
            while Instant::now() < until && wireless.get_property::<i64>("LastScan").unwrap_or(-1) == before {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        let saved = Self::saved(&conn)?;
        let active: OwnedObjectPath = wireless.get_property("ActiveAccessPoint")?;
        // The access point is named from the start of an attempt; 100: the connection is up.
        let card = Self::proxy(&conn, &device, DEVICE)?;
        let up = card.get_property::<u32>("State").map_or(true, |state| state == 100);
        let points: Vec<OwnedObjectPath> = wireless.call("GetAllAccessPoints", &())?;
        let seen = points.iter().filter_map(|path| {
            // An access point can go out of range between the list and the question.
            let ap = Self::proxy(&conn, path.as_str(), AP).ok()?;
            let ssid: Vec<u8> = ap.get_property("Ssid").ok()?;
            let security = classify(ap.get_property("Flags").ok()?, ap.get_property("WpaFlags").ok()?, ap.get_property("RsnFlags").ok()?);
            Some(Network {
                name: String::from_utf8_lossy(&ssid).into_owned(),
                signal: ap.get_property("Strength").ok()?,
                security,
                in_use: up && path == &active,
                saved: saved.iter().find(|(s, _)| *s == ssid).map(|(_, p)| p.clone()),
                ssid,
            })
        }).collect();
        let found = if up { Self::reach(&card) } else { 0 };
        // Without a check of its own NetworkManager's word says nothing about the internet.
        let checks = |name| manager.get_property::<bool>(name).unwrap_or(false);
        let no_internet = matches!(found, 1 | 3) && checks("ConnectivityCheckAvailable") && checks("ConnectivityCheckEnabled");
        Ok(Some(Listing { networks: arrange(seen), wifi_off: false, portal: found == PORTAL, no_internet }))
    }

    /// Says so when the Wi-Fi connection came up or went away, whoever changed it, and when
    /// NetworkManager found something new about the internet. None without a Wi-Fi adapter.
    pub fn listen(&self, to: mpsc::Sender<()>) -> Option<Listening> {
        let conn = self.connection().ok()?;
        let device = Self::wifi_device(&conn).ok()??;
        let states = Self::proxy(&conn, &device, DEVICE).ok()?.receive_signal("StateChanged").ok()?;
        let about = Self::proxy(&conn, &device, "org.freedesktop.DBus.Properties").ok()?
            .receive_signal_with_args("PropertiesChanged", &[(0, DEVICE)]).ok()?;
        let also = to.clone();
        std::thread::spawn(move || {
            for message in states {
                let Ok((state, old, _)) = message.body().deserialize::<(u32, u32, u32)>() else { continue };
                // Not the steps in between: nothing has changed for the person yet.
                if (old == 100 || matches!(state, 20 | 30 | 100 | 120)) && to.send(()).is_err() { break; }
            }
        });
        std::thread::spawn(move || {
            for message in about {
                let body = message.body();
                let Ok((_, changed, _)) = body.deserialize::<(String, HashMap<String, Value>, Vec<String>)>() else { continue };
                if ["Ip4Connectivity", "Ip6Connectivity"].iter().any(|k| changed.contains_key(*k)) && also.send(()).is_err() { break; }
            }
        });
        Some(Listening(Some(conn)))
    }

    /// Joins a network that has no saved profile (or whose saved password is being replaced). The
    /// new profile is kept only if it connects. As `connect_saved`, it says "connected" as soon as
    /// NetworkManager does: `settled` waits until the profile is stored, and `check_connectivity`
    /// says whether a web page wants a sign-in.
    pub fn join(&self, ssid: &[u8], security: Security, secret: &Secret, hidden: bool, replaces: Option<&str>) -> Outcome {
        let profile = settings(ssid, security, secret, hidden);
        let secrets = !matches!(secret, Secret::None);
        let replaces = replaces.map(str::to_owned);
        self.attempt(secrets, NEW_WAIT, move |conn, device| {
            let manager = Self::proxy(conn, NM_PATH, NM)?;
            let device = ObjectPath::try_from(device)?;
            let any = ObjectPath::try_from("/")?;
            // "memory": nothing is written to disk until the connection has worked.
            let options = HashMap::from([("persist", Value::from("memory"))]);
            let (made, _active, _): (OwnedObjectPath, OwnedObjectPath, HashMap<String, OwnedValue>) =
                manager.call("AddAndActivateConnection2", &(profile, device, any, options))?;
            Ok(made.as_str().to_string())
        }, move |conn, made, outcome| {
            let made = Self::proxy(conn, made, PROFILE)?;
            if outcome == Outcome::Connected {
                made.call::<_, _, ()>("Save", &())?;
                if let Some(old) = replaces {
                    Self::proxy(conn, &old, PROFILE)?.call::<_, _, ()>("Delete", &())?;
                }
            } else {
                made.call::<_, _, ()>("Delete", &())?;
            }
            Ok(())
        })
    }

    pub fn connect_saved(&self, profile: &str) -> Outcome {
        let profile = profile.to_string();
        self.attempt(false, SAVED_WAIT, move |conn, device| {
            let manager = Self::proxy(conn, NM_PATH, NM)?;
            let args = (ObjectPath::try_from(profile.as_str())?, ObjectPath::try_from(device)?, ObjectPath::try_from("/")?);
            let active: OwnedObjectPath = manager.call("ActivateConnection", &args)?;
            Ok(active.as_str().to_string())
        }, |conn, active, outcome| {
            if outcome != Outcome::Connected {
                // Stops NetworkManager asking again in the background.
                let path = ObjectPath::try_from(active)?;
                Self::proxy(conn, NM_PATH, NM)?.call::<_, _, ()>("DeactivateConnection", &(path,))?;
            }
            Ok(())
        })
    }

    /// Watches the Wi-Fi device while `start` asks for a connection, then lets `finish` tidy up.
    /// Once the network is up nothing is waited for any more; a failure is tidied up first.
    fn attempt(
        &self,
        secrets_sent: bool,
        wait: Duration,
        start: impl FnOnce(&Connection, &str) -> zbus::Result<String> + Send + 'static,
        finish: impl FnOnce(&Connection, &str, Outcome) -> zbus::Result<()> + Send + 'static,
    ) -> Outcome {
        let run = || -> zbus::Result<Outcome> {
            let conn = self.connection()?;
            let Some(device) = Self::wifi_device(&conn)? else { return Ok(Outcome::Failed) };
            // Listen first: a quick failure must not slip past. The listener has a bus connection of
            // its own so that closing it ends the thread.
            let ears = self.connection()?;
            let signals = Self::proxy(&ears, &device, DEVICE)?.receive_signal("StateChanged")?;
            let (tx, rx) = mpsc::channel();
            let answer = tx.clone();
            let listener = std::thread::spawn(move || {
                for message in signals {
                    let Ok((state, old, reason)) = message.body().deserialize() else { continue };
                    if tx.send(Heard::State(state, old, reason)).is_err() { break; }
                }
            });
            // Beside the signals: the network can be up before the answer is here.
            let asking = conn.clone();
            std::thread::spawn(move || answer.send(Heard::Asked(start(&asking, &device))));
            let mut watch = Watch::new(secrets_sent);
            let (mut made, mut outcome, mut refused) = (None, None, None);
            // The wait counts from the answer, which has a limit of its own.
            let mut until = None;
            while refused.is_none() && outcome != Some(Outcome::Connected) && (made.is_none() || outcome.is_none()) {
                let heard = match until {
                    None => rx.recv().ok(),
                    Some(until) => rx.recv_timeout(Instant::saturating_duration_since(&until, Instant::now())).ok(),
                };
                match heard {
                    Some(Heard::State(state, old, reason)) => outcome = outcome.or_else(|| watch.feed(state, old, reason)),
                    Some(Heard::Asked(Ok(path))) => (made, until) = (Some(path), Some(Instant::now() + wait)),
                    Some(Heard::Asked(Err(why))) => refused = Some(why),
                    None => {
                        outcome = outcome.or(Some(Outcome::NoAnswer));
                        break;
                    }
                }
            }
            if let Some(why) = refused {
                let _ = ears.close();
                return Err(why);
            }
            let outcome = outcome.unwrap_or(Outcome::Failed);
            let tidy = move || {
                let made = made.or_else(|| rx.iter().find_map(|heard| match heard {
                    Heard::Asked(path) => Some(path.ok()),
                    Heard::State(..) => None,
                }).flatten());
                // The connection is up or down already; a failed tidy-up must not change what is said.
                if let Some(made) = made {
                    let _ = finish(&conn, &made, outcome);
                }
                drop(rx);
                let _ = ears.close();
                let _ = listener.join();
            };
            if outcome == Outcome::Connected {
                TIDYING.lock().unwrap_or_else(|e| e.into_inner()).push((self.bus.clone(), std::thread::spawn(tidy)));
            } else {
                tidy();
            }
            Ok(outcome)
        };
        run().unwrap_or_else(|e| words(&e))
    }

    /// Waits until what the joins before it left to do is done: a new profile is on disk and the
    /// one it replaces is gone. A program that ends before that may lose the profile.
    pub fn settled(&self) {
        let mut all = TIDYING.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest) = std::mem::take(&mut *all).into_iter().partition(|(bus, _)| *bus == self.bus);
        *all = rest;
        drop(all);
        let mine: Vec<(_, std::thread::JoinHandle<()>)> = mine;
        for (_, work) in mine {
            let _ = work.join();
        }
    }

    pub fn disconnect(&self) -> Result<(), &'static str> {
        let run = || -> zbus::Result<()> {
            let conn = self.connection()?;
            let Some(device) = Self::wifi_device(&conn)? else { return Ok(()) };
            let active: OwnedObjectPath = Self::proxy(&conn, &device, DEVICE)?.get_property("ActiveConnection")?;
            Self::proxy(&conn, NM_PATH, NM)?.call("DeactivateConnection", &(active,))
        };
        run().map_err(|_| "Could not disconnect. Try again.")
    }

    pub fn forget(&self, profile: &str) -> Result<(), &'static str> {
        let run = || -> zbus::Result<()> { Self::proxy(&self.connection()?, profile, PROFILE)?.call("Delete", &()) };
        run().map_err(|_| "Could not forget this network. Try again.")
    }

    pub fn set_wireless(&self, on: bool) -> Result<(), &'static str> {
        let run = || -> zbus::Result<()> {
            Ok(Self::proxy(&self.connection()?, NM_PATH, NM)?.set_property("WirelessEnabled", on).map_err(zbus::Error::from)?)
        };
        run().map_err(|_| "Wi-Fi could not be switched. A hardware switch or airplane mode may be blocking it.")
    }

    /// The identifier of a saved profile.
    pub fn uuid_of(&self, profile: &str) -> Option<String> {
        let conn = self.connection().ok()?;
        let all: HashMap<String, HashMap<String, OwnedValue>> =
            Self::proxy(&conn, profile, PROFILE).ok()?.call("GetSettings", &()).ok()?;
        <&str>::try_from(all.get("connection")?.get("uuid")?).ok().map(str::to_owned)
    }

    /// The saved profile with this identifier.
    pub fn profile_of(&self, uuid: &str) -> Option<String> {
        let conn = self.connection().ok()?;
        let path: OwnedObjectPath = Self::proxy(&conn, SETTINGS_PATH, SETTINGS).ok()?.call("GetConnectionByUuid", &(uuid,)).ok()?;
        Some(path.as_str().to_string())
    }

    /// Makes NetworkManager look again now whether the internet is there; left to itself it may take
    /// minutes to see that a sign-in page has been passed. True when the Wi-Fi network in use wants
    /// a sign-in on a web page. Just after a join this can take a minute. None when it gave no answer:
    /// then it has not looked.
    pub fn check_connectivity(&self) -> Option<bool> {
        let ask = || -> zbus::Result<bool> {
            let conn = self.connection()?;
            // Its answer is about the whole computer; the card says what was found through it.
            Self::proxy(&conn, NM_PATH, NM)?.call::<_, _, u32>("CheckConnectivity", &())?;
            let Some(device) = Self::wifi_device(&conn)? else { return Ok(false) };
            Ok(Self::reach(&Self::proxy(&conn, &device, DEVICE)?) == PORTAL)
        };
        ask().ok()
    }

    /// The Wi-Fi card's interface name.
    pub fn wifi_interface(&self) -> Option<String> {
        let conn = self.connection().ok()?;
        let device = Self::wifi_device(&conn).ok()??;
        Self::proxy(&conn, &device, DEVICE).ok()?.get_property("Interface").ok()
    }

    /// What nizhod says about encrypted DNS; None when it does not answer.
    pub fn nizhod_dns(&self) -> Option<String> {
        let conn = self.connection_within(IN_USE_WAIT).ok()?;
        let nizhod: Proxy = proxy::Builder::new(&conn)
            .destination("org.nizho.nizhod").ok()?
            .path("/org/nizho/nizhod").ok()?
            .interface("org.nizho.nizhod").ok()?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build().ok()?;
        nizhod.get_property("DnsStatus").ok()
    }

    /// The page NetworkManager uses to spot a sign-in network; opening it shows that sign-in.
    pub fn sign_in_page(&self) -> Option<String> {
        let conn = self.connection().ok()?;
        let uri: String = Self::proxy(&conn, NM_PATH, NM).ok()?.get_property("ConnectivityCheckUri").ok()?;
        sign_in_uri(&uri)
    }
}

/// The signal in words. The bar glyphs mean nothing to a screen reader.
pub fn signal_words(signal: u8) -> &'static str {
    match signal {
        75.. => "Signal strength: excellent",
        50..=74 => "Signal strength: good",
        25..=49 => "Signal strength: fair",
        _ => "Signal strength: weak",
    }
}

pub fn signal_bars(signal: u8) -> &'static str {
    match signal {
        75.. => "▂▄▆█",
        50..=74 => "▂▄▆░",
        25..=49 => "▂▄░░",
        _ => "▂░░░",
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
