use std::sync::mpsc::Sender;

use nizho_shell_common::{BrowserSandbox, DnsStatus, SandboxStatus};

use crate::state::{DashboardState, ReliabilityState, StateUpdate};

#[zbus::proxy(
    interface = "org.nizho.nizhod",
    default_service = "org.nizho.nizhod",
    default_path = "/org/nizho/nizhod",
    gen_blocking = false
)]
trait Nizhod {
    #[zbus(property)]
    fn last_check(&self) -> zbus::Result<u64>;
    #[zbus(property)]
    fn dns_status(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn mac_randomization(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn hostname_privacy(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn ipv6_privacy(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn firewall(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn phone_link_at_home(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn remote_login_at_home(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn sandbox_status(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn browser_sandbox(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn settings(&self) -> zbus::Result<Vec<std::collections::HashMap<String, String>>>;

    #[zbus(allow_interactive_auth)]
    fn enforce_all(&self) -> zbus::Result<()>;
    #[zbus(allow_interactive_auth)]
    fn put_back(&self, id: &str) -> zbus::Result<()>;
    #[zbus(allow_interactive_auth)]
    fn use_again(&self, id: &str) -> zbus::Result<()>;
    #[zbus(allow_interactive_auth)]
    fn forget(&self, id: &str, dev: &str) -> zbus::Result<()>;
    #[zbus(allow_interactive_auth)]
    fn close_ports(&self) -> zbus::Result<()>;
    #[zbus(allow_interactive_auth)]
    fn open_ports(&self) -> zbus::Result<()>;
    #[zbus(allow_interactive_auth)]
    fn keep_open(&self, ports: &[String]) -> zbus::Result<()>;
}

/// Read-only client for nizho-pulse's reliability surface. Mirrors the Nizhod
/// proxy; every member is a property read — there is no mutating method to call.
#[zbus::proxy(
    interface = "org.nizho.pulse",
    default_service = "org.nizho.pulse",
    default_path = "/org/nizho/pulse",
    gen_blocking = false
)]
trait Pulse {
    #[zbus(property)]
    fn sampled_at(&self) -> zbus::Result<u64>;
    #[zbus(property)]
    fn health(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn summary(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn cpu_util(&self) -> zbus::Result<f64>;
    #[zbus(property)]
    fn mem_pct(&self) -> zbus::Result<f64>;
    #[zbus(property)]
    fn temp_max(&self) -> zbus::Result<f64>;
    #[zbus(property)]
    fn predictions(&self) -> zbus::Result<Vec<(String, f64, f64, String)>>;
}

/// Where the workers run, and their one connection to the system bus: both live as long as the program, so a
/// worker that ends does not take the connection from the others.
static WORKERS: std::sync::LazyLock<tokio::runtime::Runtime> = std::sync::LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio rt")
});
/// With the number of the connection: after a bus is gone, the first worker to notice makes the next one.
static BUS: tokio::sync::Mutex<(u64, Option<zbus::Connection>)> = tokio::sync::Mutex::const_new((0, None));

pub fn start_worker(tx: Sender<StateUpdate>) {
    WORKERS.spawn(async move {
        if let Err(e) = worker_loop(tx).await {
            tracing::error!("dbus worker: {e}");
        }
    });
}

/// Whether a person can see the window. A program that never says so counts as seen.
static SEEN: std::sync::LazyLock<tokio::sync::watch::Sender<bool>> =
    std::sync::LazyLock::new(|| tokio::sync::watch::channel(true).0);

/// Said by the window. While it is not seen the workers ask nothing; when it comes back they ask at once.
pub fn set_seen(seen: bool) {
    SEEN.send_if_modified(|was| std::mem::replace(was, seen) != seen);
}

/// What the window said last.
pub fn is_seen() -> bool {
    *SEEN.borrow()
}

async fn worker_loop(tx: Sender<StateUpdate>) -> zbus::Result<()> {
    let mut seen = SEEN.subscribe();
    // On the workers' one connection. A new one only when the bus itself is gone.
    let mut bus: Option<(u64, NizhodProxy<'static>, PulseProxy<'static>)> = None;
    loop {
        if seen.wait_for(|seen| *seen).await.is_err() { return Ok(()); }
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            if bus.is_none() {
                let (number, conn) = {
                    let mut shared = BUS.lock().await;
                    if shared.1.is_none() {
                        *shared = (shared.0 + 1, Some(zbus::Connection::system().await?));
                    }
                    (shared.0, shared.1.clone().expect("made above"))
                };
                let proxy = NizhodProxy::builder(&conn)
                    .cache_properties(zbus::proxy::CacheProperties::No).build().await?;
                let pulse = PulseProxy::builder(&conn)
                    .cache_properties(zbus::proxy::CacheProperties::No).build().await?;
                bus = Some((number, proxy, pulse));
            }
            let (_, proxy, pulse) = bus.as_ref().expect("made above");
            fetch_full(proxy, pulse, &tx).await
        }).await;
        if !matches!(result, Ok(Ok(()))) {
            // A service that is away, slow or in the middle of a check is asked again on the same connection.
            if !matches!(result, Err(_) | Ok(Err(zbus::Error::MethodError(..) | zbus::Error::FDO(_) | zbus::Error::Failure(_)))) {
                // Forgotten for all workers, unless another one has made the new connection already.
                if let Some((number, ..)) = bus.take() {
                    let mut shared = BUS.lock().await;
                    if shared.0 == number {
                        shared.1.take();
                    }
                }
            }
            // Replace previous success immediately.
            if tx.send(StateUpdate::Full(Box::default())).is_err() { return Ok(()); }
        }
        // Refresh even while the page stays open, including publication expiry.
        if tx.send(StateUpdate::Updates(nizho_update::status::read_published_timed())).is_err() {
            return Ok(());
        }
        // Four seconds, or until the window is hidden or comes back.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(4), seen.changed()).await;
    }
}

async fn fetch_full(
    proxy: &NizhodProxy<'_>,
    pulse: &PulseProxy<'_>,
    tx: &Sender<StateUpdate>,
) -> zbus::Result<()> {
    let last_check = proxy.last_check().await?;
    let state = DashboardState {
        available:         true,
        dns_status:        DnsStatus::from(proxy.dns_status().await?),
        mac_randomization: proxy.mac_randomization().await?,
        hostname_privacy:  proxy.hostname_privacy().await?,
        ipv6_privacy:      proxy.ipv6_privacy().await?,
        // Older nizhod builds have no firewall check: show it as needing attention.
        firewall:          proxy.firewall().await.unwrap_or(false),
        // Older nizhod builds open no exceptions at home: none to name.
        phone_link_at_home:   proxy.phone_link_at_home().await.unwrap_or(false),
        remote_login_at_home: proxy.remote_login_at_home().await.unwrap_or(false),
        transfer_port:     nizho_shell_common::send_port::is_open(),
        sandbox_status:    SandboxStatus::from(proxy.sandbox_status().await?),
        browser_sandbox:   BrowserSandbox::from(proxy.browser_sandbox().await?),
        // Older nizhod builds do not say which server is asked: then nothing is said about it.
        settings:          proxy.settings().await.unwrap_or_default(),
        last_check,
        // Best-effort: if nizho-pulse is unreachable, reliability stays the
        // default "unavailable" rather than failing the whole privacy fetch.
        reliability:       tokio::time::timeout(std::time::Duration::from_secs(1), fetch_reliability(pulse))
            .await.ok().and_then(Result::ok).unwrap_or_default(),
    };
    if proxy.last_check().await? != last_check {
        return Err(zbus::Error::Failure("Privacy check changed while reading status".into()));
    }
    tx.send(StateUpdate::Full(Box::new(state)))
        .map_err(|_| zbus::Error::Failure("Dashboard closed".into()))?;
    Ok(())
}

async fn fetch_reliability(pulse: &PulseProxy<'_>) -> zbus::Result<ReliabilityState> {
    let sampled_at = pulse.sampled_at().await?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    if sampled_at == 0 || sampled_at > now || now - sampled_at > 30 {
        return Err(zbus::Error::Failure("System health snapshot is stale".into()));
    }
    // Highest-probability prediction, if any — presented to the user as merely
    // *possible* instability, never a certain failure.
    let prediction = pulse
        .predictions()
        .await?
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(_domain, prob, _conf, summary)| (summary, prob));

    Ok(ReliabilityState {
        available: true,
        health: pulse.health().await?,
        summary: pulse.summary().await?,
        cpu_util: pulse.cpu_util().await?,
        mem_pct: pulse.mem_pct().await?,
        temp_max: pulse.temp_max().await?,
        prediction,
        sampled_at,
    })
}

pub fn call_enforce_all(tx: Sender<StateUpdate>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("tokio rt");
        let result = rt.block_on(within(async {
            let conn = zbus::Connection::system().await?;
            let proxy = NizhodProxy::new(&conn).await?;
            proxy.enforce_all().await?;
            Ok::<(), zbus::Error>(())
        }));
        let result = result.map_or_else(|_| Err(NOT_KNOWN.into()), |done| done.map_err(|e| match e {
            zbus::Error::MethodError(_, Some(why), _) => why,
            e => e.to_string(),
        }));
        tx.send(StateUpdate::EnforceResult(result)).ok();
    });
}

/// The longest wait for an answer of nizhod. It gives a password window one minute and the change itself some
/// seconds; a service that hangs must not keep the buttons of a page off for good.
const LONGEST: std::time::Duration = std::time::Duration::from_secs(if cfg!(test) { 2 } else { 180 });
async fn within<T>(call: impl std::future::Future<Output = T>) -> Result<T, tokio::time::error::Elapsed> {
    tokio::time::timeout(LONGEST, call).await
}
const NOT_KNOWN: &str = "Could not confirm whether the setting changed. Recheck before retrying.";
const NO_ANSWER: &str = "Nothing was changed. The privacy service did not answer.";

/// What Settings asks nizhod to do about a choice.
pub enum Ask<'a> {
    /// The computer's default name again.
    DefaultName,
    /// The name that is missing after going back a version.
    NameAgain,
    /// The missing choice of this setting, on this card's network, is not wanted again.
    Forget(&'a str, &'a str),
    /// The ports of Phone linking and Remote login are not to be open away from home.
    ClosePorts,
    /// The ports of Phone linking and Remote login are to be open at home again, where their switch is on.
    OpenPorts,
    /// These open ports, as nizhod names them, stay open.
    KeepOpen(&'a [String]),
}

/// Asks nizhod. Blocks, also while polkit asks for the password.
pub fn ask(what: Ask<'_>) -> Result<(), String> {
    let asked = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?.block_on(within(async {
        let conn = zbus::Connection::system().await?;
        let nizhod = NizhodProxy::new(&conn).await?;
        match &what {
            Ask::DefaultName => nizhod.put_back("hostname").await,
            Ask::NameAgain => nizhod.use_again("hostname").await,
            Ask::Forget(id, dev) => nizhod.forget(id, dev).await,
            Ask::ClosePorts => nizhod.close_ports().await,
            Ask::OpenPorts => nizhod.open_ports().await,
            Ask::KeepOpen(ports) => nizhod.keep_open(ports).await,
        }
    }));
    match asked {
        Err(_) => Err(NOT_KNOWN.into()),
        Ok(done) => done.map_err(|e| failed(&what, e)),
    }
}

/// What is said for a call that did not come back with an answer of success.
fn failed(what: &Ask<'_>, error: zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, why, _) => refusal(what, name.as_str(), why.as_deref()),
        // The connection broke, perhaps after the call was sent.
        zbus::Error::InputOutput(_) => NOT_KNOWN.into(),
        _ => NO_ANSWER.into(),
    }
}

/// What is said for an error the bus or nizhod answered with.
fn refusal(what: &Ask<'_>, error: &str, why: Option<&str>) -> String {
    match (error.strip_prefix("org.freedesktop.DBus.Error."), why) {
        // It was asked and went away before it answered: it may have made the change.
        (Some("NoReply" | "Disconnected" | "Timeout"), _) => NOT_KNOWN.into(),
        // It does not run: nobody was asked.
        (Some("ServiceUnknown" | "NameHasNoOwner"), _) | (_, None) => NO_ANSWER.into(),
        // "Could not be changed" also comes after it made the change and could not confirm it.
        (Some("Failed"), _) if matches!(what, Ask::DefaultName | Ask::NameAgain) => NOT_KNOWN.into(),
        // Some of them can be closed, or open.
        (_, Some(why)) if matches!(what, Ask::ClosePorts | Ask::OpenPorts) => format!("{why}."),
        (_, Some(why)) => format!("Nothing was changed. {why}."),
    }
}

/// Whether the service says that the port of this switch is closed on home networks while it is on. False
/// when it does not answer. Blocks for two seconds at most.
pub fn port_is_shut(switch: &str) -> bool {
    let Ok(rt) = tokio::runtime::Runtime::new() else { return false };
    let read = rt.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            let conn = zbus::Connection::system().await?;
            let nizhod = NizhodProxy::builder(&conn).cache_properties(zbus::proxy::CacheProperties::No).build().await?;
            Ok::<_, zbus::Error>(DashboardState { available: true, settings: nizhod.settings().await?, last_check: nizhod.last_check().await?, ..Default::default() })
        }).await
    });
    matches!(read, Ok(Ok(s)) if s.check_is_fresh_at(crate::checks::now_secs()) && crate::checks::port_is_shut(&s, switch))
}

