//! `org.nizho.Hotspot` on the session bus. One loop owns everything; the D-Bus methods only send
//! it a request, or read and block devices beside it (nothing there starts or stops a hotspot). When the hotspot is off and nothing was asked for a moment, the loop ends and
//! the program exits: there is no process while the hotspot is off.

use crate::clock::{Clock, IdleTimer, Tick, CHECK};
use crate::config::{AutoOff, Config};
use crate::devices::{self, Book, Joined, Note};
use crate::nm::{Change, Device, Nm, Sleep};
use crate::secret::Password;
use crate::Error;
use futures_util::StreamExt;
use nizho_shell_common::bus::answers;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use zbus::zvariant::{OwnedFd, OwnedObjectPath, Value};
use zbus::Connection;

pub const BUS_NAME: &str = "org.nizho.Hotspot";
pub const PATH: &str = "/org/nizho/Hotspot";
/// Shorter than the 25 seconds a D-Bus caller waits for an answer by default.
const START_TIMEOUT: Duration = Duration::from_secs(15);
const GONE_TIMEOUT: Duration = Duration::from_secs(8);

/// With a device that has no address or name yet, the root helper is asked again after this long.
const ASK_AGAIN: Duration = Duration::from_secs(5);
/// The session-bus name that exists exactly while meeting mode is on.
const MEETING: &str = "org.nizho.Meeting1";

/// The devices joined on a card; None when it cannot be told.
pub type JoinedOn = Arc<dyn Fn(&str) -> Option<Vec<Joined>> + Send + Sync>;
/// The root helper with fixed words: `names`, `block MAC` or `unblock MAC`. Its exit code and output.
pub type Helper = Arc<dyn Fn(&[&str]) -> Option<(i32, String)> + Send + Sync>;

/// What the loop needs from outside, so the tests can stand in for each.
pub struct Deps<C: Clock> {
    pub clock: C,
    pub joined: JoinedOn,
    pub helper: Helper,
    /// Make the blocked-device rules match the hotspot (`nizho-hotspot-devices apply`): loaded on
    /// its card while it is on, removed when it is off. True when that worked.
    pub apply: Arc<dyn Fn() -> bool + Send + Sync>,
    pub config: PathBuf,
    /// The names the user gave devices, and when they blocked one (`devices::Book`).
    pub book: PathBuf,
    /// The login name the NetworkManager profile belongs to.
    pub user: String,
    /// The blocked list, to see whether there is anything to load.
    pub blocked: PathBuf,
    /// Whether the rules loaded last are still in the kernel (`devices::rules_held`).
    pub held: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Leave this long after the last request while the hotspot is off.
    pub exit_after: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Status {
    state: &'static str, // off, starting, on, stopping
    name: String,
    password: Password,
    auto_off: u32,
    /// Why it last went off: "", user, idle, sleep, ended, failed.
    off_reason: &'static str,
    /// `Error::word` of the last start that failed; "" once a start works or is tried again.
    last_error: &'static str,
    /// The card while it is on, else "".
    interface: String,
    /// Addresses on the blocked list whose traffic was seen to be stopped on the hotspot that is on.
    stopped: HashSet<String>,
}

impl Status {
    fn of(config: &Config) -> Self {
        let mut s = Status {
            state: "off", name: String::new(), password: config.password.clone(), auto_off: 0, off_reason: "",
            last_error: "", interface: String::new(), stopped: HashSet::new(),
        };
        s.take(config);
        s
    }

