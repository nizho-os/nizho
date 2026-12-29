//! The phone link's logic for Settings: the firewall rule's state file, the privileged
//! helper call, and the words for each outcome. Nothing here touches the screen, so it
//! can be tested without one.
//!
//! Two things make the link work: KDE Connect's own program (the user daemon) and a
//! firewall rule that the helper `nizho-phone-link` opens and closes as root.

use std::process::{Command, Stdio};

const HELPER: &str = "/usr/libexec/nizho-phone-link";
const STATE: &str = "/etc/nizho/phone-link";

pub const OFF: &str = "Off. KDE Connect doesn't start by itself and its ports stay closed.";
pub const ON: &str = "On, on home networks only. Phones on a network you marked as home can connect to this \
computer. On any other network the ports stay closed, but devices there can still see that this computer runs \
KDE Connect. You still pair each phone yourself in the KDE Connect app.";
pub const ON_NO_HOME: &str = "On, but no network is marked as home, so KDE Connect's ports stay closed for now. \
To mark your home network, open it on the Wi-Fi page and turn on Home network.";
/// Shown before turning on (docs/HOME-NETWORKS-PLAN.md, Warnings).
pub const WARNING: &str = "Devices on your home network can see this computer and ask to pair. Pair only phones you own. \
A paired phone also sees what is playing, for a web page also its address, and can pause or skip it.";
pub const STOPPED_RULE_OPEN: &str = "KDE Connect is stopped, but the firewall rule is still open. \
Turn this off again to close it.";
pub const OFF_CANCELLED: &str = "Permission was not given, so the firewall rule is still open. \
Turn this off again to close it.";
pub const RUNNING_RULE_CLOSED: &str = "KDE Connect is running, but the firewall rule is closed, so phones on \
your network cannot reach this computer. Turn this off, then on again to open the rule.";
/// Closed by somebody while this is on (nizhod/src/enforcers/firewall.rs).
pub const ON_PORT_CLOSED: &str = "On, but the firewall's ports for it are closed on home networks, so phones there \
cannot reach this computer. Nizho leaves them closed.";
pub const ON_CANCELLED: &str = "Permission was not given, so phone linking stays off.";
pub const UNCHANGED: &str = "Permission was not given, so nothing changed.";
pub const DAEMON_FAILED: &str = "The firewall rule is open, but KDE Connect did not start. Open the KDE Connect \
app to start it, or turn this off to close the rule.";

/// How the privileged helper ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Done,
    /// Permission was not given: the prompt was closed (exit 126) or authorisation failed (127).
    Cancelled,
    /// The helper failed; the text is its own message.
    Failed(String),
}

/// What the file /etc/nizho/phone-link says: exactly `on` means allowed, anything else means off.
pub fn parse_state(text: &str) -> bool {
    text.trim() == "on"
}

fn state_path() -> String {
    std::env::var("NIZHO_PHONE_STATE").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| STATE.into())
}

/// Whether the firewall rule is open, read from the state file (no privilege needed).
pub fn rule_open() -> bool {
    std::fs::read_to_string(state_path()).map(|t| parse_state(&t)).unwrap_or(false)
}

/// The one place that runs the privileged helper: `pkexec /usr/libexec/nizho-phone-link on|off`.
/// Tests set NIZHO_PHONE_HELPER to a stand-in script, which then runs directly, without pkexec.
pub fn run_helper(arg: &str) -> Outcome {
    let mut cmd = match std::env::var("NIZHO_PHONE_HELPER").ok().filter(|s| !s.is_empty()) {
        Some(script) => {
            let mut c = Command::new(script);
            c.arg(arg);
            c
        }
        None => {
            let mut c = Command::new("pkexec");
            c.arg(HELPER).arg(arg);
            c
        }
    };
    match cmd.stdin(Stdio::null()).output() {
        Err(_) => Outcome::Failed("The phone link helper is not available on this system.".into()),
        Ok(out) => outcome_of(out.status.code(), &String::from_utf8_lossy(&out.stderr)),
    }
}

/// What is said when pkexec could not start the helper at all.
pub const NOT_STARTED: &str = "Nizho's helper is missing or could not be started.";

/// pkexec ends with 127 for a refused password, and also when the helper is not there or cannot be started.
/// Then nobody was asked, and it says so in one of these lines of its own (pkexec.c; they are not translated).
pub fn not_started(code: Option<i32>, stderr: &str) -> bool {
    code == Some(127) && stderr.lines().any(|l| ["Error accessing /", "Error executing /", "Cannot run program "].iter().any(|own| l.starts_with(own)))
}

pub fn outcome_of(code: Option<i32>, stderr: &str) -> Outcome {
    match code {
        Some(0) => Outcome::Done,
        Some(127) if not_started(code, stderr) => Outcome::Failed(NOT_STARTED.into()),
        Some(126) | Some(127) => Outcome::Cancelled,
        _ => {
            let msg = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("The helper did not finish.");
            // Each helper starts its messages with its own name ("nizho-phone-link: ...").
            let msg = msg.trim();
            let msg = match msg.split_once(": ") {
                Some((name, rest)) if name.starts_with("nizho-") && !name.contains(' ') => rest,
                _ => msg,
            };
            Outcome::Failed(msg.trim().to_string())
        }
    }
}

