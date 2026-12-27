//! The connection to the phone: the key exchange (UKEY2), the four digits, and the encrypted
//! session after it.
//!
//! ```text
//! us -> phone   connection request      our made-up id and "Nizho computer"; not encrypted
//! us -> phone   UKEY2 client init       a random value and SHA-512 of the message we send third
//! phone -> us   UKEY2 server init       its random value and its new P-256 key
//! us -> phone   UKEY2 client finish     our new P-256 key
//! both          connection response     "accept"; the last message that is not encrypted
//!
//! secret   SHA-256(x coordinate of the shared point)
//! auth     HKDF-SHA256(secret, salt "UKEY2 v1 auth", info = client init | server init)
//! next     HKDF-SHA256(secret, salt "UKEY2 v1 next", info = client init | server init)
//! digits   from auth: see `digits_of`
//! ours     HKDF(HKDF(next, SHA-256("D2D"), "client"), SHA-256("SecureMessage"), "ENC:2" and "SIG:1")
//! theirs   the same with "server"
//!
//! every frame afterwards: SecureMessage { header and body, HMAC-SHA256 over them }
//!   header: HMAC_SHA256, AES_256_CBC, 16 random bytes, "device to device message, version 1"
//!   body:   AES-256-CBC(PKCS#7) of { message, sequence number 1, 2, 3 ... }
//! ```
//!
//! Nobody is identified by this exchange: whoever answers gets a session. What ties the session
//! to the phone in the person's hand is the four digits, which both ends work out from `auth`
//! and which someone in the middle cannot make equal on both sides. So the digits are compared
//! by the person, on this computer, before `file_chunk` gives out anything (`gate`).
//!
//! Ported from quickie-core (MIT, commit ebe60cb): `crypto.rs` (the client half of the exchange,
//! the key derivation, sealing and opening) and from `transport.rs` the shape of the frames and
//! the joining of message pieces. What changed while porting is listed in NOTICE.md.

use std::time::Duration;

use crate::clock::Moment;

use aes::Aes256;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, SecretKey};
use prost::Message;
use sha2::{Digest, Sha256, Sha512};
use zeroize::{Zeroize, Zeroizing};

use crate::gate::{Choice, Digits, Gate, Standing};
use crate::proto::{offline, secure, ukey};
use crate::wire::{read_frame, write_frame, Link};
use crate::{key, limits, random, Error};

const NEXT_PROTOCOL: &str = "AES_256_CBC-HMAC_SHA256";

type Secret = Zeroizing<[u8; 32]>;

fn hkdf(key: &[u8], salt: &[u8], info: &[u8]) -> Secret {
    let mut out = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(Some(salt), key).expand(info, out.as_mut()).expect("a short HKDF output");
    out
}

/// A coordinate the way Java writes a big number: big-endian, shortest form, and a zero in front
/// when the first bit is set.
fn number(coordinate: &[u8]) -> Vec<u8> {
    let start = coordinate.iter().position(|b| *b != 0).unwrap_or(coordinate.len().saturating_sub(1));
    let digits = &coordinate[start..];
    let mut out = Vec::with_capacity(33);
    if digits.first().is_some_and(|b| b & 0x80 != 0) {
        out.push(0);
    }
    out.extend_from_slice(digits);
    out
}

/// Back to exactly 32 bytes. 1 to 32 bytes are taken as they are; 33 only with a zero in front.
fn coordinate(number: &[u8]) -> Option<[u8; 32]> {
    let digits = match number {
        [0, rest @ ..] if number.len() == 33 => rest,
        _ if (1..=32).contains(&number.len()) => number,
        _ => return None,
    };
    let mut out = [0u8; 32];
    out[32 - digits.len()..].copy_from_slice(digits);
    Some(out)
}

fn encode_key(public: &PublicKey) -> Vec<u8> {
    let point = public.to_sec1_point(false);
    let (x, y) = (&point.as_bytes()[1..33], &point.as_bytes()[33..65]);
    secure::GenericPublicKey {
        r#type: Some(secure::EC_P256),
        ec_p256_public_key: Some(secure::EcP256PublicKey { x: Some(number(x)), y: Some(number(y)) }),
    }
    .encode_to_vec()
}

