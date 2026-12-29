//! One thread and one poll() loop over the control descriptor, the listening socket and at most
//! eight connections. Nothing is shared between threads, so a choice made on the computer holds for
//! every request after it, and stopping cuts every download at once.

use crate::{nz, page, sandbox, text};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::process::exit;
use std::time::{Duration, Instant};

const MAX_CONNECTIONS: usize = 8;
const MAX_PER_PHONE: usize = 4;
const MAX_HEAD: usize = 8192;
const MAX_PHONES: usize = 3;
const WRONG_PER_SECOND: usize = 10;
/// New connections taken before the others are looked at again.
const ACCEPTS_PER_TURN: usize = 64;
const CHUNK: usize = nz::CHUNK;
/// Salts remembered for one phone, and for first messages. Past this, nothing more is accepted.
const MAX_SALTS: usize = 4096;
/// How much one connection may write before the others get their turn.
const TURN: usize = 1024 * 1024;

struct Times {
    head: Duration,
    stall: Duration,
    retry: Duration,
    linger: Duration,
    hold: Duration,
    /// How long a reset after the last byte waits for the page's sealed "arrived". The page sends
    /// it at once on a new connection and tries again every 1.5 s: this covers three tries.
    grace: Duration,
}

struct Shared {
    fd: RawFd,
    name: String,
    kind: String,
    mime: String,
    size: u64,
    modified: (i64, i64),
    preview: Option<(Vec<u8>, &'static str)>,
    done: bool,
}

struct Phone {
    ip: Ipv4Addr,
    /// The key agreed with this phone's page, and the address that follows from it.
    key: [u8; 32],
    sid: String,
    /// Each sealed question is accepted once.
    salts: HashSet<[u8; 16]>,
    number: u8,
}

/// One try at sending a file. "Sent" is said only when every byte went out and the phone's page
/// said, sealed, that the whole file arrived unchanged.
struct Attempt {
    file: usize,
    fsalt: [u8; 16],
    delivered: bool,
    arrived: bool,
    until: Option<Instant>,
    /// Every byte was handed to the network and the connection was then reset: how much the
    /// "broken" line says if the phone's page does not say "arrived" in time.
    reset: Option<u64>,
}

struct Held {
    phone: usize,
    salt: [u8; 16],
    /// What the page shows now; it is answered when that is no longer right.
    have: String,
}

struct Download {
    file: usize,
    /// Bytes read from the file so far.
    offset: u64,
    stream: nz::Stream,
    fsalt: [u8; 16],
    /// The last chunk has been made.
    last: bool,
    /// The encrypted chunk on its way out.
    chunk: Vec<u8>,
    written: usize,
    progress: Instant,
    queued: i32,
}

struct Conn {
    sock: TcpStream,
    ip: Ipv4Addr,
    since: Instant,
    input: Vec<u8>,
    reading: bool,
    out: Vec<u8>,
    sent: usize,
    download: Option<Download>,
    /// The phone this request is being held for, until there is something to tell it.
    held: Option<Held>,
    /// Set once everything is written and our side is shut.
    closing: Option<Instant>,
    peer_closed: bool,
    /// This connection has sent something sealed with the key in the code, or with a session made from it.
    keyed: bool,
}

enum Step {
    Keep,
    Close,
    Complete,
    Broken,
    Stalled,
    Changed,
    Unreadable,
}

struct Server {
    control: RawFd,
    control_input: Vec<u8>,
    listener: TcpListener,
    host: String,
    /// The 20 letters in the code on the screen. They never travel.
    key: String,
    id: String,
    hello_salts: HashSet<[u8; 16]>,
    attempts: Vec<Attempt>,
    limit: u64,
    files: Vec<Shared>,
    phones: Vec<Phone>,
    numbers: Vec<u8>,
    approved: Option<usize>,
    conns: Vec<Conn>,
    wrong: Vec<Instant>,
    seconds: u64,
    /// On the clock that runs during sleep.
    deadline: Duration,
    retry_until: Option<Instant>,
    reported: Instant,
    last_sent: u64,
    /// Whether any byte of a file has been handed to the network.
    went: bool,
    /// Why it is over, and until when pages are still answered.
    over: Option<(&'static str, Instant)>,
    times: Times,
}

/// `Instant` stops while the computer sleeps; the 10 minutes must not.
fn since_boot() -> Duration {
    // SAFETY: clock_gettime fills the struct.
    let t = unsafe {
        let mut t: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t);
        t
    };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: plain fcntl on a descriptor number; a bad one gives an error.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

// read() and write() only: the system call filter refuses send().
fn read(fd: RawFd, buf: &mut [u8]) -> io::Result<usize> {
    // SAFETY: the pointer and length describe `buf`.
    let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
}

fn write(fd: RawFd, buf: &[u8]) -> io::Result<usize> {
    // SAFETY: the pointer and length describe `buf`.
    let n = unsafe { libc::write(fd, buf.as_ptr().cast(), buf.len()) };
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
}

/// Bytes written that the phone has not acknowledged.
fn queued(fd: RawFd) -> i32 {
    let mut n: libc::c_int = 0;
    // SAFETY: TIOCOUTQ (SIOCOUTQ) writes one int.
    if unsafe { libc::ioctl(fd, libc::TIOCOUTQ, &mut n) } < 0 { i32::MAX } else { n }
}

fn reset(sock: &TcpStream) {
    let linger = libc::linger { l_onoff: 1, l_linger: 0 };
    // SAFETY: the option value is a linger struct of the given length.
    unsafe {
        libc::setsockopt(sock.as_raw_fd(), libc::SOL_SOCKET, libc::SO_LINGER,
            (&linger as *const libc::linger).cast(), std::mem::size_of::<libc::linger>() as libc::socklen_t);
    }
}

fn stat(fd: RawFd) -> io::Result<libc::stat> {
    // SAFETY: fstat fills the struct or fails.
    unsafe {
        let mut st: libc::stat = std::mem::zeroed();
        if libc::fstat(fd, &mut st) < 0 { Err(io::Error::last_os_error()) } else { Ok(st) }
    }
}

fn pread(fd: RawFd, buf: &mut [u8], offset: u64) -> io::Result<usize> {
    // SAFETY: the pointer and length describe `buf`.
    let n = unsafe { libc::pread(fd, buf.as_mut_ptr().cast(), buf.len(), offset as libc::off_t) };
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
}

/// A descriptor from the window: above stderr, a regular file, open for reading only.
fn file_fd(value: &Value) -> Result<(RawFd, libc::stat), String> {
    let fd = value.as_i64().filter(|fd| (3..=4096).contains(fd)).ok_or("bad file descriptor")? as RawFd;
    let st = stat(fd).map_err(|e| format!("file descriptor {fd}: {e}"))?;
    // SAFETY: plain fcntl.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if st.st_mode & libc::S_IFMT != libc::S_IFREG {
        return Err("not a regular file".into());
    }
    if flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY || flags & libc::O_PATH != 0 {
        return Err("a file is not open read-only".into());
    }
    Ok((fd, st))
}

fn shared(entry: &Value) -> Result<Shared, String> {
    let (fd, st) = file_fd(&entry["fd"])?;
    let size = entry["size"].as_u64().ok_or("a file has no size")?;
    // A size that already differs is reported when the phone asks, as a changed file.
    let preview = match entry.get("preview") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let (fd, st) = file_fd(value)?;
            let mut bytes = vec![0; st.st_size.clamp(0, 512 * 1024) as usize];
            let n = pread(fd, &mut bytes, 0).map_err(|e| format!("preview: {e}"))?;
            bytes.truncate(n);
            let mime = if bytes.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
            (st.st_size <= 512 * 1024 && n > 0).then_some((bytes, mime))
        }
    };
    Ok(Shared {
        fd,
        name: text::clean_name(entry["name"].as_str().ok_or("a file has no name")?),
        kind: entry["type"].as_str().unwrap_or("File").chars().filter(|c| !c.is_control()).take(60).collect(),
        mime: text::clean_mime(entry["mime"].as_str().unwrap_or("")),
        size,
        modified: (st.st_mtime, st.st_mtime_nsec),
        preview,
        done: false,
    })
}

