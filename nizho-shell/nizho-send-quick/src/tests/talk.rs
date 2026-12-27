//! Waiting for the phone and the person at once, over a connection on 127.0.0.1.

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::thread;
use std::time::Duration;

use crate::clock::Moment;

use super::{bytes_frame, keep_alive_frame, offline_frame, read, write, Odd, Phone};
use crate::channel::Incoming;
use crate::gate::{Choice, Digits, Standing, Why};
use crate::proto::offline;
use crate::talk::{Event, Line};
use crate::{limits, Error};

/// A line to a pretend phone, the phone's end, and the caller's descriptor with its other end.
fn line() -> (Line<TcpStream>, Phone, TcpStream, UnixStream, UnixStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let phone = thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        (Phone::answer(&mut stream, &Odd::default()).unwrap(), stream)
    });
    let line = Line::connect(TcpStream::connect(address).unwrap()).unwrap();
    let (phone, stream) = phone.join().unwrap();
    // A test that waits for a frame that never comes fails instead of hanging.
    stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let (window, commands) = UnixStream::pair().unwrap();
    (line, phone, stream, window, commands)
}

fn after(milliseconds: u64) -> Moment {
    Moment::now() + Duration::from_millis(milliseconds)
}

/// Hands over what waits to be sent.
fn flush(line: &mut Line<TcpStream>, commands: &UnixStream) {
    assert!(matches!(line.wait(commands.as_fd(), after(3000), true), Ok(Event::Room)));
}

fn is_message(event: Result<Event, Error>, wanted: &[u8]) -> bool {
    matches!(event, Ok(Event::Phone(Incoming::Message { data, .. })) if data == wanted)
}

#[test]
fn the_person_and_the_phone_in_either_order() {
    for phone_first in [false, true] {
        let (mut line, mut phone, mut stream, mut window, commands) = line();
        line.introduce(1, b"about the file").unwrap();
        flush(&mut line, &commands);
        for _ in 0..2 {
            phone.open(&read(&mut stream).unwrap());
        }
        let file = |line: &mut Line<TcpStream>| line.file_chunk(9, "lake.jpg", 5, 0, b"FILE!", true);
        for turn in 0..2 {
            assert_eq!(file(&mut line), Err(Error::NotApproved));
            if (turn == 0) == phone_first {
                write(&mut stream, &phone.seal(&bytes_frame(5, 6, 0, b"accept", true)));
                assert!(is_message(line.wait(commands.as_fd(), after(3000), false), b"accept"));
                line.session().phone_answered(true, Moment::now());
            } else {
                window.write_all(b"n").unwrap();
                assert!(matches!(line.wait(commands.as_fd(), after(3000), false), Ok(Event::Caller)));
                std::io::Read::read_exact(&mut &commands, &mut [0]).unwrap();
                assert_eq!(line.session().choose(&Digits::parse(&phone.digits).unwrap(), Moment::now()), Choice::Right);
            }
        }
        file(&mut line).unwrap();
        flush(&mut line, &commands);
        let got = phone.open(&read(&mut stream).unwrap()).payload_transfer.unwrap();
        assert_eq!(got.payload_chunk.unwrap().body.unwrap(), b"FILE!");
        // Nothing but the two introduction frames came before it.
        assert_eq!(phone.received, 3);
    }
}

#[test]
fn the_connection_is_kept_alive_while_nobody_answers() {
    let (mut line, mut phone, mut stream, _window, commands) = line();
    line.introduce(1, b"about the file").unwrap();
    flush(&mut line, &commands);
    // The phone asks for a sign of life; it is answered without the caller noticing.
    write(&mut stream, &phone.seal(&keep_alive_frame(false)));
    let start = Moment::now();
    assert!(matches!(line.wait(commands.as_fd(), start + limits::ALIVE + Duration::from_secs(1), false), Ok(Event::Late)));
    assert!(start.passed() < limits::ALIVE + Duration::from_secs(3));
    assert!(matches!(line.session().standing(Moment::now()), Standing::Asking { .. }));
    let mut signs = Vec::new();
    for _ in 0..4 {
        let frame = phone.open(&read(&mut stream).unwrap());
        if frame.r#type == Some(offline::KEEP_ALIVE) {
            signs.push(frame.keep_alive.unwrap().ack.unwrap());
        }
    }
    // An answer to the phone's, then one of our own after 10 seconds.
    assert_eq!(signs, [true, false]);
}

