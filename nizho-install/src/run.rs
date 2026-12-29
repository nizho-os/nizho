//! Running the system tools. Every command is run directly (never through a shell), and its
//! full command line goes to the install log.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};

pub const LOG: &str = "/run/nizho-install/install.log";

/// Set once an install starts: its lock, and the file that keeps what it says (running.rs).
static LOCK: OnceLock<File> = OnceLock::new();
static EVENTS: OnceLock<File> = OnceLock::new();
/// Memory put aside for the last lines: /run can be full by then, and the recovery key is said only once.
const SPARE: &str = "/run/nizho-install/spare";

/// From here on `say` also keeps every line, and every program that is started holds the lock.
pub fn is_the_install(lock: File, events: std::io::Result<File>) {
    let _ = LOCK.set(lock);
    match events {
        Ok(f) => {
            drop(EVENTS.set(f));
            if let Err(e) = std::fs::write(SPARE, [0; 1 << 16]) {
                log(&format!("no memory could be put aside for the last lines: {e}"));
            }
        }
        Err(e) => log(&format!("what this install says can't be kept for another window: {e}")),
    }
}

/// Keeps a line for a window that comes later.
pub fn keep(line: impl std::fmt::Display) {
    let Some(mut f) = EVENTS.get() else { return };
    let kept = f.write_all(format!("{line}\n").as_bytes()).or_else(|_| {
        std::fs::remove_file(SPARE)?;
        // Half of the line may be there already.
        f.write_all(format!("\n{line}\n").as_bytes())
    });
    if let Err(e) = kept {
        log(&format!("a line for a later window could not be kept: {e}"));
    }
}

/// The input of a program that is started: empty. In an install it is the lock's empty file. So the lock lasts until
/// the last of them has ended, also when the installer itself was killed and bootc still writes.
fn no_input() -> Stdio {
    LOCK.get().and_then(|f| f.try_clone().ok()).map_or_else(Stdio::null, Stdio::from)
}

