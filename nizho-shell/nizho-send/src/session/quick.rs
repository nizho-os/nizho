//! One Quick Share code: the search for the phone that scanned it, the connection to it, and the sending.
//! The two programs (nizho-send-quick, inside bubblewrap) read what the phone says; this computer listens for
//! no connection. The firewall lets phones answer only while the search runs.
//!
//! Nothing here goes into the log that names the phone, its address, a number, the key or the file.

use super::{finish, lock, open_port, Config, Event, Running as Session};
use nizho_send_quick::clock::Moment;
use nizho_send_quick::find::{self, Outcome, Phone};
use nizho_send_quick::gate::Digits;
use nizho_send_quick::launch::{connect, Commands, Program};
use nizho_send_quick::lines::Report;
use nizho_send_quick::send::{End, Note};
use nizho_send_quick::share::{file_name, About};
use nizho_send_quick::key::Code;
use std::io;
use std::os::fd::AsRawFd;
use std::process::Child;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

/// From the code to the end of a sending that is still running, as for the page's port.
const LONGEST: Duration = Duration::from_secs(1800);

/// What the window's buttons need of the program that runs now.
#[derive(Default)]
pub struct Running {
    commands: Option<Commands>,
    /// The number the person chose. The program only says that it was the right one.
    chosen: u16,
}

impl Running {
    pub fn choose(&mut self, number: u16) {
        if let Some((commands, digits)) = self.commands.as_mut().zip(Digits::parse(&format!("{number:04}"))) {
            self.chosen = number;
            commands.choose(&digits);
        }
    }

    pub fn end(&mut self) {
        if let Some(commands) = &self.commands {
            commands.hang_up();
        }
    }
}

pub fn run(config: Config, running: &Mutex<Session>, send: &mut impl FnMut(Event)) {
    let mut helper = None;
    match transfer(&config, running, send, &mut helper) {
        // Ended from the window: it knows.
        _ if lock(running).ended => {}
        Ok(None) => {}
        Ok(Some((reason, sent))) => send(Event::End { reason: reason.into(), sent }),
        Err(why) => {
            eprintln!("nizho-send: {why}");
            send(Event::PortFailed);
        }
    }
    let mut ending = lock(running);
    ending.helper_stdin = None;
    ending.quick.commands = None;
    drop(ending);
    finish(helper, Duration::from_secs(5));
}

/// Takes over the program's buttons. False: the session was ended meanwhile.
fn hold(running: &Mutex<Session>, program: &Program) -> io::Result<bool> {
    let commands = program.commands()?;
    let mut running = lock(running);
    if running.ended {
        return Ok(false);
    }
    running.quick.commands = Some(commands);
    Ok(true)
}