/// The first line, read a byte at a time so that nothing after it is swallowed.
fn first_line(fd: RawFd) -> Result<Value, String> {
    let mut line = Vec::new();
    let mut byte = [0u8];
    while line.len() < 1 << 20 {
        match read(fd, &mut byte) {
            Ok(1) if byte[0] == b'\n' => {
                return serde_json::from_slice(&line).map_err(|e| format!("first line: {e}"));
            }
            Ok(1) => line.push(byte[0]),
            Ok(_) => return Err("the window closed before the first line".into()),
            Err(e) => return Err(format!("control descriptor: {e}")),
        }
    }
    Err("first line too long".into())
}

fn listener(value: &Value) -> Result<(TcpListener, String), String> {
    let fd = value.as_i64().filter(|fd| (3..=4096).contains(fd)).ok_or("bad listening descriptor")? as RawFd;
    let mut listening: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: SO_ACCEPTCONN writes one int.
    let ok = unsafe {
        libc::getsockopt(fd, libc::SOL_SOCKET, libc::SO_ACCEPTCONN, (&mut listening as *mut libc::c_int).cast(), &mut len)
    };
    if ok < 0 || listening == 0 {
        return Err("the socket is not listening".into());
    }
    // SAFETY: the descriptor was handed to this process to own.
    let listener = unsafe { TcpListener::from_raw_fd(fd) };
    let address = match listener.local_addr() {
        Ok(SocketAddr::V4(a)) if !a.ip().is_unspecified() => a,
        _ => return Err("the socket must be bound to one IPv4 address".into()),
    };
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    Ok((listener, address.to_string()))
}

pub fn run(control: RawFd, probe: Option<u16>) -> Result<(), String> {
    let setup = first_line(control)?;
    let (listener, host) = listener(&setup["listen"])?;
    let entries = setup["files"].as_array().filter(|f| (1..=1000).contains(&f.len())).ok_or("no files")?;
    let files = entries.iter().map(shared).collect::<Result<Vec<_>, _>>()?;
    let seconds = setup["seconds"].as_u64().unwrap_or(600).clamp(1, 600);
    let mut times = Times {
        head: Duration::from_secs(5),
        stall: Duration::from_secs(60),
        retry: Duration::from_secs(20),
        linger: Duration::from_secs(15),
        hold: Duration::from_secs(25),
        grace: Duration::from_secs(5),
    };
    // Debug builds only, so that the tests need not wait a minute.
    if cfg!(debug_assertions) {
        let test = |key: &str, time: &mut Duration| {
            if let Some(ms) = setup["test"][key].as_u64() {
                *time = Duration::from_millis(ms);
            }
        };
        test("head_ms", &mut times.head);
        test("stall_ms", &mut times.stall);
        test("retry_ms", &mut times.retry);
        test("linger_ms", &mut times.linger);
        test("hold_ms", &mut times.hold);
        test("grace_ms", &mut times.grace);
    }
    sandbox::lock_down()?;
    if let Some(port) = probe {
        report_probe(listener.as_raw_fd(), files[0].fd, port);
        return Ok(());
    }
    let now = Instant::now();
    let key = sandbox::key();
    let mut server = Server {
        control,
        control_input: Vec::new(),
        listener,
        host,
        id: nz::id(key.as_bytes()),
        key,
        hello_salts: HashSet::new(),
        attempts: Vec::new(),
        // The one number lives in the window (`screen::LIMIT`); there is no second copy here.
        limit: setup["limit"].as_u64().ok_or("no limit")?,
        files,
        phones: Vec::new(),
        numbers: Vec::new(),
        approved: None,
        conns: Vec::new(),
        wrong: Vec::new(),
        seconds,
        deadline: since_boot() + Duration::from_secs(seconds),
        retry_until: None,
        reported: now,
        last_sent: 0,
        went: false,
        over: None,
        times,
    };
    // The part after # is the key: the phone's browser keeps it to itself.
    let path = format!("/#{}", server.key);
    server.tell(json!({"event": "ready", "path": path}));
    server.serve()
}

