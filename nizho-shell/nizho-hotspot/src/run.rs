//! Running the two outside programs the hotspot needs (the root helper through pkexec, and iw),
//! with a time limit that holds even when the program cannot be stopped.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// Run a fixed program with fixed arguments and an empty environment. None when it did not end
/// with an exit code inside `limit`.
pub fn run_limited(program: &str, args: &[&str], capture: bool, limit: Duration) -> Option<(i32, Vec<u8>)> {
    let child = Command::new(program).args(args).env_clear().env("PATH", "/usr/sbin:/usr/bin").env("LC_ALL", "C")
        .stdin(Stdio::null()).stdout(if capture { Stdio::piped() } else { Stdio::null() }).stderr(Stdio::null())
        .spawn().ok()?;
    // SAFETY: a plain kill of the child started above; it is not reaped before this runs.
    wait_limited(child, limit, |pid| unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) == 0 })
}

/// Waiting and reading happen on a thread of their own, so the caller is back at the limit whatever
/// the child does. A child that runs as root (pkexec) cannot be killed from here; it is then left
/// to end by itself (the helper has its own limit) and is never waited for on the caller's side.
fn wait_limited(mut child: Child, limit: Duration, kill: impl Fn(u32) -> bool) -> Option<(i32, Vec<u8>)> {
    let pid = child.id();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut data = Vec::new();
        if let Some(mut out) = child.stdout.take() { let _ = (&mut out).take(1 << 20).read_to_end(&mut data); }
        let code = child.wait().ok().and_then(|s| s.code());
        let _ = tx.send((code, data));
    });
    match rx.recv_timeout(limit) {
        Ok((Some(code), data)) => Some((code, data)),
        Ok((None, _)) => None,
        Err(_) => { let _ = kill(pid); None }
    }
}

/// How many devices in `iw dev <card> station dump` have passed the password (`authorized: yes`).
/// A device that only associated does not count: anybody nearby can do that, under any address.
pub fn count_joined(dump: &[u8]) -> usize {
    let (mut count, mut in_station, mut counted) = (0, false, false);
    for line in dump.split(|b| *b == b'\n') {
        if line.starts_with(b"Station ") { in_station = true; counted = false; continue; }
        if !in_station || counted || !line.first().is_some_and(|b| b.is_ascii_whitespace()) { continue; }
        let words: Vec<&[u8]> = line.split(|b| b.is_ascii_whitespace()).filter(|w| !w.is_empty()).collect();
        if words == [b"authorized:".as_slice(), b"yes".as_slice()] { count += 1; counted = true; }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn sh(script: &str) -> Child {
        Command::new("/bin/sh").args(["-c", script]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap()
    }

    #[test]
    fn exit_code_and_output() {
        assert_eq!(wait_limited(sh("echo hi; exit 4"), Duration::from_secs(5), |_| true), Some((4, b"hi\n".to_vec())));
        assert_eq!(run_limited("/bin/sh", &["-c", "exit 0"], false, Duration::from_secs(5)), Some((0, vec![])));
        assert_eq!(run_limited("/nonexistent/program", &[], false, Duration::from_secs(5)), None);
    }

    #[test]
    fn back_at_the_limit_even_when_the_child_cannot_be_killed() {
        // pkexec's child is root: the kill is refused. Here the refusal is played by a kill that does nothing.
        let child = sh("exec sleep 20");
        let pid = child.id();
        let started = Instant::now();
        assert_eq!(wait_limited(child, Duration::from_millis(300), |_| false), None);
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) }; // the sleep this test started
    }

    #[test]
    fn back_at_the_limit_when_something_else_keeps_the_pipe_open() {
        let started = Instant::now();
        assert_eq!(wait_limited(sh("sleep 6 & echo hi"), Duration::from_millis(300), |_| true), None);
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn only_devices_that_passed_the_password_count() {
        let dump = b"Station 02:00:00:00:00:0a (on wlan0)\n\tinactive time:\t10 ms\n\tauthorized:\tyes\n\tauthenticated:\tyes\n\
Station 02:00:00:00:00:0b (on wlan0)\n\tauthorized:\tno\n\tauthenticated:\tyes\n\
Station 02:00:00:00:00:0c (on wlan0)\n\tconnected time:\t5 seconds\n\
Station 02:00:00:00:00:0d (on wlan0)\n\tauthorized:\tyes\n\tauthorized:\tyes\n";
        assert_eq!(count_joined(dump), 2);
        assert_eq!(count_joined(b""), 0);
        assert_eq!(count_joined(b"\tauthorized:\tyes\n"), 0, "no station line, no device");
        assert_eq!(count_joined(b"Station x\nauthorized: yes\n\tauthorized:\tyes please\n"), 0);
    }
}
