//! The connection after the key exchange: both sides may speak at any time, and the person too.
//!
//! `Line::wait` watches the phone and the window's commands at once, hands over what is waiting
//! to be sent as fast as the phone takes it, answers the phone's signs of life, sends one of
//! ours every 10 seconds, and ends when a time limit does:
//!
//! ```text
//! line.introduce(id, about_the_file)?        the phone asks; show the three numbers now
//! loop {
//!     match line.wait(commands, until, false)? {
//!         Event::Caller       read the command; line.session().choose(..) or .stop()
//!         Event::Phone(what)  if it is the phone's answer: line.session().phone_answered(..)
//!         Event::Late         the time is over, or the gate is shut
//!         Event::Room         (only if asked for) everything so far is with the kernel
//!     }
//!     match line.session().standing(now) { Open => send the file, Shut(why) => end, _ => {} }
//! }
//! ```
//!
//! Nothing here waits for one side alone. A phone that sends half a frame, or takes no more
//! bytes, never holds up "Stop". A frame that has begun to arrive must be whole within 10
//! seconds, and a phone whose computer acknowledges nothing for a minute is gone.
//!
//! The caller must read its commands straight from the descriptor. A buffered reader takes more
//! than one line at a time, and the rest would wait unseen.

use std::io::ErrorKind;
use std::os::fd::{AsRawFd, BorrowedFd};
use std::time::Duration;

use crate::channel::{self, Incoming, Session};
use crate::clock::Moment;
use crate::gate::Standing;
use crate::wire::Link;
use crate::{limits, Error};

/// What ended the wait.
pub enum Event {
    /// The phone said something. Signs of life are answered here and not reported.
    Phone(Incoming),
    /// The caller's own descriptor has something to read, or its other end is gone.
    Caller,
    /// Nothing of ours waits in this program any more: there is room for the next piece.
    Room,
    /// The moment given has passed, the question's time is over, or the gate is shut:
    /// `standing` says which.
    Late,
}

/// One phone, one connection, one session.
pub struct Line<L> {
    link: L,
    session: Session,
    alive_at: Moment,
    /// A frame that is still arriving: its length bytes and what followed so far.
    part: Vec<u8>,
    part_until: Option<Moment>,
    /// Sealed frames with their lengths, and how much of them the kernel has.
    out: Vec<u8>,
    out_done: usize,
    /// All bytes handed to the kernel, how many of them are acknowledged, and since when that
    /// number (`seen` at the last look) has not moved.
    handed: u64,
    acknowledged: u64,
    seen: u64,
    moved_at: Moment,
}

/// How long poll may sleep, in whole milliseconds, rounded up so that it does not spin. At most
/// 5 seconds: the kernel's timer stands still while the computer sleeps, our clock does not.
pub(crate) fn milliseconds(time: Duration) -> libc::c_int {
    time.min(Duration::from_secs(5)).as_micros().div_ceil(1000) as libc::c_int
}

/// Waits for one of two descriptors. What each has to say; both empty after a signal.
pub(crate) fn poll(first: (BorrowedFd<'_>, i16), second: (BorrowedFd<'_>, i16), time: Duration) -> Result<[i16; 2], Error> {
    let mut fds = [first, second].map(|(fd, events)| libc::pollfd { fd: fd.as_raw_fd(), events, revents: 0 });
    // SAFETY: two valid entries, both descriptors borrowed for the whole call.
    if unsafe { libc::poll(fds.as_mut_ptr(), 2, milliseconds(time)) } < 0 {
        return match std::io::Error::last_os_error().kind() {
            ErrorKind::Interrupted => Ok([0, 0]),
            _ => Err(Error::Io),
        };
    }
    Ok(fds.map(|fd| fd.revents))
}

fn passing(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::Interrupted | ErrorKind::WouldBlock)
}

fn failed(error: std::io::Error) -> Error {
    match error.kind() {
        ErrorKind::ConnectionReset | ErrorKind::BrokenPipe | ErrorKind::ConnectionAborted => Error::Closed,
        // The network says that nobody is there any more.
        ErrorKind::TimedOut | ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable | ErrorKind::NetworkDown => Error::Closed,
        _ => Error::Io,
    }
}

impl<L: Link> Line<L> {
    /// The key exchange on a connection the caller made, within 15 seconds.
    pub fn connect(mut link: L) -> Result<Line<L>, Error> {
        let session = channel::connect(&mut link)?;
        let now = Moment::now();
        Ok(Line {
            link,
            session,
            alive_at: now + limits::ALIVE,
            part: Vec::new(),
            part_until: None,
            out: Vec::new(),
            out_done: 0,
            handed: 0,
            acknowledged: 0,
            seen: 0,
            moved_at: now,
        })
    }

    /// The digits, the two answers and where they stand.
    pub fn session(&mut self) -> &mut Session {
        &mut self.session
    }

