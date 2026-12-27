//! For the window: starting the two runs, and the connection between them.
//!
//! ```text
//! let code = Code::new();                          show code.link() when `Looking` comes
//! let (sockets, card) = find::open("wlan0")?;
//! let mut search = Program::find(&command, sockets, &card, &code, time)?;
//! ... search.wait() until `Searched(Outcome::One(phone))`; check card.allows(&phone)
//! let link = connect("wlan0", &phone)?;            10 seconds at most
//! let mut sending = Program::send(&command, link, &file, &about)?;
//! ... sending.wait() until `Ended`; meanwhile sending.commands()?.choose(..)
//! ```
//!
//! One thread must own a `Program` from start to end: `bwrap --die-with-parent` ends with the
//! thread that started it. `Commands` may be used from any thread.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::net::TcpStream;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use crate::clock::Moment;
use crate::find::{Card, Phone, Sockets};
use crate::gate::Digits;
use crate::key::Code;
use crate::lines::{self, Report};
use crate::share::About;
use crate::{limits, send};

/// bubblewrap and the program. `program` replaces the installed one, for tests; bubblewrap
/// itself cannot be left out.
pub fn command(program: Option<OsString>) -> Vec<OsString> {
    let mut command: Vec<OsString> = ["/usr/bin/bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--clearenv",
        "--cap-drop", "ALL", "--ro-bind", "/usr", "/usr", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64"]
        .map(OsString::from)
        .to_vec();
    match program {
        Some(program) => command.extend(["--ro-bind".into(), program, "/nizho-send-quick".into(), "--".into(), "/nizho-send-quick".into()]),
        None => command.extend(["--".into(), "/usr/libexec/nizho-send-quick".into()]),
    }
    command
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

/// One run of the program. Dropping it tells the phone goodbye and waits for the program to end.
pub struct Program {
    child: Child,
    control: UnixStream,
    read: fn(&str) -> Option<Report>,
}

/// What the person does, from any thread.
pub struct Commands(UnixStream);

impl Commands {
    fn tell(&mut self, command: &send::Command) {
        // A program that has just ended does not listen any more; `wait` says so.
        let _ = lines::write_line(&mut self.0, &lines::command(command));
    }

    /// Once: a second choice ends the sending.
    pub fn choose(&mut self, digits: &Digits) {
        self.tell(&send::Command::Choose(*digits));
    }

    pub fn stop(&mut self) {
        self.tell(&send::Command::Stop);
    }

    /// Ends the program: it tells the phone and is gone within a few seconds. Also what happens when the
    /// window dies.
    pub fn hang_up(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }

    /// "Make a new code", offered when the phone accepted before the number was chosen.
    pub fn new_code(&mut self) {
        self.tell(&send::Command::NewCode);
    }
}

impl Program {
    fn start(parts: &[OsString], run: &str, keep: Vec<RawFd>, first: &str, read: fn(&str) -> Option<Report>) -> io::Result<Program> {
        let (program, args) = parts.split_first().ok_or(io::ErrorKind::InvalidInput)?;
        let (mut ours, theirs) = UnixStream::pair()?;
        let mut command = Command::new(program);
        command.args(args).arg(run).arg(theirs.as_raw_fd().to_string()).current_dir("/").stdin(Stdio::null()).stdout(Stdio::null());
        only(&mut command, [keep, vec![theirs.as_raw_fd()]].concat());
        let child = command.spawn()?;
        drop(theirs);
        let started = Program { child, control: ours.try_clone()?, read };
        lines::write_line(&mut ours, first)?;
        Ok(started)
    }

    /// Looks for the phone that scanned `code`. The sockets are the program's alone afterwards.
    pub fn find(command: &[OsString], sockets: Sockets, card: &Card, code: &Code, time: Duration) -> io::Result<Program> {
        let (hear, ask) = (sockets.hear.as_raw_fd(), sockets.ask.as_raw_fd());
        let first = lines::search(hear, ask, card, code, time.min(limits::CODE).as_secs());
        Program::start(command, "find", vec![hear, ask], &first, lines::read_searched)
    }

    /// Sends the file. The connection is the program's alone afterwards.
    pub fn send(command: &[OsString], link: TcpStream, file: &File, about: &About) -> io::Result<Program> {
        let first = lines::sending(link.as_raw_fd(), file.as_raw_fd(), about);
        Program::start(command, "send", vec![link.as_raw_fd(), file.as_raw_fd()], &first, lines::read_sent)
    }

    pub fn commands(&self) -> io::Result<Commands> {
        Ok(Commands(self.control.try_clone()?))
    }

    /// Readable when `wait` has something.
    pub fn descriptor(&self) -> BorrowedFd<'_> {
        self.control.as_fd()
    }

    /// The next report. Waits for it. `None` when the program is gone: without an end before
    /// it, that is a failure, and nothing may be called sent.
    pub fn wait(&mut self) -> Option<Report> {
        loop {
            // A line that cannot be read is skipped, not trusted.
            if let Some(report) = (self.read)(&lines::read_line(&mut self.control, 4096)?) {
                return Some(report);
            }
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.control.shutdown(std::net::Shutdown::Both);
        let until = Moment::now() + limits::LEAVE * 2 + Duration::from_secs(1);
        while matches!(self.child.try_wait(), Ok(None)) {
            if Moment::now() >= until {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Connects to the phone that answered, over this card only, within 10 seconds.
pub fn connect(card_name: &str, phone: &Phone) -> io::Result<TcpStream> {
    // SAFETY: plain socket(2); owned at once.
    let raw = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK, 0) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new descriptor that nobody else holds.
    let link = unsafe { TcpStream::from_raw_fd(raw) };
    let at = libc::sockaddr_in {
        sin_family: libc::AF_INET as libc::sa_family_t,
        sin_port: phone.port.to_be(),
        sin_addr: libc::in_addr { s_addr: u32::from(phone.address).to_be() },
        sin_zero: [0; 8],
    };
    // SAFETY: both pointers are to live values of the lengths given.
    unsafe {
        if libc::setsockopt(raw, libc::SOL_SOCKET, libc::SO_BINDTODEVICE, card_name.as_ptr().cast(), card_name.len() as libc::socklen_t) != 0 {
            return Err(io::Error::last_os_error());
        }
        if libc::connect(raw, (&at as *const libc::sockaddr_in).cast(), std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t) != 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::EINPROGRESS) {
                return Err(error);
            }
        }
    }
    let until = Moment::now() + limits::CONNECT;
    loop {
        let left = until.since(Moment::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let nothing = (link.as_fd(), 0);
        let [_, ready] = crate::talk::poll(nothing, (link.as_fd(), libc::POLLOUT), left).map_err(|_| io::Error::last_os_error())?;
        if ready != 0 {
            break;
        }
    }
    if let Some(error) = link.take_error()? {
        return Err(error);
    }
    link.set_nonblocking(false)?;
    link.set_nodelay(true)?;
    Ok(link)
}
