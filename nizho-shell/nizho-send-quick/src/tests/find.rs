//! The search for the phone, fed with made-up announcements. No socket: see
//! scripts/test-send-quick.py for the same over a real one in a private network.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use crate::clock::Moment;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use crate::dns::build::{response, Rr};
use crate::dns::{self, Name};
use crate::find::{Card, Finder, Next, Outcome};
use crate::key::Code;
use crate::{b64, limits};

const US: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 20);
const PHONE: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 77);
const OTHER: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 78);

fn card() -> Card {
    Card { index: 3, address: US, prefix: 24 }
}

fn name(text: &str) -> Name {
    Name::from_labels(&text.split('.').map(str::as_bytes).collect::<Vec<_>>()).unwrap()
}

fn service() -> Name {
    name("_FC9F5ED42C8A._tcp.local")
}

/// An endpoint info: visible with a name and the mark, or whatever `record` says.
fn info(visible_name: Option<&str>, record: Option<&[u8]>) -> Vec<u8> {
    let mut out = vec![if visible_name.is_some() { 1 << 1 } else { 0x10 | 1 << 1 }];
    out.extend_from_slice(&[0xaa; 16]);
    if let Some(name) = visible_name {
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
    }
    if let Some(record) = record {
        out.extend_from_slice(&[1, record.len() as u8]);
        out.extend_from_slice(record);
    }
    out
}

struct Announcement {
    instance: Name,
    host: Name,
    port: u16,
    address: Ipv4Addr,
    info: Vec<u8>,
}

impl Announcement {
    fn new(id: &str, address: Ipv4Addr, port: u16, info: Vec<u8>) -> Announcement {
        Announcement { instance: name(&format!("{id}._FC9F5ED42C8A._tcp.local")), host: name(&format!("{id}.local")), port, address, info }
    }

    fn packet(&self) -> Vec<u8> {
        let txt = [b"n=".as_slice(), b64::encode(&self.info).as_bytes()].concat();
        response(
            &[Rr::Ptr(&service(), &self.instance), Rr::Srv(&self.instance, self.port, &self.host), Rr::Txt(&self.instance, &[&txt]), Rr::A(&self.host, self.address)],
            120,
        )
    }
}

fn from(address: Ipv4Addr) -> SocketAddrV4 {
    SocketAddrV4::new(address, 5353)
}

fn finder(code: &Code, now: Moment) -> Finder {
    Finder::new(code.clone(), card(), now, Duration::from_secs(600))
}

/// The result once nothing more can change it.
fn settle(finder: &mut Finder, mut now: Moment) -> Outcome {
    for _ in 0..10_000 {
        match finder.next(now) {
            Next::Done(outcome) => return outcome,
            Next::Ask(_) => {}
            Next::Wait(until) => now = until.max(now + Duration::from_millis(1)),
        }
    }
    panic!("the search never ends");
}

fn found(outcome: &Outcome) -> (Ipv4Addr, u16, Option<String>) {
    match outcome {
        Outcome::One(phone) => (phone.address, phone.port, phone.name.clone()),
        _ => panic!("expected one phone"),
    }
}

#[test]
fn the_phone_that_scanned_the_code_is_found() {
    let (code, now) = (Code::new(), Moment::now());
    let mut finder = finder(&code, now);
    finder.packet(&Announcement::new("AAAA", PHONE, 40123, info(Some("Asha's phone"), Some(code.mark()))).packet(), from(PHONE), now);
    // Not at once: a second device gets 2 seconds to show itself.
    assert!(!matches!(finder.next(now + Duration::from_millis(1900)), Next::Done(_)));
    let outcome = settle(&mut finder, now);
    assert_eq!(found(&outcome), (PHONE, 40123, Some("Asha's phone".into())));
    // The same announcement many times is still one phone.
    let mut finder = self::finder(&code, now);
    for _ in 0..5 {
        finder.packet(&Announcement::new("AAAA", PHONE, 40123, info(Some("Asha's phone"), Some(code.mark()))).packet(), from(PHONE), now);
    }
    assert!(matches!(settle(&mut finder, now), Outcome::One(_)));
    // Printing the result shows no name and no address.
    assert_eq!(format!("{outcome:?}"), "One(Phone(hidden))");
}