/// The switch is on when either part is running or open, so it never hides a part left behind.
pub fn switch_on(daemon_running: bool, rule_open: bool) -> bool {
    daemon_running || rule_open
}

/// The subtitle for what is true now.
pub fn subtitle(daemon_running: bool, rule_open: bool) -> &'static str {
    match (daemon_running, rule_open) {
        (true, true) => ON,
        (false, false) => OFF,
        (false, true) => STOPPED_RULE_OPEN,
        (true, false) => RUNNING_RULE_CLOSED,
    }
}

/// Turn the link on or off. `helper` runs the privileged helper with "on" or "off";
/// `daemon` starts (true) or stops (false) the user daemon and says whether that worked.
/// Returns a message to show instead of the state's own subtitle, or None.
pub fn apply(
    want: bool,
    helper: impl Fn(&str) -> Outcome,
    daemon: impl Fn(bool) -> bool,
) -> Option<String> {
    if want {
        match helper("on") {
            Outcome::Done => {}
            Outcome::Cancelled => return Some(ON_CANCELLED.into()),
            Outcome::Failed(e) => {
                return Some(format!("Couldn't open the firewall for KDE Connect: {e} Phone linking stays off."))
            }
        }
        if daemon(true) { None } else { Some(DAEMON_FAILED.into()) }
    } else {
        let stopped = daemon(false);
        match helper("off") {
            Outcome::Done => {
                if stopped { None } else { Some("The firewall rule is closed, but KDE Connect is still running. Open the KDE Connect app to quit it.".into()) }
            }
            // Without an open rule there is nothing left to close, and the subtitle says what is so.
            Outcome::Cancelled => rule_open().then(|| OFF_CANCELLED.into()),
            Outcome::Failed(e) => Some(format!(
                "Couldn't close the firewall rule: {e} KDE Connect is stopped. Turn this off again to close the rule."
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::Mutex;

    // Some tests point NIZHO_PHONE_HELPER and NIZHO_PHONE_STATE at stand-ins, so they cannot run side by side.
    static LOCK: Mutex<()> = Mutex::new(());

    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("nizho-phone-test-{}-{:?}", std::process::id(), std::thread::current().id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn fake(d: &Dir, script: &str) {
        let p = d.0.join("nizho-phone-link");
        crate::backup::stand_in(&p, &format!("#!/bin/sh\n{script}\n"));
        std::env::set_var("NIZHO_PHONE_HELPER", &p);
    }

    #[test]
    fn state_file_is_on_only_when_it_says_on() {
        assert!(parse_state("on\n"));
        assert!(parse_state("on"));
        assert!(!parse_state(""));
        assert!(!parse_state("off\n"));
        assert!(!parse_state("ON"));
        assert!(!parse_state("on please"));
        assert!(!parse_state("yes"));
    }

    #[test]
    fn rule_open_reads_the_state_file_and_defaults_to_closed() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dir::new();
        let f = d.0.join("phone-link");
        std::env::set_var("NIZHO_PHONE_STATE", &f);
        assert!(!rule_open(), "absent file means off");
        std::fs::write(&f, "on\n").unwrap();
        assert!(rule_open());
        std::fs::write(&f, "off\n").unwrap();
        assert!(!rule_open());
        std::env::remove_var("NIZHO_PHONE_STATE");
    }

    /// pkexec ends with 126 when the prompt is closed and with 127 for a wrong password or any error of its own.
    #[test]
    fn no_permission_is_not_called_cancelled() {
        for words in [ON_CANCELLED, OFF_CANCELLED, UNCHANGED] {
            assert!(words.starts_with("Permission was not given") && !words.contains("cancelled"), "{words}");
        }
    }

    #[test]
    fn exit_codes_map_to_outcomes() {
        assert_eq!(outcome_of(Some(0), ""), Outcome::Done);
        assert_eq!(outcome_of(Some(126), ""), Outcome::Cancelled);
        assert_eq!(outcome_of(Some(127), ""), Outcome::Cancelled);
        // What pkexec prints when no agent answers or the password is refused: permission was not given.
        assert_eq!(outcome_of(Some(127), "Error executing command as another user: Not authorized\n\nThis incident has been reported.\n"), Outcome::Cancelled);
        // What it prints when the helper is not there: nobody was asked, so nobody refused.
        for own in ["Error accessing /usr/libexec/nizho-phone-link: No such file or directory\n", "Error executing /usr/libexec/nizho-sign-in: Permission denied\n", "Cannot run program nizho-x: No such file or directory\n"] {
            assert_eq!(outcome_of(Some(127), own), Outcome::Failed("Nizho's helper is missing or could not be started.".into()), "{own}");
            assert_eq!(outcome_of(Some(126), own), Outcome::Cancelled, "only pkexec's own 127");
            assert_eq!(outcome_of(Some(1), own), Outcome::Failed(own.trim().into()));
        }
        assert_eq!(
            outcome_of(Some(1), "\nnizho-phone-link: could not write the rule\n"),
            Outcome::Failed("could not write the rule".into())
        );
        assert_eq!(outcome_of(Some(1), ""), Outcome::Failed("The helper did not finish.".into()));
        assert_eq!(outcome_of(Some(1), "nizho-home-network: not a connection id: x"), Outcome::Failed("not a connection id: x".into()));
        assert_eq!(outcome_of(Some(1), "Error: busy: try later"), Outcome::Failed("Error: busy: try later".into()));
        assert!(matches!(outcome_of(None, ""), Outcome::Failed(_)));
    }

    #[test]
    fn the_helper_runs_through_the_stand_in_and_reports_its_exit_code() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dir::new();
        fake(&d, r#"case "$1" in on) exit 0;; off) echo "nizho-phone-link: nft failed" >&2; exit 1;; *) exit 126;; esac"#);
        assert_eq!(run_helper("on"), Outcome::Done);
        assert_eq!(run_helper("off"), Outcome::Failed("nft failed".into()));
        assert_eq!(run_helper("status"), Outcome::Cancelled);
        std::env::remove_var("NIZHO_PHONE_HELPER");
    }

    #[test]
    fn the_switch_and_the_words_follow_what_is_true() {
        assert!(!switch_on(false, false));
        assert!(switch_on(true, true));
        assert!(switch_on(false, true), "a rule left open keeps the switch on");
        assert!(switch_on(true, false));
        assert_eq!(subtitle(false, false), "Off. KDE Connect doesn't start by itself and its ports stay closed.");
        assert!(subtitle(true, true).starts_with("On, on home networks only."));
        assert!(subtitle(true, true).ends_with("pair each phone yourself in the KDE Connect app."));
        assert_eq!(
            subtitle(false, true),
            "KDE Connect is stopped, but the firewall rule is still open. Turn this off again to close it."
        );
        assert!(subtitle(true, false).contains("firewall rule is closed"));
        // Shown before the switch goes on: what a phone gets to see belongs there.
        assert!(WARNING.ends_with("A paired phone also sees what is playing, for a web page also its address, and can pause or skip it."));
    }

    #[test]
    fn turning_on_asks_for_the_rule_first_and_changes_nothing_else_if_refused() {
        for refused in [Outcome::Cancelled, Outcome::Failed("no".into())] {
            let calls = RefCell::new(Vec::new());
            let msg = apply(true, |a| { calls.borrow_mut().push(format!("helper {a}")); refused.clone() }, |on| { calls.borrow_mut().push(format!("daemon {on}")); true });
            assert_eq!(*calls.borrow(), vec!["helper on".to_string()], "the daemon must not start");
            assert!(msg.unwrap().contains("stays off"));
        }
        let calls = RefCell::new(Vec::new());
        let msg = apply(true, |a| { calls.borrow_mut().push(format!("helper {a}")); Outcome::Done }, |on| { calls.borrow_mut().push(format!("daemon {on}")); true });
        assert_eq!(*calls.borrow(), vec!["helper on".to_string(), "daemon true".to_string()]);
        assert_eq!(msg, None);
        assert_eq!(apply(true, |_| Outcome::Done, |_| false), Some(DAEMON_FAILED.to_string()));
    }

    #[test]
    fn turning_off_stops_the_daemon_first_then_closes_the_rule() {
        let calls = RefCell::new(Vec::new());
        let msg = apply(false, |a| { calls.borrow_mut().push(format!("helper {a}")); Outcome::Done }, |on| { calls.borrow_mut().push(format!("daemon {on}")); true });
        assert_eq!(*calls.borrow(), vec!["daemon false".to_string(), "helper off".to_string()]);
        assert_eq!(msg, None);
    }

    #[test]
    fn a_cancelled_prompt_on_off_is_said_only_while_the_rule_is_open() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dir::new();
        let state = d.0.join("phone-link");
        std::env::set_var("NIZHO_PHONE_STATE", &state);
        std::fs::write(&state, "on\n").unwrap();
        let msg = apply(false, |_| Outcome::Cancelled, |_| true);
        assert_eq!(msg.as_deref(), Some("Permission was not given, so the firewall rule is still open. Turn this off again to close it."));
        // KDE Connect ran without the rule: there is no open rule to speak of.
        std::fs::write(&state, "off\n").unwrap();
        assert_eq!(apply(false, |_| Outcome::Cancelled, |_| true), None);
        std::env::remove_var("NIZHO_PHONE_STATE");
        // daemon stopped, rule still open:
        assert!(switch_on(false, true));
        assert_eq!(subtitle(false, true), STOPPED_RULE_OPEN);
        let failed = apply(false, |_| Outcome::Failed("busy.".into()), |_| true).unwrap();
        assert!(failed.contains("busy.") && failed.contains("Turn this off again"));
    }
}

#[cfg(test)]
mod where_to_go {
    #[test]
    fn the_line_names_the_place_that_exists() {
        assert!(super::ON_NO_HOME.ends_with("To mark your home network, open it on the Wi-Fi page and turn on Home network."), "{}", super::ON_NO_HOME);
    }
}
