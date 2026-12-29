//! What the Updates window asks the root helper to do, and how it words what came back. Kept free of
//! GTK and other crates, so it is tested with rustc alone as well.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operation {
    Check,
    Upgrade,
    /// Download the version that did not finish starting, because the user asked for it.
    Retry,
    /// From now on start the earlier version. The helper does nothing when that is already set.
    Rollback,
    /// The same request, where the earlier version is the one in use (after "Previous version" in the start menu).
    Keep,
    /// Take the version the person went back from again.
    Again,
    /// The same request before the restart, where that version is still the one in use.
    KeepLeft,
}

/// The helper pkexec runs as root. polkit asks for an administrator's password to go back and to download a version
/// that did not finish starting; for checking and downloading only of someone who is not signed in at the computer (system/polkit/org.nizho.update.policy).
pub const HELPER: &str = "/usr/libexec/nizho-upgrade";

/// The line the helper prints when the only newer version is the one that did not finish starting.
pub const HELD: &str = "nizho-upgrade: held the version that did not finish starting";

/// The line the helper prints when the only newer version is the one the person went back from.
pub const HELD_LEFT: &str = "nizho-upgrade: held the version you went back from";

/// How the helper's line begins when the version offered was built before the one in use. The version and why follow.
pub const OLDER: &str = "nizho-upgrade: an older version is offered";
/// The line the helper prints when bootc found the version that is in use already.
pub const IN_USE: &str = "nizho-upgrade: the version offered is the one in use";
/// The lines the helper prints when the downloaded version was taken back: it is removed, or that did not work.
pub const TAKEN_BACK: &str = "nizho-upgrade: the version waiting for the restart is not offered any more. It is taken away.";
pub const STILL_WAITS: &str = "nizho-upgrade: it could not be taken away. It starts at the next restart.";
/// The lines the helper prints after `rollback` and `again`: the version in use was kept, the left one was chosen
/// again, or it was already as asked.
pub const KEPT: &str = "nizho-upgrade: the version in use starts from now on";
pub const AGAIN: &str = "nizho-upgrade: the version you went back from starts after the next restart";
pub const NOTHING_CHANGED: &str = "nizho-upgrade: nothing was changed.";

/// The line it adds when the version that was left is held back from now on.
pub const NOW_HELD: &str = "nizho-upgrade: held back the version you went back from, until a newer one comes";

/// The line the helper prints when the same work was started before and has not ended.
pub const BUSY: &str = "nizho-upgrade: this is already running";

/// The line the helper prints when everything is downloaded and bootc puts the new version together from it.
pub const READY: &str = "nizho-upgrade: downloaded, now getting it ready";

/// What the window says from that line on.
pub const GETTING_READY: &str = "Downloaded. Now getting it ready. This can take several minutes.";

/// How long it has been working, under the line above; nothing in the first minute.
pub fn so_far(seconds: u64) -> String {
    match seconds / 60 {
        0 => String::new(),
        1 => "Still working, 1 minute so far".into(),
        minutes => format!("Still working, {minutes} minutes so far"),
    }
}

/// The filesystem that holds every system version: the ostree repository is /sysroot/ostree/repo and
/// bootc's image store is under /sysroot/ostree/bootc. Nizho installs with no separate /var or /home
/// partition (system/installer/config.toml), so this is also the disk the user's files are on.
pub const SYSTEM_STORE: &str = "/sysroot";

/// Free space asked for on SYSTEM_STORE before a download starts: 3 GiB. A heuristic, not a
/// guarantee. bootc fetches only the layers that changed and Nizho has not measured the largest
/// update, so a download can still run out above this and a small one could have fitted below it.
/// It exists to refuse the clear case (a nearly full disk) before bootc fails part way through.
pub const MIN_FREE_FOR_UPDATE: u64 = 3 * 1024 * 1024 * 1024;

