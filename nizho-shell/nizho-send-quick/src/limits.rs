//! Every limit in one place. A stranger on the network decides what arrives; these decide how
//! much of it is read.

use std::time::Duration;

/// One mDNS packet. Longer ones are dropped unread.
pub const ANNOUNCEMENT: usize = 9000;
/// Records read from one mDNS packet.
pub const RECORDS: usize = 64;
/// Devices (source addresses) remembered while looking for the phone.
pub const DEVICES: usize = 32;
/// Service instances remembered for one device, and host names.
pub const PER_DEVICE: usize = 4;
/// The `n` value of an announcement, after base64.
pub const ENDPOINT_INFO: usize = 400;
/// After the first matching answer, how long a second device may still answer.
pub const SECOND_DEVICE: Duration = Duration::from_secs(2);
/// How long a code works. A running transfer may go on after it.
pub const CODE: Duration = Duration::from_secs(600);
/// Questions sent while one code is shown: one every 3 seconds makes 200 in 10 minutes.
pub const QUESTIONS: u32 = 300;
/// Of those, how many may follow the last one after a second instead of 3.
pub const QUICK_QUESTIONS: u32 = 60;
/// One question packet, in bytes: fits any network without being cut up.
pub const QUESTION_PACKET: usize = 1200;
/// Questions in a row that could not leave before the search gives up.
pub const UNSENT: u32 = 5;
/// The group is joined again this often (some access points forget silent members).
pub const JOIN_AGAIN: Duration = Duration::from_secs(60);

/// A frame before the encrypted session starts.
pub const FRAME_PLAIN: usize = 64 * 1024;
/// A frame of the encrypted session.
pub const FRAME_SEALED: usize = 1024 * 1024;
/// A negotiation message (a "bytes payload"), ours or the phone's, in whole.
pub const MESSAGE: usize = 64 * 1024;
/// Negotiation messages the phone may have unfinished at once.
pub const UNFINISHED: usize = 4;
/// The file's bytes in one frame.
pub const FILE_CHUNK: usize = 512 * 1024;
/// Frames the phone may send in one minute. It has little to say: answers and keep-alives.
pub const FRAMES_A_MINUTE: u32 = 200;
/// And while the file goes, this many more for each piece it got in that minute: a phone may
/// acknowledge every piece.
pub const FRAMES_A_PIECE: u32 = 2;
/// Frames that are not the awaited one and are skipped before the session is encrypted.
pub const SKIPPED: usize = 4;
/// The whole key exchange, from our first byte to the phone's "connection response".
pub const KEY_EXCHANGE: Duration = Duration::from_secs(15);
/// The phone's question (Accept or Decline).
pub const QUESTION: Duration = Duration::from_secs(120);
/// A sign of life from us, as often as Android sends its own.
pub const ALIVE: Duration = Duration::from_secs(10);
/// A frame that has begun to arrive, or that we send, is whole after this.
pub const FRAME_TIME: Duration = Duration::from_secs(10);
/// The phone's next word before its question: its half of the "paired key" messages.
pub const NEXT_WORD: Duration = Duration::from_secs(15);
/// After the last byte: how long the phone may take to say that it has the file. Google's own
/// sender waits as long.
pub const CONFIRM: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });
/// The window hears about progress this often.
pub const PROGRESS: Duration = Duration::from_millis(250);
/// Saying goodbye: once for our last words, once for the phone's.
pub const LEAVE: Duration = Duration::from_secs(2);
/// Connecting to the phone that answered the code.
pub const CONNECT: Duration = Duration::from_secs(10);
/// No progress at all.
pub const SILENCE: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 60 });

/// The phone's name as shown in the window, in characters.
pub const NAME: usize = 40;