#[test]
fn a_hidden_phone_is_found_by_its_sealed_name() {
    let v = super::vectors();
    let code = Code::from_key(&v["code_a.key"]).unwrap();
    let now = Moment::now();
    let mut finder = finder(&code, now);
    finder.packet(&Announcement::new("AAAA", PHONE, 40123, info(None, Some(&v["code_a.hidden_record"]))).packet(), from(PHONE), now);
    assert_eq!(found(&settle(&mut finder, now)), (PHONE, 40123, Some("Asha's phone".into())));

    // Sealed by this test with a guessed key: not an answer.
    let cipher = aes_gcm::Aes128Gcm::new(&[1u8; 16].into());
    let forged = [&[0u8; 12][..], &cipher.encrypt(&[0u8; 12].into(), Payload { msg: b"Asha's phone", aad: code.mark() }).unwrap()].concat();
    let mut finder = self::finder(&code, now);
    finder.packet(&Announcement::new("AAAA", PHONE, 40123, info(None, Some(&forged))).packet(), from(PHONE), now);
    assert_eq!(settle(&mut finder, now), Outcome::Nobody);
}

#[test]
fn other_codes_and_other_devices_are_not_ours() {
    let (code, now) = (Code::new(), Moment::now());
    let mut finder = finder(&code, now);
    // Another code's mark, no mark at all, a mark of the wrong length, the mark cut short.
    finder.packet(&Announcement::new("AAAA", PHONE, 40123, info(Some("a"), Some(Code::new().mark()))).packet(), from(PHONE), now);
    finder.packet(&Announcement::new("BBBB", OTHER, 40123, info(Some("b"), None)).packet(), from(OTHER), now);
    finder.packet(&Announcement::new("CCCC", Ipv4Addr::new(192, 168, 1, 79), 40123, info(Some("c"), Some(&code.mark()[..15]))).packet(), from(Ipv4Addr::new(192, 168, 1, 79)), now);
    assert_eq!(settle(&mut finder, now), Outcome::Nobody);
}

#[test]
fn two_devices_answering_stop_the_search() {
    let (code, now) = (Code::new(), Moment::now());
    let good = |id: &str, address, port| Announcement::new(id, address, port, info(Some("phone"), Some(code.mark()))).packet();

    // Another address.
    let mut finder = self::finder(&code, now);
    finder.packet(&good("AAAA", PHONE, 40123), from(PHONE), now);
    finder.packet(&good("BBBB", OTHER, 40123), from(OTHER), now + Duration::from_millis(1500));
    assert_eq!(settle(&mut finder, now), Outcome::Two);
    // And nothing that comes later turns it back.
    finder.packet(&good("AAAA", PHONE, 40123), from(PHONE), now);
    assert_eq!(settle(&mut finder, now), Outcome::Two);

    // A copy of the phone's own announcement, sent from another address: the A record names
    // the phone, not the sender, so the copy is not a device.
    let mut finder = self::finder(&code, now);
    finder.packet(&good("AAAA", PHONE, 40123), from(PHONE), now);
    finder.packet(&good("AAAA", PHONE, 40123), from(OTHER), now);
    assert_eq!(found(&settle(&mut finder, now)).0, PHONE);
}

#[test]
fn the_same_phone_under_a_new_name_is_still_one_phone() {
    let (code, now) = (Code::new(), Moment::now());
    let good = |id: &str, port| Announcement::new(id, PHONE, port, info(Some("phone"), Some(code.mark()))).packet();
    // Scanned twice: a new instance name and a new port within the 2 seconds. The newest counts.
    let mut finder = self::finder(&code, now);
    finder.packet(&good("AAAA", 40123), from(PHONE), now);
    finder.packet(&good("BBBB", 40999), from(PHONE), now + Duration::from_millis(500));
    assert_eq!(found(&settle(&mut finder, now)).1, 40999);

    let mut finder = self::finder(&code, now);
    finder.packet(&good("AAAA", 40123), from(PHONE), now);
    finder.packet(&good("AAAA", 40999), from(PHONE), now);
    assert_eq!(found(&settle(&mut finder, now)).1, 40999);

    // The old name says goodbye after the new one came.
    let mut finder = self::finder(&code, now);
    finder.packet(&good("AAAA", 40123), from(PHONE), now);
    finder.packet(&good("BBBB", 40999), from(PHONE), now);
    let old = name("AAAA._FC9F5ED42C8A._tcp.local");
    finder.packet(&response(&[Rr::Ptr(&service(), &old)], 0), from(PHONE), now);
    assert_eq!(found(&settle(&mut finder, now)).1, 40999);

    // It does not get 2 more seconds each time.
    let mut finder = self::finder(&code, now);
    finder.packet(&good("AAAA", 40123), from(PHONE), now);
    finder.packet(&good("BBBB", 40999), from(PHONE), now + Duration::from_millis(1900));
    assert!(matches!(finder.next(now + limits::SECOND_DEVICE), Next::Done(Outcome::One(_))));

    // A second address is still a second device, whatever name it uses.
    finder.packet(&Announcement::new("BBBB", OTHER, 40999, info(Some("phone"), Some(code.mark()))).packet(), from(OTHER), now);
    assert_eq!(settle(&mut finder, now), Outcome::Two);
}