    fn take(&mut self, config: &Config) {
        self.name = config.name.clone();
        self.password = config.password.clone();
        self.auto_off = config.auto_off.minutes();
    }
}

type Reply = oneshot::Sender<Result<(), Error>>;

enum Request {
    On(Reply),
    Off(Reply),
    AutoOff(u32, Reply),
    Name(String, Reply),
    /// None: make a new one.
    Password(Option<String>, Reply),
}

/// An `Error` as a D-Bus reply: `org.nizho.Hotspot1.Error.<word>` and the sentence.
struct Refusal { name: String, text: String }

impl From<Error> for Refusal {
    fn from(e: Error) -> Self { Refusal { name: format!("org.nizho.Hotspot1.Error.{}", e.word()), text: e.to_string() } }
}

impl zbus::DBusError for Refusal {
    fn create_reply(&self, call: &zbus::message::Header<'_>) -> zbus::Result<zbus::Message> {
        zbus::Message::error(call, self.name())?.build(&(&self.text,))
    }
    fn name(&self) -> zbus::names::ErrorName<'_> { zbus::names::ErrorName::from_str_unchecked(&self.name) }
    fn description(&self) -> Option<&str> { Some(&self.text) }
}

type Row = HashMap<&'static str, Value<'static>>;

/// What the helper last said about the joined devices.
#[derive(Default)]
struct Known { rows: HashMap<String, (String, String)>, asked: Option<std::time::Instant> }

/// Calls being answered outside the loop; the program does not leave while there are any.
#[derive(Default)]
struct Busy { now: AtomicUsize, ever: AtomicUsize }

struct Hotspot {
    status: Arc<Mutex<Status>>,
    requests: mpsc::Sender<Request>,
    nm: Nm,
    session: Connection,
    joined: JoinedOn,
    helper: Helper,
    book: PathBuf,
    blocked: PathBuf,
    held: Arc<dyn Fn() -> bool + Send + Sync>,
    /// One at a time: held while the helper is asked, so two pages do not start it twice.
    known: tokio::sync::Mutex<Known>,
    busy: Arc<Busy>,
}

struct Working(Arc<Busy>);

impl Drop for Working {
    fn drop(&mut self) { self.0.now.fetch_sub(1, Ordering::SeqCst); }
}

impl Hotspot {
    async fn ask(&self, make: impl FnOnce(Reply) -> Request) -> Result<(), Refusal> {
        let (tx, rx) = oneshot::channel();
        let gone = || Refusal::from(Error::Bus("the hotspot service, it is stopping"));
        self.requests.send(make(tx)).await.map_err(|_| gone())?;
        Ok(rx.await.map_err(|_| gone())??)
    }

    fn working(&self) -> Working {
        self.busy.now.fetch_add(1, Ordering::SeqCst);
        self.busy.ever.fetch_add(1, Ordering::SeqCst);
        Working(self.busy.clone())
    }

    async fn helper(&self, args: Vec<String>) -> Option<(i32, String)> {
        let helper = self.helper.clone();
        tokio::task::spawn_blocking(move || helper(&args.iter().map(String::as_str).collect::<Vec<_>>())).await.ok().flatten()
    }

    /// Block or unblock, and what the helper's exit code means.
    async fn change(&self, verb: &str, address: &str, failed: Error) -> Result<bool, Error> {
        match self.helper(vec![verb.into(), address.into()]).await {
            Some((0, _)) => Ok(true),
            Some((4, _)) => Ok(false),
            Some((3, word)) => Err(match word.trim() {
                "not-on" => Error::NotOn,
                "not-joined" => Error::NotJoined,
                "not-on-list" => Error::NotBlocked,
                "list-full" => Error::ListFull,
                "own-network" => Error::OwnNetwork,
                _ => failed,
            }),
            Some((126 | 127, _)) => Err(Error::NotAllowed), // pkexec's own
            _ => Err(failed),
        }
    }

    /// What a call that ended says about an address: its traffic is stopped, or that is not known (any more).
    fn seen(&self, address: &str, stopped: bool) {
        let mut s = self.status.lock().unwrap();
        if stopped && s.state == "on" { s.stopped.insert(address.into()); } else { s.stopped.remove(address); }
    }

    async fn note(&self, address: &str, change: impl FnOnce(&mut Note)) -> Result<(), Error> {
        let mut book = Book::load(&self.book);
        let mut note = book.get(address);
        change(&mut note);
        book.put(address, note);
        book.save(&self.book)
    }
}

/// How `Block` and the others are used, with every state and error: docs/HOTSPOT-DBUS.md.
#[zbus::interface(name = "org.nizho.Hotspot1")]
impl Hotspot {
    /// Returns when the hotspot is on, or with the reason it is not.
    async fn turn_on(&self) -> Result<(), Refusal> { self.ask(Request::On).await }

    async fn turn_off(&self) -> Result<(), Refusal> { self.ask(Request::Off).await }

    /// 0 (never), 5, 10, 30 or 60: minutes with no device joined.
    async fn set_auto_off(&self, minutes: u32) -> Result<(), Refusal> { self.ask(|tx| Request::AutoOff(minutes, tx)).await }

    /// The network name. A hotspot that is on is started again with it: every device has to join again.
    async fn set_name(&self, name: String) -> Result<(), Refusal> { self.ask(|tx| Request::Name(name, tx)).await }

