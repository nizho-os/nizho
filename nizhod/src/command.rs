use std::process::Output;
use std::time::Duration;

use crate::error::NizhodError;

/// Bound external helpers and propagate unsuccessful exits. Dropping a timed-out
/// future kills its direct child rather than leaving a stuck helper behind.
pub async fn run(program: &str, args: &[&str]) -> Result<Output, NizhodError> {
    run_with_timeout(program, args, Duration::from_secs(5)).await
}

/// For helpers that are slow right after boot (firewall-cmd waits on firewalld,
/// which can take several seconds on a slow USB stick). Stays under the 15 s
/// the reconcile loop allows for one control.
pub async fn run_patient(program: &str, args: &[&str]) -> Result<Output, NizhodError> {
    run_with_timeout(program, args, Duration::from_secs(12)).await
}

/// Like `run`, with the caller's own limit.
pub async fn run_within(program: &str, args: &[&str], limit: Duration) -> Result<Output, NizhodError> {
    run_with_timeout(program, args, limit).await
}

async fn run_with_timeout(program: &str, args: &[&str], limit: Duration) -> Result<Output, NizhodError> {
    let output = run_any_exit(program, args, limit).await?;
    if !output.status.success() {
        return Err(NizhodError::Enforce(format!("{program} exited with {}", output.status)));
    }
    Ok(output)
}

/// For a helper whose error text says what happened: any exit is an answer.
pub async fn run_any_exit(program: &str, args: &[&str], limit: Duration) -> Result<Output, NizhodError> {
    let mut child = tokio::process::Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .env("SYSTEMD_COLORS", "0")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let answer = async {
        let (stdout, stderr) = tokio::try_join!(read_some(out), read_some(err))?;
        Ok::<_, std::io::Error>(Output { status: child.wait().await?, stdout, stderr })
    };
    Ok(tokio::time::timeout(limit, answer).await.map_err(|_| NizhodError::Enforce(format!("{program} timed out")))??)
}

/// No helper has this much to say. One that never stops printing must not fill the memory until its time is up.
const LONGEST: u64 = 4 << 20;

async fn read_some(from: Option<impl tokio::io::AsyncRead + Unpin>) -> std::io::Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let mut all = Vec::new();
    if let Some(from) = from { from.take(LONGEST + 1).read_to_end(&mut all).await?; }
    if all.len() as u64 > LONGEST { return Err(std::io::Error::other("the answer is too long")); }
    Ok(all)
}

/// Writes a program for a test to run. A child process writes it: a file this process has open for
/// writing can still be open in a child that another test starts at that moment, and running it then
/// fails as "text file busy".
#[cfg(test)]
pub fn write_program(path: &std::path::Path, text: &str) {
    use std::io::Write;
    let mut child = std::process::Command::new("sh")
        .args(["-c", "umask 077 && cat > \"$1\" && chmod 700 \"$1\"", "sh"]).arg(path)
        .stdin(std::process::Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_failed_commands_and_keeps_successful_output() {
        assert!(run("sh", &["-c", "exit 7"]).await.is_err());
        assert_eq!(run("printf", &["ok"]).await.unwrap().stdout, b"ok");
    }

    #[tokio::test]
    async fn patient_runner_still_returns_output_and_errors() {
        assert_eq!(run_patient("printf", &["ok"]).await.unwrap().stdout, b"ok");
        assert!(run_patient("sh", &["-c", "exit 3"]).await.is_err());
    }

    #[tokio::test]
    async fn a_failed_command_can_still_say_why() {
        let out = run_any_exit("sh", &["-c", "echo why >&2; exit 1"], Duration::from_secs(5)).await.unwrap();
        assert_eq!((out.stderr.as_slice(), out.status.success()), (&b"why\n"[..], false));
        assert!(run_any_exit("sleep", &["5"], Duration::from_millis(20)).await.is_err());
    }

    #[tokio::test]
    async fn times_out_a_stuck_child() {
        assert!(run_with_timeout("sleep", &["5"], Duration::from_millis(20)).await.is_err());
    }

    #[tokio::test]
    async fn a_helper_that_never_stops_printing_is_no_answer_and_fills_no_memory() {
        let t = std::time::Instant::now();
        let said = run("yes", &[]).await.unwrap_err().to_string();
        assert!(said.contains("too long"), "{said}");
        assert!(t.elapsed() < Duration::from_secs(4));
    }
}
