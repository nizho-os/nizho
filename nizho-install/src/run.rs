//! Running the system tools. Every command is run directly (never through a shell), and its
//! full command line goes to the install log.

use std::fs::OpenOptions;
use std::io::Write;
use std::process::{Command, Stdio};

pub const LOG: &str = "/run/nizho-install/install.log";

/// Says a line to the window. If the window is gone nobody reads it and the pipe is closed; `println!` would
/// stop the install right there, before its last step.
pub fn say(line: impl std::fmt::Display) {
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

/// While this lives, closing the lid, the power button and sleep do nothing: the computer must not
/// stop while a disk is written. Holding the power button still turns it off; that is the hardware.
/// The lock is held by a small process that ends when this side of its pipe closes, so it also goes
/// away if the installer is killed.
pub struct Awake(std::process::Child);

impl Awake {
    /// None when the lock can't be had. The install goes on then, and the window asks for care.
    pub fn hold(prog: &str) -> Option<Awake> {
        use std::io::BufRead;
        // The low-level locks: logind ignores a plain "sleep" lock when the lid closes.
        let args = ["--what=sleep:idle:handle-lid-switch:handle-power-key", "--mode=block", "--who=Install Nizho", "--why=The disk is being written", "sh", "-c", "echo held; exec cat"];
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
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not start {prog}: {e}"))?;
    Ok(Output {
        ok: out.status.success(),
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

/// Like `capture`, with extra environment variables. Their values never reach the log: this is
/// how a PIN is handed to systemd-cryptenroll ($NEWPIN).
pub fn capture_env(prog: &str, args: &[&str], env: &[(&str, &str)]) -> Result<Output, String> {
    log(&format!("$ {} {} {}", env.iter().map(|(k, _)| format!("{k}=…")).collect::<Vec<_>>().join(" "), prog, args.join(" ")));
    let out = Command::new(prog)
        .args(args)
        .envs(env.iter().copied())
        .stdin(Stdio::null())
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
    format!("{prog} failed (exit {}): {}", o.code.map(|c| c.to_string()).unwrap_or_else(|| "signal".into()), o.stderr.trim())
}

/// Runs a program and returns its standard output, or an error naming the program and its message.
pub fn stdout(prog: &str, args: &[&str]) -> Result<String, String> {
    let o = capture(prog, args)?;
    if o.ok {
        Ok(o.stdout)
    } else {
        Err(format!(
            "{prog} failed (exit {}): {}",
            o.code.map(|c| c.to_string()).unwrap_or_else(|| "signal".into()),
            o.stderr.trim()
        ))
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
        .stdin(Stdio::null())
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
            eprintln!("{l}");
        }
        let mut said = lines[lines.len().saturating_sub(SAID)..].join("\n");
        if !said.is_empty() {
            said.push('\n');
        }
        Err(format!("{said}{prog} failed (exit {}). The details are in the install log.", status.code().map_or("signal".into(), |c| c.to_string())))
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
        for part in ["sleep", "idle", "handle-lid-switch", "handle-power-key", "--mode=block"] {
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
