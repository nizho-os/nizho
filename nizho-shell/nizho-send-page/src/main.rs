//! nizho-send-page: speaks HTTP to the phone for "Send to phone".
//!
//! It gets a listening socket, read-only open files and their names from the window
//! (`nizho-send`), and one more descriptor to talk to the window over. It opens nothing itself.
//!
//! # How the window starts it
//!
//! ```text
//! bwrap --unshare-all --die-with-parent --new-session --clearenv --cap-drop ALL
//!       --ro-bind /usr /usr --symlink usr/lib /lib --symlink usr/lib64 /lib64
//!       -- /usr/libexec/nizho-send-page CONTROL_FD
//! ```
//!
//! The window must leave these descriptors open across exec: CONTROL_FD (one end of an AF_UNIX
//! stream socketpair), the listening socket (IPv4, bound to one address, never 0.0.0.0, already
//! listening) and the files (regular files, opened O_RDONLY). Nothing else should be inherited.
//! After starting, the window closes its own copy of the listening socket.
//!
//! # Protocol: one JSON object per line, UTF-8, both ways, over CONTROL_FD
//!
//! First line, window to page:
//!
//! ```text
//! {"listen":4,"seconds":600,"limit":524288000,"files":[
//!   {"fd":5,"name":"lake.jpg","type":"JPEG image","mime":"image/jpeg","size":632730,"preview":6}]}
//! ```
//!
//! `seconds` is how long the code works (1 to 600, default 600). `type` is the description shown to
//! the phone. `preview` is optional: an open JPEG or PNG thumbnail of at most 512 KiB. `limit` is
//! required: the largest file, in bytes, that is sent (what a phone's browser can hold in memory;
//! the window's `screen::LIMIT` is the only place the number is written). A larger file is listed
//! as too big and is never sent, encrypted or not.
//!
//! Page to window:
//!
//! | line | meaning |
//! |---|---|
//! | `{"event":"ready","path":"/#k7qm4xpt9wrd5hcv3tnk"}` | serving; the code is `http://ADDRESS:PORT` + path. The 20 letters after `#` are the key, made here. A browser never sends that part |
//! | `{"event":"numbers","numbers":[12,47,83],"phones":1}` | 1 to 3 phones opened the code; the three numbers never change |
//! | `{"event":"approved","number":47}` | the chosen phone now has the Download button |
//! | `{"event":"sending","file":0,"sent":65536,"size":632730}` | progress, a few times a second |
//! | `{"event":"broken","file":0,"sent":65536}` | the connection dropped; the phone has 20 s to ask again |
//! | `{"event":"sent","file":0}` | every byte acknowledged, the phone closed normally, and its page said, sealed, that the whole file arrived unchanged |
//! | `{"event":"end","reason":R,"sent":N}` | over. N is the bytes handed to the network for the last download |
//!
//! `R` is `sent` (all files), `wrong_number`, `timeout`, `stopped`, `not_finished`, `changed`,
//! `unreadable` or `damaged` (the phone's page refused the file: it did not arrive as it left).
//!
//! # What the phone gets
//!
//! `GET /` is the same page for everyone, with its script inline. Everything else is sealed with
//! keys that come from the key in the code and a one-time X25519 exchange: see `nz.rs`. Names,
//! sizes, the number, previews and files never leave this program unsealed.
//!
//! Window to page:
//!
//! | line | meaning |
//! |---|---|
//! | `{"choose":47}` | the person chose a number. One that no phone shows stops the code |
//! | `{"stop":true}` | "Stop" or "Don't send" |
//!
//! After `end` the program keeps answering for 15 seconds, so that phones can load the page saying
//! what happened, then exits 0. The window must not kill it sooner unless it is closing. When
//! CONTROL_FD closes, the program exits at once. A bad setup exits 2 with a line on stderr.

mod nz;
mod page;
mod sandbox;
mod server;
mod text;

use std::process::exit;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Debug builds only: the test script runs the program without bubblewrap, or asks what it
    // can still reach once it has locked itself in. A release build knows neither flag.
    let mut open = false;
    let mut probe = None;
    if cfg!(debug_assertions) {
        if args.first().map(String::as_str) == Some("--open-for-tests") {
            args.remove(0);
            open = true;
        }
        if args.first().map(String::as_str) == Some("--probe") && args.len() > 1 {
            probe = args[1].parse::<u16>().ok();
            args.drain(..2);
        }
    }
    let control = match args.as_slice() {
        [fd] => fd.parse::<i32>().ok().filter(|fd| *fd > 2),
        _ => None,
    };
    let Some(control) = control else {
        fail("usage: nizho-send-page CONTROL_FD (started by the Send to phone window)");
    };
    if !open {
        if let Err(why) = sandbox::confined() {
            fail(&format!("not inside bubblewrap, so not serving: {why}"));
        }
    }
    if let Err(why) = server::run(control, probe) {
        fail(&why);
    }
}

fn fail(why: &str) -> ! {
    eprintln!("nizho-send-page: {why}");
    exit(2);
}
