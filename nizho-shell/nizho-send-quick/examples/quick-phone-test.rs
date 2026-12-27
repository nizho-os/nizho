//! A test tool, not part of the image: sends one test file to a real phone from a terminal,
//! with the same program, the same bubblewrap and the same library calls as the window.
//!
//! ```text
//! quick-phone-test CARD [FILE]
//! ```
//!
//! Beside this program lie `nizho-send-quick` and a folder `files`. FILE is a name in that
//! folder; nothing else can be sent. No root, nothing installed, no firewall or network setting
//! changed. `results.txt`, also beside it, gets one line for each try: what was sent, how it
//! ended and how long it took, but no number, phone name, address or key.

use std::ffi::CString;
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::exit;

use nizho_send_quick::clock::Moment;
use nizho_send_quick::find::{self, Outcome, Phone};
use nizho_send_quick::gate::Digits;
use nizho_send_quick::key::Code;
use nizho_send_quick::launch::{self, Program};
use nizho_send_quick::lines::{read_line, Report};
use nizho_send_quick::send::{End, Note, Proof};
use nizho_send_quick::share::{file_name, About};
use nizho_send_quick::limits;

fn say(text: &str) {
    println!("{text}");
    let _ = std::io::stdout().flush();
}

fn stop(why: &str) -> ! {
    say(why);
    exit(2);
}

/// Opens a regular file directly in the test folder. The kernel refuses any way out of the
/// folder and any link.
fn open_in(folder: &Path, name: &str) -> std::io::Result<File> {
    let directory = File::open(folder)?;
    let path = CString::new(name)?;
    // SAFETY: open_how is plain numbers; all zero is its documented empty value.
    let mut how: libc::open_how = unsafe { std::mem::zeroed() };
    how.flags = (libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NONBLOCK) as u64;
    how.resolve = libc::RESOLVE_BENEATH | libc::RESOLVE_NO_SYMLINKS | libc::RESOLVE_NO_MAGICLINKS;
    // SAFETY: a live directory, a C string, and the struct with its own size.
    let fd = unsafe { libc::syscall(libc::SYS_openat2, directory.as_raw_fd(), path.as_ptr(), &how, std::mem::size_of::<libc::open_how>()) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: a new descriptor.
    let file = unsafe { File::from_raw_fd(fd as i32) };
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(std::io::ErrorKind::InvalidInput.into())
    }
}

fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next() {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain",
        _ => "application/octet-stream",
    }
}