    /// A password somebody typed. Like `SetName` when the hotspot is on.
    async fn set_password(&self, password: String) -> Result<(), Refusal> { self.ask(|tx| Request::Password(Some(password), tx)).await }

    /// A new password made by the computer ("Change password" after blocking). Like `SetName` when on.
    async fn new_password(&self) -> Result<(), Refusal> { self.ask(|tx| Request::Password(None, tx)).await }

    /// The password, for the eye button. A method and not a property: tools that list properties would show it.
    fn get_password(&self) -> String { self.status.lock().unwrap().password.expose().to_string() }

    /// The text for the "Scan to connect" code. It contains the password, so it is a method and
    /// not a property, and only answers while on.
    fn get_join_code(&self) -> Result<String, Refusal> {
        let s = self.status.lock().unwrap();
        if s.state == "on" { Ok(crate::code::join_code(&s.name, &s.password)) } else { Err(Error::NotOn.into()) }
    }

    /// Before turning on: `can` (yes, no-card, cannot-share, wifi-off, no-service), `wifi` (the network this
    /// computer is on, or ""), `internet` (cable, phone, modem, none), `meeting` (whether meeting mode is on).
    async fn get_situation(&self) -> Row {
        let _working = self.working();
        let s = self.nm.situation().await;
        let meeting = match zbus::fdo::DBusProxy::new(&self.session).await {
            Ok(bus) => bus.name_has_owner(zbus::names::WellKnownName::from_static_str_unchecked(MEETING).into()).await.unwrap_or(false),
            Err(_) => false,
        };
        HashMap::from([("can", s.can.into()), ("wifi", s.wifi.into()), ("internet", s.internet.into()), ("meeting", meeting.into())])
    }

    /// The devices joined now, longest first: `address`, `ip` ("" until it has one), `name` ("" when it gave
    /// none), `renamed`, `seconds` and `stopped` (it is blocked and this program saw its traffic being stopped). Empty while off. Cheap to call every few seconds while a page shows it:
    /// the root helper is only started when a device is new or has no address yet.
    async fn get_devices(&self) -> Result<Vec<Row>, Refusal> {
        let _working = self.working();
        let mut known = self.known.lock().await;
        let interface = self.status.lock().unwrap().interface.clone();
        if interface.is_empty() { *known = Known::default(); return Ok(vec![]); }
        let joined = self.joined.clone();
        let mut now = tokio::task::spawn_blocking(move || joined(&interface)).await.ok().flatten().ok_or(Error::Devices)?;
        now.truncate(devices::MAX);
        known.rows.retain(|a, _| now.iter().any(|d| d.address == *a));
        let new = now.iter().any(|d| !known.rows.contains_key(&d.address));
        let waiting = known.rows.values().any(|(ip, _)| ip.is_empty()) && known.asked.is_none_or(|t| t.elapsed() >= ASK_AGAIN);
        if new || waiting {
            let said = match self.helper(vec!["names".into()]).await { Some((0, out)) => devices::parse_names(&out), _ => HashMap::new() };
            known.asked = Some(std::time::Instant::now());
            for d in &now {
                match said.get(&d.address) {
                    Some(row) => { known.rows.insert(d.address.clone(), row.clone()); }
                    None => { known.rows.entry(d.address.clone()).or_default(); }
                }
            }
        }
        let book = Book::load(&self.book);
        // Nobody renewed the rules in time: whether anything is stopped is not known, until they are loaded again.
        let stopped = if (self.held)() { self.status.lock().unwrap().stopped.clone() } else { HashSet::new() };
        Ok(now.into_iter().map(|d| {
            let (ip, own) = known.rows.get(&d.address).cloned().unwrap_or_default();
            let given = book.get(&d.address).given;
            let renamed = !given.is_empty();
            HashMap::from([("ip", ip.into()), ("name", if renamed { given } else { own }.into()), ("renamed", renamed.into()),
                           ("seconds", d.seconds.into()), ("stopped", stopped.contains(&d.address).into()), ("address", d.address.into())])
        }).collect())
    }

