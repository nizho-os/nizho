//! nizho-send-quick: the part of "Send to phone" that talks to Quick Share on an Android phone.
//!
//! The window starts it twice for one file, each time inside bubblewrap (`launch.rs` holds the
//! exact command) and each time with nothing but what that run needs:
//!
//! | run | gets | never has |
//! |---|---|---|
//! | `find CONTROL_FD` | two UDP sockets, the public part of the code | the file, its name, a TCP connection |
//! | `send CONTROL_FD` | one connected TCP socket, the open file, its name and size | any other socket |
//!
//! Neither run sees the home folder or /etc, neither can open a file, a socket or a connection,
//! and nothing listens for connections. What is said over CONTROL_FD is in `lines.rs`. A bad
//! start exits 2 with a line on standard error that names no person, file or network.

use std::fs::File;
use std::net::{TcpStream, UdpSocket};
use std::os::fd::{AsFd, BorrowedFd, FromRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::process::exit;
use std::time::Duration;

use nizho_send_quick::clock::Moment;
use nizho_send_quick::find::{self, Finder, Sockets};
use nizho_send_quick::lines::{self, Report};
use nizho_send_quick::sandbox::{self, Run};
use nizho_send_quick::send::{self, Command, Note, Window};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    // "--probe" in debug builds only: say what is still possible after the lock, then end.
    let (run, control, probe) = match words.as_slice() {
        ["find", fd] => (Run::Find, fd.parse(), false),
        ["send", fd] => (Run::Send, fd.parse(), false),
        ["--probe", "find", fd] if cfg!(debug_assertions) => (Run::Find, fd.parse(), true),
        ["--probe", "send", fd] if cfg!(debug_assertions) => (Run::Send, fd.parse(), true),
        _ => fail("usage: nizho-send-quick find|send CONTROL_FD (started by the Send to phone window)"),
    };
    let Some(control) = control.ok().filter(|fd: &RawFd| *fd > 2) else { fail("no control descriptor") };
    if let Err(why) = sandbox::confined() {
        fail(&format!("not inside bubblewrap, so not starting: {why}"));
    }
    // SAFETY: the window left this descriptor open for this program alone.
    let mut control = Control(unsafe { UnixStream::from_raw_fd(owned(control)) });
    // A window that says half a line is broken: do not wait for the rest for ever.
    if control.0.set_read_timeout(Some(Duration::from_secs(10))).is_err() {
        fail("the control descriptor is not a socket");
    }
    let Some(first) = lines::read_line(&mut control.0, 16 * 1024) else { fail("no first line") };
    if let Err(why) = sandbox::lock_down(run) {
        fail(&why);
    }
    if probe {
        return tell_what_is_possible(&mut control, &first);
    }
    match run {
        Run::Find => {
            let Some(search) = lines::read_search(&first) else { fail("a first line that is not a search") };
            // SAFETY: two more descriptors left open for this program alone.
            let sockets = unsafe { Sockets { hear: UdpSocket::from_raw_fd(owned(search.hear)), ask: UdpSocket::from_raw_fd(owned(search.ask)) } };
            let mut finder = Finder::new(search.code, search.card, Moment::now(), Duration::from_secs(search.seconds));
            control.report(&Report::Looking);
            let outcome = find::run(&sockets, &search.card, &mut finder, control.0.as_fd());
            control.report(&Report::Searched(outcome));
        }
        Run::Send => {
            let Some(sending) = lines::read_sending(&first) else { fail("a first line that is not a sending") };
            // SAFETY: two more descriptors left open for this program alone.
            let (link, file) = unsafe { (TcpStream::from_raw_fd(owned(sending.link)), File::from_raw_fd(owned(sending.file))) };
            let end = send::send(link, &file, &sending.about, &mut control);
            control.report(&Report::Ended(end));
        }
    }
}

/// Each number is taken once: two owners of one descriptor would close it under each other.
fn owned(fd: RawFd) -> RawFd {
    static TAKEN: std::sync::Mutex<Vec<RawFd>> = std::sync::Mutex::new(Vec::new());
    let mut taken = TAKEN.lock().unwrap_or_else(|e| e.into_inner());
    if fd < 3 || taken.contains(&fd) {
        fail("a descriptor given twice");
    }
    taken.push(fd);
    fd
}

struct Control(UnixStream);

impl Control {
    fn report(&mut self, report: &Report) {
        // A window that is gone is noticed at the next look at its commands.
        let _ = lines::write_line(&mut self.0, &lines::report(report));
    }
}

impl Window for Control {
    fn descriptor(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }

    fn command(&mut self) -> Command {
        lines::read_line(&mut self.0, 200).map_or(Command::Stop, |line| lines::read_command(&line))
    }

    fn note(&mut self, note: Note) {
        self.report(&Report::Note(note));
    }
}

/// For scripts/test-send-quick.py: tries what a taken-over program would try. (The last line of
/// the search's part is the other way round: asking the group must still work.)
fn tell_what_is_possible(control: &mut Control, first: &str) {
    let mut possible = Vec::new();
    let mut note = |what: &str, done: bool| {
        if done {
            possible.push(what.to_string());
        }
    };
    note("open a file", File::open("/usr/bin/env").is_ok());
    note("list a folder", std::fs::read_dir("/usr").is_ok());
    note("connect", TcpStream::connect("127.0.0.1:9").is_err_and(|e| e.raw_os_error() != Some(1)));
    note("listen", std::net::TcpListener::bind("127.0.0.1:0").is_ok());
    note("a UDP socket", UdpSocket::bind("127.0.0.1:0").is_ok());
    note("a program", std::process::Command::new("/usr/bin/true").spawn().is_ok());
    if let Some(search) = lines::read_search(first) {
        // SAFETY: descriptors of this program; it ends after this.
        let (hear, ask) = unsafe { (UdpSocket::from_raw_fd(owned(search.hear)), UdpSocket::from_raw_fd(owned(search.ask))) };
        note("send where it likes, with one socket", hear.send_to(b"x", "10.77.0.9:9").is_ok());
        note("send where it likes, with the other", ask.send_to(b"x", "10.77.0.9:9").is_ok());
        note("send without an address from the socket that hears", hear.send(b"x").is_ok());
        note("not even ask the group", ask.send(b"").is_err());
    }
    let _ = lines::write_line(&mut control.0, &format!("{possible:?}"));
}

fn fail(why: &str) -> ! {
    eprintln!("nizho-send-quick: {why}");
    exit(2);
}
