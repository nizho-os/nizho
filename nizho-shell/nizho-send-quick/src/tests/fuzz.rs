//! Short fuzz loops over everything that reads a stranger's bytes. A normal test run gives each
//! loop 2 seconds; `QUICK_FUZZ_SECONDS=60 cargo test -p nizho-send-quick fuzz` gives each a
//! minute. A failure prints its seed; `QUICK_FUZZ_SEED=N` runs the same inputs again.
//!
//! What is checked: no panic, no hang, and the few things that must hold for any input (a file
//! piece is never sealed without approval; a phone is never "found" outside the card's network).

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use crate::clock::Moment;

use super::{bytes_frame, fuzz_seed, fuzz_time, keep_alive_frame, payload_frame, Dice, Phone};
use crate::channel::{Hello, Incoming, Session};
use crate::dns::build::{response, Rr};
use crate::dns::{self, Name};
use crate::find::{Card, Finder, Next, Outcome};
use crate::gate::Digits;
use crate::key::{clean_name, Announced, Code};
use crate::wire::read_frame;
use crate::{b64, limits, lines, share, Error};

pub fn run(name: &str, at_a_time: usize, mut body: impl FnMut(&mut Dice)) {
    let seed = fuzz_seed();
    let mut dice = Dice(seed);
    let (end, mut rounds) = (Moment::now() + fuzz_time(), 0u64);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        while Moment::now() < end {
            for _ in 0..at_a_time {
                body(&mut dice);
                rounds += 1;
            }
        }
    }));
    println!("fuzz {name}: {rounds} inputs, seed {seed}");
    if result.is_err() {
        panic!("fuzz {name} failed with QUICK_FUZZ_SEED={seed}");
    }
}

#[test]
fn fuzz_the_key_exchange_answer() {
    let v = super::vectors();
    let good = v["plain.server_init"].clone();
    let scalar: [u8; 32] = v["plain.client_scalar"].clone().try_into().unwrap();
    run("key exchange answer", 64, |dice| {
        let input = if dice.below(4) == 0 { dice.bytes(300) } else { dice.damage(&good) };
        let hello = Hello::from_parts(&scalar, [1; 32]).unwrap();
        if let Ok(mut session) = hello.finish(&input) {
            // Whatever the answer was, the session starts shut.
            assert_eq!(session.file_chunk(1, "a", 1, 0, b"x", true).err(), Some(Error::NotApproved));
        }
    });
}

#[test]
fn fuzz_frames_from_the_phone() {
    let (x, first, second) = ([7u8; 32], b"first".to_vec(), b"second".to_vec());
    run("sealed frames", 64, |dice| {
        let mut session = Session::from_shared(&x, &first, &second);
        let mut phone = Phone::from_shared(&x, &first, &second);
        let now = Moment::now();
        let approved = dice.below(2) == 0;
        if approved {
            session.introduce(1, b"x", now).unwrap();
            session.choose(&Digits::parse(&phone.digits).unwrap(), now);
            session.phone_answered(true, now);
        }
        let mut failed = false;
        for _ in 0..1 + dice.below(6) {
            // Mostly frames a real phone could have sealed, with nonsense inside: those get
            // past the signature and reach the readers behind it.
            let inner = match dice.below(6) {
                0 => dice.bytes(200),
                1 => dice.damage(&keep_alive_frame(false)),
                2 => {
                    let frame = bytes_frame(dice.below(3) as i64, 40, 0, &[1; 40], dice.below(2) == 0);
                    dice.damage(&frame)
                }
                3 => bytes_frame(dice.below(3) as i64, dice.below(100_000) as i64 - 10, dice.below(50) as i64 - 5, &dice.bytes(60), dice.below(2) == 0),
                4 => payload_frame(dice.below(5) as i32, 1, 5, 0, b"hello", true),
                _ => keep_alive_frame(true),
            };
            let sealed = phone.seal(&inner);
            let frame = if dice.below(5) == 0 { dice.damage(&sealed) } else { sealed };
            match session.open(&frame, now) {
                Ok(Incoming::Message { data, .. }) => assert!(data.len() <= limits::MESSAGE),
                Ok(_) => {}
                Err(_) => failed = true,
            }
            if failed {
                // After any error: dead for good, also for the file.
                assert_eq!(session.open(&phone.seal(&keep_alive_frame(false)), now).err(), Some(Error::Dead));
                assert_eq!(session.file_chunk(1, "a", 1, 0, b"x", true).err(), Some(Error::Dead));
                assert_eq!(session.keep_alive(true).err(), Some(Error::Dead));
            }
        }
        if !failed {
            let piece = session.file_chunk(1, "a", 1, 0, b"x", true);
            assert_eq!(piece.is_ok(), approved);
        }
    });
}