#[test]
fn a_second_device_after_the_two_seconds_is_too_late_to_matter_here() {
    // The search has ended by then; what protects the person afterwards is the number.
    let (code, now) = (Code::new(), Moment::now());
    let mut finder = finder(&code, now);
    finder.packet(&Announcement::new("AAAA", PHONE, 40123, info(Some("phone"), Some(code.mark()))).packet(), from(PHONE), now);
    assert!(matches!(finder.next(now + limits::SECOND_DEVICE), Next::Done(Outcome::One(_))));
}

#[test]
fn answers_from_the_wrong_place_do_not_count() {
    let (code, now) = (Code::new(), Moment::now());
    let good = |address, port| Announcement::new("AAAA", address, port, info(Some("phone"), Some(code.mark())));
    let refused = |what: &str, packet: Vec<u8>, source: SocketAddrV4| {
        let mut finder = self::finder(&code, now);
        finder.packet(&packet, source, now);
        assert_eq!(settle(&mut finder, now), Outcome::Nobody, "{what}");
    };
    refused("another network", good(Ipv4Addr::new(10, 0, 0, 5), 40123).packet(), from(Ipv4Addr::new(10, 0, 0, 5)));
    refused("the internet", good(Ipv4Addr::new(8, 8, 8, 8), 40123).packet(), from(Ipv4Addr::new(8, 8, 8, 8)));
    refused("our own address", good(US, 40123).packet(), from(US));
    refused("the network's own address", good(Ipv4Addr::new(192, 168, 1, 0), 40123).packet(), from(Ipv4Addr::new(192, 168, 1, 0)));
    refused("the broadcast address", good(Ipv4Addr::new(192, 168, 1, 255), 40123).packet(), from(Ipv4Addr::new(192, 168, 1, 255)));
    refused("not from port 5353", good(PHONE, 40123).packet(), SocketAddrV4::new(PHONE, 5354));
    refused("an address record for someone else", good(OTHER, 40123).packet(), from(PHONE));
    refused("an address record for this computer", good(US, 40123).packet(), from(PHONE));
    refused("a low port", good(PHONE, 1023).packet(), from(PHONE));
    refused("port 0", good(PHONE, 0).packet(), from(PHONE));
    // A question, not an answer.
    let mut question = good(PHONE, 40123).packet();
    question[2] = 0;
    refused("a question that carries records", question, from(PHONE));
    // "This is gone": a time to live of 0.
    let gone = good(PHONE, 40123);
    let txt = [b"n=".as_slice(), b64::encode(&gone.info).as_bytes()].concat();
    let packet = response(&[Rr::Ptr(&service(), &gone.instance), Rr::Srv(&gone.instance, gone.port, &gone.host), Rr::Txt(&gone.instance, &[&txt]), Rr::A(&gone.host, PHONE)], 0);
    refused("a goodbye", packet, from(PHONE));
    // Another service with the same records.
    let other = Announcement { instance: name("AAAA._other._tcp.local"), ..good(PHONE, 40123) };
    refused("another service", other.packet(), from(PHONE));
    // The network must be a real one.
    for prefix in [0, 31, 32, 33] {
        assert!(!Card { index: 1, address: US, prefix }.neighbour(PHONE));
    }
}