    fn queue(&mut self, frame: &[u8]) {
        if self.pending() == 0 {
            self.moved_at = Moment::now();
        }
        // Frames are far below 4 GiB: the largest is a sealed piece of 512 KiB.
        self.out.extend_from_slice(&(frame.len() as u32).to_be_bytes());
        self.out.extend_from_slice(frame);
    }

    /// All bytes of ours since the key exchange, sent or not.
    pub fn queued(&self) -> u64 {
        self.handed + (self.out.len() - self.out_done) as u64
    }

    /// Has the kernel taken all of them?
    pub fn all_handed_over(&self) -> bool {
        self.out.is_empty()
    }

    /// How many of them the phone's computer has acknowledged, by now.
    pub fn acknowledged(&mut self) -> u64 {
        if let Ok(on_the_way) = self.link.on_the_way() {
            self.acknowledged = self.acknowledged.max(self.handed.saturating_sub(on_the_way as u64));
        }
        self.acknowledged
    }

    fn pending(&self) -> u64 {
        self.queued() - self.acknowledged
    }

    /// A negotiation message. `wait` sends it. `id` is a new `channel::new_id()` for each.
    pub fn say(&mut self, id: i64, data: &[u8]) -> Result<(), Error> {
        let frames = self.session.message(id, data)?;
        frames.iter().for_each(|frame| self.queue(frame));
        Ok(())
    }

    /// Tells the phone about the file. As soon as this arrives, the phone asks and shows the
    /// digits.
    pub fn introduce(&mut self, id: i64, data: &[u8]) -> Result<(), Error> {
        let frames = self.session.introduce(id, data, Moment::now())?;
        frames.iter().for_each(|frame| self.queue(frame));
        Ok(())
    }

    /// A piece of the file, if both answers are in. See `Session::file_chunk`.
    pub fn file_chunk(&mut self, id: i64, name: &str, total: u64, offset: u64, body: &[u8], last: bool) -> Result<(), Error> {
        let frame = self.session.file_chunk(id, name, total, offset, body, last)?;
        self.queue(&frame);
        Ok(())
    }

    /// Asks the kernel how much has been acknowledged. Fails when that has stood still too long.
    fn look_at_progress(&mut self, now: Moment) -> Result<(), Error> {
        let before = self.seen;
        self.seen = self.acknowledged();
        if self.seen > before {
            self.moved_at = now;
        }
        if self.pending() > 0 && now.since(self.moved_at) >= limits::SILENCE {
            return Err(Error::Timeout);
        }
        Ok(())
    }

    fn hand_over(&mut self) -> Result<(), Error> {
        while self.out_done < self.out.len() {
            match self.link.write_now(&self.out[self.out_done..]) {
                Ok(count) => {
                    self.out_done += count;
                    self.handed += count as u64;
                }
                Err(e) if passing(e.kind()) => return Ok(()),
                Err(e) => return Err(failed(e)),
            }
        }
        self.out.clear();
        self.out_done = 0;
        Ok(())
    }

    /// Waits for the phone, for the caller's descriptor, for room to send more (if `want_room`),
    /// or for `until`, whichever is first. If the phone has been asked and the file may not go
    /// yet, the question's end counts too. Any error ends the session.
    pub fn wait(&mut self, caller: BorrowedFd<'_>, until: Moment, want_room: bool) -> Result<Event, Error> {
        let result = self.wait_alive(caller, until, want_room);
        if result.is_err() {
            self.session.end();
        }
        result
    }

    fn wait_alive(&mut self, caller: BorrowedFd<'_>, until: Moment, want_room: bool) -> Result<Event, Error> {
        loop {
            let now = Moment::now();
            // Looking at the clock first also shuts the gate when the question's time is over.
            let until = match self.session.standing(now) {
                Standing::Shut(_) => return Ok(Event::Late),
                Standing::Asking { until: end } | Standing::PhoneFirst { until: end } | Standing::NumberFirst { until: end } => until.min(end),
                Standing::NotAsked | Standing::Open => until,
            };
            if self.part_until.is_some_and(|end| now >= end) {
                return Err(Error::Timeout);
            }
            if now >= self.alive_at {
                self.alive_at = now + limits::ALIVE;
                let frame = self.session.keep_alive(false)?;
                self.queue(&frame);
            }
            self.hand_over()?;
            self.look_at_progress(now)?;
            let empty = self.out.is_empty();
            let room = want_room && empty;
            let mut wake = until.min(self.alive_at).min(self.part_until.unwrap_or(until));
            if self.pending() > 0 {
                wake = wake.min(self.moved_at + limits::SILENCE);
            }
            let time = if room { Duration::ZERO } else { wake.since(now) };
            let phone_events = libc::POLLIN | if empty { 0 } else { libc::POLLOUT };
            let [person, phone] = poll((caller, libc::POLLIN), (self.link.as_fd(), phone_events), time)?;
            // The person first: "Stop" must not wait behind a phone that talks a lot.
            if person != 0 {
                return Ok(Event::Caller);
            }
            if phone & !libc::POLLOUT != 0 {
                if let Some(event) = self.hear()? {
                    return Ok(event);
                }
                continue;
            }
            if room {
                return Ok(Event::Room);
            }
            if Moment::now() >= until {
                self.session.standing(Moment::now());
                return Ok(Event::Late);
            }
        }
    }

