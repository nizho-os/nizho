//! One file to one phone, from the key exchange to an honest end.
//!
//! ```text
//! key exchange            15 seconds
//! paired key messages     15 seconds each
//! introduction            the phone asks and shows the digits
//! two answers             120 seconds: the number chosen here, and the phone's "accept"
//! the file                as long as it moves; a minute of standing still ends it
//! the phone's last word   60 seconds
//! ```
//!
//! # When it is "sent"
//!
//! Only if every byte was acknowledged by the phone's computer AND the phone then said, inside
//! the encrypted session, that it has the file or that it is leaving. A phone leaves on its own
//! only when it is done: Google's own sender takes the same sign for "complete" (google/nearby,
//! `OutgoingShareSession::OnConnectionDisconnected`). A phone that gives up says "cancel" first.
//! A connection that just ends proves nothing, since anyone on the network can end one: that is
//! `Unconfirmed`, and so is silence.

use std::fs::File;
use std::os::fd::BorrowedFd;
use std::os::unix::fs::{FileExt, MetadataExt};

use crate::channel::{self, Incoming};
use crate::clock::Moment;
use crate::gate::{self, Choice, Digits, Standing, Why};
use crate::share::{self, About, Said};
use crate::talk::{Event, Line};
use crate::wire::Link;
use crate::{limits, Error};

/// What the window is told on the way.
#[derive(Clone, PartialEq, Eq)]
pub enum Note {
    /// The phone asks now and shows its digits. Show these three numbers. Which one is right is
    /// not told to the window: it only passes on what the person chose.
    Numbers([String; 3]),
    /// The phone accepted before a number was chosen. It shows its digits no longer, so the
    /// person may have nothing to compare: offer a new code beside the three numbers.
    AcceptedFirst,
    /// The right number was chosen; the phone has not accepted yet.
    Chosen,
    /// Both answers are in, and the file goes: bytes of the file the phone's computer has.
    Sending { sent: u64 },
    /// Every byte is with the phone's computer. Its last word is missing.
    Confirming,
}

impl std::fmt::Debug for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Note::Numbers(_) => f.write_str("Numbers(hidden)"),
            Note::AcceptedFirst => f.write_str("AcceptedFirst"),
            Note::Chosen => f.write_str("Chosen"),
            Note::Sending { sent } => write!(f, "Sending({sent})"),
            Note::Confirming => f.write_str("Confirming"),
        }
    }
}

/// How the phone said that it has the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Proof {
    /// It acknowledged the file by its number.
    Acknowledged,
    /// After the last byte it said that it is leaving.
    Left,
}

/// How it ended. Only `Sent` means that the phone has the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    Sent(Proof),
    /// Every byte went out, but the phone never said that it has the file.
    Unconfirmed,
    /// The connection ended, or stood still, before the whole file was out.
    Lost,
    /// The connection was made, but no session came of it: refused, broken, or not Quick Share.
    Failed,
    Declined,
    NoRoom,
    Unsupported,
    /// The phone stopped it after it had accepted, or while it asked.
    Cancelled,
    WrongNumber,
    /// 120 seconds without both answers. Was it the number that was missing here?
    TimeRanOut { chosen: bool },
    /// The file is not what it was when it was opened.
    Changed,
    Unreadable,
    /// "Stop" or "Don't send", or the window is gone.
    Stopped,
    /// "Make a new code": like `Stopped`, and the window starts again.
    NewCode,
}

/// What the person did in the window.
#[derive(Clone, Debug)]
pub enum Command {
    Choose(Digits),
    Stop,
    NewCode,
    /// Not a command, or one that does not fit now.
    Nothing,
}

/// Where commands come from and notes go to.
pub trait Window {
    /// Readable when a command waits, or when the window is gone.
    fn descriptor(&self) -> BorrowedFd<'_>;
    /// Called when the descriptor is readable. Reads what is there and no more; `Stop` when the
    /// window is gone. Several commands at once come one by one, `Nothing` ends them.
    fn command(&mut self) -> Command;
    fn note(&mut self, note: Note);
}

/// What the file looked like when it was opened.
#[derive(PartialEq, Eq)]
struct Look {
    size: u64,
    changed: (i64, i64),
}

fn look(file: &File) -> std::io::Result<Look> {
    let about = file.metadata()?;
    Ok(Look { size: about.len(), changed: (about.mtime(), about.mtime_nsec()) })
}

struct Sending<'a, L, W> {
    line: Line<L>,
    file: &'a File,
    about: &'a About,
    first_look: Look,
    payload: i64,
    window: &'a mut W,
    /// Bytes of the file sealed so far.
    sealed: u64,
    /// Where the last sealed piece ends, counted in all bytes of the connection.
    mark: u64,
    noted: Option<(u64, Moment)>,
    all_sealed: bool,
}