/// Says a line to the window. If the window is gone nobody reads it and the pipe is closed; `println!` would
/// stop the install right there, before its last step.
pub fn say(line: impl std::fmt::Display) {
    keep(&line);
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// Appends a line to the install log. Failing to log never stops an install.
pub fn log(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(LOG) {
        let _ = writeln!(f, "{line}");
    }
}

pub struct Output {
    pub ok: bool,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// While this lives, closing the lid, the power button and sleep do nothing, and another window can't restart the
/// computer: it must not stop while a disk is written. Holding the power button still turns it off; that is the hardware.
/// The lock is held by a small process that ends when this side of its pipe closes, so it also goes
/// away if the installer is killed.
pub struct Awake(std::process::Child);

impl Awake {
    /// None when the lock can't be had. The install goes on then, and the window asks for care.
    pub fn hold(prog: &str) -> Option<Awake> {
        use std::io::BufRead;
        // The low-level locks: logind ignores a plain "sleep" lock when the lid closes.
        let args = ["--what=shutdown:sleep:idle:handle-lid-switch:handle-power-key", "--mode=block", "--who=Install Nizho", "--why=The disk is being written", "sh", "-c", "echo held; exec cat"];
        let child = Command::new(prog).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
        let mut awake = Awake(child.map_err(|e| log(&format!("could not start {prog}: {e}"))).ok()?);
        let mut said = String::new();
        let _ = std::io::BufReader::new(awake.0.stdout.take()?).read_line(&mut said);
        if said.trim() == "held" {
            return Some(awake);
        }
        log("the lid, the power button and sleep could not be held off");
        None
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

/// Runs a program and captures its output.
pub fn capture(prog: &str, args: &[&str]) -> Result<Output, String> {
    log(&format!("$ {} {}", prog, args.join(" ")));
    let out = Command::new(prog)
        .args(args)
        .stdin(no_input())
        .output()
        .map_err(|e| format!("could not start {prog}: {e}"))?;
    Ok(Output {
        ok: out.status.success(),
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

static NO_LIMIT: AtomicBool = AtomicBool::new(false);

/// From here on `look` ends nothing for being slow. Called when the first write begins, and in a nizho-install that
/// is itself given a time.
pub fn no_limit() {
    NO_LIMIT.store(true, Ordering::SeqCst);
}

/// How long a disk, or a tool that only reads, may take. A healthy one needs seconds; an old disk that has to start
/// turning first, and is asked several things, still far less than this. The tests set less.
pub fn patience() -> Duration {
    Duration::from_secs(std::env::var("NIZHO_INSTALL_WAIT").ok().and_then(|s| s.parse().ok()).unwrap_or(90))
}

/// What a program says, or None when it did not end in time. It is ended then, with everything it started, and not
/// waited for: a program that waits for a dead disk inside the kernel can't be ended.
pub fn in_time(mut child: Child, end: Instant) -> Option<Output> {
    let (tell, told) = mpsc::channel();
    let read = |n: usize, from: Option<Box<dyn Read + Send>>| {
        let tell = tell.clone();
        std::thread::spawn(move || {
            let mut said = Vec::new();
            let _ = from.map(|mut f| f.read_to_end(&mut said));
            let _ = tell.send((n, String::from_utf8_lossy(&said).into_owned()));
        });
    };
    read(0, child.stdout.take().map(|o| Box::new(o) as _));
    read(1, child.stderr.take().map(|o| Box::new(o) as _));
    let mut said = [String::new(), String::new()];
    for _ in 0..2 {
        match told.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok((n, text)) => said[n] = text,
            Err(_) => break,
        }
    }
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let [stdout, stderr] = said;
            return Some(Output { ok: status.success(), code: status.code(), stdout, stderr });
        }
        if Instant::now() >= end {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = Command::new("kill").args(["-KILL", "--", &format!("-{}", child.id())]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    std::thread::spawn(move || child.wait());
    None
}

/// Like `capture`, for a program that only reads: it has to answer in time, see `no_limit`.
pub fn look(prog: &str, args: &[&str]) -> Result<Output, String> {
    if NO_LIMIT.load(Ordering::SeqCst) {
        capture(prog, args)
    } else {
        within(prog, args, &[])
    }
}

/// Runs a program that touches no disk and has to answer in time, also during an install. The values of `env` never
/// reach the log.
pub fn within(prog: &str, args: &[&str], env: &[(&str, &str)]) -> Result<Output, String> {
    log(&format!("$ {}{} {}", env.iter().map(|(k, _)| format!("{k}=… ")).collect::<String>(), prog, args.join(" ")));
    // Not the install's lock as input: what can't be ended would hold it.
    let child = Command::new(prog).args(args).envs(env.iter().copied()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0).spawn();
    let child = child.map_err(|e| format!("could not start {prog}: {e}"))?;
    in_time(child, Instant::now() + patience()).ok_or_else(|| {
        let why = format!("{prog} did not answer in time");
        log(&why);
        why
    })
}

/// Like `stdout`, for a program that only reads.
pub fn look_stdout(prog: &str, args: &[&str]) -> Result<String, String> {
    let o = look(prog, args)?;
    if o.ok {
        Ok(o.stdout)
    } else {
        Err(failed(prog, &o))
    }
}

/// Like `capture`, with extra environment variables. Their values never reach the log: this is
/// how a PIN is handed to systemd-cryptenroll ($NEWPIN).
pub fn capture_env(prog: &str, args: &[&str], env: &[(&str, &str)]) -> Result<Output, String> {
    log(&format!("$ {} {} {}", env.iter().map(|(k, _)| format!("{k}=…")).collect::<Vec<_>>().join(" "), prog, args.join(" ")));
    let out = Command::new(prog)
        .args(args)
        .envs(env.iter().copied())
        .stdin(no_input())
        .output()
        .map_err(|e| format!("could not start {prog}: {e}"))?;
    Ok(Output {
        ok: out.status.success(),
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

/// An error naming the program and its message, for a failed `Output`.
pub fn failed(prog: &str, o: &Output) -> String {
    format!("{prog} failed (exit {}): {}", exit(o.code), o.stderr.trim())
}

fn exit(code: Option<i32>) -> String {
    code.map_or_else(|| "signal".into(), |c| c.to_string())
}

/// Runs a program and returns its standard output, or an error naming the program and its message.
pub fn stdout(prog: &str, args: &[&str]) -> Result<String, String> {
    let o = capture(prog, args)?;
    if o.ok {
        Ok(o.stdout)
    } else {
        Err(failed(prog, &o))
    }
}

/// Runs a program whose output goes straight to the log (long-running steps such as bootc).
pub fn stream(prog: &str, args: &[&str]) -> Result<(), String> {
    stream_to(LOG, prog, args)
}

/// How many lines of a failed command's own output go to the Details view, and how many of
/// them into the error itself.
const SEEN: usize = 200;
const SAID: usize = 3;

fn stream_to(into: &str, prog: &str, args: &[&str]) -> Result<(), String> {
    log(&format!("$ {} {}", prog, args.join(" ")));
    let logf = OpenOptions::new()
        .create(true)
        .append(true)
        .open(into)
        .map_err(|e| format!("could not open the install log: {e}"))?;
    let before = logf.metadata().map(|m| m.len()).unwrap_or(0);
    let status = Command::new(prog)
        .args(args)
        .stdin(no_input())
        .stdout(logf.try_clone().map_err(|e| e.to_string())?)
        .stderr(logf)
        .status()
        .map_err(|e| format!("could not start {prog}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        // What the command itself said: the screens only get this program's own stderr.
        let all = std::fs::read(into).unwrap_or_default();
        let new = String::from_utf8_lossy(all.get(before as usize..).unwrap_or_default()).into_owned();
        let lines: Vec<&str> = new.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
        for l in &lines[lines.len().saturating_sub(SEEN)..] {
            // The window may be gone: `eprintln!` would end the installer here.
            let _ = writeln!(std::io::stderr(), "{l}");
        }
        let mut said = lines[lines.len().saturating_sub(SAID)..].join("\n");
        if !said.is_empty() {
            said.push('\n');
        }
        Err(format!("{said}{prog} failed (exit {}). The details are in the install log.", exit(status.code())))
    }
}

/// True when this process runs as root.
pub fn is_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("Uid:"))
                .and_then(|l| l.split_whitespace().nth(2).map(|u| u == "0"))
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for systemd-inhibit: it notes what it was asked and runs the command behind the options, or fails.
    fn fake(name: &str, body: &str) -> (std::path::PathBuf, String) {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nizho-awake-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prog = dir.join("systemd-inhibit");
        std::fs::write(&prog, format!("#!/bin/sh\n[ \"$1\" = ready ] && exit\ncd {}\n{body}\n", dir.display())).unwrap();
        std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Another test that starts a program at this moment can still hold the file open for writing.
        while Command::new(&prog).arg("ready").status().is_err_and(|e| e.kind() == std::io::ErrorKind::ExecutableFileBusy) {}
        (dir, prog.display().to_string())
    }

    #[test]
    fn stays_awake_until_the_writing_is_over() {
        let (dir, prog) = fake("held", "echo \"$@\" > asked\nwhile [ \"${1#--}\" != \"$1\" ]; do shift; done\n\"$@\"\necho gone > gone");
        let awake = Awake::hold(&prog).expect("held");
        let asked = std::fs::read_to_string(dir.join("asked")).unwrap();
        for part in ["shutdown", "sleep", "idle", "handle-lid-switch", "handle-power-key", "--mode=block"] {
            assert!(asked.contains(part), "{part}: {asked}");
        }
        assert!(!dir.join("gone").exists());
        drop(awake);
        assert!(dir.join("gone").exists(), "the lock is let go at the end");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_install_goes_on_without_the_lock() {
        let (dir, prog) = fake("refused", "echo no >&2; exit 1");
        assert!(Awake::hold(&prog).is_none());
        assert!(Awake::hold("/nonexistent/systemd-inhibit").is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_command_hands_on_its_own_last_lines() {
        let file = std::env::temp_dir().join(format!("nizho-stream-{}", std::process::id()));
        std::fs::write(&file, "an earlier command said this\n").unwrap();
        let into = file.to_str().unwrap();
        let err = stream_to(into, "sh", &["-c", "echo one; echo; echo two; echo three; echo 'error: Input/output error' >&2; exit 1"]).unwrap_err();
        assert_eq!(err, "two\nthree\nerror: Input/output error\nsh failed (exit 1). The details are in the install log.");
        assert_eq!(stream_to(into, "false", &[]).unwrap_err(), "false failed (exit 1). The details are in the install log.");
        assert!(stream_to(into, "true", &[]).is_ok());
        std::fs::remove_file(file).unwrap();
    }
}