/// The phone's key. It must be a point on the curve, and not the point at infinity.
fn decode_key(bytes: &[u8]) -> Option<PublicKey> {
    let key = secure::GenericPublicKey::decode(bytes).ok()?;
    if key.r#type != Some(secure::EC_P256) {
        return None;
    }
    let point = key.ec_p256_public_key?;
    let mut sec1 = [4u8; 65];
    sec1[1..33].copy_from_slice(&coordinate(point.x.as_deref()?)?);
    sec1[33..].copy_from_slice(&coordinate(point.y.as_deref()?)?);
    PublicKey::from_sec1_bytes(&sec1).ok()
}

/// The four digits, by the rule in Chromium's `nearby_sharing_service_impl.cc`.
pub(crate) fn digits_of(auth: &[u8; 32]) -> Digits {
    let mut hash: i32 = 0;
    let mut multiplier: i32 = 1;
    for byte in auth {
        // Both stay under 9973 in size, and a byte is at most 128 in size: no overflow.
        hash = (hash + (*byte as i8 as i32) * multiplier) % 9973;
        multiplier = (multiplier * 31) % 9973;
    }
    Digits::from_number(hash.unsigned_abs() as u16)
}

/// A number for one payload: a message or the file. The file's goes into the introduction too.
pub fn new_id() -> i64 {
    random::id()
}

fn ukey_message(kind: i32, data: Vec<u8>) -> Vec<u8> {
    ukey::Message { message_type: Some(kind), message_data: Some(data) }.encode_to_vec()
}

/// Our half of the key exchange, before the phone has answered.
pub(crate) struct Hello {
    secret: SecretKey,
    /// The first message. Its exact bytes go into the keys.
    pub init: Vec<u8>,
    /// The third message. `init` holds its SHA-512, so it cannot be changed after the phone's.
    pub finish: Vec<u8>,
}

impl Hello {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Hello {
        loop {
            let mut scalar = random::bytes::<32>();
            let made = Hello::from_parts(&scalar, random::bytes());
            scalar.zeroize();
            if let Some(hello) = made {
                return hello;
            }
        }
    }

    /// The same from given numbers, for the known-answer tests. `None` if the scalar is 0 or
    /// past the curve's order.
    pub fn from_parts(scalar: &[u8; 32], random: [u8; 32]) -> Option<Hello> {
        let secret = SecretKey::from_slice(scalar).ok()?;
        let finished = ukey::ClientFinished { public_key: Some(encode_key(&secret.public_key())) };
        let finish = ukey_message(ukey::CLIENT_FINISH, finished.encode_to_vec());
        let init = ukey::ClientInit {
            version: Some(1),
            random: Some(random.to_vec()),
            cipher_commitments: vec![ukey::CipherCommitment {
                handshake_cipher: Some(ukey::P256_SHA512),
                commitment: Some(Sha512::digest(&finish).to_vec()),
            }],
            next_protocol: Some(NEXT_PROTOCOL.into()),
        };
        Some(Hello { secret, init: ukey_message(ukey::CLIENT_INIT, init.encode_to_vec()), finish })
    }

    /// Takes the phone's answer and makes the session. The gate in it is shut.
    pub fn finish(self, server_init: &[u8]) -> Result<Session, Error> {
        let message = ukey::Message::decode(server_init).map_err(|_| Error::Protocol("not a key exchange message"))?;
        match message.message_type {
            Some(ukey::SERVER_INIT) => {}
            Some(ukey::ALERT) => return Err(Error::Refused),
            _ => return Err(Error::Protocol("not the phone's key exchange answer")),
        }
        let init = ukey::ServerInit::decode(message.message_data.as_deref().unwrap_or_default())
            .map_err(|_| Error::Protocol("unreadable key exchange answer"))?;
        if init.version != Some(1) {
            return Err(Error::Protocol("unknown key exchange version"));
        }
        if init.random.as_ref().map(Vec::len) != Some(32) {
            return Err(Error::Protocol("no random value in the key exchange answer"));
        }
        if init.handshake_cipher != Some(ukey::P256_SHA512) {
            return Err(Error::Protocol("a cipher that was not offered"));
        }
        let theirs = init.public_key.as_deref().and_then(decode_key).ok_or(Error::Protocol("not a P-256 key"))?;
        let shared = p256::ecdh::diffie_hellman(self.secret.to_nonzero_scalar(), theirs.as_affine());
        let mut x = [0u8; 32];
        x.copy_from_slice(shared.raw_secret_bytes());
        let session = Session::from_shared(&x, &self.init, server_init);
        x.zeroize();
        Ok(session)
    }
}

