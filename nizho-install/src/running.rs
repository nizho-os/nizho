//! One install at a time, and what it said kept for a window that was not there.
//!
//! The install goes on when its window is gone. Two files in the work folder, for root only, stand for it: `lock`,
//! which the kernel holds for as long as the installer or a program it started still runs, and `events`, every line
//! the installer said to its window, the recovery key too. Both are in /run, so they are gone when the computer
//! restarts; `seen` removes the events earlier, once a window has shown them.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

/// The window looks for these words.
pub const BUSY: &str = "An install is still running. Leave the computer on.";

/// Takes the lock for this process. Err: another install has it, or it can't be had.
pub fn lock(dir: &Path) -> Result<File, String> {
    let failed = |e: std::io::Error| format!("could not lock the installer: {e}. Nothing was written. Restart the computer and try again.");
    let path = dir.join("lock");
    OpenOptions::new().create(true).append(true).mode(0o600).open(&path).map_err(failed)?;
    // Only for reading: the programs of the install get this file as their (empty) input.
    let file = File::open(&path).map_err(failed)?;
    for _ in 0..20 {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::Error(e)) => return Err(failed(e)),
            // Somebody who only asks holds it for a moment.
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    Err(BUSY.into())
}

/// Whether an install runs now.
pub fn busy(dir: &Path) -> bool {
    File::open(dir.join("lock")).is_ok_and(|f| matches!(f.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

/// A new, empty file for what this install says. Only while the lock is held.
pub fn events(dir: &Path) -> std::io::Result<File> {
    let path = dir.join("events");
    let _ = std::fs::remove_file(&path);
    OpenOptions::new().create_new(true).append(true).mode(0o600).open(path)
}

/// The lines that were added to a file since the last call; a line that is not finished waits.
struct Lines {
    file: Option<File>,
    rest: Vec<u8>,
}

impl Lines {
    fn new(file: std::io::Result<File>) -> Lines {
        Lines { file: file.ok(), rest: Vec::new() }
    }
    fn next(&mut self) -> Vec<u8> {
        if let Some(f) = &mut self.file {
            let _ = f.read_to_end(&mut self.rest);
        }
        let end = self.rest.iter().rposition(|b| *b == b'\n').map_or(0, |n| n + 1);
        self.rest.drain(..end).collect()
    }
}

/// Says everything the install in `dir` said, from its first line, and goes on until it ends. The install's log goes
/// to `log`. Without an install, running or not yet seen, it only says that.
pub fn follow(dir: &Path, say: &mut dyn Write, log: &mut dyn Write) -> std::io::Result<()> {
    let events = File::open(dir.join("events"));
    if events.is_err() {
        let line = if busy(dir) { serde_json::json!({"event": "busy"}) } else { serde_json::json!({"event": "none"}) };
        return writeln!(say, "{line}");
    }
    let (mut events, mut logged) = (Lines::new(events), Lines::new(File::open(dir.join("install.log"))));
    loop {
        // Asked before the last look: nothing can be said after it.
        let over = !busy(dir);
        let _ = log.write_all(&logged.next());
        let said = events.next();
        say.write_all(&said)?;
        say.flush()?;
        let last = |l: &[u8]| serde_json::from_slice::<serde_json::Value>(l).is_ok_and(|v| matches!(v["event"].as_str(), Some("done" | "error" | "refused")));
        if said.split(|b| *b == b'\n').any(last) {
            return Ok(());
        }
        if over {
            // It was killed, or the events could not be written.
            return writeln!(say, "{}", serde_json::json!({"event": "error", "message": "The installer stopped without a result."}));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The person has seen how it ended: the events, and the recovery key in them, go. Err while an install runs.
pub fn seen(dir: &Path) -> Result<(), String> {
    let _held = lock(dir)?;
    match std::fs::remove_file(dir.join("events")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("could not remove what the last install said: {e}")),
        _ => Ok(()),
    }
}