    /// The blocked addresses, blocked last first: `address`, `name` ("" when not known), `renamed` and `when`
    /// (Unix seconds, 0 when another account blocked it). Also answers while the hotspot is off.
    fn get_blocked(&self) -> Result<Vec<Row>, Refusal> {
        let _working = self.working();
        let book = Book::load(&self.book);
        let mut rows: Vec<(u64, String, Note)> = devices::read_blocked(&self.blocked)?.into_iter()
            .map(|a| { let n = book.get(&a); (n.blocked_at, a, n) }).collect();
        rows.reverse(); // the list has the newest last
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        Ok(rows.into_iter().map(|(when, address, note)| HashMap::from([
            ("address", address.into()), ("name", note.name().to_string().into()), ("renamed", (!note.given.is_empty()).into()), ("when", when.into()),
        ])).collect())
    }

    /// Block the address of a device that is joined now. "gone": it was disconnected and is refused when it tries
    /// again. "traffic-stopped": nothing it sends gets through, but it is still joined; the page must not say
    /// "disconnected". It is an address: a device that changes its own gets back in.
    async fn block(&self, address: String) -> Result<&'static str, Refusal> {
        let _working = self.working();
        let address = devices::address(&address).ok_or(Error::BadAddress)?;
        let reported = self.known.lock().await.rows.get(&address).map(|r| r.1.clone()).unwrap_or_default();
        let done = self.change("block", &address, Error::BlockFailed).await;
        // Failed: the list may have been written and the rule not loaded. Refused: nothing changed.
        if matches!(done, Ok(_) | Err(Error::BlockFailed)) { self.seen(&address, done.is_ok()); }
        let gone = done?;
        let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        // It is blocked whether or not its name could be kept.
        let _ = self.note(&address, |n| { n.reported = reported; n.blocked_at = when; }).await;
        Ok(if gone { "gone" } else { "traffic-stopped" })
    }

    /// Take an address off the list. "done": it can join again. "after-restart": the running hotspot may refuse it
    /// until it is turned off and on.
    async fn unblock(&self, address: String) -> Result<&'static str, Refusal> {
        let _working = self.working();
        let address = devices::address(&address).ok_or(Error::BadAddress)?;
        let done = self.change("unblock", &address, Error::UnblockFailed).await;
        if matches!(done, Ok(_) | Err(Error::UnblockFailed)) { self.seen(&address, false); }
        let done = done?;
        let _ = self.note(&address, |n| { n.reported.clear(); n.blocked_at = 0; }).await;
        Ok(if done { "done" } else { "after-restart" })
    }

    /// The user's own name for a device that is joined or blocked, kept on this computer. "" takes it away again.
    async fn rename_device(&self, address: String, name: String) -> Result<(), Refusal> {
        let _working = self.working();
        let address = devices::address(&address).ok_or(Error::BadAddress)?;
        let clean = devices::plain(&name);
        if clean != name.trim() { return Err(Error::BadName.into()); }
        let here = self.known.lock().await.rows.contains_key(&address) || devices::read_blocked(&self.blocked)?.contains(&address);
        if !here { return Err(Error::NotJoined.into()); }
        Ok(self.note(&address, |n| n.given = clean).await?)
    }

    #[zbus(property)]
    fn state(&self) -> String { self.status.lock().unwrap().state.to_string() }
    #[zbus(property)]
    fn name(&self) -> String { self.status.lock().unwrap().name.clone() }
    #[zbus(property)]
    fn auto_off_minutes(&self) -> u32 { self.status.lock().unwrap().auto_off }
    #[zbus(property)]
    fn off_reason(&self) -> String { self.status.lock().unwrap().off_reason.to_string() }
    /// The word of the last start that failed (see `Error::word`), or "".
    #[zbus(property)]
    fn last_error(&self) -> String { self.status.lock().unwrap().last_error.to_string() }
}

struct Running {
    device: Device,
    active: OwnedObjectPath,
    earlier: Option<OwnedObjectPath>,
    timer: IdleTimer,
    /// On the clock, not "from now": a request in between does not push it back.
    next_check_at: Duration,
    sleep_hold: Option<OwnedFd>,
}

struct Loop<C: Clock> {
    deps: Deps<C>,
    nm: Nm,
    sleep: Option<Sleep>,
    session: Connection,
    status: Arc<Mutex<Status>>,
    config: Config,
    running: Option<Running>,
    /// The hotspot went down: the helper still has to take its rules away. Done after the caller
    /// has its answer; sleep is held back until then.
    rules_to_remove: bool,
    held_for_rules: Option<OwnedFd>,
}

