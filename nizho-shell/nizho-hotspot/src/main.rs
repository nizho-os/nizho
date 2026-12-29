//! nizho-hotspot: started by the session bus for org.nizho.Hotspot; exits when the hotspot is off.

use nizho_hotspot::clock::{BootClock, Clock};
use nizho_hotspot::devices::{parse_joined, rules_held, Joined};
use nizho_hotspot::run::run_limited;
use nizho_hotspot::service::{run, Deps};
use std::sync::Arc;
use std::time::Duration;

const HELPER: &str = "/usr/libexec/nizho-hotspot-devices";
const BLOCKED: &str = "/etc/nizho/hotspot-blocked";
const HELD: &str = "/run/nizho-hotspot-held";
/// The helper ends itself after 30 seconds; this is a little more.
const HELPER_LIMIT: Duration = Duration::from_secs(35);

/// Devices that passed the password on that card, from the kernel's list (no root needed to read it).
fn joined(interface: &str) -> Option<Vec<Joined>> {
    let plain = !interface.is_empty() && interface.len() <= 15
        && interface.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')) && !interface.starts_with(['-', '.']);
    if !plain { return None; }
    let (code, out) = run_limited("/usr/sbin/iw", &["dev", interface, "station", "dump"], true, Duration::from_secs(10))?;
    (code == 0).then(|| parse_joined(&out))
}

/// 0: done. 4: the traffic rules are loaded and the deny list is not; still a start.
fn apply() -> bool {
    matches!(run_limited("/usr/bin/pkexec", &[HELPER, "apply"], false, HELPER_LIMIT), Some((0, _)) | Some((4, _)))
}

/// `names`, `block MAC` or `unblock MAC`, and what it printed.
fn helper(args: &[&str]) -> Option<(i32, String)> {
    let mut all = vec![HELPER];
    all.extend(args);
    let (code, out) = run_limited("/usr/bin/pkexec", &all, true, HELPER_LIMIT)?;
    // pkexec ends with 127 for a refusal, and also when the helper is not there: then nobody refused.
    if code == 127 && !std::path::Path::new(HELPER).exists() { return None; }
    Some((code, String::from_utf8_lossy(&out).into_owned()))
}

/// The login name of this account, from the account database (never from the environment).
fn login_name() -> Option<String> {
    let mut buf = vec![0 as libc::c_char; 16384];
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: the buffers are valid for the call and `found` points into them afterwards.
    let rc = unsafe { libc::getpwuid_r(libc::getuid(), &mut entry, buf.as_mut_ptr(), buf.len(), &mut found) };
    if rc != 0 || found.is_null() { return None; }
    let name = unsafe { std::ffi::CStr::from_ptr(entry.pw_name) }.to_str().ok()?.to_string();
    let plain = !name.is_empty() && name.len() <= 64 && !name.contains(':') && !name.chars().any(char::is_control);
    plain.then_some(name)
}

fn main() -> std::process::ExitCode {
    // This program holds the hotspot password: no crash dump of it is written.
    // SAFETY: plain system calls with constant arguments.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
        libc::setrlimit(libc::RLIMIT_CORE, &libc::rlimit { rlim_cur: 0, rlim_max: 0 });
    }
    if std::env::args_os().len() != 1 {
        eprintln!("nizho-hotspot takes no arguments; it is started by the session bus for org.nizho.Hotspot");
        return 2.into();
    }
    let Some(config) = nizho_hotspot::config::default_path() else {
        eprintln!("nizho-hotspot: no home folder to keep the hotspot settings in");
        return 1.into();
    };
    let Some(user) = login_name() else {
        eprintln!("nizho-hotspot: {}", nizho_hotspot::Error::NoUser);
        return 1.into();
    };
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(r) => r,
        Err(_) => return 1.into(),
    };
    let result = runtime.block_on(async {
        let session = zbus::Connection::session().await.map_err(|_| nizho_hotspot::Error::Bus("the session bus"))?;
        let system = zbus::Connection::system().await.map_err(|_| nizho_hotspot::Error::Bus("the system bus"))?;
        run(session, system, Deps {
            clock: BootClock, joined: Arc::new(joined), helper: Arc::new(helper), apply: Arc::new(apply),
            book: config.with_file_name("hotspot-devices"), config, user,
            blocked: BLOCKED.into(), held: Arc::new(|| rules_held(HELD.as_ref(), BootClock.now())), exit_after: Duration::from_secs(5),
        }).await
    });
    match result {
        Ok(()) => 0.into(),
        Err(e) => { eprintln!("nizho-hotspot: {e}"); 1.into() }
    }
}
