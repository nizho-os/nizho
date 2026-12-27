//! The laptop's side against a pretend phone on 127.0.0.1, and against a hostile one.

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use crate::clock::Moment;

use super::{accept_frame, bytes_frame, keep_alive_frame, offline_frame, payload_frame, read, soon, write, Odd, Phone};
use crate::channel::{connect, connect_by, Incoming, Session};
use crate::gate::{Choice, Digits, Standing, Why};
use crate::proto::{offline, ukey};
use crate::wire::{read_frame, write_frame};
use crate::{limits, Error};
use prost::Message;

/// A connection to a pretend phone that runs `phone` on its end.
fn with_phone<T: Send + 'static>(phone: impl FnOnce(TcpStream) -> T + Send + 'static) -> (TcpStream, thread::JoinHandle<T>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handle = thread::spawn(move || phone(listener.accept().unwrap().0));
    (TcpStream::connect(address).unwrap(), handle)
}

/// A session with an honest pretend phone, both ends in this thread.
fn pair() -> (Session, Phone, TcpStream, TcpStream) {
    let (mut ours, handle) = with_phone(|mut stream| {
        let phone = Phone::answer(&mut stream, &Odd::default()).unwrap();
        (phone, stream)
    });
    let session = connect(&mut ours).unwrap();
    let (phone, theirs) = handle.join().unwrap();
    (session, phone, ours, theirs)
}

fn send(stream: &mut TcpStream, frame: &[u8]) {
    write_frame(stream, frame, soon()).unwrap();
}