/// Why this operation should not start, or None to go ahead. Only a download is ever refused:
/// checking fetches metadata only, and going back to the previous version must never be blocked.
/// Unknown free space (None) is not a reason to refuse.
pub fn space_refusal(operation: Operation, free_bytes: Option<u64>) -> Option<String> {
    let free = match (operation, free_bytes) {
        (Operation::Upgrade | Operation::Retry, Some(free)) if free < MIN_FREE_FOR_UPDATE => free,
        _ => return None,
    };
    const GIB: f64 = (1024 * 1024 * 1024) as f64;
    // Round down, so the message never shows the minimum itself as the free amount.
    let shown = (free as f64 / GIB * 10.0).floor() / 10.0;
    Some(format!(
        "Not enough free disk space to download an update. This computer has {shown:.1} GB free and \
         Nizho asks for at least {:.0} GB before it starts. Free some space, then try again. Nothing \
         was downloaded.",
        MIN_FREE_FOR_UPDATE as f64 / GIB
    ))
}

impl Operation {
    /// The whole command. The arguments are fixed words, never text from the user.
    pub fn argv(self) -> Vec<&'static str> {
        let args: &[&str] = match self {
            Self::Check => &["check"],
            Self::Upgrade => &["upgrade"],
            Self::Retry => &["retry"],
            Self::Rollback | Self::Keep => &["rollback"],
            Self::Again | Self::KeepLeft => &["again"],
        };
        ["pkexec", HELPER].iter().chain(args).copied().collect()
    }

    /// The line shown while it runs.
    pub fn working(self) -> &'static str {
        match self {
            Self::Check => "Checking for a newer version…",
            // True for the whole time: with packages the user added, nothing tells when the download is finished.
            Self::Upgrade | Self::Retry => "Downloading and getting it ready. This can take several minutes.",
            Self::Rollback => "Selecting the previous version…",
            Self::Keep | Self::KeepLeft => "Keeping this version…",
            // It is a download only when that version is no longer on this computer.
            Self::Again => "Selecting that version…",
        }
    }
}

const DOWNLOADED: &str = "Downloaded. It takes over when you restart.";
const WENT_BACK: &str = "The previous version starts after the next restart. Files in your home folder stay as they are now.";
const KEPT_THIS: &str = "This version starts from now on.";
const KEPT_AND_HELD: &str = "This version starts from now on. The other one is held back until a newer one comes.";
const USED_AGAIN: &str = "That version starts after the next restart, with the sign-in password it had when you last used it.";
const ALREADY_SET: &str = "Nothing was changed: that is already set.";

/// What the published status has to show before the finished sentence may be said.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Confirm {
    /// A downloaded version waiting for a restart.
    Staged,
    /// The other version on this computer selected for the next restart.
    RollbackQueued,
    /// The version in use is the one that starts.
    RunningStarts,
}

impl Confirm {
    pub fn shown_by(self, restart_needed: bool, rollback_queued: bool) -> bool {
        match self {
            Self::Staged => restart_needed,
            Self::RollbackQueued => rollback_queued,
            Self::RunningStarts => !rollback_queued,
        }
    }
}

/// Some if the result claims a change that the list in the window has to show as well.
pub fn to_confirm(operation: Operation, code: Option<i32>, output: &str) -> Option<Confirm> {
    match outcome(operation, code, output) {
        DOWNLOADED => Some(Confirm::Staged),
        WENT_BACK | USED_AGAIN => Some(Confirm::RollbackQueued),
        KEPT_THIS | KEPT_AND_HELD => Some(Confirm::RunningStarts),
        _ => None,
    }
}

/// How long the window waits for the status to be published again.
pub const CONFIRM_SECONDS: u32 = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Wait,
    Done,
    GiveUp,
}

/// `published_again`: the status file has changed since before the operation. `shown`: it shows the change.
pub fn confirm_step(published_again: bool, shown: bool, waited_seconds: u32) -> Step {
    if published_again && shown {
        Step::Done
    } else if waited_seconds >= CONFIRM_SECONDS {
        Step::GiveUp
    } else {
        Step::Wait
    }
}