/// Debug builds only: what still works after the lock-down, for the test inside bubblewrap. Each
/// value is true if the thing succeeded.
fn report_probe(listening: RawFd, file: RawFd, port: u16) {
    let passwd = std::fs::File::open("/etc/passwd").is_ok();
    let connect = TcpStream::connect(("127.0.0.1", port)).is_ok();
    // SAFETY: every pointer is to a live, correctly sized local; the forked child only exits.
    unsafe {
        let mut to: libc::sockaddr_in = std::mem::zeroed();
        to.sin_family = libc::AF_INET as libc::sa_family_t;
        to.sin_port = port.to_be();
        to.sin_addr.s_addr = u32::from(Ipv4Addr::LOCALHOST).to_be();
        let length = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
        let to = (&to as *const libc::sockaddr_in).cast::<libc::sockaddr>();
        let flags = libc::fcntl(listening, libc::F_GETFL);
        libc::fcntl(listening, libc::F_SETFL, flags & !libc::O_NONBLOCK);
        // The two ways round an empty network namespace: free the passed socket and connect with it.
        let mut none: libc::sockaddr = std::mem::zeroed();
        none.sa_family = libc::AF_UNSPEC as libc::sa_family_t;
        libc::connect(listening, &none, std::mem::size_of::<libc::sockaddr>() as libc::socklen_t);
        let reuse = libc::connect(listening, to, length) == 0;
        libc::shutdown(listening, libc::SHUT_RDWR);
        let reuse_shutdown = libc::connect(listening, to, length) == 0;
        let fchmod = libc::fchmod(file, 0o666) == 0;
        let fsetxattr = libc::fsetxattr(file, c"user.probe".as_ptr(), b"1".as_ptr().cast(), 1, 0) == 0;
        let ioctl = libc::ioctl(file, libc::FIOCLEX) == 0;
        let unshare = libc::unshare(libc::CLONE_FILES) == 0;
        // Fails either way on this descriptor; what matters is whether the kernel was asked.
        libc::setns(file, 0);
        let setns = io::Error::last_os_error().raw_os_error() != Some(libc::EPERM);
        let child = libc::fork();
        if child == 0 {
            libc::_exit(0);
        }
        let clone = child > 0;
        println!("{}", json!({"passwd": passwd, "connect": connect, "reuse": reuse, "reuse_shutdown": reuse_shutdown,
            "fchmod": fchmod, "fsetxattr": fsetxattr, "ioctl": ioctl, "unshare": unshare, "setns": setns, "clone": clone}));
    }
}