/// The code as blocks, black on white whatever the terminal's colours are.
fn draw(link: &str) {
    let Ok(code) = qrcodegen::QrCode::encode_text(link, qrcodegen::QrCodeEcc::Medium) else { return };
    let dark = |x: i32, y: i32| code.get_module(x, y);
    for y in (-3..code.size() + 3).step_by(2) {
        let row: String = (-3..code.size() + 3)
            .map(|x| match (dark(x, y), dark(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            })
            .collect();
        println!("  \x1b[30;107m{row}\x1b[0m");
    }
}

enum Done {
    End(End),
    /// It ended before a connection was made.
    Before(&'static str),
}

struct Try {
    done: Done,
    /// Seconds from the code to the phone's answer, and from both answers to the end.
    scanned: Option<f32>,
    sending: Option<f32>,
}

fn search(command: &[std::ffi::OsString], card_name: &str) -> Result<Phone, &'static str> {
    let code = Code::new();
    let (sockets, card) = find::open(card_name).map_err(|_| "This computer couldn't listen for the phone on that network card.")?;
    let mut program = Program::find(command, sockets, &card, &code, limits::CODE).map_err(|_| "The search did not start.")?;
    loop {
        match program.wait() {
            Some(Report::Looking) => {
                say("\nScan this code with the phone's camera (an Android phone on the same network):\n");
                draw(&code.link());
                say(&format!("\n  {}\n\nWaiting for the phone, 10 minutes at most. Ctrl+C stops.", code.link()));
            }
            Some(Report::Searched(Outcome::One(phone))) if card.allows(&phone) => return Ok(phone),
            Some(Report::Searched(Outcome::Two)) => return Err("Two devices answered this code. Nothing was sent."),
            Some(Report::Searched(Outcome::Nobody)) => return Err("No phone answered in 10 minutes. Nothing was sent."),
            _ => return Err("The search failed. Nothing was sent."),
        }
    }
}

fn once(command: &[std::ffi::OsString], card: &str, file: &File, about: &About) -> Try {
    let start = Moment::now();
    let mut result = Try { done: Done::Before(""), scanned: None, sending: None };
    let phone = match search(command, card) {
        Ok(phone) => phone,
        Err(why) => return Try { done: Done::Before(why), ..result },
    };
    result.scanned = Some(start.passed().as_secs_f32());
    say(&format!("\n{} answered. Connecting.", phone.name.as_deref().unwrap_or("A phone")));
    let Ok(link) = launch::connect(card, &phone) else {
        return Try { done: Done::Before("The phone answered, but the connection failed. Some networks keep devices apart."), ..result };
    };
    let Ok(mut program) = Program::send(command, link, file, about) else {
        return Try { done: Done::Before("The sending did not start."), ..result };
    };
    let Ok(mut commands) = program.commands() else { return Try { done: Done::Before("The sending did not start."), ..result } };
    let mut shown: Option<[String; 3]> = None;
    let (mut shown_percent, mut both) = (None, None::<Moment>);
    loop {
        // The keyboard counts only while a number is asked for.
        let keyboard = std::io::stdin();
        let mut fds = [program.descriptor().as_raw_fd(), keyboard.as_fd().as_raw_fd()].map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        // SAFETY: valid entries for live descriptors.
        unsafe { libc::poll(fds.as_mut_ptr(), if shown.is_some() { 2 } else { 1 }, -1) };
        if fds[0].revents == 0 && fds[1].revents != 0 {
            // SAFETY: a copy of standard input, closed again below; read without a buffer.
            let line = unsafe { File::from_raw_fd(libc::dup(0)) }.by_line();
            let Some(numbers) = &shown else { continue };
            let chosen = match line.as_deref().map(str::trim) {
                None | Some("s") => {
                    commands.stop();
                    continue;
                }
                Some("n") => {
                    commands.new_code();
                    continue;
                }
                Some("1") => Digits::parse(&numbers[0]),
                Some("2") => Digits::parse(&numbers[1]),
                Some("3") => Digits::parse(&numbers[2]),
                Some(text) => Digits::parse(text),
            };
            match chosen {
                Some(digits) => {
                    commands.choose(&digits);
                    shown = None;
                }
                None => say("Type 1, 2, 3, or the four digits; n for a new code; s for \"don't send\"."),
            }
            continue;
        }
        match program.wait() {
            Some(Report::Note(Note::Numbers(numbers))) => {
                say("\nLOOK AT THE PHONE. Do not tap Accept yet. Which number does it show?\n");
                say(&format!("  1)  {}\n  2)  {}\n  3)  {}\n", numbers[0], numbers[1], numbers[2]));
                say("Type 1, 2 or 3 and press Enter. (n = none of them, make a new code; s = don't send)");
                shown = Some(numbers);
            }
            Some(Report::Note(Note::AcceptedFirst)) => {
                say("\nThe phone has accepted already, and may not show its number any more.");
                say("If you saw it, choose it now. If not: n makes a new code. Nothing of the file has been sent.");
            }
            Some(Report::Note(Note::Chosen)) => say("\nRight number. Now tap Accept on the phone, if it asks."),
            Some(Report::Note(Note::Sending { sent })) => {
                both.get_or_insert_with(Moment::now);
                let percent = (sent * 100).checked_div(about.size).unwrap_or(100) / 5 * 5;
                if shown_percent != Some(percent) {
                    shown_percent = Some(percent);
                    say(&format!("  {percent} % is on the phone's side"));
                }
            }
            Some(Report::Note(Note::Confirming)) => say("  All bytes are out. Waiting for the phone's word (a minute at most)."),
            Some(Report::Ended(end)) => {
                result.sending = both.map(|at| at.passed().as_secs_f32());
                return Try { done: Done::End(end), ..result };
            }
            // Gone without an end: whatever happened, nobody confirmed anything.
            _ => return Try { done: Done::Before("The sending program stopped by itself. Do not count this as sent."), ..result },
        }
    }
}

trait ByLine {
    fn by_line(self) -> Option<String>;
}

impl ByLine for File {
    fn by_line(mut self) -> Option<String> {
        read_line(&mut self, 200)
    }
}

/// What the phone confirmed, in plain words, and one word for results.txt.
fn words(end: End) -> (&'static str, &'static str) {
    match end {
        End::Sent(Proof::Acknowledged) => ("SENT. The phone confirmed the whole file: it acknowledged it by its number.", "sent, acknowledged"),
        End::Sent(Proof::Left) => ("SENT. The phone has every byte and then said, encrypted, that it is done. (This is the sign Google's own sender goes by.)", "sent, phone left"),
        End::Unconfirmed => ("NOT CONFIRMED. Every byte went out, but the phone didn't confirm that it has the file. Look on the phone.", "NOT CONFIRMED"),
        End::Lost => ("NOT FINISHED. The connection ended before the whole file was out.", "lost"),
        End::Failed => ("NOTHING SENT. The connection was made, but the two did not understand each other.", "failed"),
        End::Declined => ("NOTHING SENT. The phone declined.", "declined"),
        End::NoRoom => ("NOTHING SENT. The phone says it has no room for the file.", "no room"),
        End::Unsupported => ("NOTHING SENT. The phone says it can't take this kind of file.", "unsupported"),
        End::Cancelled => ("NOT SENT. The phone stopped it.", "cancelled on the phone"),
        End::WrongNumber => ("NOTHING SENT. That was not the number of this connection.", "wrong number"),
        End::TimeRanOut { chosen: true } => ("NOTHING SENT. The phone did not accept in time.", "phone did not accept"),
        End::TimeRanOut { chosen: false } => ("NOTHING SENT. No number was chosen in two minutes.", "no number chosen"),
        End::Changed => ("NOT SENT. The file changed while it was being sent.", "file changed"),
        End::Unreadable => ("NOT SENT. The file could not be read.", "unreadable"),
        End::Stopped => ("NOT SENT. You stopped it.", "stopped"),
        End::NewCode => ("NOTHING SENT. Making a new code.", "new code"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let home = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_else(|| stop("Where am I?"));
    let folder = home.join("files");
    let names = files(&folder);
    let (card, name) = match args.as_slice() {
        [card] => {
            if names.is_empty() {
                stop("The folder `files` is empty.");
            }
            say("Which file?\n");
            for (at, name) in names.iter().enumerate() {
                let size = open_in(&folder, name).and_then(|f| f.metadata()).map(|m| m.len()).unwrap_or(0);
                say(&format!("  {})  {name}  ({size} bytes)", at + 1));
            }
            say("\nType its number and press Enter:");
            let typed = read_line(&mut std::fs::File::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap_or_else(|_| stop("No keyboard."))), 200);
            let chosen = typed.and_then(|t| t.trim().parse::<usize>().ok()).and_then(|n| names.get(n.checked_sub(1)?).cloned());
            (card.clone(), chosen.unwrap_or_else(|| stop("That is not in the list.")))
        }
        [card, name] => (card.clone(), name.clone()),
        _ => stop("usage: quick-phone-test CARD [FILE]"),
    };
    if name.contains('/') || Path::new(&name).as_os_str().as_bytes().starts_with(b"..") {
        stop("Only files in this test's own folder `files` can be sent.");
    }
    let Ok(file) = open_in(&folder, &name) else { stop("Only regular files in this test's own folder `files` can be sent.") };
    let size = file.metadata().map(|m| m.len()).unwrap_or_else(|_| stop("That file can't be read."));
    let about = About { name: file_name(&name), mime: mime(&name).into(), size };
    let command = launch::command(Some(home.join("nizho-send-quick").into_os_string()));
    say(&format!("\nFile: {name}, {size} bytes"));
    let mut good = false;
    loop {
        let result = once(&command, &card, &file, &about);
        let (text, word) = match result.done {
            Done::Before(why) => (why, "not connected"),
            Done::End(end) => words(end),
        };
        say(&format!("\n==> {text}"));
        let seconds = |s: Option<f32>| s.map_or("-".to_string(), |s| format!("{s:.1} s"));
        if let (Some(time), true) = (result.sending, matches!(result.done, Done::End(End::Sent(_)))) {
            say(&format!("    {size} bytes in {time:.1} s"));
            good = true;
        }
        if let Ok(mut log) = std::fs::OpenOptions::new().append(true).create(true).open(home.join("results.txt")) {
            let _ = writeln!(log, "{size} bytes, {}: {word}; code to answer {}, sending {}", about.mime, seconds(result.scanned), seconds(result.sending));
        }
        if !matches!(result.done, Done::End(End::NewCode)) {
            break;
        }
    }
    exit(if good { 0 } else { 1 });
}
