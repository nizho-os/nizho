//! Just enough of mDNS (RFC 6762, RFC 1035) to ask who offers Quick Share and to read the
//! answers. Written for this program; nothing is taken from another one.
//!
//! Every packet comes from a stranger. So: no packet over 9,000 bytes, no more than 64 records,
//! every length checked against the packet, and a compressed name may only point backwards,
//! before the piece that points, which makes a loop impossible. A packet with anything wrong in
//! it is dropped whole.

use std::net::Ipv4Addr;

use crate::limits;

pub const PTR: u16 = 12;
pub const TXT: u16 = 16;
pub const SRV: u16 = 33;
pub const A: u16 = 1;
const IN: u16 = 1;
/// The longest name, as its labels with their length bytes.
const NAME: usize = 254;

/// A name as length-prefixed labels, ASCII letters in lower case, without the final zero.
#[derive(Clone, PartialEq, Eq)]
pub struct Name(Vec<u8>);

impl Name {
    /// From labels of 1 to 63 bytes each.
    pub fn from_labels(labels: &[&[u8]]) -> Option<Name> {
        let mut out = Vec::new();
        for label in labels {
            if label.is_empty() || label.len() > 63 {
                return None;
            }
            out.push(label.len() as u8);
            out.extend(label.iter().map(u8::to_ascii_lowercase));
        }
        (out.len() <= NAME).then_some(Name(out))
    }

    /// If this name is one label in front of `parent`, that label.
    pub fn child_of(&self, parent: &Name) -> Option<&[u8]> {
        let length = *self.0.first()? as usize;
        (self.0.get(1 + length..)? == parent.0.as_slice()).then(|| &self.0[1..1 + length])
    }

    /// How many bytes one question about this name takes.
    pub fn question_size(&self) -> usize {
        self.0.len() + 5
    }

    fn wire(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.0);
        out.push(0);
    }
}

pub enum Data {
    Ptr(Name),
    Srv { port: u16, target: Name },
    /// The value of the `n` entry, if there is one.
    Txt(Option<Vec<u8>>),
    A(Ipv4Addr),
    Other,
}

pub struct Record {
    pub name: Name,
    pub ttl: u32,
    pub data: Data,
}

pub struct Packet {
    pub response: bool,
    pub records: Vec<Record>,
}

struct Reader<'a> {
    packet: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let out = self.packet.get(self.at..end)?;
        self.at = end;
        Some(out)
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.bytes(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.bytes(4)?.try_into().ok()?))
    }

    /// A name that starts here. Afterwards the reader stands behind it in the packet, wherever
    /// its compressed rest was read from.
    fn name(&mut self) -> Option<Name> {
        let mut out = Vec::new();
        let mut at = self.at;
        // A pointer must lead to before the piece it stands in. Each jump lowers this bound, so
        // the number of jumps is finite.
        let mut before = self.at;
        let mut after = None;
        loop {
            let length = *self.packet.get(at)? as usize;
            match length & 0xc0 {
                0 if length == 0 => {
                    self.at = after.unwrap_or(at + 1);
                    return Some(Name(out));
                }
                0 => {
                    let label = self.packet.get(at + 1..at + 1 + length)?;
                    if out.len() + 1 + length > NAME {
                        return None;
                    }
                    out.push(length as u8);
                    out.extend(label.iter().map(u8::to_ascii_lowercase));
                    at += 1 + length;
                }
                0xc0 => {
                    let target = (length & 0x3f) << 8 | *self.packet.get(at + 1)? as usize;
                    after.get_or_insert(at + 2);
                    if target >= before {
                        return None;
                    }
                    before = target;
                    at = target;
                }
                _ => return None,
            }
        }
    }
}

/// The `n` entry of a TXT record: "n=VALUE" among length-prefixed strings.
fn txt_n(mut data: &[u8]) -> Option<Option<Vec<u8>>> {
    let mut found = None;
    while let [length, rest @ ..] = data {
        let entry = rest.get(..*length as usize)?;
        if found.is_none() && entry.len() >= 2 && entry[0].eq_ignore_ascii_case(&b'n') && entry[1] == b'=' {
            found = Some(entry[2..].to_vec());
        }
        data = &rest[*length as usize..];
    }
    Some(found)
}

