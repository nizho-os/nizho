//! What the window and the program say to each other: one JSON object per line, both ways, over
//! one socket pair. Both ends use this file, so they cannot drift apart.
//!
//! # The search: `nizho-send-quick find CONTROL_FD`
//!
//! | from | line | meaning |
//! |---|---|---|
//! | window | `{"hear":4,"ask":5,"card":3,"address":"192.168.1.20","prefix":24,"key":"AAAC...","seconds":600}` | first line: the two sockets, the card, the public part of the code |
//! | program | `{"event":"looking"}` | show the code now |
//! | program | `{"event":"found","address":"192.168.1.77","port":40123,"name":"Asha's phone"}` | one phone answered. Without a `name` if it gave none. The program ends |
//! | program | `{"event":"end","reason":R}` | `two` (devices answered), `nobody`, `stopped` or `failed`. The program ends |
//! | window | `{"stop":true}` | the code is no longer shown |
//!
//! # The sending: `nizho-send-quick send CONTROL_FD`
//!
//! | from | line | meaning |
//! |---|---|---|
//! | window | `{"link":4,"file":5,"name":"lake.jpg","mime":"image/jpeg","size":632730}` | first line: the connected socket, the open file |
//! | program | `{"event":"numbers","numbers":["2572","8140","0396"]}` | the phone asks now: show the three numbers. The program does not say which is right |
//! | window | `{"choose":"2572"}` | the person's choice, once |
//! | program | `{"event":"accepted_first"}` | the phone accepted and shows its number no longer. Offer a new code beside the three numbers |
//! | program | `{"event":"chosen"}` | the right number; now Accept on the phone |
//! | program | `{"event":"sending","sent":65536}` | bytes of the file the phone's computer has, up to 4 times a second |
//! | program | `{"event":"confirming"}` | all bytes are there; the phone has a minute to say so |
//! | program | `{"event":"end","reason":R,...}` | how it ended, see below. The program ends |
//! | window | `{"stop":true}` | "Stop" or "Don't send" |
//! | window | `{"new_code":true}` | "Make a new code": ends like `stop`, with its own reason |
//!
//! | `reason` | the phone has the file? |
//! |---|---|
//! | `sent`, with `"proof":"acknowledged"` or `"left"` | yes, it said so |
//! | `unconfirmed` | all bytes went out, but it never said so: "The phone didn't confirm" |
//! | `lost`, `cancelled`, `changed`, `unreadable`, `stopped`, `new_code` | not the whole file |
//! | `failed`, `declined`, `no_room`, `unsupported`, `wrong_number`, `time_ran_out` (with `"chosen":true` or `false`) | nothing of its contents |
//!
//! When the socket pair closes, the program tells the phone and ends within 5 seconds.

use std::io::{Read, Write};
use std::net::Ipv4Addr;
use std::os::fd::RawFd;

use serde_json::{json, Value};

use crate::find::{Card, Outcome, Phone};
use crate::gate::Digits;
use crate::key::Code;
use crate::send::{Command, End, Note, Proof};
use crate::share::About;
use crate::b64;


/// What the window hears from a program.
#[derive(Debug)]
pub enum Report {
    Looking,
    /// The end of a search. `Outcome::One` is the phone.
    Searched(Outcome),
    Note(Note),
    /// The end of a sending.
    Ended(End),
}

/// The search's first line.
pub fn search(hear: RawFd, ask: RawFd, card: &Card, code: &Code, seconds: u64) -> String {
    json!({"hear": hear, "ask": ask, "card": card.index, "address": card.address.to_string(), "prefix": card.prefix,
        "key": b64::encode(code.key()), "seconds": seconds})
    .to_string()
}

pub struct Search {
    pub hear: RawFd,
    pub ask: RawFd,
    pub card: Card,
    pub code: Code,
    pub seconds: u64,
}

fn descriptor(value: &Value) -> Option<RawFd> {
    value.as_i64().and_then(|fd| RawFd::try_from(fd).ok()).filter(|fd| *fd > 2)
}

pub fn read_search(line: &str) -> Option<Search> {
    let v: Value = serde_json::from_str(line).ok()?;
    Some(Search {
        hear: descriptor(&v["hear"])?,
        ask: descriptor(&v["ask"])?,
        card: Card {
            index: u32::try_from(v["card"].as_u64()?).ok()?,
            address: v["address"].as_str()?.parse::<Ipv4Addr>().ok()?,
            prefix: u8::try_from(v["prefix"].as_u64()?).ok()?,
        },
        code: Code::from_key(&b64::decode(v["key"].as_str()?.as_bytes(), 35)?)?,
        seconds: v["seconds"].as_u64()?,
    })
}

/// The sending's first line.
pub fn sending(link: RawFd, file: RawFd, about: &About) -> String {
    json!({"link": link, "file": file, "name": about.name, "mime": about.mime, "size": about.size}).to_string()
}

pub struct Sending {
    pub link: RawFd,
    pub file: RawFd,
    pub about: About,
}

