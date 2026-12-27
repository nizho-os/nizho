//! "nz1": how the page and the phone's browser encrypt what they say to each other.
//!
//! Only known pieces: X25519, HKDF-SHA-256, ChaCha20-Poly1305, and for files the chunk scheme of
//! the age format (STREAM). The other side is `web/page.src.js`; both are checked against the same
//! test vectors (`web/vectors.json`).
//!
//! ```text
//! key text  20 letters of ALPHABET, shown only in the code on the screen (the #part of the address)
//! K         those 20 letters as bytes
//! id        hex(HKDF(K, "", "nz1 id", 8))                      visible on the network
//!
//! hello     GET /h/ID/b64url(salt16 | seal(HKDF(K, salt, "nz1 hello"), E))        E = phone's X25519 key
//! answer    seal(HKDF(K, salt, "nz1 hello answer"), 0x01 | F)                     F = ours, new each time
//!           or 0x02 | reason, when there is no place for this phone
//! S         HKDF(X25519(e, F) | K, E | F, "nz1 session", 32)   an all-zero X25519 result is refused
//! sid       hex(HKDF(S, "", "nz1 sid", 16))
//!
//! ask       GET /t/SID/b64url(salt16 | seal(HKDF(S, salt, "nz1 ask"), JSON))
//! answer    seal(HKDF(S, salt, "nz1 answer|" + kind), JSON)    tied to that one ask
//! file      fsalt16 | chunks, key HKDF(S, salt | fsalt, "nz1 file|N|SIZE")
//!           chunk i = seal(key, nonce = i as 11 bytes big-endian | 1 if last else 0, 64 KiB of file)
//! ```
//!
//! `seal` without a nonce uses twelve zero bytes: each such key is used for one message. A salt is
//! accepted once. `fsalt` is new for every attempt, so no key and nonce ever meet twice.

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::ChaCha20Poly1305;
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

pub const CHUNK: usize = 64 * 1024;
pub const TAG: usize = 16;
pub const KEY_LETTERS: usize = 20;

