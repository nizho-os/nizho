//! nizho-screen-saver: may the screen saver show now? If so it runs nizho-screen-saver-view,
//! ends it when a lock, a video, a capture or meeting mode arrives, and afterwards gives the
//! keyboard back to the window that had it. Nothing of it runs while the saver is not showing.
//!
//! It only reads what other programs publish; it never keeps the screen on and never locks.
//! A question that gets an error, or no answer within 2 s, means "do not show".
//!
//! `--preview`        the same, and the view ignores pointer movement for its first second.
//! `--restore-focus`  only gives the keyboard back, if a run that died left that undone
//!                    (the unit's ExecStopPost).
//!
//! Exit codes: 0 shown, 3 no graphics card to draw with, 4 not shown (something is in the way).

mod gpu;
mod graph;
mod state;

use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Duration;

use futures_util::StreamExt;
use nizho_shell_common::bus::answers;
use state::{Answer, Showing, Start};
use tokio::process::{Child, Command};
use tokio::signal::unix::{signal, SignalKind};
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};
use zbus::{Connection, MatchRule, MessageStream};

const NAME: &str = "org.nizho.ScreenSaver.Saver";
const OBJECT: &str = "/org/nizho/ScreenSaver";
const LIMIT: Duration = Duration::from_secs(2);
const EVERY: Duration = Duration::from_millis(500);
/// The view's way out: 0.2 s for the picture, and after a key it holds the keyboard for up to 3 s from that key,
/// so that a password typed by habit does not run on into the window underneath.
const WAY_OUT: Duration = Duration::from_millis(3500);
/// KWin must have dropped the saver's surfaces before the keyboard is given back.
const SETTLE: Duration = Duration::from_millis(200);
const EGL_VENDORS: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";
const MESA_EGL: &str = "/usr/share/glvnd/egl_vendor.d/50_mesa.json";

fn path_from(variable: &str, or: &str) -> PathBuf {
    std::env::var_os(variable).map_or_else(|| or.into(), PathBuf::from)
}

/// What a script in KWin says, and who sent it.
struct Report {
    from: Option<zbus::names::OwnedUniqueName>,
    full_screen: bool,
    active: String,
}

/// The scripts in KWin answer through this.
struct Probe(mpsc::UnboundedSender<Report>);

#[zbus::interface(name = "org.nizho.ScreenSaver.Probe")]
impl Probe {
    fn report(&self, #[zbus(header)] header: zbus::message::Header<'_>, full_screen: bool, active: String) {
        let from = header.sender().map(|s| s.to_owned().into());
        let _ = self.0.send(Report { from, full_screen, active });
    }
}

struct Desktop {
    conn: Connection,
    reports: mpsc::UnboundedReceiver<Report>,
}

impl Desktop {
    /// `None` when another saver is running (or there is no bus).
    async fn connect() -> Option<Desktop> {
        let conn = timeout(LIMIT, Connection::session()).await.ok()?.ok()?;
        let (send, reports) = mpsc::unbounded_channel();
        conn.object_server().at(OBJECT, Probe(send)).await.ok()?;
        timeout(LIMIT, answers(&conn)).await.ok()?.ok()?;
        let flags = zbus::fdo::RequestNameFlags::DoNotQueue.into();
        match conn.request_name_with_flags(NAME, flags).await {
            Ok(zbus::fdo::RequestNameReply::PrimaryOwner) => Some(Desktop { conn, reports }),
            _ => None,
        }
    }