/// Read the update status nizho-bootc-status.service publishes (bootc status
/// needs root). Read-only: never upgrades or rolls back — the Updates app does
/// that, in a terminal, with the user's password.
pub fn fetch_updates(tx: Sender<StateUpdate>) {
    std::thread::spawn(move || {
        let result = nizho_update::status::read_published_timed();
        tx.send(StateUpdate::Updates(result)).ok();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_connection_that_breaks_is_not_a_change_that_did_not_happen() {
        let broke = zbus::Error::InputOutput(std::sync::Arc::new(std::io::ErrorKind::BrokenPipe.into()));
        assert_eq!(failed(&Ask::OpenPorts, broke), NOT_KNOWN);
    }

    #[test]
    fn a_service_that_went_away_is_not_a_change_that_did_not_happen() {
        let said = |what, error: &str, why| refusal(&what, &format!("org.freedesktop.DBus.Error.{error}"), Some(why));
        assert_eq!(said(Ask::DefaultName, "NoReply", "Message recipient disconnected from message bus without replying"), NOT_KNOWN);
        assert_eq!(said(Ask::OpenPorts, "NoReply", "x"), NOT_KNOWN);
        assert_eq!(said(Ask::OpenPorts, "ServiceUnknown", "The name org.nizho.nizhod was not provided by any .service files"), NO_ANSWER);
        assert_eq!(said(Ask::OpenPorts, "Failed", "Not every port could be opened"), "Not every port could be opened.");
        assert_eq!(said(Ask::NameAgain, "AccessDenied", "Administrator authentication is required; no changes made"),
                   "Nothing was changed. Administrator authentication is required; no changes made.");
        assert_eq!(refusal(&Ask::NameAgain, "org.nizho.Odd", None), NO_ANSWER);
        // nizhod's answer when the name was set and the check after it did not confirm it.
        assert_eq!(said(Ask::DefaultName, "Failed", "The setting could not be changed"), NOT_KNOWN);
        assert_eq!(said(Ask::NameAgain, "Failed", "The setting could not be changed"), NOT_KNOWN);
    }

    /// A stand-in bus that takes the call and never answers: the page is told, and its buttons come back.
    #[test]
    fn a_service_that_hangs_is_not_waited_for_for_ever() {
        let dir = std::env::temp_dir().join(format!("nizho-hang-{}", std::process::id()));
        let _ = std::fs::remove_file(&dir);
        let _silent = std::os::unix::net::UnixListener::bind(&dir).unwrap();
        std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", format!("unix:path={}", dir.display()));
        let begun = std::time::Instant::now();
        assert_eq!(ask(Ask::OpenPorts), Err(NOT_KNOWN.into()));
        assert!(begun.elapsed() < std::time::Duration::from_secs(30));
        let _ = std::fs::remove_file(&dir);
    }
}