#[test]
fn the_wait_ends_with_the_question_and_with_the_gate() {
    // The question began 119 seconds ago: the wait ends a second later, not after the caller's
    // hour, and the right number no longer helps.
    let (mut line, phone, _stream, _window, commands) = line();
    let begun = Moment::now().before(limits::QUESTION - Duration::from_secs(1));
    line.session().introduce(1, b"x", begun).unwrap();
    let start = Moment::now();
    assert!(matches!(line.wait(commands.as_fd(), after(3_600_000), false), Ok(Event::Late)));
    assert!(start.passed() < Duration::from_secs(3));
    assert_eq!(line.session().standing(Moment::now()), Standing::Shut(Why::TimeRanOut));
    assert_eq!(line.session().choose(&Digits::parse(&phone.digits).unwrap(), Moment::now()), Choice::TooLate);
    assert_eq!(line.file_chunk(9, "a", 1, 0, b"x", true), Err(Error::NotApproved));

    // "Don't send": the wait does not begin again.
    let (mut line, _phone, _stream, _window, commands) = self::line();
    line.introduce(1, b"x").unwrap();
    flush(&mut line, &commands);
    line.session().stop();
    let start = Moment::now();
    assert!(matches!(line.wait(commands.as_fd(), after(60_000), false), Ok(Event::Late)));
    assert!(start.passed() < Duration::from_secs(1));
}

#[test]
fn a_window_that_is_gone_ends_the_wait() {
    let (mut line, _phone, _stream, window, commands) = line();
    line.introduce(1, b"x").unwrap();
    flush(&mut line, &commands);
    drop(window);
    assert!(matches!(line.wait(commands.as_fd(), after(60_000), false), Ok(Event::Caller)));
}

#[test]
fn a_frame_in_crumbs_is_put_together_and_does_not_hold_up_the_person() {
    let (mut line, mut phone, mut stream, mut window, commands) = line();
    line.introduce(1, b"x").unwrap();
    flush(&mut line, &commands);
    stream.set_nodelay(true).unwrap();
    let frame = phone.seal(&bytes_frame(5, 6, 0, b"answer", true));
    let whole = [&(frame.len() as u32).to_be_bytes()[..], &frame].concat();
    // Half a frame, then silence: the window's command still gets through at once.
    let (first, rest) = whole.split_at(whole.len() / 2);
    for byte in first {
        stream.write_all(&[*byte]).unwrap();
    }
    assert!(matches!(line.wait(commands.as_fd(), after(200), false), Ok(Event::Late)));
    window.write_all(b"n").unwrap();
    let start = Moment::now();
    assert!(matches!(line.wait(commands.as_fd(), after(60_000), false), Ok(Event::Caller)));
    assert!(start.passed() < Duration::from_secs(1));
    std::io::Read::read_exact(&mut &commands, &mut [0]).unwrap();
    // The other half, with the start of the next frame behind it.
    let next = phone.seal(&bytes_frame(6, 4, 0, b"more", true));
    stream.write_all(&[rest, &(next.len() as u32).to_be_bytes(), &next].concat()).unwrap();
    assert!(is_message(line.wait(commands.as_fd(), after(3000), false), b"answer"));
    assert!(is_message(line.wait(commands.as_fd(), after(3000), false), b"more"));

    // Both have something to say: the person first.
    let last = phone.seal(&bytes_frame(7, 4, 0, b"last", true));
    write(&mut stream, &last);
    window.write_all(b"n").unwrap();
    thread::sleep(Duration::from_millis(100));
    assert!(matches!(line.wait(commands.as_fd(), after(3000), false), Ok(Event::Caller)));
    std::io::Read::read_exact(&mut &commands, &mut [0]).unwrap();
    assert!(is_message(line.wait(commands.as_fd(), after(3000), false), b"last"));
}

#[test]
fn a_frame_that_never_ends_ends_the_session() {
    let (mut line, _phone, mut stream, _window, commands) = line();
    line.introduce(1, b"x").unwrap();
    flush(&mut line, &commands);
    stream.write_all(&[0, 0, 0, 100, 1, 2, 3]).unwrap();
    let start = Moment::now();
    assert_eq!(line.wait(commands.as_fd(), after(60_000), false).err(), Some(Error::Timeout));
    assert!(start.passed() < limits::FRAME_TIME + Duration::from_secs(2));
    assert_eq!(line.say(1, b"x"), Err(Error::Dead));
}