fn list_has_entries(path: &std::path::Path) -> bool {
    match std::fs::read(path) {
        Ok(data) => data.iter().any(|b| !b.is_ascii_whitespace()),
        Err(e) => e.kind() != std::io::ErrorKind::NotFound, // cannot tell: treat as "there are some"
    }
}

impl<C: Clock> Loop<C> {
    async fn set_state(&self, state: &'static str, off_reason: Option<&'static str>) {
        {
            let mut s = self.status.lock().unwrap();
            s.state = state;
            if state != "off" { s.last_error = ""; }
            if state != "on" { s.interface.clear(); s.stopped.clear(); }
            if let Some(r) = off_reason { s.off_reason = r; }
        }
        self.announce().await;
    }

    async fn announce(&self) {
        if let Ok(iface) = self.session.object_server().interface::<_, Hotspot>(PATH).await {
            let (hotspot, to) = (iface.get().await, iface.signal_emitter());
            let _ = hotspot.state_changed(to).await;
            let _ = hotspot.off_reason_changed(to).await;
            let _ = hotspot.last_error_changed(to).await;
            let _ = hotspot.name_changed(to).await;
            let _ = hotspot.auto_off_minutes_changed(to).await;
        }
    }

    /// Load the blocked list. Failing only matters when there is something on it.
    async fn load_blocked(&self) -> Result<(), Error> {
        let apply = self.deps.apply.clone();
        let loaded = tokio::task::spawn_blocking(move || apply()).await.unwrap_or(false);
        if loaded || !list_has_entries(&self.deps.blocked) { Ok(()) } else { Err(Error::BlockedList) }
    }

    async fn turn_on(&mut self) -> Result<(), Error> {
        if self.running.is_some() { return Ok(()); }
        let r = self.first_start().await;
        if let Err(e) = &r {
            self.status.lock().unwrap().last_error = e.word();
            self.set_state("off", Some("failed")).await;
        }
        r
    }

    async fn first_start(&mut self) -> Result<(), Error> {
        self.config = Config::load_or_create(&self.deps.config)?;
        self.status.lock().unwrap().take(&self.config);
        let device = self.nm.wifi_device().await?;
        let earlier = self.nm.current_wifi(&device).await;
        self.bring_up(device, earlier).await
    }

    /// Up on that card. When that fails: back to the earlier Wi-Fi, and nothing of ours left.
    async fn bring_up(&mut self, device: Device, earlier: Option<OwnedObjectPath>) -> Result<(), Error> {
        self.set_state("starting", None).await;
        // Read before it is loaded: what is on it now is stopped when the start works.
        let listed = devices::read_blocked(&self.deps.blocked).unwrap_or_default();
        match self.start(&device).await {
            Ok(active) => {
                let hold = match &self.sleep { Some(s) => s.hold().await, None => None };
                let now = self.deps.clock.now();
                {
                    let mut s = self.status.lock().unwrap();
                    s.interface = device.interface.clone();
                    s.stopped = listed.into_iter().collect();
                }
                self.running = Some(Running {
                    device, active, earlier, timer: IdleTimer::new(self.config.auto_off.limit(), now),
                    next_check_at: now + CHECK.min(self.config.auto_off.limit().unwrap_or(CHECK)), sleep_hold: hold,
                });
                self.set_state("on", None).await;
                Ok(())
            }
            Err(e) => {
                if let Some(earlier) = &earlier { let _ = self.nm.activate(earlier, &device).await; }
                self.rules_to_remove = true;
                Err(e)
            }
        }
    }

    /// Save a new name or password. A hotspot that is on goes down and comes up with it, on the same card
    /// and still knowing the Wi-Fi to go back to; its rules are loaded again as at every start.
    async fn change_config(&mut self, change: impl FnOnce(&mut Config) -> Result<(), Error>) -> Result<(), Error> {
        let before = Config::load_or_create(&self.deps.config)?;
        let mut config = before.clone();
        change(&mut config)?;
        if config == before { return Ok(()); }
        config.save(&self.deps.config)?;
        self.status.lock().unwrap().take(&config);
        self.config = config;
        let Some(r) = self.running.take() else { self.announce().await; return Ok(()) };
        self.set_state("starting", None).await;
        let _ = self.nm.stop(&r.active).await;
        self.nm.wait_gone(&r.active, GONE_TIMEOUT).await;
        let up = self.bring_up(r.device, r.earlier).await;
        drop(r.sleep_hold); // the new one has its own
        if let Err(e) = &up {
            self.status.lock().unwrap().last_error = e.word();
            self.set_state("off", Some("failed")).await;
        }
        up
    }

