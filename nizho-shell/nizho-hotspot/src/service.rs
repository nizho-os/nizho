//! `org.nizho.Hotspot` on the session bus. One loop owns everything; the D-Bus methods only send
//! it a request. When the hotspot is off and nothing was asked for a moment, the loop ends and
//! the program exits: there is no process while the hotspot is off.

use crate::clock::{Clock, IdleTimer, Tick, CHECK};
use crate::config::{AutoOff, Config};
use crate::nm::{Device, Nm, Sleep};
use crate::Error;
use futures_util::StreamExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use zbus::zvariant::{OwnedFd, OwnedObjectPath};
use zbus::Connection;

pub const BUS_NAME: &str = "org.nizho.Hotspot";
pub const PATH: &str = "/org/nizho/Hotspot";
/// Shorter than the 25 seconds a D-Bus caller waits for an answer by default.
const START_TIMEOUT: Duration = Duration::from_secs(15);
const GONE_TIMEOUT: Duration = Duration::from_secs(8);

/// How many devices are joined on a card; None when it cannot be told.
pub type CountStations = Arc<dyn Fn(&str) -> Option<usize> + Send + Sync>;

/// What the loop needs from outside, so the tests can stand in for each.
pub struct Deps<C: Clock> {
    pub clock: C,
    pub stations: CountStations,
    /// Make the blocked-device rules match the hotspot (`nizho-hotspot-devices apply`): loaded on
    /// its card while it is on, removed when it is off. True when that worked.
    pub apply: Arc<dyn Fn() -> bool + Send + Sync>,
    pub config: PathBuf,
    /// The login name the NetworkManager profile belongs to.
    pub user: String,
    /// The blocked list, to see whether there is anything to load.
    pub blocked: PathBuf,
    /// Leave this long after the last request while the hotspot is off.
    pub exit_after: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Status {
    state: &'static str, // off, starting, on, stopping
    name: String,
    code: String,
    auto_off: u32,
    /// Why it last went off: "", user, idle, sleep, ended, failed.
    off_reason: &'static str,
}

enum Request {
    On(oneshot::Sender<Result<(), Error>>),
    Off(oneshot::Sender<Result<(), Error>>),
    AutoOff(u32, oneshot::Sender<Result<(), Error>>),
}

struct Hotspot {
    status: Arc<Mutex<Status>>,
    requests: mpsc::Sender<Request>,
}

impl Hotspot {
    async fn ask(&self, make: impl FnOnce(oneshot::Sender<Result<(), Error>>) -> Request) -> zbus::fdo::Result<()> {
        let (tx, rx) = oneshot::channel();
        let gone = || zbus::fdo::Error::Failed("The hotspot service is stopping.".into());
        self.requests.send(make(tx)).await.map_err(|_| gone())?;
        rx.await.map_err(|_| gone())?.map_err(|e| zbus::fdo::Error::Failed(e.to_string()))
    }
}

#[zbus::interface(name = "org.nizho.Hotspot1")]
impl Hotspot {
    /// Returns when the hotspot is on, or with the reason it is not.
    async fn turn_on(&self) -> zbus::fdo::Result<()> { self.ask(Request::On).await }

    async fn turn_off(&self) -> zbus::fdo::Result<()> { self.ask(Request::Off).await }

    /// 0 (never), 5, 10, 30 or 60: minutes with no device joined.
    async fn set_auto_off(&self, minutes: u32) -> zbus::fdo::Result<()> { self.ask(|tx| Request::AutoOff(minutes, tx)).await }

    #[zbus(property)]
    fn state(&self) -> String { self.status.lock().unwrap().state.to_string() }
    /// The text for the "Scan to connect" code. It contains the password, so it is a method and
    /// not a property (tools that list properties would show it), and only answers while on.
    fn get_join_code(&self) -> zbus::fdo::Result<String> {
        let s = self.status.lock().unwrap();
        if s.state == "on" { Ok(s.code.clone()) } else { Err(zbus::fdo::Error::Failed("The hotspot is off.".into())) }
    }