/// Sends `file` over `link`, a fresh connection to the phone. `about.name` should come from
/// `share::file_name`, and `about.size` must be the file's size.
pub fn send<L: Link>(link: L, file: &File, about: &About, window: &mut impl Window) -> End {
    let Ok(first_look) = look(file) else { return End::Unreadable };
    if first_look.size != about.size || about.size > i64::MAX as u64 {
        return End::Changed;
    }
    // The key exchange does not listen to the window: 15 seconds at most, and the window can
    // end this program at any time.
    let Ok(line) = Line::connect(link) else { return End::Failed };
    let mut sending =
        Sending { line, file, about, first_look, payload: channel::new_id(), window, sealed: 0, mark: 0, noted: None, all_sealed: false };
    let end = match sending.all_steps() {
        Ok(end) | Err(end) => end,
    };
    // A phone that still waits for us is told; one that left or said no knows.
    let tell = matches!(end, End::WrongNumber | End::TimeRanOut { .. } | End::Changed | End::Unreadable | End::Stopped | End::NewCode);
    sending.line.session().stop();
    let cancel = share::cancel();
    sending.line.leave(tell.then_some(cancel.as_slice()));
    end
}

impl<L: Link, W: Window> Sending<'_, L, W> {
    fn all_steps(&mut self) -> Result<End, End> {
        self.line.say(channel::new_id(), &share::paired_key()).map_err(|_| End::Failed)?;
        self.word(Said::PairedKey)?;
        self.line.say(channel::new_id(), &share::paired_key_result()).map_err(|_| End::Failed)?;
        self.word(Said::PairedKeyResult)?;
        self.line.introduce(channel::new_id(), &share::introduction(self.about, self.payload)).map_err(|_| End::Failed)?;
        let numbers = gate::three(self.line.session().digits()).map(|digits| digits.text());
        self.window.note(Note::Numbers(numbers));
        self.two_answers()?;
        self.file()?;
        self.last_word()
    }

    /// What an error means depends on how far we are.
    fn meaning(&mut self, _why: Error) -> End {
        // With the whole file out of this program, nobody here can say that the phone lacks it.
        if self.all_sealed && self.line.all_handed_over() {
            End::Unconfirmed
        } else {
            End::Lost
        }
    }

    /// Has the phone's computer acknowledged every byte of the file?
    fn all_arrived(&mut self) -> bool {
        self.all_sealed && self.line.acknowledged() >= self.mark
    }

    /// One wait. Commands that stop are handled here, and the phone's "cancel".
    fn wait(&mut self, until: Moment, want_room: bool) -> Result<Happened, End> {
        match self.line.wait(self.window.descriptor(), until, want_room) {
            Ok(Event::Caller) => match self.window.command() {
                Command::Stop => Err(End::Stopped),
                Command::NewCode => Err(End::NewCode),
                Command::Choose(digits) => Ok(Happened::Chose(digits)),
                Command::Nothing => Ok(Happened::Nothing),
            },
            Ok(Event::Phone(Incoming::Message { data, .. })) => match share::read(&data) {
                Said::Cancel => Err(End::Cancelled),
                said => Ok(Happened::Said(said)),
            },
            Ok(Event::Phone(Incoming::Stopped)) => Err(End::Cancelled),
            Ok(Event::Phone(Incoming::Disconnecting)) => Ok(Happened::Left),
            Ok(Event::Phone(Incoming::Acknowledged { id })) => Ok(Happened::Acknowledged(id)),
            Ok(Event::Phone(_)) => Ok(Happened::Nothing),
            Ok(Event::Room) => Ok(Happened::Room),
            Ok(Event::Late) => Ok(Happened::Late),
            Err(why) => Err(self.meaning(why)),
        }
    }

    /// Waits for one of the messages that come before the introduction.
    fn word(&mut self, wanted: Said) -> Result<(), End> {
        let until = Moment::now() + limits::NEXT_WORD;
        loop {
            match self.wait(until, false).map_err(|end| if end == End::Lost { End::Failed } else { end })? {
                Happened::Said(said) if said == wanted => return Ok(()),
                // An answer to a question that was not asked is not an answer.
                Happened::Said(Said::Accept) | Happened::Left | Happened::Late => return Err(End::Failed),
                _ => {}
            }
        }
    }

    fn two_answers(&mut self) -> Result<(), End> {
        // The question's own end is shorter; this one is never reached.
        let until = Moment::now() + limits::QUESTION * 2;
        loop {
            let happened = self.wait(until, false)?;
            let now = Moment::now();
            let before = self.line.session().standing(now);
            match happened {
                Happened::Chose(digits) => {
                    if self.line.session().choose(&digits, now) == Choice::Right && !matches!(before, Standing::PhoneFirst { .. }) {
                        self.window.note(Note::Chosen);
                    }
                }
                Happened::Said(Said::Accept) => {
                    self.line.session().phone_answered(true, now);
                    if matches!(before, Standing::Asking { .. }) {
                        self.window.note(Note::AcceptedFirst);
                    }
                }
                Happened::Said(Said::Reject) => return Err(End::Declined),
                Happened::Said(Said::NoRoom) => return Err(End::NoRoom),
                Happened::Said(Said::Unsupported) => return Err(End::Unsupported),
                Happened::Said(Said::TimedOut) => return Err(End::TimeRanOut { chosen: self.line.session().number_chosen() }),
                Happened::Left => return Err(End::Cancelled),
                _ => {}
            }
            match self.line.session().standing(now) {
                Standing::Open => return Ok(()),
                Standing::Shut(Why::WrongNumber) => return Err(End::WrongNumber),
                Standing::Shut(Why::TimeRanOut) => return Err(End::TimeRanOut { chosen: self.line.session().number_chosen() }),
                Standing::Shut(Why::Phone) => return Err(End::Failed),
                // Two choices at once: the window's fault, not a wrong number.
                Standing::Shut(Why::Stopped | Why::ChosenTwice) => return Err(End::Stopped),
                _ => {}
            }
        }
    }

    fn note_progress(&mut self, always: bool) {
        // Frames are a little larger than what they carry, so this is a little low, never high.
        let sent = self.sealed.saturating_sub(self.mark.saturating_sub(self.line.acknowledged()));
        let now = Moment::now();
        let due = self.noted.is_none_or(|(last, at)| sent > last && now.since(at) >= limits::PROGRESS);
        if due || (always && self.noted.is_none_or(|(last, _)| sent > last)) {
            self.noted = Some((sent, now));
            self.window.note(Note::Sending { sent });
        }
    }

    fn file(&mut self) -> Result<(), End> {
        let mut piece = vec![0u8; limits::FILE_CHUNK.min(usize::try_from(self.about.size).unwrap_or(usize::MAX))];
        self.note_progress(true);
        loop {
            // The next piece only when nothing waits here: "Stop" then stops within one piece.
            loop {
                match self.wait(Moment::now() + limits::PROGRESS, true)? {
                    Happened::Room => break,
                    // Before the last byte this is not a "thank you".
                    Happened::Left => return Err(End::Cancelled),
                    _ => self.note_progress(false),
                }
            }
            self.note_progress(false);
            let left = self.about.size - self.sealed;
            let length = piece.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            if length > 0 {
                self.file.read_exact_at(&mut piece[..length], self.sealed).map_err(|e| match e.kind() {
                    std::io::ErrorKind::UnexpectedEof => End::Changed,
                    _ => End::Unreadable,
                })?;
            }
            // After reading, before sealing: the end mark never goes out for a file that
            // changed under our hands.
            if look(self.file).map_err(|_| End::Unreadable)? != self.first_look {
                return Err(End::Changed);
            }
            // As phones do it: all the bytes, then an empty piece that says "that was all".
            let last = length == 0;
            self.line
                .file_chunk(self.payload, &self.about.name, self.about.size, self.sealed, &piece[..length], last)
                .map_err(|_| End::Failed)?;
            self.sealed += length as u64;
            self.mark = self.line.queued();
            if last {
                return Ok(());
            }
        }
    }

    fn sent(&mut self, proof: Proof) -> End {
        self.note_progress(true);
        End::Sent(proof)
    }

    fn last_word(&mut self) -> Result<End, End> {
        self.all_sealed = true;
        // The rest still has to reach the phone's computer. That takes as long as it moves
        // (`Line` ends it after a minute of standing still); only then does this minute start.
        let mut until = None;
        loop {
            if until.is_none() && self.all_arrived() {
                self.note_progress(true);
                self.window.note(Note::Confirming);
                until = Some(Moment::now() + limits::CONFIRM);
            }
            match self.wait(until.unwrap_or_else(|| Moment::now() + limits::PROGRESS), false)? {
                Happened::Acknowledged(id) if id == Some(self.payload) && self.all_arrived() => return Ok(self.sent(Proof::Acknowledged)),
                Happened::Left if self.all_arrived() => return Ok(self.sent(Proof::Left)),
                Happened::Left => return Ok(End::Cancelled),
                Happened::Late if until.is_some_and(|end| Moment::now() >= end) => return Ok(End::Unconfirmed),
                _ if until.is_none() => self.note_progress(false),
                _ => {}
            }
        }
    }
}

enum Happened {
    Chose(Digits),
    Said(Said),
    Left,
    Acknowledged(Option<i64>),
    Room,
    Late,
    Nothing,
}
