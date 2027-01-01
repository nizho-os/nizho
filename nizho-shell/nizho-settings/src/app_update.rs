//! Automatic app updates: the "Update apps automatically" switch and the last-result line.
//! `/usr/libexec/nizho-app-update` reads the setting file and writes the record (see that script).
//! This file only reads the record and decides what the rows say.

use std::path::PathBuf;

pub const ROW_TITLE: &str = "Update apps automatically";
pub const ROW_SUBTITLE: &str = "Once a day on mains power, not on a metered network. Some updates wait for you in App Library.";
pub const WAITS_TITLE: &str = "Which app updates wait";
pub const WAITS: &str = "Updates that change an app's permissions in any way, and apps whose source lists them as end of life, are not installed automatically. Update apps in App Library installs them. An open app gets its new version the next time it starts.";
pub const ERROR_TEXT: &str = "Couldn't change this.";
pub const NEVER_RAN: &str = "No check yet.";

/// What the last run did, as the script wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Updated,
    Held,
    UpdatedHeld,
    Nothing,
    Battery,
    Metered,
    Offline,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub time: i64,
    pub outcome: Outcome,
    pub count: u32,
    pub held: u32,
    pub apps: Vec<String>,
    /// Sources (Flatpak remotes) that gave no update list on this run.
    pub no_list: Vec<String>,
    /// Sources whose update failed on this run.
    pub update_failed: Vec<String>,
}

/// Source names as the script wrote them, comma separated. Only the characters a remote name may have are kept.
fn sources(v: &str) -> Vec<String> {
    v.split(',')
        .map(|a| a.trim().chars().filter(|c| c.is_ascii_alphanumeric() || "_.-".contains(*c)).collect::<String>())
        .filter(|a| !a.is_empty())
        .collect()
}

/// Reads the script's `key=value` lines. A record without a valid time or result is ignored.
pub fn parse_record(text: &str) -> Option<Record> {
    let (mut time, mut outcome, mut count, mut held, mut apps) = (None, None, 0u32, 0u32, Vec::new());
    let (mut no_list, mut update_failed) = (Vec::new(), Vec::new());
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k {
            "time" => time = v.trim().parse::<i64>().ok(),
            "result" => {
                outcome = match v.trim() {
                    "updated" => Some(Outcome::Updated),
                    "held" => Some(Outcome::Held),
                    "updated+held" => Some(Outcome::UpdatedHeld),
                    "nothing" => Some(Outcome::Nothing),
                    "battery" => Some(Outcome::Battery),
                    "metered" => Some(Outcome::Metered),
                    "offline" => Some(Outcome::Offline),
                    "failed" => Some(Outcome::Failed),
                    _ => None,
                }
            }
            "count" => count = v.trim().parse().unwrap_or(0),
            "held" => held = v.trim().parse().unwrap_or(0),
            "apps" => apps = v.split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect(),
            "no_list" => no_list = sources(v),
            "update_failed" => update_failed = sources(v),
            _ => {}
        }
    }
    Some(Record { time: time?, outcome: outcome?, count, held, apps, no_list, update_failed })
}

/// "Last check 20 Dec 14:05: 3 apps updated". `when` is the time already formatted for the user.
pub fn last_line(r: &Record, when: &str) -> String {
    let apps = |n: u32| if n == 1 { "1 app".to_string() } else { format!("{n} apps") };
    let waiting = |n: u32| format!("{} waiting for you in App Library", n);
    let what = match r.outcome {
        Outcome::Updated => format!("{} updated", apps(r.count)),
        Outcome::Held => format!("{} waiting for you in App Library", apps(r.held)),
        Outcome::UpdatedHeld => format!("{} updated, {}", apps(r.count), waiting(r.held)),
        Outcome::Nothing => "nothing to update".to_string(),
        Outcome::Battery => "skipped, on battery".to_string(),
        Outcome::Metered => "skipped, metered connection".to_string(),
        Outcome::Offline => "skipped, no network".to_string(),
        Outcome::Failed => "failed".to_string(),
    };
    format!("Last check {when}: {what}{}", source_words(r))
}

/// "; no update list from flathub-beta" and "; update from fedora failed", or nothing.
pub fn source_words(r: &Record) -> String {
    let mut out = String::new();
    if !r.no_list.is_empty() {
        out.push_str(&format!("; no update list from {}", r.no_list.join(", ")));
    }
    if !r.update_failed.is_empty() {
        out.push_str(&format!("; update from {} failed", r.update_failed.join(", ")));
    }
    out
}

/// The setting file holds `auto=off` when the switch is off; a missing file means on.
pub fn is_enabled(conf: &str) -> bool {
    !conf.lines().any(|l| l.trim() == "auto=off")
}

pub fn conf_text(on: bool) -> &'static str {
    if on { "auto=on\n" } else { "auto=off\n" }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn dir(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var).filter(|v| !v.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => home().join(fallback),
    }
}

pub fn conf_path() -> PathBuf {
    dir("XDG_CONFIG_HOME", ".config").join("nizho/app-update.conf")
}

pub fn state_path() -> PathBuf {
    dir("XDG_STATE_HOME", ".local/state").join("nizho/app-update")
}

