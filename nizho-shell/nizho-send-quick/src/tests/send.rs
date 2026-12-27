//! The whole sending against pretend phones on 127.0.0.1: every end there is, and in each case
//! what the phone got.

use std::fs::File;
use std::io::Write;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use prost::Message;

use super::{bytes_frame, offline_frame, payload_frame, read, write, Dice, Odd, Phone};
use crate::clock::Moment;
use crate::gate::Digits;
use crate::lines;
use crate::proto::{offline, sharing};
use crate::send::{send, Command, End, Note, Proof, Window};
use crate::share::About;

/// The phone's end, after the key exchange.
struct Receiver {
    phone: Phone,
    stream: TcpStream,
    id: i64,
    /// What came in "file" payloads. Whatever happens, this is what the phone has.
    file: Vec<u8>,
    whole: bool,
    /// The file as the introduction told it.
    told: Option<sharing::FileMetadata>,
    /// The kinds of the laptop's own messages, in order.
    heard: Vec<i32>,
    left: bool,
}

impl Receiver {
    fn say(&mut self, kind: i32, status: Option<i32>) {
        let v1 = sharing::V1Frame { r#type: Some(kind), connection_response: status.map(|s| sharing::ConnectionResponse { status: Some(s) }), ..Default::default() };
        let data = sharing::Frame { version: Some(1), v1: Some(v1) }.encode_to_vec();
        self.id += 1;
        for frame in [bytes_frame(self.id, data.len() as i64, 0, &data, false), bytes_frame(self.id, data.len() as i64, data.len() as i64, b"", true)] {
            self.frame(&frame);
        }
    }

    fn frame(&mut self, frame: &[u8]) {
        let sealed = self.phone.seal(frame);
        write(&mut self.stream, &sealed);
    }

    fn leave(&mut self) {
        self.frame(&offline_frame(offline::DISCONNECTION, |f| f.disconnection = Some(offline::Disconnection::default())));
    }

    /// Takes one frame. False when the laptop has closed.
    fn take(&mut self) -> bool {
        let Some(frame) = read(&mut self.stream) else { return false };
        let v1 = self.phone.open(&frame);
        match v1.r#type {
            Some(offline::DISCONNECTION) => self.left = true,
            Some(offline::PAYLOAD_TRANSFER) => {
                let transfer = v1.payload_transfer.unwrap();
                let (header, chunk) = (transfer.payload_header.unwrap(), transfer.payload_chunk.unwrap());
                let body = chunk.body.unwrap_or_default();
                if header.r#type == Some(offline::PAYLOAD_FILE) {
                    let told = self.told.as_ref().expect("a file after its introduction");
                    assert_eq!((header.id, header.total_size), (told.payload_id, told.size));
                    assert_eq!(chunk.offset, Some(self.file.len() as i64));
                    self.file.extend_from_slice(&body);
                    self.whole |= chunk.flags == Some(1);
                } else if !body.is_empty() {
                    let v1 = sharing::Frame::decode(body.as_slice()).unwrap().v1.unwrap();
                    self.heard.push(v1.r#type.unwrap());
                    if let Some(introduction) = v1.introduction {
                        assert_eq!(introduction.file_metadata.len(), 1);
                        self.told = introduction.file_metadata.into_iter().next();
                    }
                    if let Some(key) = v1.paired_key_encryption {
                        assert_eq!((key.signed_data.unwrap().len(), key.secret_id_hash.unwrap().len()), (72, 6));
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// Up to the introduction: from here on a real phone asks and shows its digits.
    fn asks(&mut self) {
        self.say(sharing::PAIRED_KEY_ENCRYPTION, None);
        self.say(sharing::PAIRED_KEY_RESULT, None);
        while self.told.is_none() {
            assert!(self.take(), "the laptop left before the introduction");
        }
        assert_eq!(self.heard, [sharing::PAIRED_KEY_ENCRYPTION, sharing::PAIRED_KEY_RESULT, sharing::INTRODUCTION]);
    }

    fn takes_all(&mut self) {
        while !self.whole {
            assert!(self.take(), "the laptop left before the end of the file");
        }
    }

    /// Reads until the laptop closes.
    fn rest(&mut self) {
        while self.take() {}
    }
}

/// What the person does when a note comes: a line for the program.
type Person = Box<dyn FnMut(&Note, &str) -> Option<Command> + Send>;

struct TestWindow {
    commands: UnixStream,
    notes: mpsc::Sender<Note>,
}

impl Window for TestWindow {
    fn descriptor(&self) -> BorrowedFd<'_> {
        self.commands.as_fd()
    }

    fn command(&mut self) -> Command {
        lines::read_line(&mut self.commands, 200).map_or(Command::Stop, |line| lines::read_command(&line))
    }

    fn note(&mut self, note: Note) {
        let _ = self.notes.send(note);
    }
}

struct Result {
    end: End,
    notes: Vec<Note>,
    phone: Receiver,
}

fn about(size: u64) -> About {
    About { name: "நிழல் \"lake\".jpg".into(), mime: "image/jpeg".into(), size }
}

/// Sends `contents` to a phone that does what `phone` says, with a person who does what `person`
/// says. `change` gets the file after each note.
fn run(contents: &[u8], phone: impl FnOnce(&mut Receiver) + Send + 'static, person: Person) -> Result {
    run_with(contents, phone, person, |_, _| {})
}

fn run_with(contents: &[u8], phone: impl FnOnce(&mut Receiver) + Send + 'static, mut person: Person, change: impl Fn(&Note, &File) + Send + 'static) -> Result {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    // The digits, for the person, who reads them from the phone.
    let (show, digits) = mpsc::channel::<String>();
    let phone = thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let keys = Phone::answer(&mut stream, &Odd::default()).unwrap();
        let _ = show.send(keys.digits.clone());
        let mut receiver = Receiver { phone: keys, stream, id: 100, file: Vec::new(), whole: false, told: None, heard: Vec::new(), left: false };
        phone(&mut receiver);
        receiver
    });
    let (mut window, commands) = UnixStream::pair().unwrap();
    let (notes, hear) = mpsc::channel();
    // SAFETY: a new memory-backed file, owned at once.
    let file = unsafe { <File as std::os::fd::FromRawFd>::from_raw_fd(libc::memfd_create(c"test".as_ptr(), libc::MFD_CLOEXEC)) };
    (&file).write_all(contents).unwrap();
    let for_change = file.try_clone().unwrap();
    let watcher = thread::spawn(move || {
        let digits = digits.recv().unwrap_or_default();
        let mut all = Vec::new();
        for note in hear {
            change(&note, &for_change);
            if let Some(command) = person(&note, &digits) {
                let _ = lines::write_line(&mut window, &lines::command(&command));
            }
            all.push(note);
        }
        all
    });
    let mut test_window = TestWindow { commands, notes };
    let link = TcpStream::connect(address).unwrap();
    let end = send(link, &file, &about(contents.len() as u64), &mut test_window);
    drop(test_window);
    Result { end, notes: watcher.join().unwrap(), phone: phone.join().unwrap() }
}

/// Chooses the phone's number as soon as the three are shown. The right one must be among them.
fn chooses_right() -> Person {
    Box::new(|note, digits| match note {
        Note::Numbers(numbers) => {
            assert!(numbers.iter().any(|n| n == digits), "the phone's number is among the three");
            Digits::parse(digits).map(Command::Choose)
        }
        _ => None,
    })
}

fn does_nothing() -> Person {
    Box::new(|_, _| None)
}

fn data(size: usize) -> Vec<u8> {
    let mut dice = Dice(size as u64 | 1);
    (0..size).map(|_| dice.next() as u8).collect()
}

/// No byte of the file, and no end mark either.
fn got_nothing(result: &Result) {
    assert!(result.phone.file.is_empty() && !result.phone.whole);
    assert!(!result.notes.iter().any(|n| matches!(n, Note::Sending { .. } | Note::Confirming)));
}

/// The phone was told that we stop, and we left in the proper way.
fn was_told(result: &Result) {
    assert_eq!(result.phone.heard.last(), Some(&sharing::CANCEL));
    assert!(result.phone.left);
}

#[test]
fn files_of_every_size_arrive_whole_and_the_phone_says_so() {
    for size in [0, 1, 512 * 1024 - 1, 512 * 1024, 512 * 1024 + 1, 5_000_007] {
        let contents = data(size);
        let result = run(
            &contents,
            |phone| {
                phone.asks();
                phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
                phone.takes_all();
                phone.leave();
                phone.rest();
            },
            chooses_right(),
        );
        assert_eq!(result.end, End::Sent(Proof::Left), "{size} bytes");
        assert!(result.phone.file == contents, "{size} bytes");
        let told = result.phone.told.as_ref().unwrap();
        assert_eq!(told.name.as_deref(), Some("நிழல் \"lake\".jpg"));
        assert_eq!((told.size, told.r#type, told.mime_type.as_deref()), (Some(size as i64), Some(sharing::IMAGE), Some("image/jpeg")));
        // Progress only grows, ends at the whole, and "confirming" comes last.
        let sent: Vec<u64> = result.notes.iter().filter_map(|n| if let Note::Sending { sent } = n { Some(*sent) } else { None }).collect();
        assert!(sent.windows(2).all(|w| w[0] <= w[1]) && sent.first() == Some(&0) && sent.last() == Some(&(size as u64)), "{sent:?}");
        // A quick phone says goodbye before "confirming" is due.
        assert!(matches!(result.notes.last(), Some(Note::Confirming | Note::Sending { .. })));
        // Nothing was cancelled.
        assert!(!result.phone.heard.contains(&sharing::CANCEL));
    }
}

#[test]
fn an_acknowledgement_of_the_file_is_a_proof_and_one_of_something_else_is_not() {
    let ack = |id: i64| {
        offline_frame(offline::PAYLOAD_TRANSFER, |f| {
            f.payload_transfer = Some(offline::PayloadTransfer {
                packet_type: Some(offline::PACKET_ACK),
                payload_header: Some(offline::PayloadHeader { id: Some(id), ..Default::default() }),
                ..Default::default()
            })
        })
    };
    for right in [true, false] {
        let result = run(
            &data(1000),
            move |phone| {
                phone.asks();
                phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
                // Acknowledged before it came: worth nothing.
                let id = phone.told.as_ref().unwrap().payload_id.unwrap();
                phone.frame(&ack(id));
                phone.takes_all();
                phone.frame(&ack(if right { id } else { id ^ 1 }));
                phone.rest();
            },
            chooses_right(),
        );
        assert_eq!(result.end, if right { End::Sent(Proof::Acknowledged) } else { End::Unconfirmed });
    }
}

#[test]
fn without_the_phones_word_it_is_not_sent() {
    // Silence; the connection just ends; it is reset. The phone may have the file, or not.
    for how in 0..3 {
        let result = run(
            &data(100_000),
            move |phone| {
                phone.asks();
                phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
                phone.takes_all();
                match how {
                    0 => phone.rest(),
                    1 => phone.stream.shutdown(Shutdown::Both).unwrap(),
                    _ => {
                        let now = libc::linger { l_onoff: 1, l_linger: 0 };
                        // SAFETY: a live linger with its own size.
                        unsafe { libc::setsockopt(std::os::fd::AsRawFd::as_raw_fd(&phone.stream), libc::SOL_SOCKET, libc::SO_LINGER, (&now as *const libc::linger).cast(), 8) };
                        // Another connection takes its place, so that this one closes now.
                        let other = TcpListener::bind("127.0.0.1:0").unwrap();
                        phone.stream = TcpStream::connect(other.local_addr().unwrap()).unwrap();
                    }
                }
            },
            chooses_right(),
        );
        assert_eq!(result.end, End::Unconfirmed, "way {how}");
    }
}

#[test]
fn a_phone_that_leaves_or_vanishes_too_early_did_not_get_it() {
    for (how, wanted) in [(0, End::Cancelled), (1, End::Lost), (2, End::Cancelled), (3, End::Cancelled)] {
        let result = run(
            &data(20_000_000),
            move |phone| {
                phone.asks();
                phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
                while phone.file.len() < 1_000_000 {
                    assert!(phone.take());
                }
                match how {
                    0 => phone.leave(),
                    1 => return phone.stream.shutdown(Shutdown::Both).unwrap(),
                    2 => phone.say(sharing::CANCEL, None),
                    _ => phone.frame(&offline_frame(offline::PAYLOAD_TRANSFER, |f| {
                        f.payload_transfer = Some(offline::PayloadTransfer {
                            packet_type: Some(offline::PACKET_CONTROL),
                            control_message: Some(offline::ControlMessage { event: Some(2), offset: None }),
                            ..Default::default()
                        })
                    })),
                }
                phone.rest();
            },
            chooses_right(),
        );
        assert_eq!(result.end, wanted, "way {how}");
        assert!(!result.phone.whole && !result.notes.contains(&Note::Confirming));
    }
}

#[test]
fn a_phone_that_stops_taking_bytes_did_not_get_it() {
    // It keeps the connection and reads no more. Once in the middle of a large file; and once
    // with the whole file out of this program, but not on the phone's side, and then it even
    // says goodbye in the proper way.
    for (size, goodbye, wanted) in [(50_000_000, false, End::Lost), (2_000_000, true, End::Cancelled)] {
        let start = Moment::now();
        let result = run(
            &data(size),
            move |phone| {
                let little = 4096i32;
                // SAFETY: a live int with its own size.
                unsafe { libc::setsockopt(std::os::fd::AsRawFd::as_raw_fd(&phone.stream), libc::SOL_SOCKET, libc::SO_RCVBUF, (&little as *const i32).cast(), 4) };
                phone.asks();
                phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
                thread::sleep(Duration::from_millis(1000));
                if goodbye {
                    phone.leave();
                }
                thread::sleep(Duration::from_secs(5));
            },
            chooses_right(),
        );
        assert_eq!(result.end, wanted, "{size}");
        assert!(!result.notes.contains(&Note::Confirming));
        assert!(start.passed() < Duration::from_secs(12));
    }
}

#[test]
fn the_phones_no_is_told_apart_and_gives_nothing() {
    for (status, wanted) in [(2, End::Declined), (3, End::NoRoom), (4, End::Unsupported), (5, End::TimeRanOut { chosen: true }), (0, End::Declined), (77, End::Declined)] {
        let result = run(
            &data(1000),
            move |phone| {
                phone.asks();
                phone.say(sharing::RESPONSE, Some(status));
                phone.rest();
            },
            chooses_right(),
        );
        // The number may or may not have been chosen by then.
        let same = result.end == wanted || (status == 5 && matches!(result.end, End::TimeRanOut { .. }));
        assert!(same, "status {status}: {:?}", result.end);
        got_nothing(&result);
        assert!(result.phone.left);
    }
}

#[test]
fn a_wrong_number_gives_nothing_even_to_a_phone_that_accepted() {
    for accept_first in [true, false] {
        let result = run(
            &data(1000),
            move |phone| {
                phone.asks();
                if accept_first {
                    phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
                }
                phone.rest();
            },
            Box::new(|note, digits| match note {
                Note::Numbers(numbers) => numbers.iter().find(|n| *n != digits).and_then(|n| Digits::parse(n)).map(Command::Choose),
                _ => None,
            }),
        );
        assert_eq!(result.end, End::WrongNumber);
        got_nothing(&result);
        was_told(&result);
    }
}

#[test]
fn a_phone_that_accepts_first_waits_and_a_new_code_is_a_way_out() {
    // The window is told, and nothing leaves. Then either the number after all, or a new code.
    for new_code in [false, true] {
        let result = run(
            &data(1000),
            move |phone| {
                phone.asks();
                phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
                if !new_code {
                    phone.takes_all();
                    phone.leave();
                }
                phone.rest();
            },
            Box::new(move |note, digits| match note {
                Note::AcceptedFirst if new_code => Some(Command::NewCode),
                Note::AcceptedFirst => Digits::parse(digits).map(Command::Choose),
                _ => None,
            }),
        );
        assert!(matches!(result.notes[..2], [Note::Numbers(_), Note::AcceptedFirst]));
        if new_code {
            assert_eq!(result.end, End::NewCode);
            got_nothing(&result);
            was_told(&result);
        } else {
            assert_eq!(result.end, End::Sent(Proof::Left));
            // "Now accept on the phone" would be wrong: it has.
            assert!(!result.notes.contains(&Note::Chosen));
        }
    }
}

#[test]
fn the_usual_order_says_that_the_phone_is_next() {
    let (chosen, wait) = mpsc::channel();
    let result = run(
        &data(10),
        move |phone| {
            phone.asks();
            wait.recv().unwrap();
            phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
            phone.takes_all();
            phone.leave();
            phone.rest();
        },
        Box::new(move |note, digits| match note {
            Note::Numbers(_) => Digits::parse(digits).map(Command::Choose),
            Note::Chosen => {
                chosen.send(()).unwrap();
                None
            }
            _ => None,
        }),
    );
    assert_eq!(result.end, End::Sent(Proof::Left));
    assert!(matches!(result.notes[..2], [Note::Numbers(_), Note::Chosen]));
}

#[test]
fn stop_works_at_every_moment() {
    // While the phone asks.
    let result = run(
        &data(1000),
        |phone| {
            phone.asks();
            phone.rest();
        },
        Box::new(|note, _| matches!(note, Note::Numbers(_)).then_some(Command::Stop)),
    );
    assert_eq!(result.end, End::Stopped);
    got_nothing(&result);
    was_told(&result);

    // In the middle of a file that the phone takes slowly.
    let result = run(
        &data(30_000_000),
        |phone| {
            phone.asks();
            phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
            while phone.file.len() < 2_000_000 {
                assert!(phone.take());
                thread::sleep(Duration::from_millis(20));
            }
            phone.rest();
        },
        Box::new(|note, digits| match note {
            Note::Numbers(_) => Digits::parse(digits).map(Command::Choose),
            Note::Sending { sent } if *sent > 0 => Some(Command::Stop),
            _ => None,
        }),
    );
    assert_eq!(result.end, End::Stopped);
    assert!(!result.phone.whole && result.phone.file.len() < 30_000_000);
    was_told(&result);
}

#[test]
fn a_file_that_changes_under_our_hands_never_gets_its_end_mark() {
    for cut in [true, false] {
        let result = run_with(
            &data(20_000_000),
            |phone| {
                phone.asks();
                phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
                while phone.file.len() < 3_000_000 && phone.take() {}
                thread::sleep(Duration::from_millis(300));
                phone.rest();
            },
            chooses_right(),
            move |note, file| {
                if matches!(note, Note::Sending { sent } if *sent > 0) {
                    if cut {
                        file.set_len(100).unwrap();
                    } else {
                        std::os::unix::fs::FileExt::write_all_at(file, b"other", 19_000_000).unwrap();
                    }
                }
            },
        );
        assert_eq!(result.end, End::Changed);
        assert!(!result.phone.whole);
        was_told(&result);
    }
}

#[test]
fn phones_that_do_not_keep_to_the_order_get_nothing() {
    // "Accept" before anything was asked; leaving at once; a file from the phone; a flood.
    for how in 0..5 {
        let start = Moment::now();
        let result = run(
            &data(1000),
            move |phone| {
                match how {
                    0 => phone.say(sharing::RESPONSE, Some(sharing::ACCEPT)),
                    1 => phone.leave(),
                    2 => phone.frame(&payload_frame(offline::PAYLOAD_FILE, 1, 5, 0, b"hello", true)),
                    3 => {
                        for _ in 0..300 {
                            phone.say(77, None);
                        }
                    }
                    _ => phone.stream.write_all(&[0, 0, 0, 3, 1, 2, 3]).unwrap(),
                }
                phone.rest();
            },
            chooses_right(),
        );
        assert_eq!(result.end, End::Failed, "way {how}");
        // At once, not when the time for the next word is over.
        assert!(start.passed() < Duration::from_secs(6), "way {how}");
        got_nothing(&result);
        assert!(result.phone.told.is_none(), "way {how}: not even the file's name");
    }
}

#[test]
fn two_accepts_or_words_nobody_knows_change_nothing() {
    let result = run(
        &data(1000),
        |phone| {
            phone.asks();
            phone.say(99, None);
            phone.say(sharing::PAIRED_KEY_RESULT, None);
            phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
            phone.takes_all();
            phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
            phone.leave();
            phone.rest();
        },
        chooses_right(),
    );
    assert_eq!(result.end, End::Sent(Proof::Left));

    // Two accepts while the number is missing: that is not a phone we understand.
    let result = run(
        &data(1000),
        |phone| {
            phone.asks();
            phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
            phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
            phone.rest();
        },
        does_nothing(),
    );
    assert_eq!(result.end, End::Failed);
    got_nothing(&result);
}

#[test]
fn not_quick_share_at_all_is_a_failure_and_soon() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let other = thread::spawn(move || listener.accept().unwrap().0.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n"));
    let (_window, commands) = UnixStream::pair().unwrap();
    let file = File::open("/dev/null").unwrap();
    let start = Moment::now();
    let end = send(TcpStream::connect(address).unwrap(), &file, &about(0), &mut TestWindow { commands, notes: mpsc::channel().0 });
    assert_eq!(end, End::Failed);
    assert!(start.passed() < Duration::from_secs(5));
    let _ = other.join().unwrap();
}

#[test]
fn fuzz_whole_sendings() {
    // Phones that do up to 8 random things in a random order, and people who choose right, wrong
    // or not at all. Whatever happens: contents only after an accept to our question and the
    // right number, and "sent" only if the phone has every byte and said so afterwards.
    super::fuzz::run("whole sendings", 1, |dice| {
        let contents = data(dice.below(4) * 300_000 + dice.below(3));
        let right = dice.below(3) > 0;
        let acts: Vec<usize> = (0..dice.below(9)).map(|_| dice.below(14)).collect();
        let first_asks = dice.below(8) > 0;
        let junk = dice.bytes(60);
        let shown = (acts.clone(), right, first_asks, contents.len());
        let (accepted, was_accepted) = mpsc::channel();
        let (confirmed, was_confirmed) = mpsc::channel();
        let result = run(
            &contents,
            move |phone| {
                if first_asks {
                    phone.asks();
                }
                for act in acts {
                    match act {
                        0..=3 => {
                            phone.say(sharing::RESPONSE, Some(sharing::ACCEPT));
                            let _ = accepted.send(phone.told.is_some());
                        }
                        4 => phone.say(sharing::RESPONSE, Some(act as i32 + junk.len() as i32 % 5)),
                        5 => phone.say(junk.len() as i32 % 9, None),
                        6 => {
                            let _ = confirmed.send(phone.whole);
                            phone.leave();
                        }
                        7 => phone.frame(&junk),
                        8 => phone.frame(&super::keep_alive_frame(junk.len() % 2 == 0)),
                        9 => {
                            let _ = phone.stream.write_all(&junk);
                        }
                        10 => {
                            let _ = phone.stream.shutdown(Shutdown::Both);
                        }
                        11 => phone.say(sharing::CANCEL, None),
                        _ => {
                            // Reads for a while, like a phone that has nothing to say.
                            let _ = phone.stream.set_read_timeout(Some(Duration::from_millis(30)));
                            while !phone.whole && phone.take() {}
                            let _ = phone.stream.set_read_timeout(Some(Duration::from_secs(20)));
                        }
                    }
                }
                // A closed writing side ends the sending soon; what is on the way is still read.
                let _ = phone.stream.shutdown(Shutdown::Write);
                phone.rest();
            },
            Box::new(move |note, digits| match note {
                Note::Numbers(_) if right => Digits::parse(digits).map(Command::Choose),
                Note::Numbers(numbers) => numbers.iter().find(|n| *n != digits).and_then(|n| Digits::parse(n)).map(Command::Choose),
                _ => None,
            }),
        );
        let accepted = was_accepted.iter().any(|after_question| after_question);
        if !right || !accepted {
            assert!(result.phone.file.is_empty() && !result.phone.whole, "{shown:?}: contents without both answers");
        }
        if matches!(result.end, End::Sent(_)) {
            assert!(result.phone.whole && result.phone.file == contents, "{shown:?}: sent, but the phone lacks some");
            assert!(was_confirmed.iter().any(|whole| whole), "{shown:?}: sent without the phone's word");
        }
    });
}
