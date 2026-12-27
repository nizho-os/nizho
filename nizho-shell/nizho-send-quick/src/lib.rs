//! nizho-send-quick: the Quick Share way of "Send to phone", for Android phones.
//!
//! Nothing here opens a TCP port, and nothing listens for connections. The laptop shows a code,
//! the phone that scanned it announces itself on the network (`find`), the window connects to
//! it, and `send` speaks to that one connection. The program (`main.rs`) runs twice, in two
//! sandboxes: the search never has the file, the sending never has another socket.
//!
//! | module | what it does | reads from strangers |
//! |---|---|---|
//! | `key` | the code on the screen and the two values both sides derive from it | the announced mark |
//! | `find` | asks who scanned the code and matches the answers | mDNS packets (`dns`) |
//! | `wire` | 4-byte length framing with a size and a time limit | frame lengths |
//! | `channel` | the key exchange (UKEY2), the encrypted messages, the 4 digits | everything the phone says |
//! | `share` | Quick Share's own messages: about the file, and the phone's answer | inside `channel`'s messages |
//! | `gate` | holds the file's contents back until the right number is chosen | nothing |
//! | `talk` | the connection in both directions at once, with all its time limits | through `channel` |
//! | `send` | one file from the key exchange to an honest end | nothing itself |
//! | `lines` | what window and program say to each other | nothing |
//! | `launch` | for the window: the sandbox, the two runs, the connection between them | nothing |
//! | `sandbox` | what the program gives up before it reads anything | nothing |
//! | `clock` | time that also passes while the computer sleeps | nothing |
//!
//! # The one rule
//!
//! The file's contents leave only after BOTH the person chose the right four digits on this
//! computer and the phone accepted. `channel::Session::file_chunk` is the only function that
//! can seal file bytes, and it asks the gate every time. The gate and the function that seals
//! any frame are private to this crate. One run with a real phone (23 Dec 2026) seemed to go
//! through without a tap on Accept, so the number chosen here has to be a check of its own: it
//! is compared inside this crate, and a wrong or repeated choice closes the gate for good.
//!
//! # What must never be printed
//!
//! A phone's name, its address, the digits, any key, the file name. The types that hold them
//! have no `Debug` that shows them, and no function here writes to standard output or error.
//!
//! Parts of `channel` and `wire` are ported from quickie-core (MIT); the message definitions in
//! `proto` are Google's (Apache-2.0). See NOTICE.md beside Cargo.toml.

mod b64;
pub mod channel;
pub mod clock;
mod dns;
pub mod find;
pub mod gate;
pub mod key;
pub mod limits;
pub mod launch;
pub mod lines;
mod proto;
mod random;
pub mod sandbox;
pub mod send;
pub mod share;
pub mod talk;
#[cfg(test)]
mod tests;
mod wire;

pub use wire::Link;

/// Why something stopped. The texts are fixed: nothing a stranger sent is ever part of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The other side closed the connection.
    Closed,
    /// A time limit passed.
    Timeout,
    /// A frame, a message or a count was over its limit.
    TooBig,
    /// Reading or writing failed for another reason.
    Io,
    /// The other side said something this program does not accept.
    Protocol(&'static str),
    /// The other side refused: an alert in the key exchange or a "reject" answer.
    Refused,
    /// File contents were asked for before the number and the phone's answer were both in.
    NotApproved,
    /// An earlier error ended this session; nothing more is sealed or opened.
    Dead,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Error::Closed => "the connection closed",
            Error::Timeout => "time ran out",
            Error::TooBig => "over a limit",
            Error::Io => "reading or writing failed",
            Error::Protocol(why) => why,
            Error::Refused => "the other device refused",
            Error::NotApproved => "the number is not chosen or the phone has not accepted",
            Error::Dead => "the session has ended",
        })
    }
}

impl std::error::Error for Error {}