struct Keys {
    cipher: Secret,
    mac: Secret,
}

impl Keys {
    fn from(next: &[u8; 32], side: &[u8]) -> Keys {
        let side = hkdf(next, &Sha256::digest(b"D2D"), side);
        let salt = Sha256::digest(b"SecureMessage");
        Keys { cipher: hkdf(side.as_ref(), &salt, b"ENC:2"), mac: hkdf(side.as_ref(), &salt, b"SIG:1") }
    }
}

struct Unfinished {
    id: i64,
    total: usize,
    data: Vec<u8>,
}

/// What the phone said in one frame.
pub enum Incoming {
    /// "Are you there?" (`ack` false: answer with `keep_alive(true)`) or the answer to ours.
    KeepAlive { ack: bool },
    /// A whole negotiation message. What is inside is for the next layer to read.
    Message { id: i64, data: Vec<u8> },
    /// The phone acknowledged a payload.
    Acknowledged { id: Option<i64> },
    /// The phone cancelled a payload or reported an error with it.
    Stopped,
    /// The phone is leaving, in the proper way.
    Disconnecting,
    /// A piece of a message that is not whole yet, or a kind of frame this program has no use for.
    Nothing,
}

/// An encrypted session with one phone. It does no reading or writing itself: it makes frames
/// for `wire::write_frame` and takes frames from `wire::read_frame`.
pub struct Session {
    ours: Keys,
    theirs: Keys,
    sent: i32,
    received: i32,
    gate: Gate,
    dead: bool,
    unfinished: Vec<Unfinished>,
    minute: Option<Moment>,
    in_minute: u32,
    /// Pieces of the file sealed in the same minute.
    pieces: u32,
    /// Bytes of negotiation messages sealed before the gate opened.
    said: usize,
}

impl Session {
    /// From the shared point's x coordinate and the two first messages as they were on the
    /// wire. `Hello::finish` is the only way in outside the tests.
    pub(crate) fn from_shared(x: &[u8; 32], client_init: &[u8], server_init: &[u8]) -> Session {
        let secret = Zeroizing::new(<[u8; 32]>::from(Sha256::digest(x)));
        let both = [client_init, server_init].concat();
        let auth = hkdf(secret.as_ref(), b"UKEY2 v1 auth", &both);
        let next = hkdf(secret.as_ref(), b"UKEY2 v1 next", &both);
        Session {
            ours: Keys::from(&next, b"client"),
            theirs: Keys::from(&next, b"server"),
            sent: 0,
            received: 0,
            gate: Gate::new(digits_of(&auth)),
            dead: false,
            unfinished: Vec::new(),
            minute: None,
            in_minute: 0,
            pieces: 0,
            said: 0,
        }
    }

    // The gate itself is not handed out: whoever holds it could put a fresh one in its place.
    // The caller reports the person's choice and the phone's answer, nothing else.

    /// The person chose a number on this computer. See `Gate::choose`.
    pub fn choose(&mut self, chosen: &Digits, now: Moment) -> Choice {
        self.gate.choose(chosen, now)
    }

    /// The phone answered its question. See `Gate::phone_answered`.
    pub fn phone_answered(&mut self, accepted: bool, now: Moment) {
        self.gate.phone_answered(accepted, now);
    }

    /// Where the two answers stand now, for the window.
    pub fn standing(&mut self, now: Moment) -> Standing {
        self.gate.standing(now)
    }