pub const CONFIRMING: &str = "Finishing…";
pub const UNCONFIRMED: &str = "The work ended without an error, but the new status has not arrived. Open Updates again in a few minutes.";

const NEWER: &str = "An update is available. Choose Download update.";
const NOT_FOUND: &str = "No newer version was found.";
const NOT_DOWNLOADED: &str = "There is no newer version to download.";
const ALREADY_HERE: &str = "There is nothing newer than the version already downloaded. It takes over when you restart.";

/// "Nothing newer" would sound wrong next to a downloaded version that waits for a restart.
pub fn with_waiting(result: &'static str, waiting: bool) -> &'static str {
    if waiting && [NOT_FOUND, NOT_DOWNLOADED].contains(&result) { ALREADY_HERE } else { result }
}

/// An older version is not called an update: the helper's own sentence comes first.
pub fn with_older(result: &str, output: &str) -> String {
    let said = output.lines().find_map(|line| line.strip_prefix(OLDER)).map(|rest| format!("An older version is offered{rest}"));
    match (said, result) {
        (Some(said), NEWER) => format!("{said} Choose Download update to get it."),
        (Some(said), DOWNLOADED) => format!("{said} It is downloaded and takes over when you restart."),
        _ => result.into(),
    }
}
/// For bootc nothing is new when it has downloaded that version before, also when it was not applied at the restart.
pub fn with_lost(result: String, lost: bool) -> String {
    if lost && result == NOT_FOUND { nizho_update::status::LOST.into() } else { result }
}
/// Whether this ending said that there is something newer to download.
pub fn offers_update(result: &str) -> bool {
    result == NEWER
}

/// What to tell the user when it ends. `code` is None if the helper was stopped by a signal.
pub fn outcome(operation: Operation, code: Option<i32>, output: &str) -> &'static str {
    let low = output.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    // 77 is rpm-ostree's "nothing newer".
    if matches!(code, Some(0 | 77)) {
        let nothing = code == Some(77) || has(&["no changes in", "no update available", "no updates available", "no upgrade available"]);
        // What the helper says it did counts, not which button was pressed: the state can have changed in between.
        let version_chosen = !matches!(operation, Operation::Check | Operation::Upgrade | Operation::Retry);
        return match operation {
            _ if version_chosen && output.contains(NOTHING_CHANGED) => ALREADY_SET,
            _ if version_chosen && output.contains(KEPT) && output.contains(NOW_HELD) => KEPT_AND_HELD,
            _ if version_chosen && output.contains(KEPT) => KEPT_THIS,
            _ if version_chosen && output.contains(AGAIN) => USED_AGAIN,
            Operation::Rollback | Operation::Keep => WENT_BACK,
            _ if output.contains(TAKEN_BACK) => "The downloaded version was taken back, so it was removed. You keep the version in use.",
            _ if output.contains(HELD_LEFT) && operation == Operation::Check =>
                "The newest version is the one you went back from. A later one downloads as usual.",
            _ if output.contains(HELD_LEFT) => "Not downloaded: the only newer version is the one you went back from.",
            _ if output.contains(HELD) && operation == Operation::Check =>
                "The newest version is the one that did not finish starting. A later one downloads as usual.",
            _ if output.contains(HELD) => "Not downloaded: the only newer version is the one that did not finish starting.",
            Operation::Check if output.contains(IN_USE) => NOT_FOUND,
            Operation::Check if has(&["update available for", "availableupdate"]) => NEWER,
            Operation::Check if nothing => NOT_FOUND,
            Operation::Check => "The check finished. The details below show what it found.",
            _ if nothing => NOT_DOWNLOADED,
            _ => DOWNLOADED,
        };
    }
    // pkexec: 126 is a closed password window, 127 a refused or wrong password. It also ends with 127 when the
    // helper is not there or cannot be started; then nobody was asked, and it says so in a line of its own.
    if code == Some(127) && output.lines().any(|l| ["Error accessing /", "Error executing /", "Cannot run program "].iter().any(|own| l.starts_with(own))) {
        "Nothing was changed. Nizho's helper is missing or could not be started."
    } else if matches!(code, Some(126 | 127)) {
        "Nothing was changed. This needs an administrator's password."
    } else if output.contains(STILL_WAITS) {
        "The downloaded version was taken back, but it could not be removed. It starts at the next restart."
    } else if output.contains(BUSY) {
        "This is already running. Try again when it has finished."
    } else if has(&["no space left", "insufficient free space"]) {
        "There is not enough free disk space. Free some space, then try again."
    } else if has(&["no such host", "dial tcp", "connection refused", "connection reset", "network is unreachable",
                    "i/o timeout", "timed out", "name resolution", "could not resolve", "error sending request"]) {
        "Couldn't reach the update server. Check your internet connection, then try again."
    } else if has(&["signature"]) {
        "The new version's signature could not be checked, so it was not installed."
    } else {
        "It didn't work. The details below say why."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn only_a_check_that_found_something_offers_the_download() {
        let found = outcome(Operation::Check, Some(0), "Update available for: docker://example");
        assert!(offers_update(found), "{found}");
        assert!(!offers_update(outcome(Operation::Check, Some(0), "No changes in docker://example")));
        assert!(!offers_update(outcome(Operation::Upgrade, Some(0), "Queued for next boot")));
    }
    const ALL: [Operation; 7] = [Operation::Check, Operation::Upgrade, Operation::Retry, Operation::Rollback,
                                 Operation::Keep, Operation::Again, Operation::KeepLeft];

    #[test]
    fn every_action_goes_through_pkexec_and_the_one_helper() {
        for op in ALL {
            assert_eq!(&op.argv()[..2], ["pkexec", HELPER]);
        }
        assert_eq!(Operation::Check.argv()[2..], ["check"]);
        assert_eq!(Operation::Upgrade.argv()[2..], ["upgrade"]);
        assert_eq!(Operation::Retry.argv()[2..], ["retry"]);
        assert_eq!(Operation::Rollback.argv()[2..], ["rollback"]);
        assert_eq!(Operation::Keep.argv()[2..], ["rollback"]);
        assert_eq!(Operation::Again.argv()[2..], ["again"]);
        assert_eq!(Operation::KeepLeft.argv()[2..], ["again"]);
    }

    #[test]
    fn what_is_said_after_choosing_a_version_follows_what_the_helper_did() {
        let held = format!("Next boot: current deployment\n{KEPT}\n{NOW_HELD}. Updates shows it and can bring it back.\n");
        for op in [Operation::Keep, Operation::Rollback, Operation::KeepLeft] {
            assert_eq!(outcome(op, Some(0), &held), "This version starts from now on. The other one is held back until a newer one comes.");
            assert_eq!(outcome(op, Some(0), KEPT), "This version starts from now on.");
            assert_eq!(to_confirm(op, Some(0), KEPT), Some(Confirm::RunningStarts));
        }
        // Pressed or typed a second time: the helper changed nothing, and nothing is claimed.
        let twice = format!("{NOTHING_CHANGED} The previous version already starts after the next restart.");
        for op in [Operation::Rollback, Operation::Keep, Operation::Again, Operation::KeepLeft] {
            assert_eq!(outcome(op, Some(0), &twice), "Nothing was changed: that is already set.");
            assert_eq!(to_confirm(op, Some(0), &twice), None);
        }
        let again = outcome(Operation::Again, Some(0), AGAIN);
        assert_eq!(again, "That version starts after the next restart, with the sign-in password it had when you last used it.");
        assert_eq!(to_confirm(Operation::Again, Some(0), AGAIN), Some(Confirm::RollbackQueued));
        // No longer on this computer: it was downloaded.
        assert_eq!(to_confirm(Operation::Again, Some(0), "Queued for next boot"), Some(Confirm::Staged));
        assert_eq!(outcome(Operation::Rollback, Some(0), "Next boot: rollback deployment"),
            "The previous version starts after the next restart. Files in your home folder stay as they are now.");
        assert!(Confirm::RunningStarts.shown_by(false, false) && !Confirm::RunningStarts.shown_by(true, true));
    }

    #[test]
    fn a_check_says_when_the_only_newer_version_is_the_one_the_person_left() {
        let out = format!("Update available for: docker://x\n{HELD_LEFT}\n");
        assert_eq!(outcome(Operation::Check, Some(0), &out), "The newest version is the one you went back from. A later one downloads as usual.");
        assert!(!offers_update(outcome(Operation::Check, Some(0), &out)));
        assert_eq!(outcome(Operation::Upgrade, Some(0), HELD_LEFT), "Not downloaded: the only newer version is the one you went back from.");
    }

    #[test]
    fn a_downloaded_version_that_was_taken_back_is_not_said_to_take_over() {
        let gone = format!("No update available.\n{TAKEN_BACK}\n");
        // The published status can still show it as waiting.
        let said = with_waiting(outcome(Operation::Upgrade, Some(0), &gone), true);
        assert_eq!(said, "The downloaded version was taken back, so it was removed. You keep the version in use.");
        assert_eq!(outcome(Operation::Upgrade, Some(0), &format!("{HELD_LEFT}\n{TAKEN_BACK}\n")), said, "also when the one offered is held");
        assert_eq!(outcome(Operation::Upgrade, Some(1), &format!("{gone}{STILL_WAITS}\n")),
                   "The downloaded version was taken back, but it could not be removed. It starts at the next restart.");
    }
    #[test]
    fn bootc_refusing_for_lack_of_space_is_said_in_plain_words() {
        // check_disk_space_inner in bootc 1.17.6, before the download.
        let said = outcome(Operation::Upgrade, Some(1), "error: Upgrading: Insufficient free space for ghcr.io/nizho-os/nizho:latest (available: 1.2 GB required: 2.3 GB)");
        assert_eq!(said, "There is not enough free disk space. Free some space, then try again.");
    }
    #[test]
    fn an_older_version_is_offered_and_never_called_an_update() {
        let line = format!("{OLDER}: 44.14. This can happen when an update was taken back.");
        let end = |op, out: String| { let r = outcome(op, Some(0), &out); (offers_update(r), with_older(r, &out)) };
        let (offered, said) = end(Operation::Check, format!("Update available for: docker://x\n{line}\n"));
        assert!(offered);
        assert_eq!(said, "An older version is offered: 44.14. This can happen when an update was taken back. Choose Download update to get it.");
        let (_, said) = end(Operation::Upgrade, format!("Queued for next boot: x\n{line}\n"));
        assert_eq!(said, "An older version is offered: 44.14. This can happen when an update was taken back. It is downloaded and takes over when you restart.");
        assert_eq!(end(Operation::Check, "Update available for: docker://x\n".into()).1, NEWER);
        assert_eq!(end(Operation::Check, format!("Update available for: docker://x\n{IN_USE}\n")), (false, NOT_FOUND.into()));
        assert_eq!(with_lost(NOT_FOUND.into(), true), nizho_update::status::LOST);
        assert_eq!((with_lost(NOT_FOUND.into(), false), with_lost(DOWNLOADED.into(), true)), (NOT_FOUND.into(), DOWNLOADED.into()));
        assert_eq!(end(Operation::Check, format!("{HELD_LEFT}\n")).1, "The newest version is the one you went back from. A later one downloads as usual.");
    }
    #[test]
    fn a_download_is_refused_only_when_space_is_clearly_short() {
        assert_eq!(MIN_FREE_FOR_UPDATE, 3 * GIB);
        for op in [Operation::Upgrade, Operation::Retry] {
            assert!(space_refusal(op, Some(MIN_FREE_FOR_UPDATE)).is_none());
            assert!(space_refusal(op, Some(u64::MAX)).is_none());
            assert!(space_refusal(op, None).is_none());
        }
        let text = space_refusal(Operation::Upgrade, Some(MIN_FREE_FOR_UPDATE - 1)).unwrap();
        assert!(text.contains("2.9 GB free"), "{text}");
        assert!(text.contains("at least 3 GB"), "{text}");
        assert!(text.contains("Nothing was downloaded"), "{text}");
        assert!(space_refusal(Operation::Upgrade, Some(0)).unwrap().contains("0.0 GB free"));
    }

    #[test]
    fn going_back_and_checking_are_never_refused() {
        for free in [Some(0), Some(1), Some(MIN_FREE_FOR_UPDATE - 1), None] {
            for op in [Operation::Keep, Operation::Again, Operation::KeepLeft] {
                assert!(space_refusal(op, free).is_none());
            }
            assert!(space_refusal(Operation::Rollback, free).is_none());
            assert!(space_refusal(Operation::Check, free).is_none());
        }
        assert_eq!(SYSTEM_STORE, "/sysroot");
    }

    #[test]
    fn a_check_says_whether_there_is_something_newer() {
        let say = |out: &str| outcome(Operation::Check, Some(0), out);
        assert!(say("Update available for: docker://x\n  Version: 2\n").starts_with("An update is available"));
        assert_eq!(say("No changes in: docker://x\n"), "No newer version was found.");
        assert_eq!(outcome(Operation::Check, Some(77), ""), "No newer version was found.");
        assert!(say("something else").contains("details below"));
    }

    #[test]
    fn nothing_newer_is_said_differently_when_a_version_is_waiting() {
        for op in [Operation::Check, Operation::Upgrade] {
            let nothing = outcome(op, Some(0), "No changes in: docker://x\n");
            assert_eq!(with_waiting(nothing, false), nothing);
            assert!(with_waiting(nothing, true).contains("already downloaded"));
        }
        for other in [DOWNLOADED, WENT_BACK, NEWER, UNCONFIRMED] {
            assert_eq!(with_waiting(other, true), other);
        }
    }

    #[test]
    fn a_download_says_what_happened() {
        let say = |out: &str| outcome(Operation::Upgrade, Some(0), out);
        assert!(say("Queued for next boot: docker://x\n").starts_with("Downloaded."));
        assert!(say("No changes in: docker://x\n").contains("no newer version"));
        assert!(say(HELD).starts_with("Not downloaded"));
        assert!(outcome(Operation::Check, Some(0), HELD).starts_with("The newest version"));
    }

    /// What bootc 1.17.6 printed on a test computer on 26 December 2026, with the helper's own line in it.
    const REAL: &str = "layers already present: 123; layers needed: 6 (510.7\u{a0}MB)
nizho-upgrade: downloaded, now getting it ready
Deploying...done (29 seconds)
Pruned images: 2 (layers: 6, objsize: 136.5\u{a0}MB)
Queued for next boot: ghcr.io/nizho-os/nizho:candidate
  Version: 44.20261225.0
";

    #[test]
    fn only_the_helpers_line_says_that_the_download_is_finished() {
        let said: Vec<_> = REAL.lines().filter(|l| *l == READY).collect();
        assert_eq!(said.len(), 1);
        assert_eq!(GETTING_READY, "Downloaded. Now getting it ready. This can take several minutes.");
        assert!(outcome(Operation::Upgrade, Some(0), REAL).starts_with("Downloaded. It takes over"));
        assert!(outcome(Operation::Upgrade, Some(1), REAL).starts_with("It didn't work"));
    }

    /// Packages added by the user are downloaded and installed by another tool, which does not say where it is.
    #[test]
    fn the_first_line_is_true_for_the_whole_time() {
        for op in [Operation::Upgrade, Operation::Retry] {
            assert_eq!(op.working(), "Downloading and getting it ready. This can take several minutes.");
        }
        for text in ALL.map(Operation::working).into_iter().chain([GETTING_READY]) {
            assert!(!text.to_lowercase().contains("up to date"), "{text}");
        }
    }

    #[test]
    fn the_time_so_far_is_said_in_whole_minutes() {
        assert_eq!(so_far(0), "");
        assert_eq!(so_far(59), "");
        assert_eq!(so_far(60), "Still working, 1 minute so far");
        assert_eq!(so_far(179), "Still working, 2 minutes so far");
    }

    #[test]
    fn failures_are_put_in_plain_words_and_never_read_as_success() {
        let say = |code: Option<i32>, out: &str| outcome(Operation::Upgrade, code, out);
        assert!(say(Some(126), "").contains("password"));
        assert!(say(Some(127), "").contains("password"));
        assert!(say(Some(127), "Error executing command as another user: Not authorized\n").contains("password"));
        assert_eq!(say(Some(127), "Error accessing /usr/libexec/nizho-upgrade: No such file or directory\n"), "Nothing was changed. Nizho's helper is missing or could not be started.");
        assert!(say(Some(126), "Error accessing /usr/libexec/nizho-upgrade: No such file or directory\n").contains("password"));
        assert!(say(Some(1), "error: dial tcp: lookup ghcr.io: no such host").contains("internet"));
        assert!(say(Some(1), "write: No space left on device").contains("disk space"));
        assert!(say(Some(1), "error: A signature was required").contains("signature"));
        assert!(say(Some(1), BUSY).starts_with("This is already running"));
        for code in [Some(1), None] {
            assert!(say(code, "boom").starts_with("It didn't work"));
            assert!(!say(code, "No changes in").contains("no newer"));
        }
        assert!(outcome(Operation::Rollback, Some(1), "").starts_with("It didn't work"));
    }

    #[test]
    fn only_a_claimed_change_has_to_be_confirmed() {
        let queued = "Queued for next boot: docker://x\n";
        assert_eq!(to_confirm(Operation::Upgrade, Some(0), queued), Some(Confirm::Staged));
        assert_eq!(to_confirm(Operation::Retry, Some(0), queued), Some(Confirm::Staged));
        assert_eq!(to_confirm(Operation::Rollback, Some(0), ""), Some(Confirm::RollbackQueued));
        assert_eq!(to_confirm(Operation::Check, Some(0), "Update available for: x"), None);
        assert_eq!(to_confirm(Operation::Upgrade, Some(0), "No changes in: x"), None);
        assert_eq!(to_confirm(Operation::Upgrade, Some(0), HELD), None);
        assert_eq!(to_confirm(Operation::Upgrade, Some(1), queued), None);
        assert_eq!(to_confirm(Operation::Rollback, Some(126), ""), None);
    }

    #[test]
    fn finished_is_said_only_once_the_new_status_shows_it() {
        assert_eq!(confirm_step(false, false, 0), Step::Wait);
        assert_eq!(confirm_step(false, true, 1), Step::Wait);
        assert_eq!(confirm_step(true, false, 59), Step::Wait);
        assert_eq!(confirm_step(true, true, 2), Step::Done);
        assert_eq!(confirm_step(false, false, CONFIRM_SECONDS), Step::GiveUp);
        assert!(Confirm::Staged.shown_by(true, false) && !Confirm::Staged.shown_by(false, true));
        assert!(Confirm::RollbackQueued.shown_by(true, true) && !Confirm::RollbackQueued.shown_by(true, false));
    }

    #[test]
    fn going_back_does_not_claim_to_restore_user_data() {
        assert!(outcome(Operation::Rollback, Some(0), "").contains("stay as they are now"));
    }
}