impl Server {
    fn tell(&mut self, event: Value) {
        let line = format!("{event}\n");
        let mut rest = line.as_bytes();
        while !rest.is_empty() {
            match write(self.control, rest) {
                Ok(n) => rest = &rest[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                // No window, no page.
                Err(_) => exit(0),
            }
        }
    }

    fn serve(&mut self) -> Result<(), String> {
        loop {
            let watch = |fd, events| libc::pollfd { fd, events, revents: 0 };
            let mut fds = vec![watch(self.control, libc::POLLIN), watch(self.listener.as_raw_fd(), libc::POLLIN)];
            let mut timeout = 100;
            for c in &self.conns {
                let fd = c.sock.as_raw_fd();
                fds.push(match (c.reading || c.held.is_some(), c.closing) {
                    (true, _) => watch(fd, libc::POLLIN),
                    (false, None) => watch(fd, libc::POLLOUT),
                    // The phone has closed but not yet acknowledged everything: look again soon.
                    (false, Some(_)) if c.peer_closed => {
                        timeout = 10;
                        watch(-1, 0)
                    }
                    (false, Some(_)) => watch(fd, libc::POLLIN),
                });
            }
            // SAFETY: `fds` holds the given number of entries.
            if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) } < 0 {
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::Interrupted {
                    return Err(format!("poll: {e}"));
                }
                continue;
            }
            // The window first: its choice applies to anything that arrived with it.
            if fds[0].revents != 0 {
                self.listen_to_window()?;
            }
            let ready: Vec<(RawFd, i16)> = fds[2..].iter().map(|p| (p.fd, p.revents)).collect();
            self.turn(&ready);
            if fds[1].revents != 0 {
                self.accept();
            }
            self.clock();
        }
    }

    fn listen_to_window(&mut self) -> Result<(), String> {
        let mut buf = [0u8; 4096];
        match read(self.control, &mut buf) {
            Ok(0) => exit(0),
            Ok(n) => self.control_input.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => exit(0),
        }
        while let Some(end) = self.control_input.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.control_input.drain(..=end).collect();
            let message: Value = serde_json::from_slice(&line).map_err(|e| format!("from the window: {e}"))?;
            if let Some(number) = message["choose"].as_u64() {
                self.choose(number);
            } else if message["stop"] == true {
                self.end("stopped");
            }
        }
        if self.control_input.len() > 4096 {
            return Err("line from the window too long".into());
        }
        Ok(())
    }

    fn choose(&mut self, number: u64) {
        let shown = self.numbers.iter().any(|n| u64::from(*n) == number);
        if self.over.is_some() || self.approved.is_some() || !shown {
            return;
        }
        match self.phones.iter().position(|p| u64::from(p.number) == number) {
            Some(i) => {
                self.approved = Some(i);
                self.tell(json!({"event": "approved", "number": number}));
            }
            None => self.end("wrong_number"),
        }
    }

    fn end(&mut self, reason: &'static str) {
        if self.over.is_some() {
            return;
        }
        self.over = Some((reason, Instant::now() + self.times.linger));
        self.retry_until = None;
        self.conns.retain(|c| {
            let cut = c.download.is_some();
            if cut {
                reset(&c.sock);
            }
            !cut
        });
        let sent = self.last_sent;
        self.tell(json!({"event": "end", "reason": reason, "sent": sent}));
    }

    fn accept(&mut self) {
        for _ in 0..ACCEPTS_PER_TURN {
            let (sock, peer) = match self.listener.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            };
            let SocketAddr::V4(peer) = peer else { continue };
            let ip = *peer.ip();
            let count = |conns: &[Conn], ip| conns.iter().filter(|c| c.ip == ip).count();
            // A full house must not keep the real phone out: a connection that is not downloading
            // goes, this address's own first. One that has shown the key goes last of all, so that
            // somebody without the code cannot push the phone out. Then held requests stay, then
            // those still being answered (one already answered loses nothing), then the busiest
            // address's go, then the oldest.
            let own_full = count(&self.conns, ip) >= MAX_PER_PHONE;
            if own_full || self.conns.len() >= MAX_CONNECTIONS {
                let victim = (0..self.conns.len())
                    .filter(|i| self.conns[*i].download.is_none() && (!own_full || self.conns[*i].ip == ip))
                    .max_by_key(|i| {
                        let c = &self.conns[*i];
                        (!c.keyed, c.held.is_none(), c.closing.is_some(), count(&self.conns, c.ip), c.since.elapsed())
                    });
                match victim {
                    Some(i) => drop(self.conns.remove(i)),
                    None => continue,
                }
            }
            if set_nonblocking(sock.as_raw_fd()).is_err() {
                continue;
            }
            self.conns.push(Conn {
                sock,
                ip,
                since: Instant::now(),
                input: Vec::new(),
                reading: true,
                out: Vec::new(),
                sent: 0,
                download: None,
                held: None,
                closing: None,
                peer_closed: false,
                keyed: false,
            });
        }
    }

    fn turn(&mut self, ready: &[(RawFd, i16)]) {
        // One at a time, so the rest stay in `self.conns` where `request` and `end` can see them.
        let ids: Vec<RawFd> = self.conns.iter().map(|c| c.sock.as_raw_fd()).collect();
        for fd in ids {
            let Some(i) = self.conns.iter().position(|c| c.sock.as_raw_fd() == fd) else { continue };
            let mut c = self.conns.swap_remove(i);
            let events = ready.iter().find(|r| r.0 == fd).map_or(0, |r| r.1);
            match self.step(&mut c, events) {
                Step::Keep => self.conns.push(c),
                step => {
                    // Anything but a clean end is cut with a reset, so the phone cannot take what
                    // it has for the whole file.
                    if !matches!(step, Step::Close | Step::Complete) {
                        reset(&c.sock);
                    }
                    let download = c.download.take();
                    drop(c);
                    self.finished(step, download);
                }
            }
        }
    }

    fn step(&mut self, c: &mut Conn, events: i16) -> Step {
        let fd = c.sock.as_raw_fd();
        // A dropped download shows here; a normal close does not.
        if events & libc::POLLERR != 0 {
            return if c.download.is_some() { Step::Broken } else { Step::Close };
        }
        if c.reading {
            if c.since.elapsed() >= self.times.head {
                return Step::Close;
            }
            if events == 0 {
                return Step::Keep;
            }
            let mut buf = [0u8; 2048];
            match read(fd, &mut buf) {
                Ok(0) => return Step::Close,
                Ok(n) => c.input.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Step::Keep,
                Err(_) => return Step::Close,
            }
            return self.request(c);
        }
        if c.held.is_some() {
            if events != 0 {
                let mut buf = [0u8; 256];
                match read(fd, &mut buf) {
                    Ok(0) => return Step::Close,
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(_) => return Step::Close,
                }
            }
            let Some(h) = c.held.take() else { return Step::Close };
            if self.state_tag(h.phone) == h.have && c.since.elapsed() < self.times.hold {
                c.held = Some(h);
                return Step::Keep;
            }
            let state = self.state(h.phone);
            return self.sealed(c, "200 OK", h.phone, &h.salt, "state", state);
        }
        if let Some(since) = c.closing {
            if !c.peer_closed && events != 0 {
                let mut buf = [0u8; 2048];
                match read(fd, &mut buf) {
                    Ok(0) => c.peer_closed = true,
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(_) => return if c.download.is_some() { Step::Broken } else { Step::Close },
                }
            }
            let Some(d) = c.download.as_mut() else {
                return if c.peer_closed || since.elapsed() >= self.times.head { Step::Close } else { Step::Keep };
            };
            let left = queued(fd);
            if c.peer_closed && left == 0 {
                return if c.sock.take_error().is_ok_and(|e| e.is_none()) { Step::Complete } else { Step::Broken };
            }
            if left < d.queued {
                d.queued = left;
                d.progress = Instant::now();
            }
            return if d.progress.elapsed() >= self.times.stall { Step::Stalled } else { Step::Keep };
        }
        self.send(c)
    }

    /// Write as much as the socket takes, up to one turn's worth.
    fn send(&mut self, c: &mut Conn) -> Step {
        let fd = c.sock.as_raw_fd();
        let mut budget = TURN;
        loop {
            let piece: &[u8] = if c.sent < c.out.len() {
                &c.out[c.sent..]
            } else if let Some(d) = c.download.as_mut() {
                let file = &self.files[d.file];
                if d.written == d.chunk.len() {
                    if d.last {
                        break;
                    }
                    let mut plain = vec![0u8; (file.size - d.offset).min(CHUNK as u64) as usize];
                    let mut got = 0;
                    while got < plain.len() {
                        match pread(file.fd, &mut plain[got..], d.offset + got as u64) {
                            Ok(0) => return Step::Changed,
                            Ok(n) => got += n,
                            Err(_) => return Step::Unreadable,
                        }
                    }
                    d.offset += plain.len() as u64;
                    d.last = d.offset == file.size;
                    // Before the last block goes out, the file must still be what it was.
                    if d.last {
                        if let Some(step) = altered(file) {
                            return step;
                        }
                    }
                    d.chunk = d.stream.chunk(&plain, d.last);
                    d.written = 0;
                }
                &d.chunk[d.written..]
            } else {
                break;
            };
            if budget == 0 {
                return Step::Keep;
            }
            let n = match write(fd, &piece[..piece.len().min(budget)]) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    return match c.download.as_mut() {
                        Some(d) => {
                            let left = queued(fd);
                            if left < d.queued {
                                d.progress = Instant::now();
                            }
                            d.queued = left;
                            if d.progress.elapsed() >= self.times.stall { Step::Stalled } else { Step::Keep }
                        }
                        None if c.since.elapsed() >= self.times.head * 2 => Step::Close,
                        None => Step::Keep,
                    };
                }
                Err(_) => return if c.download.is_some() { Step::Broken } else { Step::Close },
            };
            budget -= n;
            if c.sent < c.out.len() {
                c.sent += n;
            } else if let Some(d) = c.download.as_mut() {
                d.written += n;
                self.went = true;
                d.progress = Instant::now();
                self.last_sent = d.offset.saturating_sub((d.chunk.len() - d.written) as u64);
                if self.reported.elapsed() >= Duration::from_millis(250) {
                    self.reported = Instant::now();
                    let (file, sent, size) = (d.file, self.last_sent, self.files[d.file].size);
                    self.tell(json!({"event": "sending", "file": file, "sent": sent, "size": size}));
                }
            }
        }
        // SAFETY: plain shutdown of our own socket.
        unsafe { libc::shutdown(fd, libc::SHUT_WR) };
        c.closing = Some(Instant::now());
        if let Some(d) = c.download.as_mut() {
            d.queued = queued(fd);
            d.progress = Instant::now();
        }
        Step::Keep
    }

    fn finished(&mut self, step: Step, download: Option<Download>) {
        let Some(d) = download else { return };
        if self.over.is_some() {
            return;
        }
        let others = self.conns.iter().any(|c| c.download.is_some());
        match step {
            Step::Complete => {
                // Every byte went out. Whether the file arrived whole is for the phone's page to say.
                self.retry_until = None;
                self.last_sent = self.files[d.file].size;
                let until = Instant::now() + self.times.retry;
                if let Some(a) = self.attempts.iter_mut().find(|a| a.fsalt == d.fsalt) {
                    a.delivered = true;
                    a.until = Some(until);
                }
                self.settle();
            }
            Step::Changed => self.end("changed"),
            Step::Unreadable => self.end("unreadable"),
            Step::Stalled if !others => self.end("not_finished"),
            // The phone's page already said, sealed, that this try arrived whole: that is the
            // stronger proof, whatever became of the connection afterwards.
            // Only for a try whose every byte was handed to the network: a word about an unfinished
            // one is not believed.
            Step::Broken if d.last && d.written == d.chunk.len() && self.attempts.iter().any(|a| a.fsalt == d.fsalt && a.arrived) => {
                self.last_sent = self.files[d.file].size;
                if let Some(a) = self.attempts.iter_mut().find(|a| a.fsalt == d.fsalt) {
                    a.delivered = true;
                }
                self.settle();
            }
            // Every byte went out and then the connection was reset, as some browsers end one. The
            // page's word may be a moment behind: wait for it before calling this broken.
            Step::Broken if !others && d.last && d.written == d.chunk.len() => {
                let until = Instant::now() + self.times.grace;
                match self.attempts.iter_mut().find(|a| a.fsalt == d.fsalt) {
                    Some(a) => (a.delivered, a.until, a.reset) = (true, Some(until), Some(self.files[d.file].size)),
                    None => self.broken(d.file, self.files[d.file].size),
                }
            }
            Step::Broken if !others => {
                let sent = d.offset.saturating_sub((d.chunk.len() - d.written) as u64);
                self.attempts.retain(|a| a.fsalt != d.fsalt);
                self.broken(d.file, sent);
            }
            _ => {}
        }
    }

    /// The connection dropped; the phone has some time to ask again.
    fn broken(&mut self, file: usize, sent: u64) {
        self.retry_until = Some(Instant::now() + self.times.retry);
        self.tell(json!({"event": "broken", "file": file, "sent": sent}));
    }

    fn clock(&mut self) {
        let now = Instant::now();
        if let Some((_, until)) = self.over {
            if now >= until {
                exit(0);
            }
            return;
        }
        // A reset after the last byte, and the page did not say "arrived" in time: broken after all.
        let late = |a: &Attempt| a.reset.is_some() && !a.arrived && a.until.is_some_and(|u| now >= u);
        if let Some(n) = self.attempts.iter().position(late) {
            let a = self.attempts.remove(n);
            if !self.conns.iter().any(|c| c.download.is_some()) {
                self.broken(a.file, a.reset.unwrap_or(0));
            }
            return;
        }
        // Everything went out, but the phone's page never said that the file arrived.
        if self.attempts.iter().any(|a| a.delivered && !a.arrived && a.until.is_some_and(|u| now >= u)) {
            return self.end("not_finished");
        }
        if self.conns.iter().any(|c| c.download.is_some()) || self.attempts.iter().any(|a| a.delivered && !a.arrived) {
            return;
        }
        match self.retry_until {
            Some(until) if now >= until => self.end("not_finished"),
            Some(_) => {}
            None if since_boot() >= self.deadline => self.end(if self.last_sent > 0 && !self.files.iter().any(|f| f.done) {
                "not_finished"
            } else {
                "timeout"
            }),
            None => {}
        }
    }

    /// Answer a request once its headers are complete.
    fn request(&mut self, c: &mut Conn) -> Step {
        let mut headers = [httparse::EMPTY_HEADER; 48];
        let mut request = httparse::Request::new(&mut headers);
        match request.parse(&c.input) {
            Ok(httparse::Status::Complete(n)) if n <= MAX_HEAD => {}
            Ok(httparse::Status::Partial) if c.input.len() < MAX_HEAD => return Step::Keep,
            _ => return Step::Close,
        }
        let all = |name: &str| {
            request.headers.iter().filter(|h| h.name.eq_ignore_ascii_case(name)).map(|h| h.value).collect::<Vec<_>>()
        };
        let one = |name: &str| all(name).first().copied();
        let hosts = all("host");
        let head = request.method == Some("HEAD");
        let path = request.path.unwrap_or("").to_string();
        let has_body = one("transfer-encoding").is_some() || one("content-length").is_some_and(|v| v != b"0");
        // Another name pointing at this address (DNS rebinding) does not get in.
        let right_host = hosts.len() == 1 && hosts[0] == self.host.as_bytes();
        let foreign_origin = one("origin").is_some_and(|o| o != format!("http://{}", self.host).as_bytes());
        let cross_site = one("sec-fetch-site") == Some(b"cross-site")
            && !(one("sec-fetch-mode") == Some(b"navigate") && one("sec-fetch-dest") == Some(b"document"));
        if request.method != Some("GET") && !head {
            return self.answer(c, head, "405 Method Not Allowed", "Allow: GET, HEAD\r\n", "");
        }
        if has_body {
            return self.answer(c, head, "400 Bad Request", "", "");
        }
        if !right_host || foreign_origin || cross_site {
            return self.answer(c, head, "403 Forbidden", "", "");
        }
        self.route(c, &path, head)
    }

    fn route(&mut self, c: &mut Conn, path: &str, head: bool) -> Step {
        // The page itself holds nothing secret: it is the same for everyone, and useless without the key.
        if path == "/" {
            let nonce = sandbox::token();
            let out = document(head, "200 OK", &page::shell(&nonce), &nonce);
            return self.reply(c, out);
        }
        if head {
            return self.not_found(c, head);
        }
        let parts: Vec<&str> = path.split('/').collect();
        match parts.as_slice() {
            ["", "h", id, message] if *id == self.id => self.hello(c, message),
            ["", "t", sid, message] => self.ask(c, sid, message),
            _ => self.not_found(c, false),
        }
    }

    /// The first message of a page that has the key from the code: its half of the key exchange.
    /// Nothing counts as a phone before this opens, and each one is accepted once.
    fn hello(&mut self, c: &mut Conn, message: &str) -> Step {
        let opened = nz::b64url(message).and_then(|m| nz::open_hello(self.key.as_bytes(), &m));
        let Some((salt, theirs)) = opened else { return self.refused(c) };
        c.keyed = true;
        if self.hello_salts.len() >= MAX_SALTS || !self.hello_salts.insert(salt) {
            return self.refused(c);
        }
        // A place belongs to one exchange of keys, never to an address: two devices can share an
        // address behind a router. So every first message is a new device with a new number, a
        // number is given out once, and after the choice nobody new is let in, the chosen phone
        // included. The address only picks the words for the one that is turned away.
        let away = match (self.over, self.approved) {
            (Some((reason, _)), _) => Some(self.gone(reason)),
            (None, Some(chosen)) if self.phones[chosen].ip == c.ip => Some("opened_again"),
            (None, Some(_)) => Some("not_chosen"),
            (None, None) if self.phones.len() >= MAX_PHONES => Some("busy"),
            (None, None) => None,
        };
        if let Some(reason) = away {
            let body = nz::turn_away(self.key.as_bytes(), &salt, reason);
            return self.bytes(c, "200 OK", body);
        }
        let Some((answer, session)) = nz::accept(self.key.as_bytes(), &salt, &theirs, sandbox::random()) else {
            return self.refused(c);
        };
        self.join(c.ip, session);
        self.bytes(c, "200 OK", answer)
    }

    /// A sealed question from a phone that has a session.
    fn ask(&mut self, c: &mut Conn, sid: &str, message: &str) -> Step {
        // The session works only from the address that made it.
        let Some(i) = self.phones.iter().position(|p| p.ip == c.ip && p.sid == sid) else {
            return self.not_found(c, false);
        };
        let opened = nz::b64url(message).and_then(|m| nz::open_ask(&self.phones[i].key, &m));
        let Some((salt, plain)) = opened else { return self.refused(c) };
        c.keyed = true;
        let salts = &mut self.phones[i].salts;
        if salts.len() >= MAX_SALTS || !salts.insert(salt) {
            return self.refused(c);
        }
        let Ok(ask) = serde_json::from_slice::<Value>(&plain) else { return self.refused(c) };
        let kind = ask["ask"].as_str().unwrap_or("").to_string();
        let wanted = ask["file"].as_u64().map(|n| n as usize).filter(|n| *n < self.files.len());
        match (kind.as_str(), wanted) {
            // Answered at once if the page shows something else, otherwise when there is news.
            ("state", _) => {
                let have = ask["have"].as_str().unwrap_or("");
                if self.state_tag(i) != have {
                    let state = self.state(i);
                    return self.sealed(c, "200 OK", i, &salt, "state", state);
                }
                self.conns.retain(|o| o.held.as_ref().map(|h| h.phone) != Some(i));
                c.held = Some(Held { phone: i, salt, have: have.to_string() });
                c.reading = false;
                c.input = Vec::new();
                c.since = Instant::now();
                Step::Keep
            }
            ("file" | "preview", Some(f)) => {
                if self.state_tag(i) != "files" {
                    let state = self.state(i);
                    return self.sealed(c, "410 Gone", i, &salt, &kind, state);
                }
                if kind == "file" {
                    return self.file(c, i, salt, f);
                }
                match self.files[f].preview.clone() {
                    Some((bytes, _)) => {
                        let fsalt = sandbox::random::<16>();
                        let mut stream = nz::Stream::new(&self.phones[i].key, &salt, &fsalt, "preview", f, bytes.len() as u64);
                        let mut out = headers("200 OK", "application/octet-stream", nz::sealed_len(bytes.len() as u64), "", None);
                        out.extend(fsalt);
                        let pieces: Vec<&[u8]> = if bytes.is_empty() { vec![&[][..]] } else { bytes.chunks(CHUNK).collect() };
                        for (n, piece) in pieces.iter().enumerate() {
                            out.extend(stream.chunk(piece, n + 1 == pieces.len()));
                        }
                        self.reply(c, out)
                    }
                    None => self.sealed(c, "404 Not Found", i, &salt, &kind, json!({"error": "none"})),
                }
            }
            // What the page made of a download: only "arrived" lets the computer say "sent".
            ("result", _) => {
                // Only the chosen phone has a say. The salt of a try is visible on the network, and
                // another device that scanned the code has a session of its own.
                if self.approved != Some(i) {
                    return self.refused(c);
                }
                let attempt = ask["attempt"].as_str().unwrap_or("");
                let found = self.attempts.iter().position(|a| nz::hex(&a.fsalt) == attempt);
                match (found, ask["result"].as_str()) {
                    (Some(a), Some("arrived")) => {
                        self.attempts[a].arrived = true;
                        self.settle();
                    }
                    // Sealed by the chosen phone, so it is the phone speaking, whichever bytes it was handed.
                    (_, Some("refused")) => self.end("damaged"),
                    _ => {}
                }
                self.sealed(c, "200 OK", i, &salt, "result", json!({"ok": found.is_some()}))
            }
            _ => self.refused(c),
        }
    }

    fn state_tag(&self, i: usize) -> &'static str {
        match (self.over, self.approved) {
            (Some(_), _) => "gone",
            (None, Some(chosen)) if chosen == i => "files",
            (None, Some(_)) => "gone",
            (None, None) => "number",
        }
    }

    /// What this phone's page should show. Names, sizes and the number go out only inside this.
    fn state(&self, i: usize) -> Value {
        match self.state_tag(i) {
            "number" => json!({"state": "number", "number": self.phones[i].number}),
            "files" => {
                let files: Vec<Value> = self
                    .files
                    .iter()
                    .map(|f| {
                        json!({"name": f.name, "kind": f.kind, "mime": f.mime, "size": f.size, "done": f.done,
                            "too_big": f.size > self.limit, "preview": f.preview.as_ref().map(|p| p.1),
                            "preview_size": f.preview.as_ref().map(|p| p.0.len())})
                    })
                    .collect();
                json!({"state": "files", "files": files, "seconds": self.seconds, "limit": self.limit})
            }
            _ => json!({"state": "gone", "why": self.over.map_or("not_chosen", |(reason, _)| self.gone(reason))}),
        }
    }

    /// The word the page gets for an ending.
    fn gone(&self, reason: &str) -> &'static str {
        match reason {
            "wrong_number" => "wrong_number",
            // It says nothing was sent, so only when that is so.
            "timeout" if !self.went => "time_ran_out",
            "damaged" => "damaged",
            _ => "stopped",
        }
    }

    /// Files that went out whole and that the phone's page confirmed.
    fn settle(&mut self) {
        while let Some(n) = self.attempts.iter().position(|a| a.delivered && a.arrived) {
            let file = self.attempts.remove(n).file;
            if self.files[file].done || self.over.is_some() {
                continue;
            }
            self.files[file].done = true;
            self.retry_until = None;
            self.attempts.retain(|a| a.file != file);
            // A second request for the same file from the same phone is over too.
            self.conns.retain(|c| {
                let same = c.download.as_ref().is_some_and(|o| o.file == file);
                if same {
                    reset(&c.sock);
                }
                !same
            });
            self.last_sent = self.files[file].size;
            self.tell(json!({"event": "sent", "file": file}));
            if self.files.iter().all(|f| f.done) {
                self.end("sent");
            }
        }
    }

    fn file(&mut self, c: &mut Conn, i: usize, salt: [u8; 16], f: usize) -> Step {
        let asked_already = self.conns.iter().any(|o| o.download.as_ref().is_some_and(|d| d.file == f));
        let late = since_boot() >= self.deadline && self.retry_until.is_none() && !asked_already;
        if self.files[f].done || late {
            return self.sealed(c, "410 Gone", i, &salt, "file", json!({"error": "stopped"}));
        }
        // Never sent another way: there is no route without encryption.
        if self.files[f].size > self.limit {
            return self.sealed(c, "413 Content Too Large", i, &salt, "file", json!({"error": "too_big"}));
        }
        let file = &self.files[f];
        if let Some(step) = altered(file) {
            let reason = if matches!(step, Step::Changed) { "changed" } else { "unreadable" };
            self.end(reason);
            return self.sealed(c, "410 Gone", i, &salt, "file", json!({"error": "stopped"}));
        }
        // A new salt for every try: the same key and nonce never cover two readings of a file.
        let fsalt = sandbox::random::<16>();
        let stream = nz::Stream::new(&self.phones[i].key, &salt, &fsalt, "file", f, file.size);
        let mut out = headers("200 OK", "application/octet-stream", nz::sealed_len(file.size), "Accept-Ranges: none\r\n", None);
        out.extend(fsalt);
        self.retry_until = None;
        self.attempts.push(Attempt { file: f, fsalt, delivered: false, arrived: false, until: None, reset: None });
        c.download =
            Some(Download { file: f, offset: 0, stream, fsalt, last: false, chunk: Vec::new(), written: 0, progress: Instant::now(), queued: i32::MAX });
        self.reply(c, out)
    }

    fn join(&mut self, ip: Ipv4Addr, session: nz::Session) -> usize {
        while self.numbers.len() < 3 {
            let n = 10 + sandbox::below(90) as u8;
            if !self.numbers.contains(&n) {
                self.numbers.push(n);
                // In order, so that where a number sits says nothing.
                self.numbers.sort_unstable();
            }
        }
        let free: Vec<u8> = self.numbers.iter().copied().filter(|n| self.phones.iter().all(|p| p.number != *n)).collect();
        let number = free[sandbox::below(free.len())];
        self.phones.push(Phone { ip, key: session.key, sid: session.sid, salts: HashSet::new(), number });
        let (numbers, phones) = (self.numbers.clone(), self.phones.len());
        self.tell(json!({"event": "numbers", "numbers": numbers, "phones": phones}));
        phones - 1
    }

    fn reply(&mut self, c: &mut Conn, out: Vec<u8>) -> Step {
        c.out = out;
        c.reading = false;
        c.input = Vec::new();
        c.since = Instant::now();
        self.send(c)
    }

    fn answer(&mut self, c: &mut Conn, head: bool, status: &str, extra: &str, body: &str) -> Step {
        let mut out = headers(status, "text/plain; charset=utf-8", body.len() as u64, extra, None);
        if !head {
            out.extend(body.as_bytes());
        }
        self.reply(c, out)
    }

    /// A sealed answer, tied to the question it answers.
    fn sealed(&mut self, c: &mut Conn, status: &str, i: usize, salt: &[u8; 16], kind: &str, value: Value) -> Step {
        let body = nz::seal_answer(&self.phones[i].key, salt, kind, value.to_string().as_bytes());
        self.bytes(c, status, body)
    }

    fn bytes(&mut self, c: &mut Conn, status: &str, body: Vec<u8>) -> Step {
        let mut out = headers(status, "application/octet-stream", body.len() as u64, "", None);
        out.extend(body);
        self.reply(c, out)
    }

    /// Something that did not open with the right key, or was sent a second time.
    fn refused(&mut self, c: &mut Conn) -> Step {
        let now = Instant::now();
        self.wrong.retain(|t| now - *t < Duration::from_secs(1));
        if self.wrong.len() >= WRONG_PER_SECOND {
            return Step::Close;
        }
        self.wrong.push(now);
        self.answer(c, false, "403 Forbidden", "", "")
    }

    /// Wrong addresses get a 404, a few a second. More than that get nothing. The send goes on.
    fn not_found(&mut self, c: &mut Conn, head: bool) -> Step {
        let now = Instant::now();
        self.wrong.retain(|t| now - *t < Duration::from_secs(1));
        if self.wrong.len() >= WRONG_PER_SECOND {
            return Step::Close;
        }
        self.wrong.push(now);
        self.answer(c, head, "404 Not Found", "", "Not found\n")
    }
}