type Ending = Option<(&'static str, u64)>;

/// How it ended and how much of the file the phone got. None: nothing more to say.
fn transfer(config: &Config, running: &Mutex<Session>, send: &mut impl FnMut(Event), helper: &mut Option<Child>) -> Result<Ending, String> {
    if lock(running).ended {
        return Ok(None);
    }
    let began = Moment::now();
    let phone = match search(config, running, send, helper)? {
        Found::One(phone) => phone,
        Found::End(reason) => return Ok(Some((reason, 0))),
        Found::Stopped => return Ok(None),
    };
    // No phone is listened for any more.
    lock(running).helper_stdin = None;
    let Ok(link) = connect(&config.interface, &phone) else { return Ok(Some(("unreached", 0))) };
    let about = About { name: file_name(&config.name), mime: config.mime.clone(), size: config.size };
    let mut sending = Program::send(&config.program, link, &config.file, &about).map_err(|e| format!("the sending did not start: {e}"))?;
    if !hold(running, &sending).map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let mut sent = 0;
    let mut out_of_time = false;
    loop {
        if !out_of_time && !wait(&sending, LONGEST.saturating_sub(began.passed())) {
            out_of_time = true;
            lock(running).quick.end();
        }
        match sending.wait() {
            Some(Report::Note(note)) => send(match note {
                Note::Numbers(numbers) => {
                    let Ok(numbers) = numbers.iter().map(|n| n.parse()).collect() else { return Ok(Some(("no_session", 0))) };
                    Event::Numbers { numbers, phones: 1 }
                }
                Note::AcceptedFirst => Event::AcceptedFirst,
                Note::Chosen => Event::Approved(lock(running).quick.chosen),
                Note::Sending { sent: now } => {
                    sent = now;
                    Event::Sending { sent }
                }
                Note::Confirming => {
                    sent = config.size;
                    Event::Confirming
                }
            }),
            Some(Report::Ended(end)) => return Ok(Some((word(end), if matches!(end, End::Sent(_)) { config.size } else { sent }))),
            // Gone without an end: nobody confirmed anything.
            _ => return Ok(Some((if sent == 0 { "no_session" } else { "not_finished" }, sent))),
        }
    }
}

/// True when the program has something to say, false when the time is over.
fn wait(program: &Program, time: Duration) -> bool {
    let until = Moment::now();
    loop {
        let left = time.saturating_sub(until.passed());
        if left.is_zero() {
            return false;
        }
        let mut fd = libc::pollfd { fd: program.descriptor().as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid entry for a live descriptor.
        if unsafe { libc::poll(&mut fd, 1, left.as_millis().clamp(1, 60_000) as i32) } > 0 {
            return true;
        }
    }
}

/// The words `screen` knows.
fn word(end: End) -> &'static str {
    match end {
        End::Sent(_) => "sent",
        End::Unconfirmed | End::Lost => "not_finished",
        End::Failed => "no_session",
        End::Declined => "declined",
        End::NoRoom => "no_room",
        End::Unsupported => "unsupported",
        End::Cancelled => "cancelled",
        End::WrongNumber => "wrong_number",
        End::TimeRanOut { .. } => "timeout",
        End::Changed => "changed",
        End::Unreadable => "unreadable",
        // Not from the window, or `run` would not say it: the longest time is over.
        End::Stopped | End::NewCode => "not_finished",
    }
}

enum Found {
    One(Phone),
    End(&'static str),
    Stopped,
}

/// Opens the firewall for the answer, shows the code, and waits for the one phone that scanned it.
fn search(config: &Config, running: &Mutex<Session>, send: &mut impl FnMut(Event), helper: &mut Option<Child>) -> Result<Found, String> {
    let code = Code::new();
    let (sockets, card) = find::open(&config.interface).map_err(|e| format!("cannot listen for a phone: {e}"))?;
    if card.address != config.address {
        return Err("this computer has another address now".into());
    }
    let Some(helper_gone) = open_port(config, find::GROUP, find::PORT, running, helper)? else { return Ok(Found::Stopped) };
    let time = Duration::from_secs(config.seconds);
    let mut search = Program::find(&config.program, sockets, &card, &code, time).map_err(|e| format!("the search did not start: {e}"))?;
    let watcher = search.commands().map_err(|e| e.to_string())?;
    if !hold(running, &search).map_err(|e| e.to_string())? {
        return Ok(Found::Stopped);
    }
    // A code that no phone can answer any more is not left on the screen.
    thread::spawn(move || {
        let _ = io::copy(&mut &helper_gone, &mut io::sink());
        watcher.hang_up();
    });
    let mut shown = false;
    loop {
        return Ok(match search.wait() {
            Some(Report::Looking) if !shown => {
                shown = true;
                send(Event::Ready { url: code.link() });
                continue;
            }
            Some(Report::Searched(Outcome::One(phone))) if shown && card.allows(&phone) => {
                send(Event::Found { name: phone.name.clone() });
                Found::One(phone)
            }
            Some(Report::Searched(Outcome::Two)) => Found::End("two"),
            Some(Report::Searched(Outcome::Nobody)) => Found::End("timeout"),
            // The helper or the program ended by itself; after the code was up the screen says so.
            _ if shown => {
                send(Event::Gone);
                Found::Stopped
            }
            _ => return Err("the search did not start".into()),
        });
    }
}
