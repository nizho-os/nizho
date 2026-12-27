//! The code on the screen, and how a phone that scanned it marks its announcement.
//!
//! Written from the public description of the protocol (NearDrop's PROTOCOL.md, "QR codes" and
//! "How devices find each other"):
//!
//! ```text
//! key     00 00 | compressed P-256 point (02 or 03, then X)       35 bytes
//! link    https://quickshare.google/qrcode#key= base64url(key)
//! mark    HKDF-SHA256(key, no salt, "advertisingContext", 16)     the phone announces it
//! namekey HKDF-SHA256(key, no salt, "encryptionKey", 16)
//!
//! announced "endpoint info":
//!   1 byte   version (3 bits) | hidden (1 bit) | device type (3 bits) | 0
//!   16 bytes that mean nothing to us
//!   if not hidden: 1 byte length, the device's name
//!   records: 1 byte type, 1 byte length, value. Type 1 answers a code:
//!     a visible phone sends the mark itself;
//!     a hidden phone sends 12 bytes | AES-128-GCM(namekey, those 12 bytes, its name, extra = mark)
//! ```
//!
//! Everything in the link is public: whoever sees the screen, or hears a visible phone repeat
//! the mark, can answer the code too. So the mark only finds the phone. It proves nothing; the
//! four digits do that (`channel`, `gate`).
//!
//! The private half of the point is thrown away at once. It would only be needed to sign the
//! connection so that the phone skips its question, and Nizho wants the phone to ask.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes128Gcm;
use hkdf::Hkdf;
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::SecretKey;
use sha2::Sha256;
use subtle::ConstantTimeEq;
use zeroize::Zeroize;

use crate::{b64, limits, random};

pub const LINK: &str = "https://quickshare.google/qrcode#key=";
pub const KEY: usize = 35;
const MARK: usize = 16;
const NONCE: usize = 12;
const TAG: usize = 16;
/// The record type that answers a code.
const RECORD_CODE: u8 = 1;
/// What this computer calls itself to the phone. Never the computer's or the person's name.
pub const OUR_NAME: &str = "Nizho computer";
const LAPTOP: u8 = 3;

fn derive(key: &[u8], info: &[u8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    Hkdf::<Sha256>::new(None, key).expand(info, &mut out).expect("a short HKDF output");
    out
}

/// One code. Holds only public values.
#[derive(Clone)]
pub struct Code {
    key: [u8; KEY],
    mark: [u8; MARK],
    name_key: [u8; 16],
}

impl Code {
    /// A new code, from 32 random bytes that are forgotten before this returns.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Code {
        loop {
            let mut scalar = random::bytes::<32>();
            let secret = SecretKey::from_slice(&scalar);
            scalar.zeroize();
            // Fails for 0 and for numbers past the curve's order: one draw in 2^32 or so.
            let Ok(secret) = secret else { continue };
            let point = secret.public_key().to_sec1_point(true);
            let mut key = [0u8; KEY];
            key[2..].copy_from_slice(point.as_bytes());
            return Code::from_key(&key).expect("a point this program just made");
        }
    }

    /// The same code in another process, from its public bytes (`key()`).
    pub fn from_key(key: &[u8]) -> Option<Code> {
        let key: [u8; KEY] = key.try_into().ok()?;
        if key[..2] != [0, 0] || !matches!(key[2], 2 | 3) {
            return None;
        }
        p256::PublicKey::from_sec1_bytes(&key[2..]).ok()?;
        Some(Code { key, mark: derive(&key, b"advertisingContext"), name_key: derive(&key, b"encryptionKey") })
    }

    pub fn key(&self) -> &[u8; KEY] {
        &self.key
    }

    /// What the code on the screen says.
    pub fn link(&self) -> String {
        format!("{LINK}{}", b64::encode(&self.key))
    }

    pub fn mark(&self) -> &[u8; MARK] {
        &self.mark
    }

    /// Does this announcement answer our code? If so, the name to show.
    pub fn answered_by(&self, info: &Announced<'_>) -> Option<Scanned> {
        let record = info.code?;
        if record.len() == MARK {
            // Not a secret (the phone shouts it), but there is no reason to compare it loosely.
            return bool::from(record.ct_eq(&self.mark)).then(|| Scanned { name: info.name.and_then(clean_name) });
        }
        if record.len() <= NONCE + TAG || record.len() > NONCE + TAG + 255 {
            return None;
        }
        let cipher = Aes128Gcm::new(&self.name_key.into());
        let nonce: [u8; NONCE] = record[..NONCE].try_into().ok()?;
        let name = cipher.decrypt(&nonce.into(), Payload { msg: &record[NONCE..], aad: &self.mark }).ok()?;
        Some(Scanned { name: clean_name(&name) })
    }
}

