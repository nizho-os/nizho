//! "Update apps", the check afterwards: how many of the user's apps still have a newer version waiting.
//!
//! Flatpak asks its sources over the network for this, and on a bad network it can wait a long time for
//! an answer. So the question is asked on another thread (the window goes on working) and for at most
//! `LIMIT`; after that Flatpak is stopped and the person is told that the check took too long.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const LIMIT: Duration = Duration::from_secs(60);
pub const CHECKING: &str = "Checking what is left to update…";
pub const UP_TO_DATE: &str = "Your apps are up to date.";
pub const FAILED: &str = "Could not check whether the updates worked.";
pub const TOO_LONG: &str = "Could not check whether the updates worked: Flatpak took more than a minute to answer.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    Count(usize),
    /// Flatpak could not say (it failed or could not be started).
    Failed,
    /// No answer within the time limit; Flatpak was stopped.
    TookTooLong,
}

/// What the note under "Update apps" says after the update ran.
pub fn words(pending: Pending) -> String {
    match pending {
        Pending::Count(0) => UP_TO_DATE.to_string(),
        Pending::Count(1) => "1 app still has an update waiting. Choose Update apps again to see why.".to_string(),
        Pending::Count(n) => format!("{n} apps still have updates waiting. Choose Update apps again to see why."),
        Pending::Failed => FAILED.to_string(),
        Pending::TookTooLong => TOO_LONG.to_string(),
    }
}

pub fn flatpak() -> Command {
    let mut cmd = Command::new("flatpak");
    cmd.args(["remote-ls", "--user", "--updates", "--app", "--columns=application"]);
    cmd
}

/// Runs the command and counts the lines it prints. Blocks for at most `limit` (plus the time to stop it).
pub fn count(mut cmd: Command, limit: Duration) -> Pending {
    let Ok(mut child) = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return Pending::Failed;
    };
    let Some(mut out) = child.stdout.take() else { return Pending::Failed };
    // Read while it runs: a long list would otherwise fill the pipe and stop the program for good.
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = out.read_to_end(&mut bytes);
        bytes
    });
    let end = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Pending::TookTooLong; // the reader ends by itself when the pipe closes
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Pending::Failed;
            }
        }
    };
    if !status.success() {
        return Pending::Failed;
    }
    match reader.join() {
        Ok(bytes) => Pending::Count(String::from_utf8_lossy(&bytes).lines().filter(|l| !l.trim().is_empty()).count()),
        Err(_) => Pending::Failed,
    }
}

/// The same, off the calling thread: the window's main loop keeps running while Flatpak is asked.
pub async fn check(cmd: Command, limit: Duration) -> Pending {
    gtk4::gio::spawn_blocking(move || count(cmd, limit)).await.unwrap_or(Pending::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]);
        cmd
    }

    #[test]
    fn counts_the_lines_and_skips_empty_ones() {
        assert_eq!(count(sh("printf 'org.a.B\\n\\n  \\norg.c.D\\n'"), LIMIT), Pending::Count(2));
        assert_eq!(count(sh("true"), LIMIT), Pending::Count(0));
    }

    #[test]
    fn a_failure_or_a_missing_program_is_failed() {
        assert_eq!(count(sh("echo org.a.B; exit 1"), LIMIT), Pending::Failed);
        assert_eq!(count(Command::new("/nonexistent/nizho-no-such-program"), LIMIT), Pending::Failed);
    }

    #[test]
    fn a_program_that_does_not_answer_is_stopped_at_the_limit() {
        let start = Instant::now();
        assert_eq!(count(sh("echo org.a.B; exec sleep 30"), Duration::from_millis(300)), Pending::TookTooLong);
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    }

    #[test]
    fn a_long_list_does_not_block_the_program() {
        // 200 000 lines are more than a pipe holds.
        assert_eq!(count(sh("i=0; while [ $i -lt 200000 ]; do echo org.a.B$i; i=$((i+1)); done"), LIMIT), Pending::Count(200000));
    }

    #[test]
    fn bytes_that_are_not_text_do_not_fail() {
        assert_eq!(count(sh("printf '\\377\\376\\n\\000\\n'"), LIMIT), Pending::Count(2));
    }

    #[test]
    fn the_main_loop_keeps_running_while_flatpak_is_asked() {
        let ctx = glib::MainContext::new();
        let main = glib::MainLoop::new(Some(&ctx), false);
        let ticks = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let found = std::rc::Rc::new(std::cell::Cell::new(None));
        ctx.with_thread_default(|| {
            let t = ticks.clone();
            let tick = glib::timeout_source_new(Duration::from_millis(20), None, glib::Priority::DEFAULT, move || {
                t.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                glib::ControlFlow::Continue
            });
            tick.attach(Some(&ctx));
            let (f, m) = (found.clone(), main.clone());
            ctx.spawn_local(async move {
                f.set(Some(check(sh("sleep 1; echo org.a.B"), LIMIT).await));
                m.quit();
            });
            main.run();
            tick.destroy();
        })
        .unwrap();
        assert_eq!(found.get(), Some(Pending::Count(1)));
        let ticks = ticks.load(std::sync::atomic::Ordering::Relaxed);
        assert!(ticks >= 20, "the loop ran only {ticks} times in a second");
    }

    #[test]
    fn the_words_are_plain() {
        assert_eq!(words(Pending::Count(0)), "Your apps are up to date.");
        assert_eq!(words(Pending::Count(1)), "1 app still has an update waiting. Choose Update apps again to see why.");
        assert_eq!(words(Pending::Count(3)), "3 apps still have updates waiting. Choose Update apps again to see why.");
        assert_eq!(words(Pending::Failed), "Could not check whether the updates worked.");
        assert!(words(Pending::TookTooLong).contains("more than a minute"));
        assert_eq!(LIMIT, Duration::from_secs(60));
    }
}