pub fn read_sending(line: &str) -> Option<Sending> {
    let v: Value = serde_json::from_str(line).ok()?;
    let text = |key: &str| v[key].as_str().map(str::to_owned);
    Some(Sending { link: descriptor(&v["link"])?, file: descriptor(&v["file"])?, about: About { name: text("name")?, mime: text("mime")?, size: v["size"].as_u64()? } })
}

pub fn command(command: &Command) -> String {
    match command {
        Command::Choose(digits) => json!({"choose": digits.text()}),
        Command::Stop => json!({"stop": true}),
        Command::NewCode => json!({"new_code": true}),
        Command::Nothing => json!({}),
    }
    .to_string()
}

pub fn read_command(line: &str) -> Command {
    let v: Value = serde_json::from_str(line).unwrap_or_default();
    if v["stop"] == true {
        Command::Stop
    } else if v["new_code"] == true {
        Command::NewCode
    } else {
        v["choose"].as_str().and_then(Digits::parse).map_or(Command::Nothing, Command::Choose)
    }
}

pub fn report(report: &Report) -> String {
    let end = |reason: &str| json!({"event": "end", "reason": reason});
    match report {
        Report::Looking => json!({"event": "looking"}),
        Report::Searched(Outcome::One(phone)) => {
            let mut line = json!({"event": "found", "address": phone.address.to_string(), "port": phone.port});
            if let Some(name) = &phone.name {
                line["name"] = json!(name);
            }
            line
        }
        Report::Searched(Outcome::Two) => end("two"),
        Report::Searched(Outcome::Nobody) => end("nobody"),
        Report::Searched(Outcome::Stopped) => end("stopped"),
        Report::Searched(Outcome::Failed) => end("failed"),
        Report::Note(Note::Numbers(numbers)) => json!({"event": "numbers", "numbers": numbers}),
        Report::Note(Note::AcceptedFirst) => json!({"event": "accepted_first"}),
        Report::Note(Note::Chosen) => json!({"event": "chosen"}),
        Report::Note(Note::Sending { sent }) => json!({"event": "sending", "sent": sent}),
        Report::Note(Note::Confirming) => json!({"event": "confirming"}),
        Report::Ended(how) => {
            let mut line = end(word(how));
            match how {
                End::Sent(Proof::Acknowledged) => line["proof"] = json!("acknowledged"),
                End::Sent(Proof::Left) => line["proof"] = json!("left"),
                End::TimeRanOut { chosen } => line["chosen"] = json!(chosen),
                _ => {}
            }
            line
        }
    }
    .to_string()
}

fn word(end: &End) -> &'static str {
    match end {
        End::Sent(_) => "sent",
        End::Unconfirmed => "unconfirmed",
        End::Lost => "lost",
        End::Failed => "failed",
        End::Declined => "declined",
        End::NoRoom => "no_room",
        End::Unsupported => "unsupported",
        End::Cancelled => "cancelled",
        End::WrongNumber => "wrong_number",
        End::TimeRanOut { .. } => "time_ran_out",
        End::Changed => "changed",
        End::Unreadable => "unreadable",
        End::Stopped => "stopped",
        End::NewCode => "new_code",
    }
}

/// A line from the search.
pub fn read_searched(line: &str) -> Option<Report> {
    let v: Value = serde_json::from_str(line).ok()?;
    Some(match v["event"].as_str()? {
        "looking" => Report::Looking,
        "found" => Report::Searched(Outcome::One(Phone {
            address: v["address"].as_str()?.parse().ok()?,
            port: u16::try_from(v["port"].as_u64()?).ok()?,
            // Cleaned again on this side: the other one read strangers' packets.
            name: v["name"].as_str().and_then(|name| crate::key::clean_name(name.as_bytes())),
        })),
        "end" => Report::Searched(match v["reason"].as_str()? {
            "two" => Outcome::Two,
            "nobody" => Outcome::Nobody,
            "stopped" => Outcome::Stopped,
            "failed" => Outcome::Failed,
            _ => return None,
        }),
        _ => return None,
    })
}

/// A line from the sending.
pub fn read_sent(line: &str) -> Option<Report> {
    let v: Value = serde_json::from_str(line).ok()?;
    Some(match v["event"].as_str()? {
        "numbers" => {
            let numbers: Vec<String> = v["numbers"].as_array()?.iter().map(|n| Digits::parse(n.as_str()?).map(|d| d.text())).collect::<Option<_>>()?;
            Report::Note(Note::Numbers(numbers.try_into().ok()?))
        }
        "accepted_first" => Report::Note(Note::AcceptedFirst),
        "chosen" => Report::Note(Note::Chosen),
        "sending" => Report::Note(Note::Sending { sent: v["sent"].as_u64()? }),
        "confirming" => Report::Note(Note::Confirming),
        "end" => Report::Ended(match v["reason"].as_str()? {
            "sent" => End::Sent(match v["proof"].as_str()? {
                "acknowledged" => Proof::Acknowledged,
                "left" => Proof::Left,
                _ => return None,
            }),
            "unconfirmed" => End::Unconfirmed,
            "lost" => End::Lost,
            "failed" => End::Failed,
            "declined" => End::Declined,
            "no_room" => End::NoRoom,
            "unsupported" => End::Unsupported,
            "cancelled" => End::Cancelled,
            "wrong_number" => End::WrongNumber,
            "time_ran_out" => End::TimeRanOut { chosen: v["chosen"].as_bool()? },
            "changed" => End::Changed,
            "unreadable" => End::Unreadable,
            "stopped" => End::Stopped,
            "new_code" => End::NewCode,
            _ => return None,
        }),
        _ => return None,
    })
}