    /// Loads a script into KWin, runs it, and returns what KWin, and nobody else, reports.
    async fn script(&mut self, file: &Path) -> Option<(bool, String)> {
        const PLUGIN: &str = "nizho-screen-saver";
        while self.reports.try_recv().is_ok() {}
        let file = file.to_str()?.to_string();
        let kwin = |method: &'static str| {
            zbus::message::Message::method_call("/Scripting", method)
                .and_then(|m| m.destination("org.kde.KWin"))
                .and_then(|m| m.interface("org.kde.kwin.Scripting"))
        };
        let answer = timeout(LIMIT, async {
            let bus = zbus::fdo::DBusProxy::new(&self.conn).await.ok()?;
            let owner = bus.get_name_owner("org.kde.KWin".try_into().ok()?).await.ok()?;
            let unload = kwin("unloadScript").ok()?.build(&(PLUGIN,)).ok()?;
            let _ = self.call(unload).await;
            let load = kwin("loadScript").ok()?.build(&(file.as_str(), PLUGIN)).ok()?;
            self.call(load).await?;
            let start = kwin("start").ok()?.build(&()).ok()?;
            self.call(start).await?;
            loop {
                let report = self.reports.recv().await?;
                if report.from.as_ref() == Some(&owner) {
                    return Some((report.full_screen, report.active));
                }
            }
        })
        .await
        .ok()
        .flatten();
        if let Ok(unload) = kwin("unloadScript").and_then(|m| m.build(&(PLUGIN,))) {
            let _ = timeout(LIMIT, self.call(unload)).await;
        }
        answer
    }

    /// Sends a method call and waits for its reply; `None` on an error reply.
    async fn call(&self, message: zbus::Message) -> Option<zbus::Message> {
        let serial = message.primary_header().serial_num();
        let mut replies = MessageStream::from(&self.conn);
        self.conn.send(&message).await.ok()?;
        while let Some(Ok(reply)) = replies.next().await {
            if reply.header().reply_serial() == Some(serial) {
                return (reply.message_type() == zbus::message::Type::MethodReturn).then_some(reply);
            }
        }
        None
    }
}

async fn locked(conn: &Connection) -> Answer {
    ask(conn, "org.freedesktop.ScreenSaver", "/ScreenSaver", "org.freedesktop.ScreenSaver", "GetActive", None).await
}

/// PowerDevil's "keep the screen as it is" (type 4): video players, calls, ScreenSaver.Inhibit.
async fn inhibited(conn: &Connection) -> Answer {
    const AGENT: &str = "org.kde.Solid.PowerManagement.PolicyAgent";
    ask(conn, AGENT, "/org/kde/Solid/PowerManagement/PolicyAgent", AGENT, "HasInhibition", Some(4)).await
}

/// A method that answers yes or no.
async fn ask(conn: &Connection, to: &str, path: &str, interface: &str, method: &str, argument: Option<u32>) -> Answer {
    let reply = timeout(LIMIT, async {
        match argument {
            Some(n) => conn.call_method(Some(to), path, Some(interface), method, &(n,)).await,
            None => conn.call_method(Some(to), path, Some(interface), method, &()).await,
        }
    });
    reply.await.ok()?.ok()?.body().deserialize::<bool>().ok()
}

async fn meeting(conn: &Connection) -> Answer {
    timeout(LIMIT, async {
        let bus = zbus::fdo::DBusProxy::new(conn).await.ok()?;
        bus.name_has_owner("org.nizho.Meeting1".try_into().ok()?).await.ok()
    })
    .await
    .ok()?
}

/// Is Phone Transfer showing its code or sending? Its window says so as GTK's "Busy"; it is never started by asking.
async fn transfer(conn: &Connection) -> Answer {
    const APP: &str = "org.nizho.send";
    timeout(LIMIT, async {
        let bus = zbus::fdo::DBusProxy::new(conn).await.ok()?;
        if !bus.name_has_owner(APP.try_into().ok()?).await.ok()? {
            return Some(false);
        }
        let get = conn.call_method(Some(APP), "/org/nizho/send", Some("org.freedesktop.DBus.Properties"), "Get", &("org.gtk.Application", "Busy"));
        get.await.ok()?.body().deserialize::<zbus::zvariant::Value>().ok()?.downcast::<bool>().ok()
    })
    .await
    .ok()?
}

/// Is a program using the microphone, the camera or the screen? Asked of PipeWire, so it does not
/// depend on the privacy dots being on.
async fn captured() -> Answer {
    let dump = Command::new("pw-dump").stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true).output();
    let out = timeout(LIMIT, dump).await.ok()?.ok()?;
    if !out.status.success() {
        return None;
    }
    let graph: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    if !graph.is_array() {
        return None;
    }
    let exe = |pid: u32| std::fs::read_link(format!("/proc/{pid}/exe")).ok().and_then(|p| p.to_str().map(String::from));
    Some(!nizho_sensors::find_uses(&graph, &exe).is_empty())
}