pub fn enabled() -> bool {
    std::fs::read_to_string(conf_path()).map(|t| is_enabled(&t)).unwrap_or(true)
}

pub fn set_enabled(on: bool) -> bool {
    let p = conf_path();
    p.parent().map(std::fs::create_dir_all);
    std::fs::write(p, conf_text(on)).is_ok()
}

pub fn read_record() -> Option<Record> {
    parse_record(&std::fs::read_to_string(state_path()).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(text: &str) -> Record {
        parse_record(text).expect("record")
    }

    #[test]
    fn updated_names_and_counts() {
        let r = rec("time=1800000000\nresult=updated\ncount=2\napps=Firefox,VLC\n");
        assert_eq!(r.apps, ["Firefox", "VLC"]);
        assert_eq!(last_line(&r, "20 Dec 14:05"), "Last check 20 Dec 14:05: 2 apps updated");
    }

    #[test]
    fn held_updates_are_counted_without_names() {
        let both = rec("time=1\nresult=updated+held\ncount=3\nheld=1\napps=A,B,C\nheld_apps=Secret App\n");
        assert_eq!(
            last_line(&both, "20 Dec 14:05"),
            "Last check 20 Dec 14:05: 3 apps updated, 1 waiting for you in App Library"
        );
        assert!(!last_line(&both, "x").contains("Secret"));
        let only = rec("time=1\nresult=held\ncount=0\nheld=2\napps=\nheld_apps=A,B\n");
        assert_eq!(last_line(&only, "20 Dec 14:05"), "Last check 20 Dec 14:05: 2 apps waiting for you in App Library");
    }

    #[test]
    fn one_app_is_singular() {
        let r = rec("time=1\nresult=updated\ncount=1\napps=VLC\n");
        assert_eq!(last_line(&r, "20 Dec 14:05"), "Last check 20 Dec 14:05: 1 app updated");
    }

    #[test]
    fn every_outcome_has_its_words() {
        let words = [
            ("nothing", "nothing to update"),
            ("battery", "skipped, on battery"),
            ("metered", "skipped, metered connection"),
            ("offline", "skipped, no network"),
            ("failed", "failed"),
        ];
        for (code, text) in words {
            let r = rec(&format!("time=1\nresult={code}\ncount=0\napps=\n"));
            assert_eq!(last_line(&r, "20 Dec 14:05"), format!("Last check 20 Dec 14:05: {text}"));
        }
    }

    #[test]
    fn a_source_that_did_not_answer_is_named() {
        let r = rec("time=1\nresult=updated\ncount=1\napps=VLC\nno_list=flathub-beta\nupdate_failed=\n");
        assert_eq!(last_line(&r, "20 Dec 14:05"), "Last check 20 Dec 14:05: 1 app updated; no update list from flathub-beta");
        let r = rec("time=1\nresult=failed\ncount=0\napps=\nno_list=flathub,beta\n");
        assert_eq!(last_line(&r, "20 Dec 14:05"), "Last check 20 Dec 14:05: failed; no update list from flathub, beta");
        let r = rec("time=1\nresult=updated\ncount=2\napps=A,B\nno_list=\nupdate_failed=fedora\n");
        assert_eq!(last_line(&r, "20 Dec 14:05"), "Last check 20 Dec 14:05: 2 apps updated; update from fedora failed");
        let r = rec("time=1\nresult=nothing\ncount=0\napps=\nno_list=a\nupdate_failed=b\n");
        assert_eq!(last_line(&r, "x"), "Last check x: nothing to update; no update list from a; update from b failed");
    }

    #[test]
    fn source_names_keep_only_name_characters() {
        let r = rec("time=1\nresult=nothing\nno_list=fl at<b>hub\u{202e},,\n");
        assert_eq!(r.no_list, ["flatbhub"]);
        let old = rec("time=1\nresult=nothing\ncount=0\napps=\n");
        assert!(old.no_list.is_empty() && old.update_failed.is_empty());
        assert_eq!(last_line(&old, "x"), "Last check x: nothing to update");
    }

    #[test]
    fn bad_records_are_ignored() {
        assert!(parse_record("").is_none());
        assert!(parse_record("result=updated\ncount=1\n").is_none());
        assert!(parse_record("time=abc\nresult=updated\n").is_none());
        assert!(parse_record("time=1\nresult=exploded\n").is_none());
    }

    #[test]
    fn setting_defaults_to_on() {
        assert!(is_enabled(""));
        assert!(is_enabled("auto=on\n"));
        assert!(is_enabled("something=else\n"));
        assert!(!is_enabled("auto=off\n"));
        assert!(is_enabled(conf_text(true)));
        assert!(!is_enabled(conf_text(false)));
    }

    #[test]
    fn wording_follows_the_rules() {
        assert_eq!(ROW_TITLE, "Update apps automatically");
        assert_eq!(
            ROW_SUBTITLE,
            "Once a day on mains power, not on a metered network. Some updates wait for you in App Library."
        );
        for banned in ["secure", "safe", "protect", "verified", "100", "anonymous", "Capsule"] {
            assert!(!ROW_SUBTITLE.to_lowercase().contains(&banned.to_lowercase()) && !WAITS.to_lowercase().contains(&banned.to_lowercase()), "{banned}");
        }
    }
}
