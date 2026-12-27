//! Shared by the tests: the known answers, and a pretend phone.
//!
//! The pretend phone does the phone's half of the key exchange with its own code, written from
//! the protocol descriptions, not with the crate's `channel` module. It uses the crate only for
//! the message structures. Inside the crate, because what these tests drive (sealing any frame,
//! a session from given numbers) must not be reachable from outside it.

mod find;
mod fuzz;
mod known;
mod phone;
mod send;
mod talk;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::time::Duration;

use crate::clock::Moment;

use aes::Aes256;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use p256::elliptic_curve::sec1::ToSec1Point;
use prost::Message;
use sha2::{Digest, Sha256, Sha512};

use crate::proto::{offline, secure, ukey};
use crate::random;

pub fn hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2).map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// src/tests/vectors.txt, made by scripts/quick-vectors.py with Python's `cryptography`.
pub fn vectors() -> HashMap<String, Vec<u8>> {
    include_str!("vectors.txt")
        .lines()
        .map(|line| {
            let (name, value) = line.split_once(" = ").unwrap();
            (name.to_string(), hex(value))
        })
        .collect()
}

pub fn soon() -> Moment {
    Moment::now() + Duration::from_secs(5)
}

fn derive(key: &[u8], salt: &[u8], info: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(Some(salt), key).expand(info, &mut out).unwrap();
    out
}

pub fn read<S: Read>(stream: &mut S) -> Option<Vec<u8>> {
    let mut length = [0u8; 4];
    stream.read_exact(&mut length).ok()?;
    let mut frame = vec![0u8; u32::from_be_bytes(length) as usize];
    stream.read_exact(&mut frame).ok()?;
    Some(frame)
}

pub fn write<S: Write>(stream: &mut S, frame: &[u8]) {
    let _ = stream.write_all(&[&(frame.len() as u32).to_be_bytes()[..], frame].concat());
}