#[test]
fn fuzz_the_framing() {
    run("framing", 64, |dice| {
        let (mut a, mut b) = std::os::unix::net::UnixStream::pair().unwrap();
        let input = dice.bytes(64);
        std::io::Write::write_all(&mut a, &input).unwrap();
        drop(a);
        let most = dice.below(40);
        if let Ok(frame) = read_frame(&mut b, most, Moment::now() + Duration::from_millis(200)) {
            assert!(frame.len() <= most);
        }
    });
}

#[test]
fn fuzz_announcements() {
    let code = Code::new();
    let card = Card { index: 1, address: Ipv4Addr::new(192, 168, 1, 20), prefix: 24 };
    let name = |text: &str| Name::from_labels(&text.split('.').map(str::as_bytes).collect::<Vec<_>>()).unwrap();
    let (service, instance, host) = (name("_FC9F5ED42C8A._tcp.local"), name("AAAA._FC9F5ED42C8A._tcp.local"), name("AAAA.local"));
    let mut info = vec![2];
    info.extend_from_slice(&[0; 16]);
    info.extend_from_slice(b"\x05phone\x01\x10");
    info.extend_from_slice(code.mark());
    let txt = [b"n=".as_slice(), b64::encode(&info).as_bytes()].concat();
    let phone = Ipv4Addr::new(192, 168, 1, 77);
    let good = response(&[Rr::Ptr(&service, &instance), Rr::Srv(&instance, 40123, &host), Rr::Txt(&instance, &[&txt]), Rr::A(&host, phone)], 120);
    run("announcements", 64, |dice| {
        let now = Moment::now();
        let mut finder = Finder::new(code.clone(), card, now, Duration::from_secs(600));
        for _ in 0..1 + dice.below(5) {
            let packet = match dice.below(4) {
                0 => dice.bytes(400),
                1 => good.clone(),
                _ => dice.damage(&good),
            };
            let _ = dns::parse(&packet);
            let source = match dice.below(6) {
                0 => Ipv4Addr::from(dice.next() as u32),
                1 => Ipv4Addr::new(192, 168, 1, dice.next() as u8),
                _ => phone,
            };
            let port = if dice.below(8) == 0 { dice.next() as u16 } else { 5353 };
            finder.packet(&packet, SocketAddrV4::new(source, port), now);
        }
        let mut at = now;
        for step in 0.. {
            assert!(step < 2000, "the search must end");
            match finder.next(at) {
                Next::Done(Outcome::One(found)) => {
                    assert!(card.neighbour(found.address) && found.port >= 1024);
                    assert!(found.name.is_none_or(|n| n.chars().count() <= limits::NAME && !n.chars().any(char::is_control)));
                    break;
                }
                Next::Done(_) => break,
                Next::Ask(question) => assert!(question.len() <= 1500),
                Next::Wait(until) => at = until.max(at + Duration::from_millis(1)),
            }
        }
    });
}

#[test]
fn fuzz_the_small_readers() {
    let code = Code::new();
    run("endpoint info, base64, names, digits", 64, |dice| {
        let raw = dice.bytes(80);
        if let Some(info) = Announced::parse(&raw) {
            let _ = code.answered_by(&info);
        }
        let text = dice.bytes(40);
        if let Some(decoded) = b64::decode(&text, 20) {
            assert!(decoded.len() <= 20);
            // One value, one spelling (apart from the optional padding).
            let stripped: Vec<u8> = text.iter().copied().filter(|c| *c != b'=').collect();
            assert_eq!(b64::encode(&decoded).as_bytes(), stripped);
        }
        if let Some(name) = clean_name(&dice.bytes(300)) {
            assert!(name.chars().count() <= limits::NAME && !name.is_empty());
        }
        let _ = Code::from_key(&dice.bytes(40));
        let _ = Digits::parse(&String::from_utf8_lossy(&dice.bytes(6)));
        let _ = share::read(&dice.bytes(40));
        let name = share::file_name(&String::from_utf8_lossy(&dice.bytes(400)));
        assert!(!name.is_empty() && name.len() <= 255 && !name.contains(['/', '\n', '\0', '\u{202e}']) && name != "..");
        let _ = lines::read_command(&String::from_utf8_lossy(&dice.bytes(40)));
    });
}