pub fn derive<const N: usize>(ikm: &[u8], salt: &[u8], info: &str) -> [u8; N] {
    let mut out = [0u8; N];
    Hkdf::<Sha256>::new(Some(salt), ikm).expand(info.as_bytes(), &mut out).expect("a short HKDF output");
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn cipher(key: &[u8; 32]) -> ChaCha20Poly1305 {
    ChaCha20Poly1305::new(key.into())
}

/// One message under a key that is used once.
pub fn seal(key: &[u8; 32], plain: &[u8]) -> Vec<u8> {
    cipher(key).encrypt(&[0u8; 12].into(), plain).expect("sealing a short message")
}

pub fn open(key: &[u8; 32], sealed: &[u8]) -> Option<Vec<u8>> {
    cipher(key).decrypt(&[0u8; 12].into(), sealed).ok()
}

pub fn id(k: &[u8]) -> String {
    hex(&derive::<8>(k, &[], "nz1 id"))
}

/// The phone's first message: its salt and its public key.
pub fn open_hello(k: &[u8], message: &[u8]) -> Option<([u8; 16], [u8; 32])> {
    if message.len() != 16 + 32 + TAG {
        return None;
    }
    let salt: [u8; 16] = message[..16].try_into().ok()?;
    let theirs = open(&derive(k, &salt, "nz1 hello"), &message[16..])?;
    Some((salt, theirs.try_into().ok()?))
}

pub struct Session {
    pub key: [u8; 32],
    pub sid: String,
}

/// Our half of the exchange, made from 32 fresh random bytes. `None` if the phone's key is one
/// of the few that give an all-zero result.
pub fn accept(k: &[u8], salt: &[u8; 16], theirs: &[u8; 32], random: [u8; 32]) -> Option<(Vec<u8>, Session)> {
    let secret = StaticSecret::from(random);
    let ours = PublicKey::from(&secret);
    let shared = secret.diffie_hellman(&PublicKey::from(*theirs));
    if !shared.was_contributory() {
        return None;
    }
    let ikm = [shared.as_bytes().as_slice(), k].concat();
    let both = [theirs.as_slice(), ours.as_bytes().as_slice()].concat();
    let key: [u8; 32] = derive(&ikm, &both, "nz1 session");
    let sid = hex(&derive::<16>(&key, &[], "nz1 sid"));
    let answer = [&[1u8][..], ours.as_bytes()].concat();
    Some((seal(&derive(k, salt, "nz1 hello answer"), &answer), Session { key, sid }))
}

/// The answer for a phone that gets no place.
pub fn turn_away(k: &[u8], salt: &[u8; 16], reason: &str) -> Vec<u8> {
    seal(&derive(k, salt, "nz1 hello answer"), &[&[2u8][..], reason.as_bytes()].concat())
}

pub fn open_ask(s: &[u8; 32], message: &[u8]) -> Option<([u8; 16], Vec<u8>)> {
    if message.len() < 16 + TAG {
        return None;
    }
    let salt: [u8; 16] = message[..16].try_into().ok()?;
    Some((salt, open(&derive(s, &salt, "nz1 ask"), &message[16..])?))
}

pub fn seal_answer(s: &[u8; 32], salt: &[u8; 16], kind: &str, plain: &[u8]) -> Vec<u8> {
    seal(&derive(s, salt, &format!("nz1 answer|{kind}")), plain)
}

/// One file (or preview) on its way out.
pub struct Stream {
    cipher: ChaCha20Poly1305,
    next: u64,
}

impl Stream {
    pub fn new(s: &[u8; 32], ask_salt: &[u8; 16], fsalt: &[u8; 16], what: &str, n: usize, size: u64) -> Stream {
        let salt = [ask_salt.as_slice(), fsalt.as_slice()].concat();
        Stream { cipher: cipher(&derive(s, &salt, &format!("nz1 {what}|{n}|{size}"))), next: 0 }
    }

    pub fn chunk(&mut self, plain: &[u8], last: bool) -> Vec<u8> {
        let mut nonce = [0u8; 12];
        nonce[3..11].copy_from_slice(&self.next.to_be_bytes());
        nonce[11] = last as u8;
        self.next += 1;
        self.cipher.encrypt(&nonce.into(), plain).expect("sealing a chunk")
    }
}

/// Bytes on the wire for a file of `size`: the salt, the file, and one tag per chunk.
pub fn sealed_len(size: u64) -> u64 {
    16 + size + TAG as u64 * size.div_ceil(CHUNK as u64).max(1)
}

pub fn b64url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
    }

    /// The same numbers the page script is checked against (web/vectors.json, made by the Python
    /// reference in scripts/nz1.py).
    #[test]
    fn the_shared_test_vectors() {
        let v: Value = serde_json::from_str(include_str!("../web/vectors.json")).unwrap();
        let k = v["key_text"].as_str().unwrap().as_bytes();
        assert_eq!(id(k), v["id"].as_str().unwrap());
        let hello = unhex(v["hello"].as_str().unwrap());
        let (salt, theirs) = open_hello(k, &hello).unwrap();
        assert_eq!(hex(&theirs), v["phone_public"].as_str().unwrap());
        let random: [u8; 32] = unhex(v["laptop_secret"].as_str().unwrap()).try_into().unwrap();
        let (answer, session) = accept(k, &salt, &theirs, random).unwrap();
        assert_eq!(hex(&answer), v["hello_answer"].as_str().unwrap());
        assert_eq!(hex(&session.key), v["session_key"].as_str().unwrap());
        assert_eq!(session.sid, v["sid"].as_str().unwrap());
        let (ask_salt, ask) = open_ask(&session.key, &unhex(v["ask"].as_str().unwrap())).unwrap();
        assert_eq!(ask, v["ask_plain"].as_str().unwrap().as_bytes());
        assert_eq!(hex(&seal_answer(&session.key, &ask_salt, "state", b"{\"state\":\"number\",\"number\":47}")), v["answer"].as_str().unwrap());
        let fsalt: [u8; 16] = unhex(v["fsalt"].as_str().unwrap()).try_into().unwrap();
        let plain: Vec<u8> = (0..CHUNK + 5).map(|i| (i % 251) as u8).collect();
        let mut stream = Stream::new(&session.key, &ask_salt, &fsalt, "file", 0, plain.len() as u64);
        let wire = [stream.chunk(&plain[..CHUNK], false), stream.chunk(&plain[CHUNK..], true)].concat();
        assert_eq!(hex(&derive::<32>(&wire, &[], "nz1 test")), v["file_digest"].as_str().unwrap());
        assert_eq!(sealed_len(plain.len() as u64), 16 + wire.len() as u64);
    }

    #[test]
    fn what_is_refused() {
        let k = b"k7qm4xpt9wrd5hcv3tnk";
        let secret = StaticSecret::from([7u8; 32]);
        let public = *PublicKey::from(&secret).as_bytes();
        let salt = [9u8; 16];
        let hello = [salt.as_slice(), &seal(&derive(k, &salt, "nz1 hello"), &public)].concat();
        assert!(open_hello(k, &hello).is_some());
        assert!(open_hello(b"k7qm4xpt9wrd5hcv3tnj", &hello).is_none(), "another key");
        let mut changed = hello.clone();
        changed[20] ^= 1;
        assert!(open_hello(k, &changed).is_none(), "a changed hello");
        assert!(open_hello(k, &hello[..40]).is_none(), "a short hello");
        assert!(accept(k, &salt, &[0u8; 32], [3u8; 32]).is_none(), "a key that gives an all-zero result");
        let (_, a) = accept(k, &salt, &public, [3u8; 32]).unwrap();
        let (_, b) = accept(k, &salt, &public, [4u8; 32]).unwrap();
        assert_ne!(a.key, b.key, "a new session key for each hello");
        let ask = [salt.as_slice(), &seal(&derive(&a.key, &salt, "nz1 ask"), b"{}")].concat();
        assert!(open_ask(&a.key, &ask).is_some());
        assert!(open_ask(&b.key, &ask).is_none(), "an ask from another session");
        assert_ne!(seal_answer(&a.key, &salt, "state", b"x"), seal_answer(&a.key, &salt, "file", b"x"), "answers are tied to their kind");
        assert_ne!(seal_answer(&a.key, &salt, "state", b"x"), seal_answer(&a.key, &[8u8; 16], "state", b"x"), "and to their ask");
        assert_eq!(sealed_len(0), 32);
        assert_eq!(sealed_len(CHUNK as u64), 16 + CHUNK as u64 + 16);
        assert_eq!(sealed_len(CHUNK as u64 + 1), 16 + CHUNK as u64 + 1 + 32);
        assert_eq!(b64url("AQID_-8").unwrap(), [1, 2, 3, 255, 239]);
        assert!(b64url("a+b").is_none());
    }
}