/// Reduce motion, from the person's kdeglobals or, when that does not say, the system's.
fn reduce_motion() -> Answer {
    let home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    let system = std::env::var("XDG_CONFIG_DIRS").unwrap_or_else(|_| "/etc/xdg".into());
    for dir in std::iter::once(home).chain(system.split(':').filter(|d| !d.is_empty()).map(PathBuf::from)) {
        match std::fs::read_to_string(dir.join("kdeglobals")) {
            Ok(text) => {
                if let Some(reduced) = state::reduced_motion(&text) {
                    return Some(reduced);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    Some(false)
}

fn runtime(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(name))
}

/// Where the id of the window that had the keyboard waits until it is given back.
fn record() -> Option<PathBuf> {
    runtime("nizho-screen-saver.focus")
}

/// Gives the keyboard back to the recorded window, if that is still right, and forgets it.
async fn give_back(desktop: &mut Desktop, lock_seen: bool) {
    let Some(file) = record() else { return };
    let Ok(text) = std::fs::read_to_string(&file) else { return };
    let _ = std::fs::remove_file(&file);
    let Some(id) = state::window_id(text.trim()) else { return };
    if !state::may_give_back(locked(&desktop.conn).await, lock_seen) {
        return;
    }
    // A window that has gone, is minimised or is on another desktop is left alone: KWin's choice.
    let script = format!(
        r#"for (const w of workspace.windowList()) {{
    if (String(w.internalId) === "{id}" && !w.minimized && (w.onAllDesktops || w.desktops.indexOf(workspace.currentDesktop) >= 0)) {{
        workspace.activeWindow = w;
        break;
    }}
}}
callDBus("{NAME}", "{OBJECT}", "org.nizho.ScreenSaver.Probe", "Report", false, "");
"#
    );
    let Some(path) = runtime("nizho-screen-saver.js") else { return };
    if std::fs::write(&path, script).is_ok() {
        desktop.script(&path).await;
        let _ = std::fs::remove_file(&path);
    }
}

/// The view, told to die with us, and kept to the card KWin draws with.
async fn start_view(preview: bool) -> Option<Child> {
    let mut view = Command::new(path_from("NIZHO_SAVER_VIEW", "/usr/libexec/nizho-screen-saver-view"));
    if preview {
        view.arg("--preview");
    }
    let driver = timeout(LIMIT, tokio::task::spawn_blocking(gpu::compositor_driver)).await.ok().and_then(Result::ok).flatten();
    if state::keep_to_mesa(driver.as_deref()) && std::env::var_os(EGL_VENDORS).is_none() && Path::new(MESA_EGL).exists() {
        view.env(EGL_VENDORS, MESA_EGL);
    }
    // SAFETY: prctl is async-signal-safe and touches only the child.
    unsafe {
        view.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    view.kill_on_drop(true).spawn().ok()
}

/// The two signals of the lock screen.
struct Locks {
    active: MessageStream,
    about: MessageStream,
}

impl Locks {
    /// Waits until the screen is being locked.
    async fn next(&mut self) {
        loop {
            tokio::select! {
                Some(_) = self.about.next() => return,
                Some(Ok(signal)) = self.active.next() => {
                    if signal.body().deserialize::<bool>().unwrap_or(true) {
                        return;
                    }
                }
                else => std::future::pending().await,
            }
        }
    }
}

fn tell(view: &Child, signal: libc::c_int) {
    if let Some(pid) = view.id() {
        // SAFETY: the id of our own child, which has not been waited for.
        unsafe { libc::kill(pid as libc::pid_t, signal) };
    }
}

/// Ends the view at once, for a lock.
async fn end_now(view: &mut Child) -> Option<i32> {
    tell(view, libc::SIGTERM);
    if timeout(Duration::from_millis(500), view.wait()).await.is_err() {
        let _ = view.kill().await;
    }
    None
}

/// Lets the view fade out and hold the keyboard for as long as it needs, but not over a lock: true if one came.
async fn end(view: &mut Child, locks: &mut Locks) -> bool {
    tell(view, libc::SIGUSR1);
    tokio::select! {
        left = timeout(WAY_OUT, view.wait()) => {
            if left.is_err() {
                let _ = view.kill().await;
            }
            false
        }
        _ = locks.next() => {
            end_now(view).await;
            true
        }
    }
}

async fn signals(conn: &Connection, interface: &str, member: &str) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(interface.to_string())?
        .member(member.to_string())?
        .build();
    MessageStream::for_match_rule(rule, conn, None).await
}

async fn run(preview: bool) -> u8 {
    let (Ok(mut term), Ok(mut int)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) else { return 1 };
    let Some(mut desktop) = Desktop::connect().await else { return 4 };
    let conn = desktop.conn.clone();
    // Listen before asking, so a lock between the two is not missed.
    let (Ok(active), Ok(about)) = (
        signals(&conn, "org.freedesktop.ScreenSaver", "ActiveChanged").await,
        signals(&conn, "org.kde.screensaver", "AboutToLock").await,
    ) else {
        return 4;
    };
    let mut locks = Locks { active, about };

    let fullscreen = path_from("NIZHO_SAVER_SCRIPT", "/usr/share/nizho/screen-saver/fullscreen.js");
    let answers = async { tokio::join!(locked(&conn), inhibited(&conn), captured(), meeting(&conn), transfer(&conn), desktop.script(&fullscreen)) };
    // Stopped while still asking: the person is back, so nothing is shown.
    let (l, i, c, m, t, probe) = tokio::select! {
        answers = answers => answers,
        _ = term.recv() => return 0,
        _ = int.recv() => return 0,
    };
    let start = Start {
        locked: l,
        reduce_motion: reduce_motion(),
        inhibited: i,
        captured: c,
        meeting: m,
        full_screen: probe.as_ref().map(|p| p.0),
        transfer: t,
    };
    if let Some(reason) = start.blocked() {
        eprintln!("nizho-screen-saver: not shown: {reason}");
        return 4;
    }

    let Some(file) = record() else { return 4 };
    let _ = std::fs::write(&file, probe.map(|p| p.1).unwrap_or_default());
    let Some(mut view) = start_view(preview).await else {
        let _ = std::fs::remove_file(&file);
        eprintln!("nizho-screen-saver: the view could not be started");
        return 1;
    };

    // The slower questions run beside the signals, so a lock is heard at once.
    let (send, mut answers) = mpsc::channel(1);
    let asking = conn.clone();
    let mut graph = graph::Graph::watch(Path::new("pw-dump"));
    let poll = tokio::spawn(async move {
        loop {
            // A change in PipeWire's graph is asked about at once, but not more than ten times a second.
            sleep(EVERY / 5).await;
            tokio::select! {
                _ = sleep(EVERY - EVERY / 5) => {}
                _ = graph.news() => {}
            }
            let (l, i, c, m) = tokio::join!(locked(&asking), inhibited(&asking), graph.captured(captured), meeting(&asking));
            if send.send(Showing { locked: l, inhibited: i, captured: c, meeting: m }).await.is_err() {
                break;
            }
        }
    });

    let mut lock_seen = false;
    let code = loop {
        tokio::select! {
            status = view.wait() => break status.ok().and_then(|s| s.code()),
            _ = async { tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} } } => {
                lock_seen = end(&mut view, &mut locks).await;
                break None;
            }
            _ = locks.next() => {
                lock_seen = true;
                break end_now(&mut view).await;
            }
            Some(answer) = answers.recv() => {
                if let Some(reason) = answer.ends() {
                    eprintln!("nizho-screen-saver: ended: {reason}");
                    if answer.locked != Some(false) {
                        lock_seen = true;
                        break end_now(&mut view).await;
                    }
                    lock_seen = end(&mut view, &mut locks).await;
                    break None;
                }
            }
        }
    };
    poll.abort();

    sleep(SETTLE).await;
    give_back(&mut desktop, lock_seen).await;
    state::exit_code(code)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return ExitCode::from(1) };
    let code = runtime.block_on(async {
        match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            [] => run(false).await,
            ["--preview"] => run(true).await,
            ["--restore-focus"] => {
                // While another saver shows, the record is its own.
                if let Some(mut desktop) = Desktop::connect().await {
                    give_back(&mut desktop, false).await;
                }
                0
            }
            _ => {
                eprintln!("usage: nizho-screen-saver [--preview | --restore-focus]");
                2
            }
        }
    });
    ExitCode::from(code)
}