/// A device whose announcement answers the code. The name is for the window only.
#[derive(Clone, PartialEq, Eq)]
pub struct Scanned {
    pub name: Option<String>,
}

/// An announcement's "endpoint info", taken apart. Borrowed from the packet.
pub struct Announced<'a> {
    pub hidden: bool,
    pub device_type: u8,
    pub name: Option<&'a [u8]>,
    pub code: Option<&'a [u8]>,
}

impl<'a> Announced<'a> {
    /// `None` if the fixed part or the name is cut short, or if it answers two codes at once.
    /// Records after that are optional: reading stops at the first one whose length is wrong, and
    /// what came before it counts. A match still needs the whole mark.
    pub fn parse(data: &'a [u8]) -> Option<Announced<'a>> {
        if data.len() < 17 || data.len() > limits::ENDPOINT_INFO {
            return None;
        }
        let hidden = data[0] & 0x10 != 0;
        let device_type = data[0] >> 1 & 7;
        let mut rest = &data[17..];
        let mut name = None;
        // Some phones announce the 17 bytes alone.
        if !hidden && !rest.is_empty() {
            let (length, after) = rest.split_first()?;
            if after.len() < *length as usize {
                return None;
            }
            let (text, after) = after.split_at(*length as usize);
            name = Some(text);
            rest = after;
        }
        let mut code = None;
        while !rest.is_empty() {
            let [kind, length, after @ ..] = rest else { break };
            if after.len() < *length as usize {
                break;
            }
            let (value, after) = after.split_at(*length as usize);
            if *kind == RECORD_CODE {
                // Two answers in one announcement: which one would be meant?
                if code.is_some() {
                    return None;
                }
                code = Some(value);
            }
            rest = after;
        }
        Some(Announced { hidden, device_type, name, code })
    }
}

/// Characters that change the direction of text or take no space.
pub(crate) fn unseen(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fffd}')
}

/// A stranger's name for their device, made fit to show: one line, nothing hidden, 40 characters.
pub fn clean_name(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(&raw[..raw.len().min(255)]);
    let seen: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !unseen(*c)).collect();
    let words: Vec<&str> = seen.split(' ').filter(|w| !w.is_empty()).collect();
    let name: String = words.join(" ").chars().take(limits::NAME).collect();
    let name = name.trim_end().to_string();
    (!name.is_empty()).then_some(name)
}

/// Our "endpoint info" for the connection request: a visible laptop called `OUR_NAME`.
pub fn our_info() -> Vec<u8> {
    let mut out = vec![LAPTOP << 1];
    out.extend_from_slice(&random::bytes::<16>());
    out.push(OUR_NAME.len() as u8);
    out.extend_from_slice(OUR_NAME.as_bytes());
    out
}