    /// Was the right number chosen? Tells what was missing when the time ran out.
    pub fn number_chosen(&self) -> bool {
        self.gate.number_chosen()
    }

    /// "Don't send" or "Stop": no piece of the file is sealed after this.
    pub fn stop(&mut self) {
        self.gate.close();
    }

    /// The four digits, for the window. The phone shows its own only while it asks.
    pub fn digits(&self) -> Digits {
        self.gate.digits()
    }

    fn alive(&self) -> Result<(), Error> {
        if self.dead {
            Err(Error::Dead)
        } else {
            Ok(())
        }
    }

    fn seal(&mut self, frame: &offline::Frame) -> Result<Vec<u8>, Error> {
        self.alive()?;
        self.seal_with(&frame.encode_to_vec(), random::bytes())
    }

    /// Sealing with a given start value. Only `seal` calls it, with a new random one for each
    /// frame, and the known-answer tests. Private: it would seal a piece of the file too.
    pub(crate) fn seal_with(&mut self, message: &[u8], iv: [u8; 16]) -> Result<Vec<u8>, Error> {
        self.alive()?;
        let Some(number) = self.sent.checked_add(1) else {
            self.dead = true;
            return Err(Error::TooBig);
        };
        self.sent = number;
        let inner = secure::DeviceToDeviceMessage { message: Some(message.to_vec()), sequence_number: Some(number) };
        let body = cbc::Encryptor::<Aes256>::new((&*self.ours.cipher).into(), &iv.into()).encrypt_padded_vec::<Pkcs7>(&inner.encode_to_vec());
        let metadata = secure::GcmMetadata { r#type: Some(secure::DEVICE_TO_DEVICE_MESSAGE), version: Some(1) };
        let header_and_body = secure::HeaderAndBody {
            header: Some(secure::Header {
                signature_scheme: Some(secure::HMAC_SHA256),
                encryption_scheme: Some(secure::AES_256_CBC),
                iv: Some(iv.to_vec()),
                public_metadata: Some(metadata.encode_to_vec()),
            }),
            body: Some(body),
        }
        .encode_to_vec();
        let mut mac = Hmac::<Sha256>::new_from_slice(self.ours.mac.as_ref()).expect("any key length");
        mac.update(&header_and_body);
        let signature = mac.finalize().into_bytes().to_vec();
        Ok(secure::SecureMessage { header_and_body: Some(header_and_body), signature: Some(signature) }.encode_to_vec())
    }

    /// The message inside one frame from the phone, if it is whole, signed with the phone's key
    /// and the next in order.
    fn unseal(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error> {
        let outer = secure::SecureMessage::decode(frame).map_err(|_| Error::Protocol("not a sealed message"))?;
        let (Some(header_and_body), Some(signature)) = (outer.header_and_body, outer.signature) else {
            return Err(Error::Protocol("a sealed message with a part missing"));
        };
        // The signature first, in constant time. Nothing else in the frame is looked at before.
        let mut mac = Hmac::<Sha256>::new_from_slice(self.theirs.mac.as_ref()).expect("any key length");
        mac.update(&header_and_body);
        mac.verify_slice(&signature).map_err(|_| Error::Protocol("a wrong signature"))?;
        let inner = secure::HeaderAndBody::decode(header_and_body.as_slice()).map_err(|_| Error::Protocol("unreadable message"))?;
        let (Some(header), Some(body)) = (inner.header, inner.body) else {
            return Err(Error::Protocol("a message with a part missing"));
        };
        // Signed is not enough: the phone must also have encrypted it. (Some phones took
        // messages marked "not encrypted": arXiv 2606.26967.)
        if header.signature_scheme != Some(secure::HMAC_SHA256) || header.encryption_scheme != Some(secure::AES_256_CBC) {
            return Err(Error::Protocol("a message that is not encrypted as agreed"));
        }
        let metadata = secure::GcmMetadata::decode(header.public_metadata.as_deref().unwrap_or_default())
            .map_err(|_| Error::Protocol("unreadable message kind"))?;
        if metadata.r#type != Some(secure::DEVICE_TO_DEVICE_MESSAGE) {
            return Err(Error::Protocol("not a device to device message"));
        }
        let iv: [u8; 16] = header.iv.as_deref().unwrap_or_default().try_into().map_err(|_| Error::Protocol("no start value"))?;
        let plain = cbc::Decryptor::<Aes256>::new((&*self.theirs.cipher).into(), &iv.into())
            .decrypt_padded_vec::<Pkcs7>(&body)
            .map_err(|_| Error::Protocol("a body that does not decrypt"))?;
        let inner = secure::DeviceToDeviceMessage::decode(plain.as_slice()).map_err(|_| Error::Protocol("unreadable inner message"))?;
        // 1, 2, 3 ...: a frame sent twice, left out or moved ends the session.
        let expected = self.received.checked_add(1).ok_or(Error::TooBig)?;
        if inner.sequence_number != Some(expected) {
            return Err(Error::Protocol("a message out of order"));
        }
        self.received = expected;
        Ok(inner.message.unwrap_or_default())
    }

    /// Takes one frame from the phone. Any error ends the session: nothing is sealed or opened
    /// after it.
    pub fn open(&mut self, frame: &[u8], now: Moment) -> Result<Incoming, Error> {
        self.alive()?;
        let result = self.open_alive(frame, now);
        if result.is_err() {
            self.end();
        }
        result
    }

    /// Ends the session for good, as an error does.
    pub(crate) fn end(&mut self) {
        self.dead = true;
        self.gate.close();
        self.unfinished.clear();
    }

    fn open_alive(&mut self, frame: &[u8], now: Moment) -> Result<Incoming, Error> {
        if frame.len() > limits::FRAME_SEALED {
            return Err(Error::TooBig);
        }
        match self.minute {
            Some(start) if now.since(start) < Duration::from_secs(60) => {}
            _ => (self.minute, self.in_minute, self.pieces) = (Some(now), 0, 0),
        }
        self.in_minute += 1;
        if self.in_minute > limits::FRAMES_A_MINUTE + self.pieces.saturating_mul(limits::FRAMES_A_PIECE) {
            return Err(Error::TooBig);
        }
        let message = self.unseal(frame)?;
        let frame = offline::Frame::decode(message.as_slice()).map_err(|_| Error::Protocol("unreadable frame"))?;
        let Some(v1) = frame.v1 else { return Ok(Incoming::Nothing) };
        match v1.r#type {
            Some(offline::KEEP_ALIVE) => Ok(Incoming::KeepAlive { ack: v1.keep_alive.and_then(|k| k.ack).unwrap_or(false) }),
            Some(offline::DISCONNECTION) => Ok(Incoming::Disconnecting),
            Some(offline::PAYLOAD_TRANSFER) => self.payload(v1.payload_transfer.ok_or(Error::Protocol("an empty payload frame"))?),
            _ => Ok(Incoming::Nothing),
        }
    }