/// One line of at most `most` bytes, read byte by byte: what follows stays in the kernel, where
/// `poll` sees it. `None` when the other end is gone or says too much.
pub fn read_line(from: &mut impl Read, most: usize) -> Option<String> {
    let (mut line, mut byte) = (Vec::new(), [0u8]);
    loop {
        match from.read(&mut byte) {
            Ok(1) if byte[0] == b'\n' => return String::from_utf8(line).ok(),
            Ok(1) if line.len() < most => line.push(byte[0]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            _ => return None,
        }
    }
}

pub fn write_line(to: &mut impl Write, line: &str) -> std::io::Result<()> {
    to.write_all(format!("{line}\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_comes_back_as_it_was() {
        let phone = Phone { address: Ipv4Addr::new(10, 0, 0, 7), port: 40123, name: Some("நிழல்".into()) };
        for outcome in [Outcome::One(phone.clone()), Outcome::One(Phone { name: None, ..phone }), Outcome::Two, Outcome::Nobody, Outcome::Stopped, Outcome::Failed] {
            let Some(Report::Searched(back)) = read_searched(&report(&Report::Searched(outcome.clone()))) else { panic!() };
            assert_eq!(back, outcome);
        }
        assert!(matches!(read_searched(&report(&Report::Looking)), Some(Report::Looking)));
        for note in [Note::Numbers(["0001".into(), "2572".into(), "9999".into()]), Note::AcceptedFirst, Note::Chosen, Note::Sending { sent: u64::MAX }, Note::Confirming] {
            let Some(Report::Note(back)) = read_sent(&report(&Report::Note(note.clone()))) else { panic!() };
            assert_eq!(back, note);
        }
        for end in [
            End::Sent(Proof::Acknowledged), End::Sent(Proof::Left), End::Unconfirmed, End::Lost, End::Failed, End::Declined, End::NoRoom, End::Unsupported, End::Cancelled,
            End::WrongNumber, End::TimeRanOut { chosen: true }, End::TimeRanOut { chosen: false }, End::Changed, End::Unreadable, End::Stopped, End::NewCode,
        ] {
            let Some(Report::Ended(back)) = read_sent(&report(&Report::Ended(end))) else { panic!() };
            assert_eq!(back, end);
        }
        let code = Code::new();
        let card = Card { index: 3, address: Ipv4Addr::new(192, 168, 1, 20), prefix: 24 };
        let back = read_search(&search(4, 5, &card, &code, 600)).unwrap();
        assert_eq!((back.hear, back.ask, back.seconds, back.card.index, back.card.address, back.card.prefix), (4, 5, 600, 3, card.address, 24));
        assert_eq!(back.code.key(), code.key());
        let about = About { name: "a \"b\"\n\\ நிழல்.jpg".into(), mime: "image/jpeg".into(), size: 7 };
        let back = read_sending(&sending(4, 5, &about)).unwrap();
        assert_eq!((back.link, back.file, back.about.name, back.about.size), (4, 5, about.name, 7));
    }

    #[test]
    fn commands_are_read_strictly() {
        assert!(matches!(read_command(&command(&Command::Stop)), Command::Stop));
        assert!(matches!(read_command(&command(&Command::NewCode)), Command::NewCode));
        assert!(matches!(read_command(r#"{"choose":"0042"}"#), Command::Choose(d) if d.text() == "0042"));
        for odd in ["", "{}", "nonsense", r#"{"choose":42}"#, r#"{"choose":"42"}"#, r#"{"choose":"00421"}"#, r#"{"stop":1}"#, "[]"] {
            assert!(matches!(read_command(odd), Command::Nothing), "{odd}");
        }
        // "Sent" without saying how it is known is not a line.
        assert!(read_sent(r#"{"event":"end","reason":"sent"}"#).is_none());
        // Standard input, output and error are never the sockets.
        assert!(read_sending(r#"{"link":1,"file":5,"name":"a","mime":"b","size":1}"#).is_none());
    }

    #[test]
    fn a_line_takes_no_more_than_itself() {
        let mut input = &b"first\nsecond\nrest"[..];
        assert_eq!(read_line(&mut input, 10).as_deref(), Some("first"));
        assert_eq!(input, b"second\nrest");
        assert_eq!(read_line(&mut input, 3), None);
        assert_eq!(read_line(&mut &b"no end"[..], 10), None);
    }
}
