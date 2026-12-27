//! One code: the listening socket, the port helper (root, through pkexec) and the page program
//! (inside bubblewrap). One thread owns both programs from start to end, because pkexec and
//! `bwrap --die-with-parent` end with the thread that started them. When the window dies the kernel
//! closes our ends, and both notice.
//!
//! The Quick Share way (`quick`) has the same thread, helper and events with other programs.

use crate::screen::Event;
use crate::way::Way;
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, Shutdown};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(feature = "quick-share")]
mod quick;

const PORTS: (u16, u16) = (32768, 60999);
/// How long the helper has to say "open".
pub const HELPER_WAIT: Duration = Duration::from_secs(15);
/// How long the page has to say it is ready.
const PAGE_WAIT: Duration = Duration::from_secs(10);

/// The preview, made on another thread: not there yet, or there (possibly none).
#[derive(Default)]
pub struct Preview {
    made: Mutex<Option<Option<Arc<Vec<u8>>>>>,
    ready: Condvar,
}

impl Preview {
    pub fn set(&self, preview: Option<Arc<Vec<u8>>>) {
        *lock(&self.made) = Some(preview);
        self.ready.notify_all();
    }

    fn wait(&self, at_most: Duration) -> Option<Arc<Vec<u8>>> {
        let made = lock(&self.made);
        let (made, _) = self.ready.wait_timeout_while(made, at_most, |m| m.is_none()).unwrap_or_else(|e| e.into_inner());
        made.clone().flatten()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Config {
    /// The port helper and its first arguments; the interface, address and port follow.
    pub helper: Vec<OsString>,
    pub way: Way,
    /// bubblewrap and the program of that way; what is particular to one run follows.
    pub program: Vec<OsString>,
    pub interface: String,
    pub address: Ipv4Addr,
    pub file: Arc<File>,
    pub name: String,
    pub kind: String,
    pub mime: String,
    pub size: u64,
    pub preview: Arc<Preview>,
    pub seconds: u64,
    pub helper_wait: Duration,
}

/// `pkexec /usr/libexec/nizho-send-port`.
pub fn helper_command() -> Vec<OsString> {
    ["/usr/bin/pkexec", "/usr/libexec/nizho-send-port"].map(OsString::from).to_vec()
}

/// The command at the top of the page program's main.rs. `program` replaces the installed page
/// program in debug builds' tests; bubblewrap itself cannot be left out.
pub fn page_command(program: Option<OsString>) -> Vec<OsString> {
    let mut command: Vec<OsString> = ["/usr/bin/bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--clearenv",
        "--cap-drop", "ALL", "--ro-bind", "/usr", "/usr", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64"]
        .map(OsString::from)
        .to_vec();
    match program {
        Some(program) => command.extend(["--ro-bind".into(), program, "/nizho-send-page".into(), "--".into(), "/nizho-send-page".into()]),
        None => command.extend(["--".into(), "/usr/libexec/nizho-send-page".into()]),
    }
    command
}

/// The same for the Quick Share program; empty in a window built without that way.
#[cfg_attr(not(feature = "quick-share"), allow(unused_variables))]
pub fn quick_command(program: Option<OsString>) -> Vec<OsString> {
    #[cfg(feature = "quick-share")]
    return nizho_send_quick::launch::command(program);
    #[cfg(not(feature = "quick-share"))]
    Vec::new()
}

#[derive(Default)]
struct Running {
    control: Option<UnixStream>,
    #[cfg(feature = "quick-share")]
    quick: quick::Running,
    /// Held open for as long as the port should be.
    helper_stdin: Option<ChildStdin>,
    ended: bool,
}

pub struct Session {
    way: Way,
    running: Arc<Mutex<Running>>,
    thread: Option<JoinHandle<()>>,
}

impl Session {
    /// `previous` is ended and waited for first: the helper opens one port at a time. Events arrive
    /// on the session's thread; the last one is `Event::Gone`, when nothing is left running.
    pub fn start(config: Config, previous: Option<Session>, mut send: impl FnMut(Event) + Send + 'static) -> Session {
        let running = Arc::new(Mutex::new(Running::default()));
        let (shared, way) = (running.clone(), config.way);
        let thread = thread::spawn(move || {
            if let Some(previous) = previous {
                previous.join();
            }
            match way {
                Way::Browser => run(config, &shared, &mut send),
                #[cfg(feature = "quick-share")]
                Way::QuickShare => quick::run(config, &shared, &mut send),
                #[cfg(not(feature = "quick-share"))]
                Way::QuickShare => send(Event::PortFailed),
            }
            send(Event::Gone);
        });
        Session { way, running, thread: Some(thread) }
    }

    fn tell(&self, message: Value) {
        if let Some(control) = lock(&self.running).control.as_mut() {
            let _ = control.write_all(format!("{message}\n").as_bytes());
        }
    }

    pub fn choose(&self, number: u16) {
        #[cfg(feature = "quick-share")]
        lock(&self.running).quick.choose(number);
        self.tell(json!({"choose": number}));
    }

    /// The page and the port stay for the page's 15 seconds. Quick Share has nobody else to tell and ends.
    pub fn stop(&self) {
        if self.way == Way::QuickShare {
            return self.end();
        }
        self.tell(json!({"stop": true}));
    }

    /// Close the page and the port now. Does not wait.
    pub fn end(&self) {
        let mut running = lock(&self.running);
        running.ended = true;
        running.helper_stdin = None;
        if let Some(control) = &running.control {
            let _ = control.shutdown(Shutdown::Both);
        }
        #[cfg(feature = "quick-share")]
        running.quick.end();
    }

    /// Both programs are gone and the thread is done.
    pub fn finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// `end`, and wait until both programs are gone.
    pub fn join(mut self) {
        self.end();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// An IPv4 socket listening on one address of one interface, on a random port.
pub fn listen(interface: &str, address: Ipv4Addr) -> io::Result<(OwnedFd, u16)> {
    // SAFETY: plain socket calls on a descriptor this function owns; every pointer is to a local of
    // the length given.
    unsafe {
        let fd = libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let socket = OwnedFd::from_raw_fd(fd);
        if libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_BINDTODEVICE, interface.as_ptr().cast(), interface.len() as libc::socklen_t) < 0 {
            return Err(io::Error::last_os_error());
        }
        let span = u32::from(PORTS.1 - PORTS.0) + 1;
        for _ in 0..100 {
            let mut random = 0u32;
            if libc::getrandom((&mut random as *mut u32).cast(), 4, 0) != 4 {
                return Err(io::Error::last_os_error());
            }
            let port = PORTS.0 + (random % span) as u16;
            let mut at: libc::sockaddr_in = std::mem::zeroed();
            at.sin_family = libc::AF_INET as libc::sa_family_t;
            at.sin_port = port.to_be();
            at.sin_addr.s_addr = u32::from(address).to_be();
            let length = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
            if libc::bind(fd, (&at as *const libc::sockaddr_in).cast(), length) == 0 {
                if libc::listen(fd, 64) < 0 {
                    return Err(io::Error::last_os_error());
                }
                return Ok((socket, port));
            }
            if io::Error::last_os_error().raw_os_error() != Some(libc::EADDRINUSE) {
                return Err(io::Error::last_os_error());
            }
        }
        Err(io::Error::new(io::ErrorKind::AddrInUse, "no free port"))
    }
}

/// Only stdin, stdout, stderr and `keep` cross exec, whatever else this process has open.
fn only(command: &mut Command, keep: Vec<RawFd>) {
    // SAFETY: close_range and fcntl are safe to call between fork and exec, and nothing allocates.
    unsafe {
        command.pre_exec(move || {
            if libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) < 0 {
                return Err(io::Error::last_os_error());
            }
            for fd in &keep {
                if libc::fcntl(*fd, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
}

/// The preview as a read-only descriptor to a file that is only in memory.
fn in_memory(bytes: &[u8]) -> io::Result<File> {
    // SAFETY: the name is a C string; the descriptor is owned by the File at once.
    let fd = unsafe { libc::memfd_create(c"nizho-send-preview".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new descriptor.
    let mut writable = unsafe { File::from_raw_fd(fd) };
    writable.write_all(bytes)?;
    File::open(format!("/proc/self/fd/{fd}"))
}

fn run(config: Config, running: &Mutex<Running>, send: &mut impl FnMut(Event)) {
    if lock(running).ended {
        return;
    }
    let mut helper = None;
    let mut page = None;
    if let Err(why) = serve(&config, running, send, &mut helper, &mut page) {
        if !lock(running).ended {
            eprintln!("nizho-send: {why}");
            send(Event::PortFailed);
        }
    }
    // The page first, then the port.
    if let Some(control) = lock(running).control.take() {
        let _ = control.shutdown(Shutdown::Both);
    }
    finish(page, Duration::from_secs(2));
    lock(running).helper_stdin = None;
    finish(helper, Duration::from_secs(5));
}

/// Wait for a program that has been told to go, and end it if it does not.
fn finish(child: Option<Child>, at_most: Duration) {
    let Some(mut child) = child else { return };
    let until = Instant::now() + at_most;
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn command(parts: &[OsString]) -> io::Result<Command> {
    let (program, args) = parts.split_first().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command"))?;
    let mut command = Command::new(program);
    command.args(args).current_dir("/");
    Ok(command)
}

/// Has the helper open the port and waits until it has. What comes back ends when the helper does. None: the
/// session was ended meanwhile.
fn open_port(
    config: &Config,
    address: Ipv4Addr,
    port: u16,
    running: &Mutex<Running>,
    helper: &mut Option<Child>,
) -> Result<Option<UnixStream>, String> {
    let mut opening = command(&config.helper).map_err(|e| e.to_string())?;
    opening.arg(&config.interface).arg(address.to_string()).arg(port.to_string());
    opening.stdin(Stdio::piped()).stdout(Stdio::piped());
    only(&mut opening, Vec::new());
    let child = helper.insert(opening.spawn().map_err(|e| format!("port helper: {e}"))?);
    let stdout = child.stdout.take().ok_or("port helper: no output")?;
    {
        let mut running = lock(running);
        if running.ended {
            child.stdin = None;
            return Ok(None);
        }
        running.helper_stdin = child.stdin.take();
    }
    let (said, line) = mpsc::channel();
    let (gone, helper_gone) = UnixStream::pair().map_err(|e| e.to_string())?;
    thread::spawn(move || {
        let mut out = BufReader::new(stdout);
        let mut first = String::new();
        let _ = out.read_line(&mut first);
        let _ = said.send(first);
        // It says no more; its output ends with it, and the port with that.
        let _ = io::copy(&mut out, &mut io::sink());
        drop(gone);
    });
    let until = Instant::now() + config.helper_wait;
    loop {
        match line.recv_timeout(Duration::from_millis(100)) {
            Ok(first) if first.trim_end() == "open" => break,
            Ok(_) => return Err("the port helper did not open the port".into()),
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("the port helper did not open the port".into()),
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() >= until => return Err("the port helper did not answer".into()),
            Err(mpsc::RecvTimeoutError::Timeout) if lock(running).ended => return Ok(None),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    Ok(Some(helper_gone))
}

fn serve(
    config: &Config,
    running: &Mutex<Running>,
    send: &mut impl FnMut(Event),
    helper: &mut Option<Child>,
    page: &mut Option<Child>,
) -> Result<(), String> {
    // Before the port opens: a slow picture does not keep it open with nothing behind it.
    let preview = config.preview.wait(Duration::from_secs(10)).and_then(|bytes| in_memory(&bytes).ok());
    if lock(running).ended {
        return Ok(());
    }
    let (listener, port) = listen(&config.interface, config.address).map_err(|e| format!("cannot listen: {e}"))?;

    let Some(helper_gone) = open_port(config, config.address, port, running, helper)? else { return Ok(()) };

    let (ours, theirs) = UnixStream::pair().map_err(|e| e.to_string())?;
    let mut serving = command(&config.program).map_err(|e| e.to_string())?;
    serving.arg(theirs.as_raw_fd().to_string()).stdin(Stdio::null()).stdout(Stdio::null());
    let mut keep = vec![theirs.as_raw_fd(), listener.as_raw_fd(), config.file.as_raw_fd()];
    let mut entry = json!({"fd": config.file.as_raw_fd(), "name": config.name, "type": config.kind,
        "mime": config.mime, "size": config.size});
    if let Some(preview) = &preview {
        keep.push(preview.as_raw_fd());
        entry["preview"] = json!(preview.as_raw_fd());
    }
    only(&mut serving, keep);
    *page = Some(serving.spawn().map_err(|e| format!("page: {e}"))?);
    drop(theirs);
    let setup = json!({"listen": listener.as_raw_fd(), "seconds": config.seconds, "limit": crate::screen::LIMIT, "files": [entry]});
    let reading = ours.try_clone().map_err(|e| e.to_string())?;
    reading.set_read_timeout(Some(PAGE_WAIT)).map_err(|e| e.to_string())?;
    let mut writing = ours.try_clone().map_err(|e| e.to_string())?;
    {
        let mut running = lock(running);
        if running.ended {
            return Ok(());
        }
        running.control = Some(ours);
    }
    // A page that has already died is noticed below.
    let _ = writing.write_all(format!("{setup}\n").as_bytes());
    // The page has its own copy now; ours would keep the port answering after it has gone.
    drop(listener);

    // A code whose port is closed is not left on the screen: the page ends with the helper.
    let watched = reading.try_clone().map_err(|e| e.to_string())?;
    thread::spawn(move || {
        let _ = io::copy(&mut &helper_gone, &mut io::sink());
        let _ = watched.shutdown(Shutdown::Both);
    });
    let mut lines = BufReader::new(reading);
    let mut ready = false;
    let mut line = String::new();
    loop {
        line.clear();
        match lines.read_line(&mut line) {
            Ok(0) | Err(_) if !ready => return Err("the page did not start".into()),
            Ok(0) | Err(_) => return Ok(()),
            Ok(_) => {}
        }
        match event(&line, config.address, port) {
            Some(e @ Event::Ready { .. }) if !ready => {
                ready = true;
                lines.get_ref().set_read_timeout(None).map_err(|e| e.to_string())?;
                send(e);
            }
            Some(e) if ready => send(e),
            None if ready => {}
            // Not its content: the first line carries the key.
            _ => return Err("unexpected first line from the page".into()),
        }
    }
}

/// One line of the page's protocol.
pub fn event(line: &str, address: Ipv4Addr, port: u16) -> Option<Event> {
    let v: Value = serde_json::from_str(line).ok()?;
    let number = |value: &Value| value.as_u64().and_then(|n| u8::try_from(n).ok()).map(u16::from);
    let sent = || v["sent"].as_u64().unwrap_or(0);
    Some(match v["event"].as_str()? {
        "ready" => {
            // "/#" and the 20 letters of the key. The phone's browser keeps what follows # to itself.
            let path = v["path"].as_str()?;
            let key = path.strip_prefix("/#")?;
            if key.len() != 20 || !key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) {
                return None;
            }
            Event::Ready { url: format!("http://{address}:{port}{path}") }
        }
        "numbers" => Event::Numbers {
            numbers: v["numbers"].as_array()?.iter().map(number).collect::<Option<_>>()?,
            phones: v["phones"].as_u64().and_then(|n| u8::try_from(n).ok())?,
        },
        "approved" => Event::Approved(number(&v["number"])?),
        "sending" => Event::Sending { sent: sent() },
        "broken" => Event::Broken { sent: sent() },
        "end" => Event::End { reason: v["reason"].as_str()?.to_string(), sent: sent() },
        // "sent" for one file: the "end" that follows says the same.
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_lines() {
        let ip = Ipv4Addr::new(10, 0, 0, 2);
        assert_eq!(event(r#"{"event":"ready","path":"/#k7qm4xpt9wrd5hcv3tnk"}"#, ip, 40000),
            Some(Event::Ready { url: "http://10.0.0.2:40000/#k7qm4xpt9wrd5hcv3tnk".into() }));
        assert_eq!(event(r#"{"event":"ready","path":"/k7qm4xpt"}"#, ip, 1), None, "a code without a key is not shown");
        assert_eq!(event(r#"{"event":"ready","path":"/a b"}"#, ip, 1), None);
        assert_eq!(event(r#"{"event":"numbers","numbers":[12,47,83],"phones":2}"#, ip, 1),
            Some(Event::Numbers { numbers: vec![12, 47, 83], phones: 2 }));
        assert_eq!(event(r#"{"event":"end","reason":"sent","sent":5}"#, ip, 1), Some(Event::End { reason: "sent".into(), sent: 5 }));
        assert_eq!(event("nonsense", ip, 1), None);
    }

    #[test]
    fn the_port_is_in_range_and_on_the_given_address() {
        for _ in 0..20 {
            let (socket, port) = listen("lo", Ipv4Addr::LOCALHOST).unwrap();
            assert!((PORTS.0..=PORTS.1).contains(&port), "{port}");
            let listener = std::net::TcpListener::from(socket);
            assert_eq!(listener.local_addr().unwrap().to_string(), format!("127.0.0.1:{port}"));
        }
        assert!(listen("no-such-if", Ipv4Addr::LOCALHOST).is_err());
    }
}