    /// Profile up, wait until it is on, then the blocked list on its card. The helper puts rules
    /// only on a card that is running a hotspot, so there is nothing to load before the start.
    async fn start(&self, device: &Device) -> Result<OwnedObjectPath, Error> {
        let uuid = crate::secret::uuid()?;
        let active = self.nm.start(device, &self.config.name, &self.config.password, &uuid, &self.deps.user).await?;
        let wait = async {
            loop {
                match self.nm.state(&active).await {
                    Some(2) => return true,
                    Some(1) => tokio::time::sleep(Duration::from_millis(200)).await,
                    _ => return false,
                }
            }
        };
        let up = tokio::time::timeout(START_TIMEOUT, wait).await.unwrap_or(false);
        let result = if up { self.load_blocked().await } else { Err(Error::DidNotStart) };
        if let Err(e) = result {
            let _ = self.nm.stop(&active).await;
            self.nm.wait_gone(&active, GONE_TIMEOUT).await;
            return Err(e);
        }
        Ok(active)
    }

    /// `gone`: NetworkManager already ended it. `restore`: go back to the earlier Wi-Fi.
    async fn turn_off(&mut self, reason: &'static str, gone: bool, restore: bool) {
        let Some(r) = self.running.take() else { return };
        self.set_state("stopping", None).await;
        if !gone { let _ = self.nm.stop(&r.active).await; }
        // Really down before anything else: the helper removes its rules only from a card that
        // is no longer a hotspot, and only this program's own connection is ever touched.
        self.nm.wait_gone(&r.active, GONE_TIMEOUT).await;
        if restore {
            if let Some(earlier) = &r.earlier { let _ = self.nm.activate(earlier, &r.device).await; }
        }
        self.set_state("off", Some(reason)).await;
        self.rules_to_remove = true;
        self.held_for_rules = r.sleep_hold;
    }

    /// After the hotspot went down and the caller was answered. Nothing waits for this but sleep.
    async fn remove_rules(&mut self) {
        if std::mem::take(&mut self.rules_to_remove) { let _ = self.load_blocked().await; }
        self.held_for_rules = None;
    }

    async fn check(&mut self) {
        let Some(r) = self.running.as_mut() else { return };
        if !matches!(self.nm.state(&r.active).await, Some(1) | Some(2)) {
            return self.turn_off("ended", true, false).await;
        }
        let (joined, iface) = (self.deps.joined.clone(), r.device.interface.clone());
        let devices = tokio::task::spawn_blocking(move || joined(&iface)).await.unwrap_or(None).map(|d| d.len());
        let now = self.deps.clock.now();
        match r.timer.observe(now, devices) {
            Tick::Stay(wait) => r.next_check_at = now + wait,
            Tick::TurnOff => self.turn_off("idle", false, true).await,
        }
    }

    async fn set_auto_off(&mut self, minutes: u32) -> Result<(), Error> {
        let choice = AutoOff::from_minutes(minutes).ok_or(Error::BadChoice)?;
        self.config = Config::load_or_create(&self.deps.config)?;
        self.config.auto_off = choice;
        self.config.save(&self.deps.config)?;
        self.status.lock().unwrap().auto_off = minutes;
        if let Some(r) = self.running.as_mut() {
            r.timer.set_limit(choice.limit());
            r.next_check_at = self.deps.clock.now(); // judge the new choice now
        }
        self.announce().await;
        Ok(())
    }
}