/// A new 4-character name for this connection, as the protocol wants.
pub fn endpoint_id() -> String {
    const LETTERS: &[u8; 62] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    (0..4).map(|_| LETTERS[random::below(LETTERS.len())] as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_code_is_a_point_on_the_curve_and_differs_each_time() {
        let (a, b) = (Code::new(), Code::new());
        assert_ne!(a.key(), b.key());
        assert_eq!(a.key()[..2], [0, 0]);
        assert!(a.link().starts_with(LINK));
        assert_eq!(a.link().len(), LINK.len() + 47);
        let again = Code::from_key(a.key()).unwrap();
        assert_eq!(again.mark(), a.mark());
    }

    #[test]
    fn only_a_real_key_makes_a_code() {
        let good = *Code::new().key();
        assert!(Code::from_key(&good).is_some());
        assert!(Code::from_key(&good[..34]).is_none());
        let mut bad = good;
        bad[0] = 1;
        assert!(Code::from_key(&bad).is_none());
        bad = good;
        bad[2] = 4;
        assert!(Code::from_key(&bad).is_none());
        // No point of the curve has X = 1.
        let mut off = [0u8; KEY];
        off[2] = 2;
        off[34] = 1;
        assert!(Code::from_key(&off).is_none());
    }

    fn info(first: u8, name: Option<&[u8]>, records: &[(u8, &[u8])]) -> Vec<u8> {
        let mut out = vec![first];
        out.extend_from_slice(&[7; 16]);
        if let Some(name) = name {
            out.push(name.len() as u8);
            out.extend_from_slice(name);
        }
        for (kind, value) in records {
            out.push(*kind);
            out.push(value.len() as u8);
            out.extend_from_slice(value);
        }
        out
    }

    #[test]
    fn a_visible_phone_answers_with_the_mark() {
        let code = Code::new();
        let data = info(1 << 1, Some("Asha's phone".as_bytes()), &[(2, &[1]), (1, code.mark())]);
        let parsed = Announced::parse(&data).unwrap();
        assert!(!parsed.hidden);
        assert_eq!(parsed.device_type, 1);
        assert_eq!(code.answered_by(&parsed).unwrap().name.as_deref(), Some("Asha's phone"));
        // Another code's mark is not ours.
        let other = Code::new();
        assert!(other.answered_by(&parsed).is_none());
        // No record, no answer.
        let plain = info(1 << 1, Some(b"phone"), &[]);
        assert!(code.answered_by(&Announced::parse(&plain).unwrap()).is_none());
    }

    #[test]
    fn a_hidden_phone_answers_with_its_sealed_name() {
        let code = Code::new();
        let cipher = Aes128Gcm::new(&code.name_key.into());
        let nonce = [9u8; 12];
        let sealed = cipher.encrypt(&nonce.into(), Payload { msg: "Asha\u{202e}'s\tphone".as_bytes(), aad: code.mark() }).unwrap();
        let record = [&nonce[..], &sealed].concat();
        let data = info(0x10 | 1 << 1, None, &[(1, &record)]);
        let parsed = Announced::parse(&data).unwrap();
        assert!(parsed.hidden && parsed.name.is_none());
        assert_eq!(code.answered_by(&parsed).unwrap().name.as_deref(), Some("Asha's phone"));
        // One changed bit anywhere, and it is not an answer.
        for i in 0..record.len() {
            let mut changed = record.clone();
            changed[i] ^= 1;
            let data = info(0x10 | 1 << 1, None, &[(1, &changed)]);
            assert!(code.answered_by(&Announced::parse(&data).unwrap()).is_none(), "byte {i}");
        }
        // Sealed for another code.
        assert!(Code::new().answered_by(&parsed).is_none());
    }

    #[test]
    fn broken_lengths_are_refused() {
        assert!(Announced::parse(&[0; 16]).is_none());
        assert!(Announced::parse(&[0; 17]).is_some());
        let good = info(2, Some(b"abc"), &[(1, &[5; 16])]);
        assert!(Announced::parse(&good).is_some());
        for cut in 18..good.len() {
            // Inside the name: refused. Inside the record: the record does not count.
            let parsed = Announced::parse(&good[..cut]);
            assert_eq!(parsed.is_some(), cut >= 21, "cut at {cut}");
            assert!(parsed.is_none_or(|p| p.code.is_none()), "cut at {cut}");
        }
        // A bad record after the code's: the code still counts.
        for tail in [&[2u8][..], &[2, 1], &[9, 200, 1, 2, 3]] {
            let padded = [&good[..], tail].concat();
            assert_eq!(Announced::parse(&padded).unwrap().code, Some(&[5u8; 16][..]));
        }
        let mut long = good.clone();
        long[17] = 200;
        assert!(Announced::parse(&long).is_none());
        let twice = info(2, Some(b"abc"), &[(1, &[5; 16]), (1, &[5; 16])]);
        assert!(Announced::parse(&twice).is_none());
        assert!(Announced::parse(&vec![0; limits::ENDPOINT_INFO + 1]).is_none());
    }

    #[test]
    fn names_are_made_fit_to_show() {
        assert_eq!(clean_name(b"  Pixel \n 9  ").as_deref(), Some("Pixel 9"));
        assert_eq!(clean_name("a\u{202e}b\u{200b}c\u{0}".as_bytes()).as_deref(), Some("abc"));
        assert_eq!(clean_name(&[0xff, 0xfe]), None);
        assert_eq!(clean_name(b" \t "), None);
        assert_eq!(clean_name("நிழல்".as_bytes()).as_deref(), Some("நிழல்"));
        assert_eq!(clean_name(&[b'x'; 300]).unwrap().chars().count(), 40);
    }

    #[test]
    fn what_we_say_about_ourselves_names_nobody() {
        let ours = our_info();
        let parsed = Announced::parse(&ours).unwrap();
        assert_eq!(parsed.name, Some(OUR_NAME.as_bytes()));
        assert_eq!(parsed.device_type, LAPTOP);
        assert!(!parsed.hidden && parsed.code.is_none());
        let id = endpoint_id();
        assert!(id.len() == 4 && id.bytes().all(|b| b.is_ascii_alphanumeric()));
    }
}