#[test]
fn both_ends_get_the_same_digits_and_can_talk() {
    for _ in 0..20 {
        let (mut session, mut phone, mut ours, mut theirs) = pair();
        assert_eq!(session.digits().text(), phone.digits);

        send(&mut ours, &session.keep_alive(false).unwrap());
        let got = phone.open(&read(&mut theirs).unwrap());
        assert_eq!(got.r#type, Some(offline::KEEP_ALIVE));

        write(&mut theirs, &phone.seal(&keep_alive_frame(true)));
        let frame = read_frame(&mut ours, limits::FRAME_SEALED, soon()).unwrap();
        assert!(matches!(session.open(&frame, Moment::now()), Ok(Incoming::KeepAlive { ack: true })));

        // A negotiation message arrives as two frames and is handed over whole.
        for frame in session.message(77, b"the file's name and size").unwrap() {
            send(&mut ours, &frame);
        }
        let first = phone.open(&read(&mut theirs).unwrap()).payload_transfer.unwrap();
        assert_eq!(first.payload_chunk.unwrap().body.unwrap(), b"the file's name and size");
        let second = phone.open(&read(&mut theirs).unwrap()).payload_transfer.unwrap();
        assert_eq!(second.payload_chunk.unwrap().flags, Some(1));

        write(&mut theirs, &phone.seal(&bytes_frame(5, 6, 0, b"answer", false)));
        write(&mut theirs, &phone.seal(&bytes_frame(5, 6, 6, b"", true)));
        let now = Moment::now();
        assert!(matches!(session.open(&read_frame(&mut ours, limits::FRAME_SEALED, soon()).unwrap(), now), Ok(Incoming::Nothing)));
        match session.open(&read_frame(&mut ours, limits::FRAME_SEALED, soon()).unwrap(), now) {
            Ok(Incoming::Message { id: 5, data }) => assert_eq!(data, b"answer"),
            _ => panic!("the phone's message did not arrive whole"),
        }
    }
}

/// Tries to send a piece of the file. Returns what the phone would have received.
fn try_file(session: &mut Session) -> Result<Vec<u8>, Error> {
    session.file_chunk(9, "lake.jpg", 11, 0, b"FILE BYTES!", true)
}

#[test]
fn the_file_waits_for_the_right_number_and_the_phone() {
    let (mut session, mut phone, mut ours, mut theirs) = pair();
    let right = Digits::parse(&phone.digits).unwrap();
    let now = Moment::now();

    // Nothing asked yet: no file, and no choice either.
    assert_eq!(try_file(&mut session), Err(Error::NotApproved));
    assert_eq!(session.choose(&right, now), Choice::TooEarly);
    assert_eq!(try_file(&mut session), Err(Error::NotApproved));

    // The introduction goes out; the phone now asks. Still no file.
    for frame in session.introduce(1, b"lake.jpg, JPEG image, 11 bytes", now).unwrap() {
        send(&mut ours, &frame);
    }
    assert!(matches!(session.standing(now), Standing::Asking { .. }));
    assert_eq!(try_file(&mut session), Err(Error::NotApproved));

    // The right number alone is not enough.
    assert_eq!(session.choose(&right, now), Choice::Right);
    assert!(matches!(session.standing(now), Standing::NumberFirst { .. }));
    assert_eq!(try_file(&mut session), Err(Error::NotApproved));

    // The phone accepts: now the file goes.
    session.phone_answered(true, now);
    assert_eq!(session.standing(now), Standing::Open);
    send(&mut ours, &try_file(&mut session).unwrap());

    // What the phone received, in order: two introduction frames, then the file. The refused
    // tries used no sequence number, so nothing of them was ever sealed.
    for _ in 0..2 {
        let frame = phone.open(&read(&mut theirs).unwrap()).payload_transfer.unwrap();
        assert_eq!(frame.payload_header.unwrap().r#type, Some(offline::PAYLOAD_BYTES));
    }
    let file = phone.open(&read(&mut theirs).unwrap()).payload_transfer.unwrap();
    let header = file.payload_header.unwrap();
    assert_eq!((header.r#type, header.file_name.as_deref(), header.total_size), (Some(offline::PAYLOAD_FILE), Some("lake.jpg"), Some(11)));
    assert_eq!(file.payload_chunk.unwrap().body.unwrap(), b"FILE BYTES!");
    assert_eq!(phone.received, 3);
}

#[test]
fn a_phone_that_accepts_at_once_gets_nothing_without_the_number() {
    // What a real phone seemed to do once (23 Dec 2026): take the file with no tap on Accept.
    let (mut session, phone, _ours, _theirs) = pair();
    let now = Moment::now();
    session.introduce(1, b"about the file", now).unwrap();
    session.phone_answered(true, now);
    assert!(matches!(session.standing(now), Standing::PhoneFirst { .. }));
    assert_eq!(try_file(&mut session), Err(Error::NotApproved));
    // Nobody chooses for two minutes: over.
    let later = now + limits::QUESTION;
    assert_eq!(session.standing(later), Standing::Shut(Why::TimeRanOut));
    assert_eq!(session.choose(&Digits::parse(&phone.digits).unwrap(), later), Choice::TooLate);
    assert_eq!(try_file(&mut session), Err(Error::NotApproved));
}

#[test]
fn every_wrong_number_shuts_the_gate() {
    let (mut session, phone, _ours, _theirs) = pair();
    let now = Moment::now();
    session.introduce(1, b"about the file", now).unwrap();
    session.phone_answered(true, now);
    let right: u16 = phone.digits.parse().unwrap();
    let wrong = Digits::from_number((right + 1) % 10_000);
    assert_eq!(session.choose(&wrong, now), Choice::Wrong);
    assert_eq!(try_file(&mut session), Err(Error::NotApproved));
    // The right number afterwards does not help.
    assert_eq!(session.choose(&Digits::from_number(right), now), Choice::TooLate);
    assert_eq!(try_file(&mut session), Err(Error::NotApproved));
    assert_eq!(session.standing(now), Standing::Shut(Why::WrongNumber));

    // All 9,999 wrong numbers, each on a fresh gate over the same keys.
    let (client_init, server_init) = (b"first".to_vec(), b"second".to_vec());
    let digits = Session::from_shared(&[7; 32], &client_init, &server_init).digits().text();
    for n in 0..10_000u16 {
        let mut session = Session::from_shared(&[7; 32], &client_init, &server_init);
        session.introduce(1, b"x", now).unwrap();
        session.phone_answered(true, now);
        let choice = session.choose(&Digits::from_number(n), now);
        let sent = try_file(&mut session);
        if format!("{n:04}") == digits {
            assert!(choice == Choice::Right && sent.is_ok());
        } else {
            assert!(choice == Choice::Wrong && sent == Err(Error::NotApproved), "{n}");
        }
    }
}

#[test]
fn file_pieces_have_limits_too() {
    let (mut session, phone, _ours, _theirs) = pair();
    let now = Moment::now();
    session.introduce(1, b"x", now).unwrap();
    session.choose(&Digits::parse(&phone.digits).unwrap(), now);
    session.phone_answered(true, now);
    let big = vec![0u8; limits::FILE_CHUNK + 1];
    assert_eq!(session.file_chunk(9, "a", 1 << 30, 0, &big, false), Err(Error::TooBig));
    assert_eq!(session.file_chunk(9, "a", 10, 5, b"123456", true), Err(Error::TooBig));
    assert_eq!(session.file_chunk(9, "a", u64::MAX, u64::MAX - 2, b"123", true), Err(Error::TooBig));
    assert!(session.file_chunk(9, "a", 1 << 30, 0, &big[1..], false).unwrap().len() < limits::FRAME_SEALED);
    assert_eq!(session.message(1, &vec![0u8; limits::MESSAGE + 1]).err(), Some(Error::TooBig));
    // Once the file may go, messages are limited one by one.
    for _ in 0..3 {
        assert!(session.message(1, &vec![0u8; limits::MESSAGE]).is_ok());
    }
}

#[test]
fn messages_are_not_a_way_around_the_number() {
    // All messages before the approval together: 64 KiB. A file cannot leave in small pieces.
    let mut session = Session::from_shared(&[7; 32], b"first", b"second");
    let half = vec![0u8; limits::MESSAGE / 2];
    assert!(session.message(1, &half).is_ok());
    assert!(session.introduce(2, &half[1..], Moment::now()).is_ok());
    assert!(session.message(3, b"x").is_ok());
    assert_eq!(session.message(4, b"x").err(), Some(Error::TooBig));
    assert_eq!(session.message(5, b"").err(), None);
}

// ---- a hostile phone in the key exchange ----

fn exchange_with(odd: Odd) -> Result<Session, Error> {
    let (mut ours, handle) = with_phone(move |mut stream| {
        let _ = Phone::answer(&mut stream, &odd);
        // Keep the connection until the laptop has decided.
        let _ = read(&mut stream);
    });
    let result = connect_by(&mut ours, Moment::now() + Duration::from_secs(3));
    drop(ours);
    handle.join().unwrap();
    result
}

fn server_init(change: impl FnOnce(&mut ukey::ServerInit)) -> Vec<u8> {
    let mut init = ukey::ServerInit {
        version: Some(1),
        random: Some(vec![3; 32]),
        handshake_cipher: Some(100),
        // The curve's base point: a valid key.
        public_key: Some(public_key(
            &super::hex("6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296"),
            &super::hex("4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5"),
        )),
    };
    change(&mut init);
    ukey::Message { message_type: Some(ukey::SERVER_INIT), message_data: Some(init.encode_to_vec()) }.encode_to_vec()
}

fn public_key(x: &[u8], y: &[u8]) -> Vec<u8> {
    use crate::proto::secure;
    secure::GenericPublicKey { r#type: Some(1), ec_p256_public_key: Some(secure::EcP256PublicKey { x: Some(x.to_vec()), y: Some(y.to_vec()) }) }.encode_to_vec()
}

#[test]
fn a_wrong_key_exchange_answer_is_refused() {
    fn refused(what: &str, init: Vec<u8>) {
        let result = exchange_with(Odd { server_init: Some(init), ..Default::default() });
        assert!(matches!(result, Err(Error::Protocol(_)) | Err(Error::Refused)), "{what}");
    }
    // The untouched one works, so each refusal below is for its one change.
    assert!(exchange_with(Odd { server_init: Some(server_init(|_| {})), ..Default::default() }).is_ok());

    refused("version 2", server_init(|i| i.version = Some(2)));
    refused("no version", server_init(|i| i.version = None));
    refused("short random", server_init(|i| i.random = Some(vec![3; 31])));
    refused("no random", server_init(|i| i.random = None));
    refused("another cipher", server_init(|i| i.handshake_cipher = Some(200)));
    refused("no cipher", server_init(|i| i.handshake_cipher = None));
    refused("no key", server_init(|i| i.public_key = None));
    refused("empty key", server_init(|i| i.public_key = Some(Vec::new())));
    refused("the point at infinity", server_init(|i| i.public_key = Some(public_key(&[0], &[0]))));
    refused("a point off the curve", server_init(|i| i.public_key = Some(public_key(&[1], &[1]))));
    refused("coordinates of 34 bytes", server_init(|i| i.public_key = Some(public_key(&[1; 34], &[1; 34]))));
    refused("a 33rd byte that is not zero", server_init(|i| i.public_key = Some(public_key(&[1; 33], &[1; 33]))));
    let base = [
        super::hex("6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296"),
        super::hex("4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5"),
    ];
    // The right point behind one byte too many: fine if it is the zero Java writes, else not.
    let behind = |first: u8| public_key(&[&[first][..], &base[0]].concat(), &[&[first][..], &base[1]].concat());
    assert!(exchange_with(Odd { server_init: Some(server_init(|i| i.public_key = Some(behind(0)))), ..Default::default() }).is_ok());
    refused("a 33rd byte in front of the right point", server_init(|i| i.public_key = Some(behind(1))));
    refused("the right point under another key type", server_init(|i| {
        use crate::proto::secure;
        let point = secure::EcP256PublicKey { x: Some(base[0].clone()), y: Some(base[1].clone()) };
        i.public_key = Some(secure::GenericPublicKey { r#type: Some(2), ec_p256_public_key: Some(point) }.encode_to_vec());
    }));
    refused("empty coordinates", server_init(|i| i.public_key = Some(public_key(&[], &[]))));
    refused("an RSA key", server_init(|i| i.public_key = Some(vec![8, 2])));
    refused("random bytes", vec![0xff; 40]);
    refused("nothing", Vec::new());
    let good = server_init(|_| {});
    for cut in [1, 2, 10, good.len() - 1] {
        refused("a cut answer", good[..cut].to_vec());
    }
    refused("an alert", ukey::Message { message_type: Some(ukey::ALERT), message_data: None }.encode_to_vec());
    refused("our own kind of message", ukey::Message { message_type: Some(ukey::CLIENT_INIT), message_data: Some(vec![1]) }.encode_to_vec());
    refused("a connection response instead", accept_frame());
}

#[test]
fn a_changed_key_exchange_answer_gives_other_digits() {
    // Someone in the middle who changes the phone's random value (or anything else in the first
    // two messages) cannot keep the digits: both messages go into them.
    let v = super::vectors();
    let get = |what: &str| v[&format!("plain.{what}")].clone();
    let shared: [u8; 32] = get("shared_x").try_into().unwrap();
    let honest = Session::from_shared(&shared, &get("client_init"), &get("server_init")).digits().text();
    assert_eq!(honest.as_bytes(), get("digits"));
    let mut same = 0;
    for byte in 0..get("server_init").len() {
        let mut changed = get("server_init");
        changed[byte] ^= 1;
        same += (Session::from_shared(&shared, &get("client_init"), &changed).digits().text() == honest) as u32;
    }
    // Four digits: about one change in ten thousand lands on the same number by chance.
    assert!(same <= 1, "{same} changed answers kept the digits");
}

#[test]
fn an_oversized_or_silent_or_closed_phone_ends_the_exchange() {
    // Says "70,000 bytes follow" where at most 64 KiB may come.
    let (mut ours, handle) = with_phone(|mut stream| {
        read(&mut stream);
        read(&mut stream);
        stream.write_all(&70_000u32.to_be_bytes()).unwrap();
        let _ = read(&mut stream);
    });
    assert_eq!(connect_by(&mut ours, soon()).err(), Some(Error::TooBig));
    drop(ours);
    handle.join().unwrap();

    // Says nothing at all.
    let (mut ours, handle) = with_phone(|mut stream| {
        let _ = (read(&mut stream), read(&mut stream), read(&mut stream));
    });
    let start = Moment::now();
    assert_eq!(connect_by(&mut ours, start + Duration::from_millis(400)).err(), Some(Error::Timeout));
    assert!(start.passed() < Duration::from_secs(3));
    drop(ours);
    handle.join().unwrap();

    // Closes at once.
    let (mut ours, handle) = with_phone(drop);
    handle.join().unwrap();
    assert_eq!(connect_by(&mut ours, soon()).err(), Some(Error::Closed));
}

#[test]
fn the_connection_response_must_be_an_accept_and_come_soon() {
    let reject = offline_frame(offline::CONNECTION_RESPONSE, |f| {
        f.connection_response = Some(offline::ConnectionResponse { status: Some(1), response: Some(2), os_info: None })
    });
    assert_eq!(exchange_with(Odd { response: Some(reject), ..Default::default() }).err(), Some(Error::Refused));
    let empty = offline_frame(offline::CONNECTION_RESPONSE, |_| {});
    assert_eq!(exchange_with(Odd { response: Some(empty), ..Default::default() }).err(), Some(Error::Refused));
    let leaving = offline_frame(offline::DISCONNECTION, |_| {});
    assert_eq!(exchange_with(Odd { response: Some(leaving), ..Default::default() }).err(), Some(Error::Closed));
    assert!(matches!(exchange_with(Odd { response: Some(vec![0xff; 9]), ..Default::default() }), Err(Error::Protocol(_))));

    // A few other frames first are skipped; many are not waited through.
    let other = keep_alive_frame(false);
    assert!(exchange_with(Odd { before_response: vec![other.clone(); limits::SKIPPED], ..Default::default() }).is_ok());
    assert!(matches!(exchange_with(Odd { before_response: vec![other; limits::SKIPPED + 1], ..Default::default() }), Err(Error::Protocol(_))));
}

// ---- a hostile phone, or someone between, after the key exchange ----

/// A laptop session and a pretend phone with the same keys, without a connection. The gate is
/// open, to show that every error below shuts it again.
fn open_pair() -> (Session, Phone) {
    let (x, first, second) = ([7u8; 32], b"first".to_vec(), b"second".to_vec());
    let mut session = Session::from_shared(&x, &first, &second);
    let phone = Phone::from_shared(&x, &first, &second);
    let now = Moment::now();
    session.introduce(1, b"x", now).unwrap();
    assert_eq!(session.choose(&Digits::parse(&phone.digits).unwrap(), now), Choice::Right);
    session.phone_answered(true, now);
    assert!(try_file(&mut session).is_ok());
    (session, phone)
}

fn dead(session: &mut Session) {
    let now = Moment::now();
    assert_eq!(session.keep_alive(false).err(), Some(Error::Dead));
    assert_eq!(session.disconnect().err(), Some(Error::Dead));
    assert_eq!(session.message(1, b"x").err(), Some(Error::Dead));
    assert_eq!(try_file(session).err(), Some(Error::Dead));
    assert_eq!(session.open(b"", now).err(), Some(Error::Dead));
    assert_eq!(session.standing(now), Standing::Shut(Why::Stopped));
}

fn ends(what: &str, session: &mut Session, frame: &[u8]) {
    assert!(session.open(frame, Moment::now()).is_err(), "{what}");
    dead(session);
}

#[test]
fn a_frame_changed_in_any_byte_ends_the_session() {
    let (_, mut phone) = open_pair();
    let frame = phone.seal(&keep_alive_frame(false));
    for byte in 0..frame.len() {
        for bit in [0, 7] {
            let mut changed = frame.clone();
            changed[byte] ^= 1 << bit;
            let (mut session, _) = open_pair();
            ends(&format!("byte {byte} bit {bit}"), &mut session, &changed);
        }
    }
    for cut in 0..frame.len() {
        let (mut session, _) = open_pair();
        ends(&format!("cut at {cut}"), &mut session, &frame[..cut]);
    }
    let (mut session, _) = open_pair();
    ends("one byte more", &mut session, &[&frame[..], &[0]].concat());
    let (mut session, _) = open_pair();
    assert!(session.open(&frame, Moment::now()).is_ok());
}

#[test]
fn repeated_missing_and_swapped_frames_end_the_session() {
    let now = Moment::now();
    let (mut session, mut phone) = open_pair();
    let first = phone.seal(&keep_alive_frame(false));
    assert!(session.open(&first, now).is_ok());
    ends("the same frame again", &mut session, &first);

    let (mut session, mut phone) = open_pair();
    let (_first, second) = (phone.seal(&keep_alive_frame(false)), phone.seal(&keep_alive_frame(false)));
    ends("the second frame first", &mut session, &second);

    let (mut session, mut phone) = open_pair();
    let frames: Vec<_> = (0..3).map(|_| phone.seal(&keep_alive_frame(false))).collect();
    assert!(session.open(&frames[0], now).is_ok());
    ends("one frame left out", &mut session, &frames[2]);

    for number in [0, -1, 2, i32::MAX, i32::MIN] {
        let (mut session, phone) = open_pair();
        let frame = Phone::seal_as(&phone.send_cipher, &phone.send_mac, &keep_alive_frame(false), number, 1, 2, 13);
        ends(&format!("number {number}"), &mut session, &frame);
    }
}

#[test]
fn frames_under_wrong_keys_or_not_encrypted_end_the_session() {
    let (mut session, phone) = open_pair();
    let message = keep_alive_frame(false);
    // Our own frame sent back to us.
    let ours = session.keep_alive(false).unwrap();
    ends("our own frame", &mut session, &ours);

    let (mut session, _) = open_pair();
    ends("our keys", &mut session, &Phone::seal_as(&phone.receive_cipher, &phone.receive_mac, &message, 1, 1, 2, 13));
    let (mut session, _) = open_pair();
    ends("wrong signing key", &mut session, &Phone::seal_as(&phone.send_cipher, &[9; 32], &message, 1, 1, 2, 13));
    let (mut session, _) = open_pair();
    ends("wrong cipher key", &mut session, &Phone::seal_as(&[9; 32], &phone.send_mac, &message, 1, 1, 2, 13));
    let (mut session, _) = open_pair();
    ends("another session's keys", &mut session, &Phone::from_shared(&[8; 32], b"first", b"second").seal(&message));
    // Signed with the right key, but marked and sent unencrypted (arXiv 2606.26967).
    let (mut session, _) = open_pair();
    ends("not encrypted", &mut session, &Phone::seal_as(&phone.send_cipher, &phone.send_mac, &message, 1, 1, 1, 13));
    // Encrypted as agreed, but marked with another scheme.
    let (mut session, _) = open_pair();
    ends("marked as not encrypted", &mut session, &Phone::seal_as(&phone.send_cipher, &phone.send_mac, &message, 1, 1, 3, 13));
    let (mut session, _) = open_pair();
    ends("another signature scheme", &mut session, &Phone::seal_as(&phone.send_cipher, &phone.send_mac, &message, 1, 2, 2, 13));
    let (mut session, _) = open_pair();
    ends("another kind of message", &mut session, &Phone::seal_as(&phone.send_cipher, &phone.send_mac, &message, 1, 1, 2, 12));
    let (mut session, _) = open_pair();
    ends("random bytes", &mut session, &[0x5a; 200]);
    let (mut session, _) = open_pair();
    ends("nothing", &mut session, b"");
    let (mut session, _) = open_pair();
    assert_eq!(session.open(&vec![0; limits::FRAME_SEALED + 1], Moment::now()).err(), Some(Error::TooBig));
    dead(&mut session);
}

#[test]
fn properly_sealed_nonsense_is_refused_or_ignored() {
    let now = Moment::now();
    let nothing = |inner: &[u8]| {
        let (mut session, mut phone) = open_pair();
        assert!(matches!(session.open(&phone.seal(inner), now), Ok(Incoming::Nothing)));
    };
    nothing(b"");
    nothing(&offline_frame(4, |_| {}));
    nothing(&offline_frame(99, |_| {}));
    nothing(&payload_frame(3, 1, 5, 0, b"hello", true));

    let (mut session, mut phone) = open_pair();
    ends("not a frame", &mut session, &phone.seal(&[0xff; 30]));
    let (mut session, mut phone) = open_pair();
    ends("an empty payload frame", &mut session, &phone.seal(&offline_frame(offline::PAYLOAD_TRANSFER, |_| {})));
    // A phone that starts sending a file to a program that only sends.
    let (mut session, mut phone) = open_pair();
    ends("a file from the phone", &mut session, &phone.seal(&payload_frame(offline::PAYLOAD_FILE, 1, 5, 0, b"hello", true)));
    let (mut session, mut phone) = open_pair();
    ends("a message over 64 KiB", &mut session, &phone.seal(&bytes_frame(1, limits::MESSAGE as i64 + 1, 0, b"", false)));
    let (mut session, mut phone) = open_pair();
    ends("a negative size", &mut session, &phone.seal(&bytes_frame(1, -5, 0, b"", false)));
    let (mut session, mut phone) = open_pair();
    ends("a negative place", &mut session, &phone.seal(&bytes_frame(1, 5, -1, b"", false)));
    let (mut session, mut phone) = open_pair();
    ends("a piece that does not start at 0", &mut session, &phone.seal(&bytes_frame(1, 5, 2, b"abc", false)));
    let (mut session, mut phone) = open_pair();
    ends("more than the announced size", &mut session, &phone.seal(&bytes_frame(1, 5, 0, b"abcdef", true)));
    let (mut session, mut phone) = open_pair();
    assert!(session.open(&phone.seal(&bytes_frame(1, 5, 0, b"abc", false)), now).is_ok());
    ends("the same piece again", &mut session, &phone.seal(&bytes_frame(1, 5, 0, b"abc", false)));
    let (mut session, mut phone) = open_pair();
    assert!(session.open(&phone.seal(&bytes_frame(1, 5, 0, b"abc", false)), now).is_ok());
    ends("a size that changes", &mut session, &phone.seal(&bytes_frame(1, 6, 3, b"de", true)));

    // Four unfinished messages are held; the fifth ends the session.
    let (mut session, mut phone) = open_pair();
    for id in 0..limits::UNFINISHED as i64 {
        assert!(session.open(&phone.seal(&bytes_frame(id, 5, 0, b"a", false)), now).is_ok());
    }
    ends("a fifth unfinished message", &mut session, &phone.seal(&bytes_frame(99, 5, 0, b"a", false)));

    // The phone's stop and acknowledgement are told apart.
    let control = |event: i32| {
        offline_frame(offline::PAYLOAD_TRANSFER, |f| {
            f.payload_transfer = Some(offline::PayloadTransfer {
                packet_type: Some(offline::PACKET_CONTROL),
                payload_header: Some(offline::PayloadHeader { id: Some(4), ..Default::default() }),
                payload_chunk: None,
                control_message: Some(offline::ControlMessage { event: Some(event), offset: None }),
            })
        })
    };
    let (mut session, mut phone) = open_pair();
    assert!(matches!(session.open(&phone.seal(&control(1)), now), Ok(Incoming::Stopped)));
    assert!(matches!(session.open(&phone.seal(&control(2)), now), Ok(Incoming::Stopped)));
    assert!(matches!(session.open(&phone.seal(&control(3)), now), Ok(Incoming::Acknowledged { id: Some(4) })));
    assert!(matches!(session.open(&phone.seal(&offline_frame(offline::DISCONNECTION, |_| {})), now), Ok(Incoming::Disconnecting)));
}

#[test]
fn a_flood_of_frames_ends_the_session() {
    let start = Moment::now();
    let (mut session, mut phone) = open_pair();
    for _ in 0..limits::FRAMES_A_MINUTE {
        assert!(session.open(&phone.seal(&keep_alive_frame(false)), start).is_ok());
    }
    let one_more = phone.seal(&keep_alive_frame(false));
    assert_eq!(session.open(&one_more, start + Duration::from_secs(59)).err(), Some(Error::TooBig));
    dead(&mut session);

    // While a file goes, each piece allows 2 more: a phone may acknowledge every piece.
    let (mut session, mut phone) = open_pair();
    let pieces = 500;
    assert!(session.open(&phone.seal(&keep_alive_frame(false)), start).is_ok());
    for _ in 0..pieces {
        session.file_chunk(9, "a", 1 << 30, 0, b"x", false).unwrap();
    }
    for _ in 1..limits::FRAMES_A_MINUTE + pieces * limits::FRAMES_A_PIECE {
        assert!(session.open(&phone.seal(&keep_alive_frame(false)), start).is_ok());
    }
    assert_eq!(session.open(&phone.seal(&keep_alive_frame(false)), start).err(), Some(Error::TooBig));

    // The same number spread over more than a minute is fine.
    let (mut session, mut phone) = open_pair();
    for i in 0..3 * limits::FRAMES_A_MINUTE {
        let now = start + Duration::from_millis(400 * i as u64);
        assert!(session.open(&phone.seal(&keep_alive_frame(false)), now).is_ok(), "frame {i}");
    }
}

#[test]
fn nothing_the_laptop_seals_before_approval_is_a_file_frame() {
    // Everything a caller can make before the gate opens, opened by the phone: no FILE payload.
    let (x, first, second) = ([7u8; 32], b"first".to_vec(), b"second".to_vec());
    let mut session = Session::from_shared(&x, &first, &second);
    let mut phone = Phone::from_shared(&x, &first, &second);
    let now = Moment::now();
    let mut frames = vec![session.keep_alive(false).unwrap(), session.keep_alive(true).unwrap()];
    frames.extend(session.message(3, b"paired key").unwrap());
    frames.extend(session.introduce(4, b"about the file", now).unwrap());
    for _ in 0..50 {
        assert_eq!(try_file(&mut session), Err(Error::NotApproved));
    }
    session.phone_answered(true, now);
    assert_eq!(try_file(&mut session), Err(Error::NotApproved));
    frames.push(session.disconnect().unwrap());
    for frame in &frames {
        let inner = phone.open(frame);
        if let Some(transfer) = inner.payload_transfer {
            assert_eq!(transfer.payload_header.unwrap().r#type, Some(offline::PAYLOAD_BYTES));
        }
    }
    // 7 frames, numbered 1 to 7: the 51 refused tries left no gap and no trace.
    assert_eq!(phone.received, 7);
}