    fn hear(&mut self) -> Result<Option<Event>, Error> {
        let Some(frame) = self.read_some()? else { return Ok(None) };
        match self.session.open(&frame, Moment::now())? {
            Incoming::KeepAlive { ack: false } => {
                let frame = self.session.keep_alive(true)?;
                self.queue(&frame);
                Ok(None)
            }
            Incoming::KeepAlive { ack: true } | Incoming::Nothing => Ok(None),
            other => Ok(Some(Event::Phone(other))),
        }
    }

    /// The length of the frame that is arriving, once its 4 bytes are here.
    fn length(&self) -> Result<Option<usize>, Error> {
        match self.part.first_chunk::<4>().map(|length| u32::from_be_bytes(*length) as usize) {
            Some(length) if length > limits::FRAME_SEALED => Err(Error::TooBig),
            length => Ok(length),
        }
    }

    /// One read, never past the frame that is arriving. The frame, once it is whole.
    fn read_some(&mut self) -> Result<Option<Vec<u8>>, Error> {
        let wanted = self.length()?.map_or(4, |length| 4 + length) - self.part.len();
        // Memory grows with what arrives, not with what the length promises.
        let mut buffer = [0u8; 16 * 1024];
        let room = wanted.min(buffer.len());
        // The descriptor is readable, so this does not wait; the limit is for a false alarm.
        self.link.wait_at_most(Duration::from_millis(50)).map_err(|_| Error::Io)?;
        match self.link.read(&mut buffer[..room]) {
            Ok(0) => return Err(Error::Closed),
            Ok(n) => self.part.extend_from_slice(&buffer[..n]),
            Err(e) if passing(e.kind()) => return Ok(None),
            Err(e) => return Err(failed(e)),
        }
        // An oversized frame is refused here, on its length alone.
        if self.length()?.map(|length| 4 + length) != Some(self.part.len()) {
            self.part_until.get_or_insert_with(|| Moment::now() + limits::FRAME_TIME);
            return Ok(None);
        }
        self.part_until = None;
        let frame = self.part.split_off(4);
        self.part.clear();
        Ok(Some(frame))
    }

    /// Ends the connection so that the phone still gets our last words. First they are sent
    /// (`last` and "we are leaving"), then we say that no more comes, then what the phone still
    /// sends is read and thrown away until it closes too: closing with unread bytes would reset
    /// the connection, and the phone could lose what is on the way. All within `limits::LEAVE`,
    /// twice. A phone that takes nothing in that time is cut off, and what is still in the
    /// kernel is dropped with it.
    pub fn leave(mut self, last: Option<&[u8]>) {
        if let Some(last) = last {
            let _ = self.say(channel::new_id(), last);
        }
        if let Ok(frame) = self.session.disconnect() {
            self.queue(&frame);
        }
        // What is half sent must be finished even if the session is dead: it is sealed already.
        self.session.end();
        let until = Moment::now() + limits::LEAVE;
        let mut open = true;
        while open && !self.out.is_empty() && Moment::now() < until {
            open = self.hand_over().is_ok() && self.throw_away(until, libc::POLLOUT);
        }
        if open && self.out.is_empty() {
            self.link.finish_writing();
            let until = Moment::now() + limits::LEAVE;
            while Moment::now() < until && self.throw_away(until, 0) {}
        } else {
            let now = libc::linger { l_onoff: 1, l_linger: 0 };
            // SAFETY: a live linger with its own size.
            unsafe {
                let size = std::mem::size_of::<libc::linger>() as libc::socklen_t;
                libc::setsockopt(self.link.as_fd().as_raw_fd(), libc::SOL_SOCKET, libc::SO_LINGER, (&now as *const libc::linger).cast(), size);
            }
        }
    }

    /// Waits a moment and reads what is there. False when the phone has closed.
    fn throw_away(&mut self, until: Moment, also: i16) -> bool {
        let link = self.link.as_fd();
        let Ok([_, events]) = poll((link, 0), (link, libc::POLLIN | also), until.since(Moment::now())) else { return false };
        if events & !libc::POLLOUT == 0 {
            return true;
        }
        let mut buffer = [0u8; 16 * 1024];
        if self.link.wait_at_most(Duration::from_millis(50)).is_err() {
            return false;
        }
        match self.link.read(&mut buffer) {
            Ok(0) => false,
            Ok(_) => true,
            Err(e) => passing(e.kind()),
        }
    }
}