#[test]
fn broken_announcements_are_dropped() {
    let (code, now) = (Code::new(), Moment::now());
    let good = Announcement::new("AAAA", PHONE, 40123, info(Some("phone"), Some(code.mark())));
    let packet = good.packet();
    // Every cut, and every single changed byte: never a panic, and never a phone at another
    // place than the real one.
    for cut in 0..packet.len() {
        let mut finder = finder(&code, now);
        finder.packet(&packet[..cut], from(PHONE), now);
        assert_eq!(settle(&mut finder, now), Outcome::Nobody, "cut at {cut}");
    }
    for byte in 0..packet.len() {
        for value in [0u8, 0x3f, 0x80, 0xc0, 0xff] {
            let mut changed = packet.clone();
            changed[byte] = value;
            let mut finder = finder(&code, now);
            finder.packet(&changed, from(PHONE), now);
            if let Outcome::One(phone) = settle(&mut finder, now) {
                assert_eq!(phone.address, PHONE, "byte {byte}");
                assert!(phone.port >= 1024, "byte {byte}");
            }
        }
    }
    // The info: not base64, too long, lengths that lie.
    let with_txt = |txt: &[u8]| response(&[Rr::Ptr(&service(), &good.instance), Rr::Srv(&good.instance, 40123, &good.host), Rr::Txt(&good.instance, &[txt]), Rr::A(&good.host, PHONE)], 120);
    let mut lying = info(Some("phone"), Some(code.mark()));
    lying[17] = 200;
    let mut cut = info(Some("phone"), Some(code.mark()));
    cut.pop();
    for txt in [&b"n=***"[..], b"n=", b"x=1", &[b"n=".as_slice(), b64::encode(&lying).as_bytes()].concat(), &[b"n=".as_slice(), b64::encode(&cut).as_bytes()].concat()] {
        let mut finder = finder(&code, now);
        finder.packet(&with_txt(txt), from(PHONE), now);
        assert_eq!(settle(&mut finder, now), Outcome::Nobody);
    }
}

#[test]
fn an_answer_in_pieces_is_put_together_and_asked_for() {
    let (code, now) = (Code::new(), Moment::now());
    let good = Announcement::new("AAAA", PHONE, 40123, info(Some("phone"), Some(code.mark())));
    let txt = [b"n=".as_slice(), b64::encode(&good.info).as_bytes()].concat();
    let mut finder = finder(&code, now);
    let Next::Ask(first) = finder.next(now) else { panic!("the first question goes out at once") };
    assert_eq!(first, dns::question(&[(&service(), dns::PTR)]));

    finder.packet(&response(&[Rr::Ptr(&service(), &good.instance)], 120), from(PHONE), now);
    let Next::Ask(second) = finder.next(now + Duration::from_secs(1)) else { panic!("a question for the rest") };
    assert_eq!(second, dns::question(&[(&service(), dns::PTR), (&good.instance, dns::SRV), (&good.instance, dns::TXT)]));

    finder.packet(&response(&[Rr::Srv(&good.instance, 40123, &good.host), Rr::Txt(&good.instance, &[&txt])], 120), from(PHONE), now);
    let Next::Ask(third) = finder.next(now + Duration::from_secs(2)) else { panic!("a question for the address") };
    assert_eq!(third, dns::question(&[(&service(), dns::PTR), (&good.host, dns::A)]));
    assert!(!matches!(finder.next(now + Duration::from_secs(2)), Next::Done(_)));

    // The pieces must all come from the phone: the address from someone else does not complete it.
    finder.packet(&response(&[Rr::A(&good.host, PHONE)], 120), from(OTHER), now);
    assert!(!matches!(finder.next(now + Duration::from_secs(60)), Next::Done(_)));
    let at = now + Duration::from_secs(61);
    finder.packet(&response(&[Rr::A(&good.host, PHONE)], 120), from(PHONE), at);
    assert!(matches!(finder.next(at + limits::SECOND_DEVICE), Next::Done(Outcome::One(_))));
}

#[test]
fn the_search_has_an_end_and_a_bounded_voice() {
    let (code, now) = (Code::new(), Moment::now());
    // Nobody answers: 10 minutes at most, whatever the caller asks for.
    let mut finder = Finder::new(code.clone(), card(), now, Duration::from_secs(86_400));
    let (mut at, mut questions) = (now, 0);
    let outcome = loop {
        match finder.next(at) {
            Next::Done(outcome) => break outcome,
            Next::Ask(question) => {
                questions += 1;
                assert!(question.len() < 512);
            }
            Next::Wait(until) => {
                assert!(until > at);
                at = until;
            }
        }
    };
    assert_eq!(outcome, Outcome::Nobody);
    assert_eq!(at, now + limits::CODE);
    assert!((150..=limits::QUESTIONS).contains(&questions), "{questions} questions in 10 minutes");

    // A crowd of 100 where 32 devices are remembered, each with at most 4 of its 8 instances:
    // our phone is found whether it answers before, among or after them.
    let mut finder = self::finder(&code, now);
    let crowd = |finder: &mut Finder, range: std::ops::Range<u8>| {
        for host in range {
            let address = Ipv4Addr::new(192, 168, 1, host);
            for instance in 0..8 {
                finder.packet(&Announcement::new(&format!("X{host}{instance}"), address, 40000, info(Some("x"), None)).packet(), from(address), now);
            }
        }
    };
    crowd(&mut finder, 100..120);
    finder.packet(&Announcement::new("AAAA", PHONE, 40123, info(Some("phone"), Some(code.mark()))).packet(), from(PHONE), now);
    crowd(&mut finder, 120..200);
    let Next::Ask(question) = finder.next(now) else { panic!() };
    assert!(question.len() < 1400, "a question of {} bytes", question.len());
    assert!(matches!(settle(&mut finder, now), Outcome::One(_)));
    let mut finder = self::finder(&code, now);
    crowd(&mut finder, 100..200);
    finder.packet(&Announcement::new("AAAA", PHONE, 40123, info(Some("phone"), Some(code.mark()))).packet(), from(PHONE), now);
    assert!(matches!(settle(&mut finder, now), Outcome::One(_)));
}