    fn payload(&mut self, transfer: offline::PayloadTransfer) -> Result<Incoming, Error> {
        let id = transfer.payload_header.as_ref().and_then(|h| h.id);
        match transfer.packet_type {
            Some(offline::PACKET_DATA) => {}
            Some(offline::PACKET_ACK) => return Ok(Incoming::Acknowledged { id }),
            Some(offline::PACKET_CONTROL) => {
                return Ok(match transfer.control_message.and_then(|c| c.event) {
                    Some(1 | 2) => Incoming::Stopped,
                    Some(3) => Incoming::Acknowledged { id },
                    _ => Incoming::Nothing,
                })
            }
            _ => return Ok(Incoming::Nothing),
        }
        let (Some(header), Some(chunk)) = (transfer.payload_header, transfer.payload_chunk) else {
            return Err(Error::Protocol("a payload with a part missing"));
        };
        match header.r#type {
            Some(offline::PAYLOAD_BYTES) => {}
            // This program only sends. A phone that starts sending a file is not our phone.
            Some(offline::PAYLOAD_FILE) => return Err(Error::Protocol("the phone sent a file")),
            _ => return Ok(Incoming::Nothing),
        }
        let id = header.id.unwrap_or(0);
        let total = usize::try_from(header.total_size.unwrap_or(0)).map_err(|_| Error::Protocol("a negative size"))?;
        if total > limits::MESSAGE {
            return Err(Error::TooBig);
        }
        let offset = usize::try_from(chunk.offset.unwrap_or(0)).map_err(|_| Error::Protocol("a negative place"))?;
        let body = chunk.body.unwrap_or_default();
        let last = chunk.flags.unwrap_or(0) & offline::LAST_CHUNK != 0;
        let place = match self.unfinished.iter().position(|u| u.id == id) {
            Some(place) => place,
            None => {
                if self.unfinished.len() >= limits::UNFINISHED {
                    return Err(Error::TooBig);
                }
                self.unfinished.push(Unfinished { id, total, data: Vec::new() });
                self.unfinished.len() - 1
            }
        };
        let piece = &mut self.unfinished[place];
        if piece.total != total || offset != piece.data.len() || body.len() > total - piece.data.len() {
            return Err(Error::Protocol("a message piece out of place"));
        }
        piece.data.extend_from_slice(&body);
        if !last {
            return Ok(Incoming::Nothing);
        }
        let whole = self.unfinished.swap_remove(place);
        Ok(Incoming::Message { id, data: whole.data })
    }

    fn v1(kind: i32, fill: impl FnOnce(&mut offline::V1Frame)) -> offline::Frame {
        let mut v1 = offline::V1Frame { r#type: Some(kind), ..Default::default() };
        fill(&mut v1);
        offline::Frame { version: Some(offline::V1), v1: Some(v1) }
    }

    /// Android sends one every 10 seconds and expects the same from us: see `talk`.
    pub fn keep_alive(&mut self, ack: bool) -> Result<Vec<u8>, Error> {
        self.seal(&Session::v1(offline::KEEP_ALIVE, |f| f.keep_alive = Some(offline::KeepAlive { ack: Some(ack) })))
    }

    /// "We are leaving."
    pub fn disconnect(&mut self) -> Result<Vec<u8>, Error> {
        self.seal(&Session::v1(offline::DISCONNECTION, |f| f.disconnection = Some(offline::Disconnection::default())))
    }

    #[allow(clippy::too_many_arguments)] // one argument for each field of the message
    fn chunk(&mut self, id: i64, kind: i32, name: Option<&str>, total: i64, offset: i64, body: &[u8], last: bool) -> Result<Vec<u8>, Error> {
        self.seal(&Session::v1(offline::PAYLOAD_TRANSFER, |f| {
            f.payload_transfer = Some(offline::PayloadTransfer {
                packet_type: Some(offline::PACKET_DATA),
                payload_header: Some(offline::PayloadHeader {
                    id: Some(id),
                    r#type: Some(kind),
                    total_size: Some(total),
                    is_sensitive: Some(false),
                    file_name: name.map(str::to_owned),
                }),
                payload_chunk: Some(offline::PayloadChunk {
                    flags: Some(if last { offline::LAST_CHUNK } else { 0 }),
                    offset: Some(offset),
                    body: Some(body.to_vec()),
                }),
                control_message: None,
            })
        }))
    }

    /// A negotiation message of at most 64 KiB, as the two frames Android itself sends: all of
    /// it, then an empty last piece. This is how the file's name, type and size reach the phone,
    /// before the number is chosen. It is not a way to send the file: see `file_chunk`. Until
    /// the gate is open, all messages together may hold 64 KiB; a real exchange needs about 1.
    pub fn message(&mut self, id: i64, data: &[u8]) -> Result<[Vec<u8>; 2], Error> {
        self.alive()?;
        let said = if self.gate.open() { 0 } else { self.said };
        if data.len() > limits::MESSAGE - said.min(limits::MESSAGE) {
            return Err(Error::TooBig);
        }
        self.said = said + data.len();
        let total = data.len() as i64;
        Ok([
            self.chunk(id, offline::PAYLOAD_BYTES, None, total, 0, data, false)?,
            self.chunk(id, offline::PAYLOAD_BYTES, None, total, total, &[], true)?,
        ])
    }

    /// The message that tells the phone the file's name, type and size. From the moment these
    /// frames are written the phone asks its question and shows the digits, so the caller shows
    /// its three numbers now (`digits`), waits with `talk::Line::wait` (which keeps the connection
    /// alive), and asks `standing` for what to say. The question lasts 120 seconds.
    pub fn introduce(&mut self, id: i64, data: &[u8], now: Moment) -> Result<[Vec<u8>; 2], Error> {
        let frames = self.message(id, data)?;
        self.gate.asked(now);
        Ok(frames)
    }

    /// A piece of the file. Refused, with nothing sealed and no sequence number used, until the
    /// person has chosen the right number on this computer and the phone has accepted.
    pub fn file_chunk(&mut self, id: i64, name: &str, total: u64, offset: u64, body: &[u8], last: bool) -> Result<Vec<u8>, Error> {
        self.alive()?;
        if !self.gate.open() {
            return Err(Error::NotApproved);
        }
        let end = offset.checked_add(body.len() as u64).ok_or(Error::TooBig)?;
        if body.len() > limits::FILE_CHUNK || end > total || total > i64::MAX as u64 {
            return Err(Error::TooBig);
        }
        self.pieces = self.pieces.saturating_add(1);
        self.chunk(id, offline::PAYLOAD_FILE, Some(name), total as i64, offset as i64, body, last)
    }
}