/// Serve `org.nizho.Hotspot` until the hotspot is off and nothing has been asked for
/// `exit_after`. `session` is where the service is offered; `system` reaches NetworkManager and
/// logind.
pub async fn run<C: Clock>(session: Connection, system: Connection, deps: Deps<C>) -> Result<(), Error> {
    let config = Config::load_or_create(&deps.config)?;
    let status = Arc::new(Mutex::new(Status::of(&config)));
    let nm = Nm::new(system.clone());
    let busy = Arc::new(Busy::default());
    let (tx, mut requests) = mpsc::channel(8);
    let hotspot = Hotspot {
        status: status.clone(), requests: tx, nm: nm.clone(), session: session.clone(), joined: deps.joined.clone(), helper: deps.helper.clone(),
        book: deps.book.clone(), blocked: deps.blocked.clone(), held: deps.held.clone(), known: Default::default(), busy: busy.clone(),
    };
    session.object_server().at(PATH, hotspot).await.map_err(|_| Error::Bus("the session bus"))?;
    answers(&session).await.map_err(|_| Error::Bus("the session bus"))?;
    let flags = zbus::fdo::RequestNameFlags::DoNotQueue;
    session.request_name_with_flags(BUS_NAME, flags.into()).await.map_err(|_| Error::Bus("the session bus (the hotspot service is already running)"))?;

    let sleep = Sleep::new(&system).await;
    let mut sleeping: std::pin::Pin<Box<dyn futures_util::Stream<Item = zbus::Message> + Send>> = match &sleep {
        Some(s) => match s.changes().await { Some(stream) => Box::pin(stream), None => Box::pin(futures_util::stream::pending()) },
        None => Box::pin(futures_util::stream::pending()),
    };
    // So a hotspot that ends elsewhere is not shown as on until the next look.
    let mut changes: std::pin::Pin<Box<dyn futures_util::Stream<Item = Change> + Send>> = match nm.changes().await {
        Some(stream) => Box::pin(stream),
        None => Box::pin(futures_util::stream::pending()),
    };
    let mut answered = 0;
    let mut l = Loop { nm, sleep, session: session.clone(), status, config, running: None,
                       rules_to_remove: false, held_for_rules: None, deps };
    let mut last_request = l.deps.clock.now();

    loop {
        let wait = match &l.running {
            Some(r) => r.next_check_at.saturating_sub(l.deps.clock.now()).max(Duration::from_millis(1)),
            None => {
                let ever = busy.ever.load(Ordering::SeqCst);
                if ever != answered || busy.now.load(Ordering::SeqCst) > 0 { answered = ever; last_request = l.deps.clock.now(); }
                let quiet = l.deps.clock.now().saturating_sub(last_request);
                if quiet >= l.deps.exit_after { break; }
                l.deps.exit_after - quiet
            }
        };
        tokio::select! {
            request = requests.recv() => {
                let Some(request) = request else { break };
                match request {
                    Request::On(reply) => { let r = l.turn_on().await; let _ = reply.send(r); }
                    Request::Off(reply) => { l.turn_off("user", false, true).await; let _ = reply.send(Ok(())); }
                    Request::AutoOff(minutes, reply) => { let r = l.set_auto_off(minutes).await; let _ = reply.send(r); }
                    Request::Name(name, reply) => {
                        let r = if crate::config::valid_name(&name) { l.change_config(|c| { c.name = name; Ok(()) }).await } else { Err(Error::BadName) };
                        let _ = reply.send(r);
                    }
                    Request::Password(typed, reply) => {
                        let r = l.change_config(|c| {
                            c.password = match typed { Some(t) => Password::parse(&t).ok_or(Error::BadPassword)?, None => Password::generate()? };
                            Ok(())
                        }).await;
                        let _ = reply.send(r);
                    }
                }
                last_request = l.deps.clock.now();
            }
            _ = l.deps.clock.sleep(wait) => {
                if l.running.is_some() { l.check().await; last_request = l.deps.clock.now(); }
            }
            Some(change) = changes.next() => {
                let ours = match (&l.running, &change) {
                    (Some(r), Change::Ended(path)) => r.active.as_str() == path,
                    (Some(_), Change::Service) => true,
                    (None, _) => false,
                };
                if ours { l.check().await; last_request = l.deps.clock.now(); }
            }
            Some(message) = sleeping.next() => {
                if message.body().deserialize::<bool>().unwrap_or(false) {
                    // Off before sleep, and it stays off: the earlier Wi-Fi comes back by itself on waking.
                    l.turn_off("sleep", false, false).await;
                }
            }
        }
        l.remove_rules().await;
    }
    let _ = session.release_name(BUS_NAME).await;
    let _ = session.object_server().remove::<Hotspot, _>(PATH).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The code to scan holds the password. It is put together when it is asked for and kept nowhere.
    #[test]
    fn the_code_is_not_kept() {
        let config = Config { name: "Nizho-4821".into(), password: Password::parse("made-up-pass-1").unwrap(), auto_off: AutoOff::DEFAULT };
        for state in ["off", "on"] {
            let text = format!("{:?}", Status { state, ..Status::of(&config) });
            assert!(text.contains("Nizho-4821") && !text.contains("made-up") && !text.contains("WIFI:"), "{text}");
        }
    }
}