    #[zbus(property)]
    fn name(&self) -> String { self.status.lock().unwrap().name.clone() }
    #[zbus(property)]
    fn auto_off_minutes(&self) -> u32 { self.status.lock().unwrap().auto_off }
    #[zbus(property)]
    fn off_reason(&self) -> String { self.status.lock().unwrap().off_reason.to_string() }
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
            if let Some(r) = off_reason { s.off_reason = r; }
        }
        if let Ok(iface) = self.session.object_server().interface::<_, Hotspot>(PATH).await {
            let hotspot = iface.get().await;
            let _ = hotspot.state_changed(iface.signal_emitter()).await;
            let _ = hotspot.off_reason_changed(iface.signal_emitter()).await;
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
        self.config = Config::load_or_create(&self.deps.config)?;
        {
            let mut s = self.status.lock().unwrap();
            s.name = self.config.name.clone();
            s.code = self.config.join_code();
            s.auto_off = self.config.auto_off.minutes();
        }
        let device = self.nm.wifi_device().await?;
        let earlier = self.nm.current_wifi(&device).await;
        self.set_state("starting", None).await;
        let started = self.start(&device).await;
        match started {
            Ok(active) => {
                let hold = match &self.sleep { Some(s) => s.hold().await, None => None };
                let now = self.deps.clock.now();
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
                self.set_state("off", Some("failed")).await;
                Err(e)
            }
        }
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
        let (stations, iface) = (self.deps.stations.clone(), r.device.interface.clone());
        let devices = tokio::task::spawn_blocking(move || stations(&iface)).await.unwrap_or(None);
        let now = self.deps.clock.now();
        match r.timer.observe(now, devices) {
            Tick::Stay(wait) => r.next_check_at = now + wait,
            Tick::TurnOff => self.turn_off("idle", false, true).await,
        }
    }

    fn set_auto_off(&mut self, minutes: u32) -> Result<(), Error> {
        let choice = AutoOff::from_minutes(minutes).ok_or(Error::BadChoice)?;
        self.config = Config::load_or_create(&self.deps.config)?;
        self.config.auto_off = choice;
        self.config.save(&self.deps.config)?;
        self.status.lock().unwrap().auto_off = minutes;
        if let Some(r) = self.running.as_mut() {
            r.timer.set_limit(choice.limit());
            r.next_check_at = self.deps.clock.now(); // judge the new choice now
        }
        Ok(())
    }
}

/// Serve `org.nizho.Hotspot` until the hotspot is off and nothing has been asked for
/// `exit_after`. `session` is where the service is offered; `system` reaches NetworkManager and
/// logind.
pub async fn run<C: Clock>(session: Connection, system: Connection, deps: Deps<C>) -> Result<(), Error> {
    let config = Config::load_or_create(&deps.config)?;
    let status = Arc::new(Mutex::new(Status {
        state: "off", name: config.name.clone(), code: config.join_code(), auto_off: config.auto_off.minutes(), off_reason: "",
    }));
    let (tx, mut requests) = mpsc::channel(8);
    session.object_server().at(PATH, Hotspot { status: status.clone(), requests: tx }).await.map_err(|_| Error::Bus("the session bus"))?;
    let flags = zbus::fdo::RequestNameFlags::DoNotQueue;
    session.request_name_with_flags(BUS_NAME, flags.into()).await.map_err(|_| Error::Bus("the session bus (the hotspot service is already running)"))?;

    let sleep = Sleep::new(&system).await;
    let mut sleeping: std::pin::Pin<Box<dyn futures_util::Stream<Item = zbus::Message> + Send>> = match &sleep {
        Some(s) => match s.changes().await { Some(stream) => Box::pin(stream), None => Box::pin(futures_util::stream::pending()) },
        None => Box::pin(futures_util::stream::pending()),
    };
    let mut l = Loop { nm: Nm::new(system), sleep, session: session.clone(), status, config, running: None,
                       rules_to_remove: false, held_for_rules: None, deps };
    let mut last_request = l.deps.clock.now();

    loop {
        let wait = match &l.running {
            Some(r) => r.next_check_at.saturating_sub(l.deps.clock.now()).max(Duration::from_millis(1)),
            None => {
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
                    Request::AutoOff(minutes, reply) => { let _ = reply.send(l.set_auto_off(minutes)); }
                }
                last_request = l.deps.clock.now();
            }
            _ = l.deps.clock.sleep(wait) => {
                if l.running.is_some() { l.check().await; last_request = l.deps.clock.now(); }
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