/// Reads one packet. `None` if anything in it is wrong.
pub fn parse(packet: &[u8]) -> Option<Packet> {
    if packet.len() > limits::ANNOUNCEMENT {
        return None;
    }
    let mut reader = Reader { packet, at: 0 };
    let _id = reader.u16()?;
    let flags = reader.u16()?;
    let questions = reader.u16()? as usize;
    let count = reader.u16()? as usize + reader.u16()? as usize + reader.u16()? as usize;
    // An opcode other than "query" or an error code: not for us.
    if flags & 0x7800 != 0 || flags & 0x000f != 0 || count > limits::RECORDS || questions > limits::RECORDS {
        return None;
    }
    for _ in 0..questions {
        reader.name()?;
        reader.bytes(4)?;
    }
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        let name = reader.name()?;
        let kind = reader.u16()?;
        // The top bit of the class says "forget older answers"; the rest must be "internet".
        let class = reader.u16()? & 0x7fff;
        let ttl = reader.u32()?;
        let length = reader.u16()? as usize;
        let start = reader.at;
        let end = start.checked_add(length)?;
        let raw = packet.get(start..end)?;
        let data = if class != IN {
            Data::Other
        } else {
            match kind {
                PTR => {
                    let target = reader.name()?;
                    if reader.at != end {
                        return None;
                    }
                    Data::Ptr(target)
                }
                SRV => {
                    reader.bytes(4)?;
                    let port = reader.u16()?;
                    let target = reader.name()?;
                    if reader.at != end {
                        return None;
                    }
                    Data::Srv { port, target }
                }
                TXT => Data::Txt(txt_n(raw)?),
                A => Data::A(Ipv4Addr::from(<[u8; 4]>::try_from(raw).ok()?)),
                _ => Data::Other,
            }
        };
        reader.at = end;
        records.push(Record { name, ttl, data });
    }
    Some(Packet { response: flags & 0x8000 != 0, records })
}

/// A question packet: who has these? Answers are to come to the group, not to us alone.
pub fn question(asked: &[(&Name, u16)]) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 0];
    out.extend_from_slice(&(asked.len() as u16).to_be_bytes());
    out.extend_from_slice(&[0; 6]);
    for (name, kind) in asked {
        name.wire(&mut out);
        out.extend_from_slice(&kind.to_be_bytes());
        out.extend_from_slice(&IN.to_be_bytes());
    }
    out
}

/// Builds packets for the tests and the fuzzer.
#[cfg(test)]
pub mod build {
    use super::*;