fn connection_request() -> Vec<u8> {
    Session::v1(offline::CONNECTION_REQUEST, |f| {
        f.connection_request = Some(offline::ConnectionRequest {
            endpoint_id: Some(key::endpoint_id()),
            endpoint_name: Some(key::OUR_NAME.as_bytes().to_vec()),
            mediums: vec![offline::MEDIUM_WIFI_LAN],
            endpoint_info: Some(key::our_info()),
        })
    })
    .encode_to_vec()
}

fn connection_accept() -> Vec<u8> {
    Session::v1(offline::CONNECTION_RESPONSE, |f| {
        f.connection_response = Some(offline::ConnectionResponse {
            status: Some(0),
            response: Some(offline::RESPONSE_ACCEPT),
            os_info: Some(offline::OsInfo { r#type: Some(offline::OS_LINUX) }),
        })
    })
    .encode_to_vec()
}

/// Everything up to the encrypted session, on a connection the caller made, within 15 seconds.
/// The session that comes back has a shut gate; no file byte has been read or sent.
pub fn connect<L: Link>(link: &mut L) -> Result<Session, Error> {
    connect_by(link, Moment::now() + limits::KEY_EXCHANGE)
}

/// The same with the moment it must be done by, for the tests. Never later than 15 seconds.
pub(crate) fn connect_by<L: Link>(link: &mut L, until: Moment) -> Result<Session, Error> {
    let until = until.min(Moment::now() + limits::KEY_EXCHANGE);
    let hello = Hello::new();
    write_frame(link, &connection_request(), until)?;
    write_frame(link, &hello.init, until)?;
    let server_init = read_frame(link, limits::FRAME_PLAIN, until)?;
    let finish = hello.finish.clone();
    let session = hello.finish(&server_init)?;
    write_frame(link, &finish, until)?;
    write_frame(link, &connection_accept(), until)?;
    for _ in 0..=limits::SKIPPED {
        let frame = read_frame(link, limits::FRAME_PLAIN, until)?;
        let frame = offline::Frame::decode(frame.as_slice()).map_err(|_| Error::Protocol("unreadable frame"))?;
        let Some(v1) = frame.v1 else { continue };
        match v1.r#type {
            Some(offline::CONNECTION_RESPONSE) => {
                let accepted = v1.connection_response.and_then(|r| r.response) == Some(offline::RESPONSE_ACCEPT);
                return if accepted { Ok(session) } else { Err(Error::Refused) };
            }
            Some(offline::DISCONNECTION) => return Err(Error::Closed),
            _ => {}
        }
    }
    Err(Error::Protocol("no answer to the connection request"))
}