/// Is the file no longer what it was when the window handed it over?
fn altered(file: &Shared) -> Option<Step> {
    match stat(file.fd) {
        Ok(st) if st.st_size as u64 == file.size && (st.st_mtime, st.st_mtime_nsec) == file.modified => None,
        Ok(_) => Some(Step::Changed),
        Err(_) => Some(Step::Unreadable),
    }
}

/// Only the page itself may run a script and use styles, and only its own.
fn headers(status: &str, mime: &str, length: u64, extra: &str, nonce: Option<&str>) -> Vec<u8> {
    let policy = match nonce {
        Some(n) => format!("default-src 'none'; script-src 'nonce-{n}'; style-src 'nonce-{n}'; img-src blob: data:; connect-src 'self'"),
        None => "default-src 'none'".to_string(),
    };
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {length}\r\n{extra}\
Content-Security-Policy: {policy}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n\
X-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
Cross-Origin-Resource-Policy: same-origin\r\nConnection: close\r\n\r\n"
    )
    .into_bytes()
}

fn document(head: bool, status: &str, body: &str, nonce: &str) -> Vec<u8> {
    let mut out = headers(status, "text/html; charset=utf-8", body.len() as u64, "", Some(nonce));
    if !head {
        out.extend(body.as_bytes());
    }
    out
}