#[test]
fn errors_end_the_session() {
    let ended = |mut line: Line<TcpStream>, commands: UnixStream, wanted: Option<Error>| {
        let got = line.wait(commands.as_fd(), after(5000), false).err().expect("an error");
        assert!(wanted.is_none_or(|w| w == got), "{got:?}");
        assert_eq!(line.session().standing(Moment::now()), Standing::Shut(Why::Stopped));
        assert_eq!(line.say(1, b"x"), Err(Error::Dead));
        assert_eq!(line.file_chunk(9, "a", 1, 0, b"x", true), Err(Error::Dead));
    };
    // An oversized frame, refused on its length alone.
    let (line_, _phone, mut stream, _window, commands) = line();
    stream.write_all(&(limits::FRAME_SEALED as u32 + 1).to_be_bytes()).unwrap();
    ended(line_, commands, Some(Error::TooBig));
    // An empty frame, and one of random bytes.
    for junk in [&[0u8, 0, 0, 0][..], &[0, 0, 0, 5, 1, 2, 3, 4, 5]] {
        let (line_, _phone, mut stream, _window, commands) = line();
        stream.write_all(junk).unwrap();
        ended(line_, commands, None);
    }
    // The connection closes between frames, and in the middle of one.
    for part in [&[][..], &[0, 0, 0, 9, 1]] {
        let (line_, _phone, mut stream, _window, commands) = line();
        stream.write_all(part).unwrap();
        drop(stream);
        ended(line_, commands, Some(Error::Closed));
    }
    // A flood of signs of life.
    let (line_, mut phone, mut stream, _window, commands) = line();
    for _ in 0..=limits::FRAMES_A_MINUTE {
        write(&mut stream, &phone.seal(&keep_alive_frame(true)));
    }
    ended(line_, commands, Some(Error::TooBig));
}

#[test]
fn a_phone_that_leaves_is_reported() {
    let (mut line, mut phone, mut stream, _window, commands) = line();
    line.introduce(1, b"x").unwrap();
    flush(&mut line, &commands);
    write(&mut stream, &phone.seal(&offline_frame(offline::DISCONNECTION, |_| {})));
    assert!(matches!(line.wait(commands.as_fd(), after(3000), false), Ok(Event::Phone(Incoming::Disconnecting))));
}

#[test]
fn leaving_gets_the_last_words_through_and_reads_what_was_still_said() {
    let (mut line, mut phone, mut stream, _window, commands) = line();
    line.introduce(1, b"x").unwrap();
    flush(&mut line, &commands);
    // 200 KiB from the phone that nobody has read yet. Closing now would reset the connection.
    for id in 0..4 {
        write(&mut stream, &phone.seal(&bytes_frame(id, 50_000, 0, &[7; 50_000], true)));
    }
    let start = Moment::now();
    let leaving = thread::spawn(move || line.leave(Some(b"cancel")));
    let mut kinds = Vec::new();
    while kinds.last() != Some(&offline::DISCONNECTION) {
        kinds.push(phone.open(&read(&mut stream).unwrap()).r#type.unwrap());
    }
    // Introduction, "cancel" (two frames each), "leaving", and then a proper end of the stream.
    assert_eq!(kinds, [offline::PAYLOAD_TRANSFER, offline::PAYLOAD_TRANSFER, offline::PAYLOAD_TRANSFER, offline::PAYLOAD_TRANSFER, offline::DISCONNECTION]);
    // The end, not a reset: that could cost the phone what it has not read yet.
    assert_eq!(std::io::Read::read(&mut stream, &mut [0]).unwrap(), 0);
    thread::sleep(Duration::from_millis(100));
    assert!(stream.take_error().unwrap().is_none());
    drop(stream);
    leaving.join().unwrap();
    assert!(start.passed() < Duration::from_secs(2));
}

#[test]
fn leaving_a_phone_that_does_not_care_takes_four_seconds_at_most() {
    let (mut line, _phone, stream, _window, commands) = line();
    line.introduce(1, b"x").unwrap();
    flush(&mut line, &commands);
    let start = Moment::now();
    line.leave(None);
    assert!(start.passed() < limits::LEAVE * 2 + Duration::from_secs(1));
    drop(stream);
}

#[test]
fn a_phone_that_takes_nothing_holds_up_neither_the_person_nor_the_end() {
    let (mut line, phone, _stream, mut window, commands) = line();
    line.introduce(1, b"x").unwrap();
    line.session().choose(&Digits::parse(&phone.digits).unwrap(), Moment::now());
    line.session().phone_answered(true, Moment::now());
    // Pieces until the kernel takes no more.
    let piece = vec![5u8; limits::FILE_CHUNK];
    let mut offset = 0;
    while matches!(line.wait(commands.as_fd(), after(300), true), Ok(Event::Room)) {
        line.file_chunk(9, "a", 1 << 40, offset, &piece, false).unwrap();
        offset += piece.len() as u64;
        assert!(offset < 1 << 30);
    }
    assert!(line.acknowledged() < line.queued());
    window.write_all(b"n").unwrap();
    let start = Moment::now();
    assert!(matches!(line.wait(commands.as_fd(), after(60_000), true), Ok(Event::Caller)));
    assert!(start.passed() < Duration::from_secs(1));
    line.session().stop();
    line.leave(Some(b"cancel"));
    assert!(start.passed() < limits::LEAVE * 2 + Duration::from_secs(1));
}