pub fn offline_frame(kind: i32, fill: impl FnOnce(&mut offline::V1Frame)) -> Vec<u8> {
    let mut v1 = offline::V1Frame { r#type: Some(kind), ..Default::default() };
    fill(&mut v1);
    offline::Frame { version: Some(1), v1: Some(v1) }.encode_to_vec()
}

pub fn accept_frame() -> Vec<u8> {
    offline_frame(offline::CONNECTION_RESPONSE, |f| {
        f.connection_response = Some(offline::ConnectionResponse { status: Some(0), response: Some(1), os_info: None })
    })
}

pub fn keep_alive_frame(ack: bool) -> Vec<u8> {
    offline_frame(offline::KEEP_ALIVE, |f| f.keep_alive = Some(offline::KeepAlive { ack: Some(ack) }))
}

pub fn bytes_frame(id: i64, total: i64, offset: i64, body: &[u8], last: bool) -> Vec<u8> {
    payload_frame(offline::PAYLOAD_BYTES, id, total, offset, body, last)
}

pub fn payload_frame(kind: i32, id: i64, total: i64, offset: i64, body: &[u8], last: bool) -> Vec<u8> {
    offline_frame(offline::PAYLOAD_TRANSFER, |f| {
        f.payload_transfer = Some(offline::PayloadTransfer {
            packet_type: Some(offline::PACKET_DATA),
            payload_header: Some(offline::PayloadHeader { id: Some(id), r#type: Some(kind), total_size: Some(total), is_sensitive: None, file_name: None }),
            payload_chunk: Some(offline::PayloadChunk { flags: Some(last as i32), offset: Some(offset), body: Some(body.to_vec()) }),
            control_message: None,
        })
    })
}

/// The phone's keys for one session, and its counters.
pub struct Phone {
    pub digits: String,
    pub send_cipher: [u8; 32],
    pub send_mac: [u8; 32],
    pub receive_cipher: [u8; 32],
    pub receive_mac: [u8; 32],
    pub sent: i32,
    pub received: i32,
}

/// What a pretend phone does differently from a real one in the key exchange.
#[derive(Default)]
pub struct Odd {
    /// Sent instead of the real server init.
    pub server_init: Option<Vec<u8>>,
    /// Plain frames sent before the connection response.
    pub before_response: Vec<Vec<u8>>,
    /// Sent instead of "accept".
    pub response: Option<Vec<u8>>,
}

impl Phone {
    /// The phone's half of the key exchange on a connection the laptop opened.
    pub fn answer<S: Read + Write>(stream: &mut S, odd: &Odd) -> Option<Phone> {
        let request = read(stream)?;
        let request = offline::Frame::decode(request.as_slice()).ok()?.v1?;
        assert_eq!(request.r#type, Some(offline::CONNECTION_REQUEST));
        let client_init = read(stream)?;
        let message = ukey::Message::decode(client_init.as_slice()).ok()?;
        assert_eq!(message.message_type, Some(ukey::CLIENT_INIT));
        let init = ukey::ClientInit::decode(message.message_data?.as_slice()).ok()?;
        assert_eq!(init.version, Some(1));
        assert_eq!(init.random.as_ref()?.len(), 32);
        assert_eq!(init.next_protocol.as_deref(), Some("AES_256_CBC-HMAC_SHA256"));
        let commitment = init.cipher_commitments.iter().find(|c| c.handshake_cipher == Some(100))?.commitment.clone()?;

        let secret = loop {
            if let Ok(secret) = p256::SecretKey::from_slice(&random::bytes::<32>()) {
                break secret;
            }
        };
        let point = secret.public_key().to_sec1_point(false);
        let java = |coordinate: &[u8]| {
            let digits: Vec<u8> = coordinate.iter().copied().skip_while(|b| *b == 0).collect();
            if digits.first().is_some_and(|b| *b > 127) {
                [&[0][..], &digits].concat()
            } else {
                digits
            }
        };
        let key = secure::GenericPublicKey {
            r#type: Some(1),
            ec_p256_public_key: Some(secure::EcP256PublicKey { x: Some(java(&point.as_bytes()[1..33])), y: Some(java(&point.as_bytes()[33..])) }),
        };
        let real = ukey::Message {
            message_type: Some(ukey::SERVER_INIT),
            message_data: Some(
                ukey::ServerInit { version: Some(1), random: Some(random::bytes::<32>().to_vec()), handshake_cipher: Some(100), public_key: Some(key.encode_to_vec()) }
                    .encode_to_vec(),
            ),
        }
        .encode_to_vec();
        let server_init = odd.server_init.clone().unwrap_or(real);
        write(stream, &server_init);

        let finish = read(stream)?;
        assert_eq!(Sha512::digest(&finish).as_slice(), commitment.as_slice(), "the third message is the one promised in the first");
        let finished = ukey::ClientFinished::decode(ukey::Message::decode(finish.as_slice()).ok()?.message_data?.as_slice()).ok()?;
        let theirs = secure::GenericPublicKey::decode(finished.public_key?.as_slice()).ok()?.ec_p256_public_key?;
        let pad = |number: Vec<u8>| {
            let digits: Vec<u8> = number.into_iter().skip_while(|b| *b == 0).collect();
            [vec![0u8; 32 - digits.len()], digits].concat()
        };
        let sec1 = [vec![4u8], pad(theirs.x?), pad(theirs.y?)].concat();
        let theirs = p256::PublicKey::from_sec1_bytes(&sec1).ok()?;
        let shared = p256::ecdh::diffie_hellman(secret.to_nonzero_scalar(), theirs.as_affine());
        let phone = Phone::from_shared(shared.raw_secret_bytes(), &client_init, &server_init);
        for frame in &odd.before_response {
            write(stream, frame);
        }
        write(stream, &odd.response.clone().unwrap_or_else(accept_frame));
        let response = offline::Frame::decode(read(stream)?.as_slice()).ok()?.v1?;
        assert_eq!(response.r#type, Some(offline::CONNECTION_RESPONSE));
        Some(phone)
    }

    /// The phone's keys and digits from the shared point and the first two messages.
    pub fn from_shared(x: &[u8], client_init: &[u8], server_init: &[u8]) -> Phone {
        let secret = Sha256::digest(x);
        let both = [client_init, server_init].concat();
        let auth = derive(&secret, b"UKEY2 v1 auth", &both);
        let next = derive(&secret, b"UKEY2 v1 next", &both);
        let (d2d, sm) = (Sha256::digest(b"D2D"), Sha256::digest(b"SecureMessage"));
        let (client, server) = (derive(&next, &d2d, b"client"), derive(&next, &d2d, b"server"));
        let (mut hash, mut multiplier) = (0i64, 1i64);
        for byte in auth {
            hash = (hash + (byte as i8 as i64) * multiplier) % 9973;
            multiplier = multiplier * 31 % 9973;
        }
        Phone {
            digits: format!("{:04}", hash.abs()),
            send_cipher: derive(&server, &sm, b"ENC:2"),
            send_mac: derive(&server, &sm, b"SIG:1"),
            receive_cipher: derive(&client, &sm, b"ENC:2"),
            receive_mac: derive(&client, &sm, b"SIG:1"),
            sent: 0,
            received: 0,
        }
    }

    /// Seals with any keys, schemes and sequence number: the tests need wrong ones too.
    pub fn seal_as(cipher: &[u8; 32], mac_key: &[u8; 32], message: &[u8], sequence: i32, signature_scheme: i32, encryption_scheme: i32, kind: i32) -> Vec<u8> {
        let inner = secure::DeviceToDeviceMessage { message: Some(message.to_vec()), sequence_number: Some(sequence) }.encode_to_vec();
        let iv = random::bytes::<16>();
        let body = if encryption_scheme != 1 {
            cbc::Encryptor::<Aes256>::new(cipher.into(), &iv.into()).encrypt_padded_vec::<Pkcs7>(&inner)
        } else {
            inner
        };
        let header_and_body = secure::HeaderAndBody {
            header: Some(secure::Header {
                signature_scheme: Some(signature_scheme),
                encryption_scheme: Some(encryption_scheme),
                iv: Some(iv.to_vec()),
                public_metadata: Some(secure::GcmMetadata { r#type: Some(kind), version: Some(1) }.encode_to_vec()),
            }),
            body: Some(body),
        }
        .encode_to_vec();
        let mut mac = Hmac::<Sha256>::new_from_slice(mac_key).unwrap();
        mac.update(&header_and_body);
        secure::SecureMessage { header_and_body: Some(header_and_body), signature: Some(mac.finalize().into_bytes().to_vec()) }.encode_to_vec()
    }

    /// The next frame from the phone, sealed properly.
    pub fn seal(&mut self, message: &[u8]) -> Vec<u8> {
        self.sent += 1;
        Phone::seal_as(&self.send_cipher, &self.send_mac, message, self.sent, 1, 2, 13)
    }

    /// Opens a frame from the laptop, checking signature and order. The offline frame inside.
    pub fn open(&mut self, frame: &[u8]) -> offline::V1Frame {
        let outer = secure::SecureMessage::decode(frame).unwrap();
        let header_and_body = outer.header_and_body.unwrap();
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.receive_mac).unwrap();
        mac.update(&header_and_body);
        mac.verify_slice(&outer.signature.unwrap()).expect("the laptop's signature");
        let inner = secure::HeaderAndBody::decode(header_and_body.as_slice()).unwrap();
        let header = inner.header.unwrap();
        assert_eq!((header.signature_scheme, header.encryption_scheme), (Some(1), Some(2)));
        let iv: [u8; 16] = header.iv.unwrap().try_into().unwrap();
        let plain = cbc::Decryptor::<Aes256>::new((&self.receive_cipher).into(), &iv.into()).decrypt_padded_vec::<Pkcs7>(&inner.body.unwrap()).unwrap();
        let message = secure::DeviceToDeviceMessage::decode(plain.as_slice()).unwrap();
        self.received += 1;
        assert_eq!(message.sequence_number, Some(self.received), "the laptop's frames are numbered 1, 2, 3 ...");
        offline::Frame::decode(message.message.unwrap().as_slice()).unwrap().v1.unwrap()
    }
}

/// A tiny random number generator for the fuzz loops, so that a failure can be run again.
pub struct Dice(pub u64);

impl Dice {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    pub fn bytes(&mut self, most: usize) -> Vec<u8> {
        let length = self.below(most + 1);
        (0..length).map(|_| self.next() as u8).collect()
    }

    /// The input with a few changes of the kinds that break parsers: flipped bits, extreme
    /// bytes, a cut, a repeated or inserted run.
    pub fn damage(&mut self, input: &[u8]) -> Vec<u8> {
        let mut out = input.to_vec();
        for _ in 0..1 + self.below(4) {
            if out.is_empty() {
                return self.bytes(8);
            }
            let at = self.below(out.len());
            match self.below(7) {
                0 => out[at] ^= 1 << self.below(8),
                1 => out[at] = [0, 1, 0x7f, 0x80, 0xc0, 0xff][self.below(6)],
                2 => out.truncate(at),
                3 => {
                    let run = out[at..(at + 1 + self.below(16)).min(out.len())].to_vec();
                    out.splice(at..at, run);
                }
                4 => {
                    let run = self.bytes(12);
                    out.splice(at..at, run);
                }
                5 => {
                    out.remove(at);
                }
                _ => out[at] = self.next() as u8,
            }
        }
        out
    }
}

/// How long the fuzz loops run: QUICK_FUZZ_SECONDS, or 2 seconds each.
pub fn fuzz_time() -> Duration {
    Duration::from_secs_f64(std::env::var("QUICK_FUZZ_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(2.0))
}

pub fn fuzz_seed() -> u64 {
    std::env::var("QUICK_FUZZ_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or_else(|| u64::from_be_bytes(random::bytes::<8>()) | 1)
}
