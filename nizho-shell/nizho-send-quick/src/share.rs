//! What the two ends say to each other about the file: Quick Share's own messages.
//!
//! ```text
//! both   "paired key encryption"   made-up bytes from us: it is for contacts with Google accounts
//! both   "paired key result"       from us always "unable"
//! us     "introduction"            the file's name, kind, size and payload number
//! phone  "response"                accept, reject, no room, ...
//! either "cancel"
//! ```
//!
//! The first message could also carry a signature made with the key of the code on the screen. A
//! phone may then take the file without asking. Nizho wants it to ask, so nothing is signed.

use prost::Message;

use crate::proto::sharing;
use crate::random;

/// The phone's answer, or its other words. What this program has no use for is `Other`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Said {
    PairedKey,
    PairedKeyResult,
    Accept,
    Reject,
    NoRoom,
    Unsupported,
    TimedOut,
    Cancel,
    Other,
}

/// Reads one message from the phone. What cannot be read is `Other`, never an error: phones may
/// learn new words. It is never taken for "accept".
pub(crate) fn read(data: &[u8]) -> Said {
    let Some(v1) = sharing::Frame::decode(data).ok().and_then(|f| f.v1) else { return Said::Other };
    match v1.r#type {
        Some(sharing::PAIRED_KEY_ENCRYPTION) => Said::PairedKey,
        Some(sharing::PAIRED_KEY_RESULT) => Said::PairedKeyResult,
        Some(sharing::CANCEL) => Said::Cancel,
        Some(sharing::RESPONSE) => match v1.connection_response.and_then(|r| r.status) {
            Some(sharing::ACCEPT) => Said::Accept,
            Some(sharing::NOT_ENOUGH_SPACE) => Said::NoRoom,
            Some(sharing::UNSUPPORTED) => Said::Unsupported,
            Some(sharing::TIMED_OUT) => Said::TimedOut,
            // Also an answer without a value, or with one not known here.
            _ => Said::Reject,
        },
        _ => Said::Other,
    }
}

fn frame(kind: i32, fill: impl FnOnce(&mut sharing::V1Frame)) -> Vec<u8> {
    let mut v1 = sharing::V1Frame { r#type: Some(kind), ..Default::default() };
    fill(&mut v1);
    sharing::Frame { version: Some(sharing::V1), v1: Some(v1) }.encode_to_vec()
}

pub(crate) fn paired_key() -> Vec<u8> {
    let mut signed = vec![0u8; 72];
    random::fill(&mut signed);
    frame(sharing::PAIRED_KEY_ENCRYPTION, |f| {
        f.paired_key_encryption = Some(sharing::PairedKeyEncryption { signed_data: Some(signed), secret_id_hash: Some(random::bytes::<6>().to_vec()) });
    })
}

pub(crate) fn paired_key_result() -> Vec<u8> {
    frame(sharing::PAIRED_KEY_RESULT, |f| f.paired_key_result = Some(sharing::PairedKeyResult { status: Some(sharing::UNABLE) }))
}

pub(crate) fn cancel() -> Vec<u8> {
    frame(sharing::CANCEL, |_| {})
}

/// What the phone is told about the file before it gets it.
#[derive(Clone)]
pub struct About {
    pub name: String,
    pub mime: String,
    pub size: u64,
}

/// `payload` is the number the file's pieces will carry.
pub(crate) fn introduction(about: &About, payload: i64) -> Vec<u8> {
    let kind = match about.mime.split('/').next() {
        Some("image") => sharing::IMAGE,
        Some("video") => sharing::VIDEO,
        Some("audio") => sharing::AUDIO,
        _ if about.mime == "application/vnd.android.package-archive" => sharing::ANDROID_APP,
        _ => sharing::UNKNOWN,
    };
    frame(sharing::INTRODUCTION, |f| {
        f.introduction = Some(sharing::Introduction {
            file_metadata: vec![sharing::FileMetadata {
                name: Some(about.name.clone()),
                r#type: Some(kind),
                payload_id: Some(payload),
                size: i64::try_from(about.size).ok(),
                mime_type: Some(about.mime.clone()),
                id: Some(random::id()),
            }],
        });
    })
}

/// The file's name as the phone gets it: one name, not a path, without characters that hide or
/// turn round a part of it. (The two joiners stay: Indian scripts and emoji need them.) A name that is nothing after that is "file".
pub fn file_name(name: &str) -> String {
    let mut out: String = name.chars().filter(|c| !crate::key::unseen(*c) || matches!(c, '\u{200c}' | '\u{200d}')).map(|c| if matches!(c, '/' | '\\') { '_' } else { c }).collect();
    // 255 bytes is what file systems take, on Linux and on Android.
    if out.len() > 255 {
        let end = out.rfind('.').filter(|at| out.len() - at <= 16).unwrap_or(out.len());
        let ending = out.split_off(end);
        while out.len() + ending.len() > 255 {
            out.pop();
        }
        out += &ending;
    }
    if out.chars().all(|c| c.is_whitespace() || crate::key::unseen(c)) || matches!(out.as_str(), "." | "..") {
        return "file".into();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_themselves_unless_they_could_mislead() {
        for name in ["lake.jpg", "நிழல் படம்.jpg", "a: b?*\"<>|.txt", ".hidden", "no ending", "ends with dot.", "👩‍🚀.png"] {
            assert_eq!(file_name(name), name);
        }
        assert_eq!(file_name("../../etc/passwd"), ".._.._etc_passwd");
        assert_eq!(file_name("a\\b"), "a_b");
        assert_eq!(file_name("inv\u{202e}gpj.exe\n"), "invgpj.exe");
        for nothing in ["", "  ", "..", ".", "\u{200b}", "\u{200d}"] {
            assert_eq!(file_name(nothing), "file");
        }
        let long = file_name(&format!("{}.jpg", "ழ".repeat(200)));
        assert!(long.len() <= 255 && long.len() > 250 && long.ends_with("ழ.jpg"));
    }

    #[test]
    fn only_an_accept_is_an_accept() {
        let answer = |status| frame(sharing::RESPONSE, |f| f.connection_response = Some(sharing::ConnectionResponse { status }));
        assert_eq!(read(&answer(Some(1))), Said::Accept);
        assert_eq!(read(&answer(Some(2))), Said::Reject);
        assert_eq!(read(&answer(Some(3))), Said::NoRoom);
        assert_eq!(read(&answer(Some(4))), Said::Unsupported);
        assert_eq!(read(&answer(Some(5))), Said::TimedOut);
        for odd in [Some(0), Some(-1), Some(99), None] {
            assert_eq!(read(&answer(odd)), Said::Reject);
        }
        assert_eq!(read(&frame(sharing::RESPONSE, |_| {})), Said::Reject);
        // "Accept" in a message of another kind is nothing.
        assert_eq!(read(&frame(7, |f| f.connection_response = Some(sharing::ConnectionResponse { status: Some(1) }))), Said::Other);
        assert_eq!(read(&[0xff; 9]), Said::Other);
        assert_eq!(read(&[]), Said::Other);
        assert_eq!(read(&cancel()), Said::Cancel);
    }

    #[test]
    fn nothing_is_signed() {
        // Field 4 of the paired key message would be the signature.
        let v1 = sharing::Frame::decode(paired_key().as_slice()).unwrap().v1.unwrap();
        let inner = v1.paired_key_encryption.unwrap().encode_to_vec();
        assert_eq!((inner[0], inner[1], inner[74], inner[75], inner.len()), (0x0a, 72, 0x12, 6, 82));
    }
}