    pub enum Rr<'a> {
        Ptr(&'a Name, &'a Name),
        Srv(&'a Name, u16, &'a Name),
        Txt(&'a Name, &'a [&'a [u8]]),
        A(&'a Name, Ipv4Addr),
    }

    pub fn response(records: &[Rr<'_>], ttl: u32) -> Vec<u8> {
        let mut out = vec![0, 0, 0x84, 0, 0, 0];
        out.extend_from_slice(&(records.len() as u16).to_be_bytes());
        out.extend_from_slice(&[0; 4]);
        for record in records {
            let (name, kind, data) = match record {
                Rr::Ptr(name, target) => {
                    let mut data = Vec::new();
                    target.wire(&mut data);
                    (name, PTR, data)
                }
                Rr::Srv(name, port, target) => {
                    let mut data = vec![0, 0, 0, 0];
                    data.extend_from_slice(&port.to_be_bytes());
                    target.wire(&mut data);
                    (name, SRV, data)
                }
                Rr::Txt(name, entries) => {
                    let mut data = Vec::new();
                    for entry in *entries {
                        data.push(entry.len() as u8);
                        data.extend_from_slice(entry);
                    }
                    (name, TXT, data)
                }
                Rr::A(name, address) => (name, A, address.octets().to_vec()),
            };
            name.wire(&mut out);
            out.extend_from_slice(&kind.to_be_bytes());
            out.extend_from_slice(&(IN | 0x8000).to_be_bytes());
            out.extend_from_slice(&ttl.to_be_bytes());
            out.extend_from_slice(&(data.len() as u16).to_be_bytes());
            out.extend_from_slice(&data);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::build::{response, Rr};
    use super::*;

    fn name(text: &str) -> Name {
        Name::from_labels(&text.split('.').map(str::as_bytes).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn a_whole_answer_is_read() {
        let service = name("_FC9F5ED42C8A._tcp.local");
        let instance = name("I0FCQ0T8n14AAA._fc9f5ed42c8a._tcp.local");
        let host = name("Android.local");
        let packet = response(
            &[
                Rr::Ptr(&service, &instance),
                Rr::Srv(&instance, 40123, &host),
                Rr::Txt(&instance, &[b"x=1", b"n=AbCd", b"n=second"]),
                Rr::A(&host, Ipv4Addr::new(10, 0, 0, 7)),
            ],
            120,
        );
        let parsed = parse(&packet).unwrap();
        assert!(parsed.response);
        assert_eq!(parsed.records.len(), 4);
        assert!(matches!(&parsed.records[0].data, Data::Ptr(target) if *target == instance));
        assert!(parsed.records[0].name == service);
        assert!(matches!(&parsed.records[1].data, Data::Srv { port: 40123, target } if *target == host));
        assert!(matches!(&parsed.records[2].data, Data::Txt(Some(n)) if n == b"AbCd"));
        assert!(matches!(&parsed.records[3].data, Data::A(a) if *a == Ipv4Addr::new(10, 0, 0, 7)));
        assert_eq!(instance.child_of(&service), Some(&b"i0fcq0t8n14aaa"[..]));
        assert_eq!(service.child_of(&service), None);
        assert_eq!(host.child_of(&service), None);
    }

    #[test]
    fn every_cut_of_an_answer_is_refused() {
        let (service, instance, host) = (name("_s._tcp.local"), name("x._s._tcp.local"), name("h.local"));
        let packet = response(&[Rr::Ptr(&service, &instance), Rr::Srv(&instance, 5000, &host), Rr::Txt(&instance, &[b"n=AA"]), Rr::A(&host, Ipv4Addr::LOCALHOST)], 120);
        for cut in 0..packet.len() {
            assert!(parse(&packet[..cut]).is_none(), "cut at {cut}");
        }
        assert!(parse(&packet).is_some());
    }

    #[test]
    fn compressed_names_are_followed_backwards_only() {
        // One question "a.local", then a PTR whose name points at the question's name and whose
        // target is "b" + a pointer to "local".
        let mut packet = vec![0, 0, 0x84, 0, 0, 1, 0, 1, 0, 0, 0, 0];
        packet.extend_from_slice(b"\x01a\x05local\x00\x00\x0c\x00\x01");
        packet.extend_from_slice(&[0xc0, 12, 0, 12, 0, 1, 0, 0, 0, 9, 0, 4, 1, b'b', 0xc0, 14]);
        let parsed = parse(&packet).unwrap();
        assert!(parsed.records[0].name == name("a.local"));
        assert!(matches!(&parsed.records[0].data, Data::Ptr(target) if *target == name("b.local")));

        // A name that points at itself, at its own later part, or forward.
        for target in [12u8, 13, 14, 40] {
            let mut looped = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0xc0, target, 0xc0, 12];
            looped.extend_from_slice(&[0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 1, 2, 3, 4]);
            assert!(parse(&looped).is_none(), "pointer to {target}");
        }
        // Two names that point at each other.
        let mut pair = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        pair.extend_from_slice(&[1, b'a', 0xc0, 16, 0, 0, 1, b'b', 0xc0, 12]);
        assert!(parse(&pair).is_none());
        // The two reserved label kinds.
        for kind in [0x40u8, 0x80] {
            let bad = [&[0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0, kind, 0][..], &[0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 1, 2, 3, 4]].concat();
            assert!(parse(&bad).is_none());
        }
    }

    #[test]
    fn a_name_cannot_grow_past_its_limit() {
        // 5 labels of 63 bytes are 320 bytes: too long, even though each label is fine.
        let mut packet = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        for _ in 0..5 {
            packet.push(63);
            packet.extend_from_slice(&[b'a'; 63]);
        }
        packet.extend_from_slice(&[0, 0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 1, 2, 3, 4]);
        assert!(parse(&packet).is_none());
        assert!(Name::from_labels(&[&[b'a'; 64][..]]).is_none());
        assert!(Name::from_labels(&[&[b'a'; 63][..]; 4]).is_none());
        assert!(Name::from_labels(&[b""]).is_none());
    }

    #[test]
    fn counts_and_sizes_have_limits() {
        let host = name("h.local");
        let many: Vec<Rr> = (0..65).map(|_| Rr::A(&host, Ipv4Addr::LOCALHOST)).collect();
        assert!(parse(&response(&many, 120)).is_none());
        assert!(parse(&response(&many[..64], 120)).is_some());
        assert!(parse(&vec![0; limits::ANNOUNCEMENT + 1]).is_none());
        // Says 60,000 records, has none.
        assert!(parse(&[0, 0, 0x84, 0, 0, 0, 0xea, 0x60, 0, 0, 0, 0]).is_none());
        // Says 5 questions, has none.
        assert!(parse(&[0, 0, 0x84, 0, 0, 5, 0, 0, 0, 0, 0, 0]).is_none());
        // An error code, another opcode.
        assert!(parse(&[0, 0, 0x84, 3, 0, 0, 0, 0, 0, 0, 0, 0]).is_none());
        assert!(parse(&[0, 0, 0xa4, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_none());
    }

    #[test]
    fn wrong_record_lengths_are_refused() {
        let host = name("h.local");
        let mut packet = response(&[Rr::A(&host, Ipv4Addr::LOCALHOST)], 120);
        let at = packet.len() - 5;
        packet[at] = 3; // an address of 3 bytes
        packet.pop();
        assert!(parse(&packet).is_none());
        // A PTR with a byte left over after its name.
        let mut packet = response(&[Rr::Ptr(&host, &host)], 120);
        let at = packet.len() - 9 - 1;
        packet[at] += 1;
        packet.push(0);
        assert!(parse(&packet).is_none());
        // A TXT whose string runs past the record.
        let mut packet = response(&[Rr::Txt(&host, &[b"n=AA"])], 120);
        let at = packet.len() - 5;
        packet[at] = 9;
        assert!(parse(&packet).is_none());
    }

    #[test]
    fn our_question_is_a_plain_question() {
        let service = name("_FC9F5ED42C8A._tcp.local");
        let packet = question(&[(&service, PTR)]);
        assert_eq!(&packet[..12], &[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&packet[12..], b"\x0d_fc9f5ed42c8a\x04_tcp\x05local\x00\x00\x0c\x00\x01");
        let parsed = parse(&packet).unwrap();
        assert!(!parsed.response && parsed.records.is_empty());
    }
}