#[test]
fn a_phone_with_two_addresses_is_found_at_the_one_it_speaks_from() {
    // Mobile data, a VPN or a hotspot of its own gives a phone a second address, and it names
    // both. In either order, the one in our network counts.
    let (code, now) = (Code::new(), Moment::now());
    let good = Announcement::new("AAAA", PHONE, 40123, info(Some("phone"), Some(code.mark())));
    let txt = [b"n=".as_slice(), b64::encode(&good.info).as_bytes()].concat();
    let elsewhere = Ipv4Addr::new(10, 200, 3, 4);
    for (first, second) in [(PHONE, elsewhere), (elsewhere, PHONE), (PHONE, OTHER), (OTHER, PHONE)] {
        let packet = response(
            &[
                Rr::Ptr(&service(), &good.instance),
                Rr::Srv(&good.instance, 40123, &good.host),
                Rr::Txt(&good.instance, &[&txt]),
                Rr::A(&good.host, first),
                Rr::A(&good.host, second),
            ],
            120,
        );
        let mut finder = finder(&code, now);
        finder.packet(&packet, from(PHONE), now);
        assert_eq!(found(&settle(&mut finder, now)).0, PHONE);
    }
}

#[test]
fn a_phone_that_changed_its_name_often_is_still_found() {
    // The same phone announced itself under five earlier names, without our mark.
    let (code, now) = (Code::new(), Moment::now());
    let mut finder = finder(&code, now);
    for id in ["A1", "A2", "A3", "A4", "A5"] {
        finder.packet(&Announcement::new(id, PHONE, 40000, info(Some("phone"), None)).packet(), from(PHONE), now);
    }
    finder.packet(&Announcement::new("AAAA", PHONE, 40123, info(Some("phone"), Some(code.mark()))).packet(), from(PHONE), now);
    assert_eq!(found(&settle(&mut finder, now)).1, 40123);
}

#[test]
fn a_device_that_never_tells_the_rest_does_not_use_up_the_questions() {
    let (code, now) = (Code::new(), Moment::now());
    let half = Announcement::new("AAAA", OTHER, 40123, Vec::new());
    let mut finder = finder(&code, now);
    finder.packet(&response(&[Rr::Ptr(&service(), &half.instance)], 120), from(OTHER), now);
    let (mut at, mut last) = (now, now);
    loop {
        match finder.next(at) {
            Next::Done(outcome) => break assert_eq!(outcome, Outcome::Nobody),
            Next::Ask(_) => last = at,
            Next::Wait(until) => at = until,
        }
    }
    // Still asking in the last seconds of the 10 minutes.
    assert!(last + Duration::from_secs(4) >= now + limits::CODE);

    // Long names from many devices: one packet, never over its limit, and the newest is in it.
    let long = "x".repeat(60);
    let mut finder = self::finder(&code, now);
    let mut newest = None;
    for host in 100..130u8 {
        let address = Ipv4Addr::new(192, 168, 1, host);
        let half = Announcement::new(&format!("{long}{host}"), address, 1, Vec::new());
        finder.packet(&response(&[Rr::Ptr(&service(), &half.instance)], 120), from(address), now);
        newest = Some(half.instance);
    }
    let Next::Ask(question) = finder.next(now) else { panic!() };
    assert!(question.len() <= limits::QUESTION_PACKET);
    let wanted = dns::question(&[(&newest.unwrap(), dns::SRV)]);
    assert!(question.windows(wanted.len() - 12).any(|w| w == &wanted[12..]));
}
