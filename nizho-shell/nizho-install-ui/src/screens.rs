//! What the installer's pages say, decided from what the backend reported. No widgets here, so
//! each case can be tested by itself.

use crate::backend::{gb, Choice, Disk, Lock, Plan};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seg {
    /// Stays as it is.
    Kept,
    /// Nizho's.
    Used,
    Free,
}

pub const BITLOCKER_WARNING: &str = "Windows locks this disk with BitLocker.";
pub const LOCK_UNREAD: &str = "Nizho could not read whether Windows uses BitLocker here. If it does, have the BitLocker recovery key written down before you install.";
pub const KEY_AT_LINE: &str = KEY_AT;

/// Where the BitLocker key is found, for a pick that leaves a Windows whose lock is there or unknown.
pub fn key_at(lock: Lock) -> Option<&'static str> {
    match lock {
        Lock::Yes => Some(KEY_AT),
        Lock::Unread => Some(KEY_AT_UNREAD),
        Lock::No => None,
    }
}

/// The right side of "Where to install", for one plan.
#[derive(Debug, PartialEq)]
pub struct DiskView {
    pub bar: Vec<(Seg, u64)>,
    /// The words under the bar, one at each end.
    pub keeps: String,
    pub uses: String,
    /// (dot, line)
    pub lines: Vec<(&'static str, String)>,
}

/// The kinds of the partitions that stay, in words.
fn stays(d: &Disk, shared: Option<&str>) -> String {
    let mut found = [false; 5];
    const NAMES: [&str; 5] = ["Windows data", "Windows recovery", "Microsoft reserved", "the EFI system partition", "other partitions"];
    for p in &d.partitions {
        if shared.is_some() && p["node"].as_str() == shared {
            continue;
        }
        let windows = matches!(p["fs"].as_str(), Some("ntfs") | Some("BitLocker"));
        found[match p["type"].as_str().unwrap_or_default().to_ascii_uppercase().as_str() {
            "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7" if windows => 0,
            "DE94BBA4-06D1-4D40-A16A-BFD50179D6AC" => 1,
            "E3C9E316-0B5C-4DB8-817D-F92DF00215AE" => 2,
            "C12A7328-F81F-11D2-BA4B-00A0C93EC93B" => 3,
            _ => 4,
        }] = true;
    }
    let names: Vec<&str> = NAMES.iter().zip(found).filter(|n| n.1).map(|n| *n.0).collect();
    match names.split_last() {
        None => String::new(),
        Some((one, [])) => format!("Stays: {one}."),
        Some((last, rest)) => format!("Stays: {} and {last}.", rest.join(", ")),
    }
}

/// Drawn from the rows repart planned: what is there stays, what it creates is Nizho's, and the
/// holes between them are free.
pub fn disk_view(p: &Plan) -> DiskView {
    let size = p.disk.size_bytes;
    let mut rows: Vec<(u64, u64, Seg)> =
        p.rows.iter().filter_map(|r| Some((r.offset?, r.raw_size?, if r.activity == "create" { Seg::Used } else { Seg::Kept }))).collect();
    rows.sort_by_key(|r| r.0);
    let mut bar: Vec<(Seg, u64)> = vec![];
    let mut end = 0;
    // Less than a two-hundredth of the disk is the room the table itself takes, not a hole to show.
    let mut add = |seg, len: u64| match bar.last_mut() {
        // Neighbours of one kind are one block: a start partition of 100 MB is not a sliver of its own.
        Some(last) if last.0 == seg => last.1 += len,
        _ => bar.push((seg, len)),
    };
    for (at, len, seg) in rows {
        if at.saturating_sub(end) > size / 200 {
            add(Seg::Free, at - end);
        }
        add(seg, len);
        end = at + len;
    }
    if size.saturating_sub(end) > size / 200 {
        add(Seg::Free, size - end);
    }
    let kept: u64 = bar.iter().filter(|b| b.0 == Seg::Kept).map(|b| b.1).sum();
    let used = gb(p.created_size());
    let uses = format!("Nizho uses {used}");
    let (keeps, lines) = match p.mode.as_str() {
        "erase" => ("Nothing stays".to_string(), vec![("erase", "Everything on this disk is deleted.".to_string())]),
        "empty" => ("No data was found".to_string(), vec![("fg", "Nizho uses the whole disk.".to_string())]),
        _ => {
            // Windows is named only for a disk it starts from: NTFS alone can be a data disk.
            let windows = p.disk.has_windows && p.disk.starts_windows();
            let keeps = if windows && !p.disk.other_system() { format!("Windows keeps {}", gb(kept)) } else { format!("{} stays", gb(kept)) };
            let shared = p.esp_node.as_deref();
            let start = match shared {
                Some(node) => {
                    let size = p.disk.part_size(node).map(|s| format!(" ({})", gb(s))).unwrap_or_default();
                    let windows = if windows { "Windows’ own start files are left alone. " } else { "" };
                    format!("Uses the small start partition that is there{size} too, and adds about 8 MB. {windows}The spare start file (EFI\\BOOT\\BOOTX64.EFI) can become Nizho’s.")
                }
                None => {
                    let own = p.rows.iter().find(|r| r.label.as_deref() == Some("nizho-esp")).and_then(|r| r.raw_size);
                    let own = own.map(|s| format!(" ({})", gb(s))).unwrap_or_default();
                    format!("Nizho makes its own small start partition{own}. A start partition that is there already is not changed.")
                }
            };
            let mut lines = vec![("win", stays(&p.disk, shared)), ("fg", start)];
            lines.retain(|l| !l.1.is_empty());
            (keeps, lines)
        }
    };
    DiskView { bar, keeps, uses, lines }
}

const KEY_AT: &str = "For a personal Microsoft account it is often at account.microsoft.com/devices/recoverykey. If it is not there, open Terminal (Admin) in Windows and type “manage-bde -protectors -get C:” (use the locked drive’s letter if it is not C:). Write down the 48 digits under Numerical Password, not the ID. If the command lists none, Windows has not made one yet: finish setting up device encryption, or turn it off, in Windows Settings.";
/// The same when the lock could not be read: there may be no BitLocker at all.
const KEY_AT_UNREAD: &str = "For a personal Microsoft account it is often at account.microsoft.com/devices/recoverykey. If it is not there, open Terminal (Admin) in Windows and type “manage-bde -protectors -get C:” (use the locked drive’s letter if it is not C:). Write down the 48 digits under Numerical Password, not the ID. If the command lists no key and device encryption is off in Settings, you don’t need one.";
/// The short form for the page that is photographed: all its steps must fit on one small screen.
const KEY_FROM_WINDOWS: &str = "For a personal Microsoft account the key is often at account.microsoft.com/devices/recoverykey. Or type in Terminal (Admin) “manage-bde -protectors -get C:” (use the locked drive’s letter if it is not C:). Write down the 48 digits under Numerical Password, not the ID.";
/// Under "Good to know" on that page, when it has the BitLocker step.
const NO_KEY_LISTED: &str = "If the command lists no key, there is none yet: finish or turn off device encryption in Settings.";
/// The same place when the lock could not be read: there may be no BitLocker at all.
const NO_KEY_NEEDED: &str = "If the command lists no key and device encryption is off in Settings, you don’t need one.";
/// The computer's own boot menu, as the pages name it.
pub const BOOT_MENU: &str = "the computer’s own boot menu (often F9, F12 or Esc)";

const PHOTO: &str = "Photograph this screen before restarting: the install log is lost when the computer restarts.";
const HOW: &str = "Before trying again, delete the unfinished partitions. How: github.com/nizho-os/nizho, docs, REMOVE-FROM-WINDOWS.md.";
/// After `PHOTO` wherever the page shows the recovery key.
const KEY_IN_PHOTO: &str = "Your Nizho recovery key is in the photo too: don’t send it to anyone. For help, photograph only the installer’s own message.";
/// In place of `HOW` when the check of the other partitions did not finish.
const NOT_YET: &str = "Do not delete anything before you have seen that the system that was there before starts.";
/// The backend's words when the start option of a Nizho on another disk could not be put back.
pub const NOT_PUT_BACK: &str = "The start option of the Nizho on your other disk could not be put back. That disk is not changed. To start it, try picking that disk in the computer's boot menu.";
/// The same when it could not be checked whether there was one to put back.
pub const NOT_CHECKED: &str = "Nizho could not check whether a Nizho on another disk still has its start option. Other disks are not changed. If that Nizho is missing from the computer's boot menu, try picking its disk there.";

/// What was done before the install stopped, as far as the backend reported it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    /// Nothing was written: it did not get past checking.
    Nothing,
    /// Beside what is there: partitions, but copying had not begun.
    Partitions,
    /// Beside what is there: copying had begun.
    Copying,
    Erasing,
    EmptyDisk,
    /// Everything was copied, then a check failed.
    Finished,
}

/// What the backend reported, for the page after a failure.
#[derive(Clone, Copy, Default)]
pub struct Failure<'a> {
    pub message: &'a str,
    /// The last step it began, and its words on screen.
    pub step: Option<(&'a str, &'a str)>,
    pub mode: &'a str,
    pub windows: bool,
    /// The start partition that was there holds Windows' start files.
    pub start_files: bool,
    /// What is known about BitLocker on a Windows that stays.
    pub lock: Lock,
    /// Nizho shares the start partition that was there.
    pub shared_start: bool,
    pub encrypt: bool,
    pub has_key: bool,
}

#[derive(Debug, PartialEq)]
pub struct Stopped {
    pub case: Stop,
    pub title: &'static str,
    pub sub: String,
    /// (dot, line): what changed on the disk, or for Finished what happened.
    pub changed: Vec<(&'static str, String)>,
    pub next: Vec<String>,
    /// The last lines of the installer's own error.
    pub message: String,
    /// The pictures give "Start over" where nothing was written, and where the disk that was
    /// being written held nothing that stays.
    pub start_over: bool,
    /// The recovery key is on this page: once copying is over, the disk may start.
    pub show_key: bool,
}

/// Whether a Windows is still there after the install: beside Nizho on this disk, or on another
/// disk (then the menu gets its entry).
pub fn windows_stays(mode: &str, has_windows: bool, in_menu: bool) -> bool {
    in_menu || (mode == "free" && has_windows)
}

/// The short way to make room, under a card that was refused.
pub fn room_short(shrink_mb: u64) -> String {
    format!("Back up the files you can’t lose. If Windows uses BitLocker, have its recovery key written down. In Windows, right-click Start and open Disk Management. Right-click the C: drive, choose Shrink Volume, and enter at least {shrink_mb} as the amount to shrink in MB. Leave the new space empty: don't make a volume in it. Then choose Restart and start this stick again.")
}

pub fn stopped(f: Failure) -> Stopped {
    let step = f.step.map(|s| s.0);
    let case = if f.message.starts_with("The install finished") {
        Stop::Finished
    } else {
        match (step, f.mode) {
            (None | Some("check"), _) => Stop::Nothing,
            (_, "erase") => Stop::Erasing,
            (_, "empty") => Stop::EmptyDisk,
            (Some("partition" | "keys" | "mount"), _) => Stop::Partitions,
            _ => Stop::Copying,
        }
    };
    let other = [NOT_PUT_BACK, NOT_CHECKED].into_iter().find(|said| f.message.contains(said));
    let whole = other.map_or(f.message.to_string(), |said| f.message.replace(said, ""));
    let lines: Vec<&str> = whole.lines().filter(|l| !l.trim().is_empty()).collect();
    let message = lines[lines.len().saturating_sub(4)..].join("\n");
    let stick = if f.windows {
        let ask = if f.lock == Lock::No { "" } else { " Windows may ask for its BitLocker recovery key. That does not mean your files are gone." };
        format!("Take out the USB stick when the screen goes dark. If Windows does not start, try {BOOT_MENU} and pick Windows Boot Manager or the disk.{ask}")
    } else {
        "Take out the USB stick when the screen goes dark.".to_string()
    };
    let unfinished = ("erase", "The disk may now hold unfinished Nizho partitions in what was free space.".to_string());
    let again = vec![PHOTO.to_string(), format!("Restart and check that the system that was there before still starts. {stick}"), HOW.to_string()];
    let (mut changed, mut next) = match case {
        Stop::Nothing => (
            vec![("", "Nothing was written to any disk.".to_string())],
            vec!["Choose Start over to read the disks again and make a new plan.".to_string()],
        ),
        Stop::Partitions => {
            let start = match (f.shared_start, f.start_files) {
                (true, true) => "Copying had not begun, so nothing was added to the small start partition Windows uses.",
                (true, false) => "Copying had not begun, so nothing was added to the start partition that was there.",
                (false, _) => "Copying had not begun.",
            };
            (vec![unfinished, ("", start.to_string())], again)
        }
        Stop::Copying => {
            let start = match (f.shared_start, f.start_files) {
                (true, true) => "Nizho’s start files may be on the small start partition Windows uses, and the computer may list a start option named Nizho.",
                (true, false) => "Nizho’s start files may be on the start partition that was there, and the computer may list a start option named Nizho.",
                (false, _) => "The computer may list a start option named Nizho.",
            };
            let mut v = vec![unfinished, ("erase", start.to_string())];
            // At the last step the check had run; what it found is not known here.
            match step {
                Some("install") => v.push(("", "The check that the other partitions are the same comes after copying. It was not done.".to_string())),
                Some("verify") => v.push(("", "The check that the other partitions are the same was not finished.".to_string())),
                _ => {}
            }
            let mut again = again;
            if step == Some("verify") {
                again[2] = NOT_YET.to_string();
            }
            (v, again)
        }
        Stop::Erasing => (
            vec![("erase", "The disk was being erased: treat what was on it as gone.".to_string())],
            vec![PHOTO.to_string(), "Choose Start over to try the same disk again. If you restart without the stick, this disk may have nothing to start.".to_string()],
        ),
        Stop::EmptyDisk => (
            vec![("erase", "The disk may now have partitions on it, so it may be offered under “Or erase a disk”.".to_string())],
            vec![PHOTO.to_string(), "Choose Start over to try again.".to_string()],
        ),
        Stop::Finished => {
            let mut v = vec![("erase", "Nizho was copied to the disk, but a check afterwards failed.".to_string())];
            if let Some((_, found)) = whole.split_once("a check afterwards failed: ") {
                let found = found.split(" The details are in").next().unwrap_or(found).trim();
                if !found.is_empty() {
                    v.push(("erase", found.to_string()));
                }
            }
            let mut next = vec!["Do not delete or erase anything yet.".to_string(), PHOTO.to_string()];
            if f.mode == "free" || f.windows {
                next.push(format!("Restart and check that the system that was on this computer before still starts. {stick}"));
            }
            if f.encrypt && !f.has_key {
                next.push("No recovery key was shown, so do not keep files on this Nizho install that exist nowhere else.".to_string());
            }
            (v, next)
        }
    };
    if let Some(said) = other {
        changed.push(("warn", said.to_string()));
    }
    // The backend asks for it when this session cannot go on with the disk (apply.rs).
    let restart = f.message.contains("Restart from the stick");
    if restart {
        let last = next.len() - 1;
        next[last] = "Choose Restart the computer, leave the USB stick in, and start from it again.".to_string();
    }
    let finished = case == Stop::Finished;
    let show_key = f.has_key && (finished || matches!(step, Some("verify" | "boot-menu")));
    if show_key {
        next.iter_mut().filter(|l| l.starts_with(PHOTO)).for_each(|l| *l = format!("{l} {KEY_IN_PHOTO}"));
    }
    Stopped {
        case,
        title: if finished { "The install finished, but a check failed" } else { "The install stopped" },
        sub: match f.step {
            _ if finished => "The disk was written. Read this page before you restart.".to_string(),
            // By these two steps Nizho is copied.
            Some(("verify" | "boot-menu", at)) => format!("The install was not finished. It stopped at: {at}. This Nizho may start all the same."),
            Some((_, at)) => format!("Nizho was not installed. It stopped at: {at}."),
            None => "Nizho was not installed.".to_string(),
        },
        changed,
        next,
        message,
        start_over: case == Stop::Nothing || (!restart && matches!(case, Stop::Erasing | Stop::EmptyDisk)),
        show_key,
    }
}

/// What the question before a restart says. `after`: the failure on screen, if there is one.
pub fn restart_body(after: Option<Stop>) -> &'static str {
    match after {
        None => "Nothing has been installed. Save your work in any other open program first.",
        Some(Stop::Nothing) => "Nothing was written to any disk. The install log is lost when the computer restarts.",
        Some(Stop::Finished) => "The install finished, but a check failed. Photograph the screen first. If a Nizho recovery key is shown, it is in the photo too: don’t send it to anyone.",
        Some(_) => "The disk was being changed when the install stopped. Photograph the screen first: the install log is lost when the computer restarts. If a Nizho recovery key is shown, it is in the photo too: don’t send it to anyone.",
    }
}

/// Under "Installing Nizho".
pub const TAKES: &str = "Copying takes longest: more than 7 minutes on one laptop we tried.";

/// The lines under "While it runs". `held`: whether the backend holds off the lid, the power
/// button and sleep; None until it said.
pub fn while_it_runs(held: Option<bool>, on_battery: bool) -> Vec<&'static str> {
    let mut v = vec![if on_battery {
        "Keep the USB stick connected until it finishes."
    } else {
        "Keep the charger and the USB stick connected until it finishes."
    }];
    match held {
        Some(true) => v.extend([
            "You can close the lid, and a short press of the power button does nothing.",
            "Holding that button down still turns the computer off and stops the install.",
        ]),
        Some(false) => v.push("Leave the lid open and don’t press the power button: the computer could go to sleep or turn off, which stops the install."),
        None => {}
    }
    v
}

/// How long each step has taken, by the monotonic clock (`Instant`): a changed date or time of
/// day does not move it.
#[derive(Default)]
pub struct StepClock(Option<(usize, Instant)>);

impl StepClock {
    /// Step `k` is running at `now`. The step this ends, if any, with all it took.
    pub fn start(&mut self, k: usize, now: Instant) -> Option<(usize, Duration)> {
        if self.0.is_some_and(|c| c.0 == k) {
            return None;
        }
        let ended = self.running(now);
        self.0 = Some((k, now));
        ended
    }

    pub fn running(&self, now: Instant) -> Option<(usize, Duration)> {
        self.0.map(|(k, from)| (k, now.saturating_duration_since(from)))
    }

    pub fn stop(&mut self, now: Instant) -> Option<(usize, Duration)> {
        let ended = self.running(now);
        self.0 = None;
        ended
    }
}

/// "4:12"
pub fn mmss(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

/// The disk the "Make room in Windows first" page is about: no install beside anything or on an
/// empty disk can be picked, and a disk with Windows would take one if it had free space. A disk
/// inside the computer goes before a USB disk.
pub fn make_room<'a>(disks: &'a [Disk], choices: &[Choice]) -> Option<&'a Disk> {
    if choices.iter().any(|c| !c.destructive && c.refused.is_none()) {
        return None;
    }
    let waiting = |d: &&Disk| !d.in_use && d.room.is_some();
    disks.iter().filter(waiting).find(|d| !d.usb()).or_else(|| disks.iter().find(waiting))
}

/// What that page's BitLocker step goes by: the worst that is known of all disks that stay in the
/// computer, as C: can be on another disk than the one drawn.
pub fn room_lock(disks: &[Disk]) -> Lock {
    let stay: Vec<Lock> = disks.iter().filter(|d| !d.in_use && !d.usb()).map(|d| d.lock).collect();
    [Lock::Yes, Lock::Unread].into_iter().find(|l| stay.contains(l)).unwrap_or_default()
}

/// The steps of that page, in order. The step about BitLocker is there unless the disks were read
/// and none was found; the page numbers them from this list. `own` is the lock of the disk the
/// page draws, `lock` the worst of all disks that stay (`room_lock`).
pub struct RoomSteps {
    /// (heading, text)
    pub steps: Vec<(&'static str, String)>,
    /// The number of the step that shrinks C:, and of the one that comes back.
    pub shrink: usize,
    pub back: usize,
}

pub fn room_steps(own: Lock, lock: Lock, shrink_mb: u64) -> RoomSteps {
    let mut steps = vec![
        ("Photograph this page, then restart into Windows", "Take out the USB stick when the screen goes dark.".to_string()),
        ("Back up first", "Back up the files you can’t lose to another disk, then unplug that disk.".to_string()),
    ];
    let key = match lock {
        Lock::Yes if own == Lock::Yes => Some("Windows locks this disk with BitLocker."),
        Lock::Yes => Some("Another disk in this computer is locked with BitLocker."),
        Lock::Unread => Some("Windows may have locked its disk with BitLocker, even if you never turned it on."),
        Lock::No => None,
    };
    if let Some(first) = key {
        steps.push(("Find the BitLocker recovery key", format!("{first} {KEY_FROM_WINDOWS}")));
    }
    steps.push((
        "Shrink the C: drive",
        format!("Right-click Start, open Disk Management, right-click the C: drive, choose Shrink Volume, enter at least {shrink_mb} (in MB). Leave the new space empty."),
    ));
    let shrink = steps.len();
    steps.push((
        "Come back with Restart, not Shut down",
        format!("Put the stick in and choose Restart. If Windows starts, restart again and pick the stick in {BOOT_MENU}."),
    ));
    let back = steps.len();
    RoomSteps { steps, shrink, back }
}

/// `lock` is what the BitLocker step of the page goes by.
pub fn good_to_know(shrink_mb: u64, back: usize, lock: Lock) -> Vec<String> {
    let mut lines = vec![
        format!("If Windows lets you shrink by less than {shrink_mb}, stop there: Nizho doesn’t fit next to Windows yet."),
        format!("After Shut down, Windows can leave its disk half open (Fast Startup). So step {back} says Restart."),
    ];
    match lock {
        Lock::Yes => lines.push(NO_KEY_LISTED.into()),
        Lock::Unread => lines.push(NO_KEY_NEEDED.into()),
        Lock::No => {}
    }
    lines
}

/// (the page's second line, the words over the "Now" bar). `free` is the largest free area.
pub fn room_words(min_gb: u64, free: u64, other_system: bool) -> (String, String) {
    let need = format!("Nizho can go next to Windows. It needs at least {min_gb} GB of free space");
    if free >= 1 << 30 {
        let have = crate::backend::gb(free);
        (format!("{need}, and this disk has only {have} free in one piece."), format!("{have} free"))
    } else if other_system {
        (format!("{need}, and all of this disk is in use."), "All of it is in use".into())
    } else {
        (format!("{need}, and Windows uses all of this disk."), "Windows uses all of it".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Room;

    fn disk(path: &str, room: bool, usb: bool) -> Disk {
        Disk {
            path: path.into(),
            transport: usb.then(|| "usb".into()),
            room: room.then_some(Room { min_gb: 40, shrink_mb: 42000, after_gb: 41 }),
            has_windows: room,
            ..Default::default()
        }
    }

    fn choice(mode: &'static str, refused: bool) -> Choice {
        Choice {
            disk: "/dev/x".into(),
            mode,
            title: String::new(),
            disk_line: String::new(),
            sub: String::new(),
            refused: refused.then(|| "no".into()),
            warnings: vec![],
            destructive: mode == "erase",
            plan: None,
        }
    }

    #[test]
    fn make_room_is_shown_only_when_nothing_else_keeps_what_is_there() {
        let disks = [disk("/dev/sdb", true, true), disk("/dev/nvme0n1", true, false)];
        let only_erase = [choice("free", true), choice("erase", false)];
        assert_eq!(make_room(&disks, &only_erase).unwrap().path, "/dev/nvme0n1");
        for usable in ["free", "empty"] {
            assert!(make_room(&disks, &[choice(usable, false), choice("erase", false)]).is_none(), "{usable}");
        }
        assert!(make_room(&[disk("/dev/sda", false, false)], &only_erase).is_none());
        // The step about BitLocker: C: can be on another disk than the one the page draws.
        let with = |lock: Lock, usb: bool| Disk { lock, ..disk("/dev/sdb", false, usb) };
        assert_eq!(room_lock(&[disk("/dev/sda", true, false), with(Lock::Yes, false)]), Lock::Yes);
        assert_eq!(room_lock(&[with(Lock::Unread, false), with(Lock::Yes, false)]), Lock::Yes);
        assert_eq!(room_lock(&[disk("/dev/sda", true, false), with(Lock::Unread, false)]), Lock::Unread);
        assert_eq!(room_lock(&[disk("/dev/sda", true, false), with(Lock::Yes, true)]), Lock::No, "a USB disk does not stay");
    }

    #[test]
    fn the_steps_follow_what_is_known_about_bitlocker() {
        let heads = |s: &RoomSteps| s.steps.iter().map(|s| s.0).collect::<Vec<_>>();
        let found = room_steps(Lock::Yes, Lock::Yes, 42000);
        assert_eq!((found.steps.len(), found.shrink, found.back), (5, 4, 5));
        assert!(found.steps[2].1.starts_with("Windows locks this disk with BitLocker. For a personal Microsoft account the key is often at"));
        let unread = room_steps(Lock::Unread, Lock::Unread, 42000);
        assert_eq!((unread.steps.len(), unread.shrink, unread.back), (5, 4, 5));
        assert!(unread.steps[2].1.starts_with("Windows may have locked its disk with BitLocker, even if you never turned it on."));
        let none = room_steps(Lock::No, Lock::No, 42000);
        assert_eq!((none.steps.len(), none.shrink, none.back), (4, 3, 4));
        assert!(!heads(&none).iter().any(|h| h.contains("BitLocker")) && none.steps.iter().all(|s| !s.1.contains("BitLocker")));
        assert!(good_to_know(42000, none.back, Lock::No)[1].ends_with("So step 4 says Restart."));
        assert!(none.steps[2].1.contains("enter at least 42000 (in MB)"));
    }

    #[test]
    fn the_first_line_does_not_claim_a_full_disk_that_is_not_full() {
        assert!(room_words(40, 0, false).0.ends_with("Windows uses all of this disk."));
        assert!(room_words(40, 20 << 30, false).0.ends_with("has only 20.0 GB free in one piece."));
        assert!(room_words(40, 0, true).0.ends_with("all of this disk is in use."));
    }

    fn planned(mode: &str, shared: bool) -> Plan {
        let part = |node: &str, ptype: &str, fs: &str, size: u64| serde_json::json!({"node": node, "type": ptype, "fs": fs, "size": size});
        let row = |at: u64, len: u64, activity: &str, label: &str| {
            serde_json::json!({"offset": at << 20, "raw_size": len << 20, "activity": activity, "label": label})
        };
        let kept = mode == "free";
        let mut rows = vec![];
        if kept {
            rows = vec![row(1, 100, "unchanged", ""), row(101, 16, "unchanged", ""), row(117, 281_600, "unchanged", ""), row(486_000, 800, "unchanged", "")];
        }
        rows.extend([row(281_717, 2048, "create", "nizho-boot"), row(283_765, 202_235, "create", "nizho-root")]);
        if !shared {
            rows.push(row(281_717, 512, "create", "nizho-esp"));
        }
        serde_json::from_value(serde_json::json!({
            "mode": mode, "encrypt": true, "entry_label": "Nizho", "warnings": [], "review": [], "rows": rows,
            "esp_node": shared.then_some("/dev/nvme0n1p1"),
            "disk": {"path": "/dev/nvme0n1", "size_bytes": 512_000_000_000u64, "sector": 512, "has_windows": true, "esps": [{"node": "/dev/nvme0n1p1", "has_windows_boot": true}], "partitions": [
                part("/dev/nvme0n1p1", "C12A7328-F81F-11D2-BA4B-00A0C93EC93B", "vfat", 204_800),
                part("/dev/nvme0n1p2", "E3C9E316-0B5C-4DB8-817D-F92DF00215AE", "", 32_768),
                part("/dev/nvme0n1p3", "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7", "ntfs", 576_716_800),
                part("/dev/nvme0n1p4", "DE94BBA4-06D1-4D40-A16A-BFD50179D6AC", "ntfs", 1_638_400)]}
        }))
        .unwrap()
    }

    #[test]
    fn the_bar_and_its_words_come_from_the_plan() {
        let v = disk_view(&planned("free", true));
        assert_eq!(v.uses, "Nizho uses 199.5 GB");
        assert_eq!(v.keeps, "Windows keeps 275.9 GB");
        assert_eq!(v.bar.iter().filter(|b| b.0 == Seg::Used).count(), 1);
        assert_eq!(v.lines[0].1, "Stays: Windows data, Windows recovery and Microsoft reserved.");
        assert!(v.lines[1].1.starts_with("Uses the small start partition that is there (100 MB) too, and adds about 8 MB. Windows’ own"));
        assert!(v.lines[1].1.contains("EFI\\BOOT\\BOOTX64.EFI"));
        let own = disk_view(&planned("free", false));
        assert!(own.lines[0].1.contains("the EFI system partition") && own.lines[1].1.starts_with("Nizho makes its own small start partition (512 MB)."));
        let erased = disk_view(&planned("erase", false));
        assert!(erased.bar.iter().all(|b| b.0 != Seg::Kept) && erased.keeps == "Nothing stays");
    }

    /// The same disk with sectors of 512 and of 4096 bytes: the table sfdisk reads and what repart 259.10 plans.
    #[test]
    fn a_disk_with_4096_byte_sectors_has_the_same_sizes() {
        let view = |sector: Option<u64>, table: &str, rows: &str| {
            let table: serde_json::Value = serde_json::from_str(table).unwrap();
            let rows: serde_json::Value = serde_json::from_str(rows).unwrap();
            let p: Plan = serde_json::from_value(serde_json::json!({
                "mode": "free", "encrypt": true, "entry_label": "Nizho", "warnings": [], "review": [], "rows": rows, "esp_node": "/dev/vda1",
                "disk": {"path": "/dev/vda", "size_bytes": 80u64 << 30, "sector": sector, "has_windows": true,
                    "esps": [{"node": "/dev/vda1", "has_windows_boot": true}], "partitions": table["partitiontable"]["partitions"]}
            }))
            .unwrap();
            disk_view(&p)
        };
        macro_rules! recorded {
            ($n:literal, $what:literal) => {
                include_str!(concat!("../../../nizho-install/tests/fixtures/esp-", $n, ".", $what, ".json"))
            };
        }
        let large = |sector| view(sector, recorded!("win260-4k", "sfdisk"), recorded!("win260-4k", "repart"));
        let v = large(Some(4096));
        assert!(v.lines[1].1.starts_with("Uses the small start partition that is there (260 MB) too"), "{}", v.lines[1].1);
        assert_eq!((v.keeps.as_str(), v.uses.as_str()), ("Windows keeps 25.3 GB", "Nizho uses 54.7 GB"));
        let small = view(Some(512), recorded!("win260", "sfdisk"), recorded!("win260", "repart"));
        assert_eq!((&v.keeps, &v.uses, &v.lines), (&small.keeps, &small.uses, &small.lines));
        // Without the sector size no size is said, rather than a wrong one.
        assert!(large(None).lines[1].1.starts_with("Uses the small start partition that is there too"));
    }

    fn after<'a>(step: Option<&'a str>, mode: &'a str) -> Failure<'a> {
        Failure { message: "bootc failed (exit 1).", step: step.map(|s| (s, "Words")), mode, windows: true, start_files: true, lock: Lock::No, shared_start: true, encrypt: true, has_key: step.is_some_and(|s| !matches!(s, "check" | "partition")) }
    }

    fn says(s: &Stopped) -> String {
        s.changed.iter().map(|c| c.1.clone()).chain(s.next.clone()).collect::<Vec<_>>().join(" | ")
    }

    #[test]
    fn the_case_follows_what_was_really_done() {
        use Stop::*;
        for (step, mode, case) in [
            (None, "free", Nothing), (Some("check"), "erase", Nothing),
            (Some("partition"), "free", Partitions), (Some("keys"), "free", Partitions),
            (Some("install"), "free", Copying), (Some("verify"), "free", Copying), (Some("boot-menu"), "free", Copying),
            (Some("partition"), "erase", Erasing), (Some("install"), "erase", Erasing),
            (Some("partition"), "empty", EmptyDisk), (Some("install"), "empty", EmptyDisk),
        ] {
            let s = stopped(after(step, mode));
            assert_eq!(s.case, case, "{step:?} {mode}");
            assert_eq!(s.start_over, matches!(case, Nothing | Erasing | EmptyDisk), "{step:?} {mode}");
            assert_eq!(says(&s).contains("Nothing was written to any disk"), case == Nothing, "{step:?} {mode}");
        }
        assert!(says(&stopped(after(Some("keys"), "free"))).contains("Copying had not begun"));
        assert!(says(&stopped(after(Some("install"), "free"))).contains("It was not done."));
        assert!(!says(&stopped(after(Some("boot-menu"), "free"))).contains("It was not done."));
        let own = stopped(Failure { shared_start: false, ..after(Some("install"), "free") });
        assert!(!says(&own).contains("partition Windows uses"));
    }

    #[test]
    fn a_check_that_did_not_finish_does_not_send_anyone_to_delete_partitions() {
        let s = stopped(after(Some("verify"), "free"));
        assert!(!says(&s).contains("delete the unfinished partitions"));
        assert!(s.next.contains(&NOT_YET.to_string()));
        assert!(says(&stopped(after(Some("install"), "free"))).contains("delete the unfinished partitions"));
        let m = "The install finished, but a check afterwards failed: Partition 3 changed. Then the installer stopped too: umount: target is busy. The details are in /run/x.";
        let s = stopped(Failure { message: m, ..after(Some("verify"), "free") });
        assert!(s.case == Stop::Finished && s.next[0] == "Do not delete or erase anything yet.");
        assert_eq!(s.changed[1].1, "Partition 3 changed. Then the installer stopped too: umount: target is busy.");
    }

    #[test]
    fn a_photo_with_the_recovery_key_is_never_asked_for_without_the_warning() {
        const KEY: &str = "Your Nizho recovery key is in the photo too: don’t send it to anyone. For help, photograph only the installer’s own message.";
        let m = "The install finished, but a check afterwards failed: x. The details are in /run/x.";
        for mode in ["free", "erase", "empty"] {
            for step in ["partition", "keys", "mount", "install", "verify", "boot-menu"] {
                for has_key in [false, true] {
                    for message in ["bootc failed (exit 1).", m] {
                        let s = stopped(Failure { message, has_key, ..after(Some(step), mode) });
                        let photo: Vec<&String> = s.next.iter().filter(|l| l.starts_with(PHOTO)).collect();
                        assert_eq!(photo.len(), 1, "{mode} {step}");
                        assert_eq!(photo[0].ends_with(KEY), s.show_key, "{mode} {step} {has_key} {message}");
                        assert_eq!(says(&s).matches("recovery key is in the photo").count(), s.show_key as usize);
                    }
                }
            }
        }
        for case in [Stop::Partitions, Stop::Copying, Stop::Erasing, Stop::EmptyDisk, Stop::Finished] {
            assert!(restart_body(Some(case)).ends_with("If a Nizho recovery key is shown, it is in the photo too: don’t send it to anyone."), "{case:?}");
        }
    }

    #[test]
    fn windows_is_named_only_where_its_start_files_are() {
        let mut p = planned("free", true);
        p.disk.esps.clear();
        let v = disk_view(&p);
        assert_eq!(v.keeps, "275.9 GB stays");
        assert!(!v.lines[1].1.contains("Windows’ own start files"));
        for step in ["partition", "install"] {
            let s = stopped(Failure { start_files: false, ..after(Some(step), "free") });
            assert!(!says(&s).contains("partition Windows uses") && says(&s).contains("the start partition that was there"), "{step}");
            assert!(says(&stopped(after(Some(step), "free"))).contains("the small start partition Windows uses"), "{step}");
        }
    }

    #[test]
    fn a_windows_that_was_erased_is_not_looked_for_afterwards() {
        assert!(windows_stays("free", true, false) && windows_stays("erase", true, true) && windows_stays("erase", false, true));
        assert!(!windows_stays("erase", true, false) && !windows_stays("empty", true, false) && !windows_stays("free", false, false));
        let m = "The install finished, but a check afterwards failed: x. The details are in /run/x.";
        let s = stopped(Failure { message: m, windows: windows_stays("erase", true, false), ..after(Some("boot-menu"), "erase") });
        assert!(!says(&s).contains("still starts") && !says(&s).contains("Windows Boot Manager"));
    }

    #[test]
    fn the_last_two_steps_do_not_say_nizho_was_not_installed() {
        for step in ["verify", "boot-menu"] {
            assert_eq!(stopped(after(Some(step), "free")).sub, "The install was not finished. It stopped at: Words. This Nizho may start all the same.");
        }
        assert_eq!(stopped(after(Some("install"), "free")).sub, "Nizho was not installed. It stopped at: Words.");
    }

    #[test]
    fn a_stop_beside_a_locked_windows_says_that_it_may_ask_for_its_key() {
        const ASK: &str = "Windows may ask for its BitLocker recovery key. That does not mean your files are gone.";
        let m = "The install finished, but a check afterwards failed: x. The details are in /run/x.";
        for (step, message) in [("partition", "x"), ("install", "x"), ("verify", "x"), ("boot-menu", m)] {
            for lock in [Lock::Yes, Lock::Unread, Lock::No] {
                let s = stopped(Failure { message, lock, ..after(Some(step), "free") });
                assert_eq!(says(&s).matches(ASK).count(), (lock != Lock::No) as usize, "{step} {lock:?}");
                let none = stopped(Failure { message, lock, windows: false, ..after(Some(step), "free") });
                assert!(!says(&none).contains(ASK), "{step} {lock:?}");
            }
        }
    }

    #[test]
    fn the_lock_of_another_disk_is_not_said_of_the_disk_that_is_drawn() {
        // The drawn disk is not locked, another one that stays is: C2.
        for own in [Lock::No, Lock::Unread] {
            let other = room_steps(own, Lock::Yes, 42000);
            assert_eq!(other.steps.len(), 5);
            assert!(other.steps[2].1.starts_with("Another disk in this computer is locked with BitLocker. For a personal Microsoft account the key is often at"), "{}", other.steps[2].1);
            assert!(!other.steps[2].1.contains("locks this disk"));
        }
        assert!(room_steps(Lock::Yes, Lock::Yes, 42000).steps[2].1.starts_with("Windows locks this disk with BitLocker."));
        // The locked drive need not be C:.
        for said in [KEY_AT_LINE.to_string(), room_steps(Lock::No, Lock::Yes, 42000).steps[2].1.clone(), room_steps(Lock::Unread, Lock::Unread, 42000).steps[2].1.clone()] {
            assert!(said.contains("(use the locked drive’s letter if it is not C:)"), "{said}");
        }
    }

    #[test]
    fn the_key_sentences_say_what_to_write_down_and_what_if_there_is_no_key() {
        for said in [KEY_AT_LINE.to_string(), room_steps(Lock::Yes, Lock::Yes, 42000).steps[2].1.clone()] {
            // The command stands apart from the sentence after it, and the ID is not taken for the key.
            assert!(said.contains("“manage-bde -protectors -get C:”"), "{said}");
            assert!(said.contains("the 48 digits under Numerical Password, not the ID"), "{said}");
        }
        // On the photographed page, what to do when the command lists no key is under "Good to know", only with the BitLocker step.
        assert_eq!(good_to_know(42000, 5, Lock::Yes).last().map(String::as_str), Some("If the command lists no key, there is none yet: finish or turn off device encryption in Settings."));
        assert_eq!(good_to_know(42000, 5, Lock::Yes).len(), 3);
        assert!(good_to_know(42000, 4, Lock::No).iter().all(|l| !l.contains("key")));
        // A lock that could not be read may be no lock: nobody is told to finish or turn off what is not on.
        const UNREAD: &str = "If the command lists no key and device encryption is off in Settings, you don’t need one.";
        assert_eq!(good_to_know(42000, 5, Lock::Unread).last().map(String::as_str), Some(UNREAD));
        let at = key_at(Lock::Unread).unwrap();
        assert!(at.ends_with(UNREAD) && !at.contains("finish") && at.contains("the 48 digits under Numerical Password, not the ID"), "{at}");
        assert!(at.contains("(use the locked drive’s letter if it is not C:)"));
        assert_eq!(key_at(Lock::Yes), Some(KEY_AT_LINE));
        assert_eq!(key_at(Lock::No), None);
    }

    #[test]
    fn where_the_key_is_also_covers_a_local_account() {
        for said in [KEY_AT_LINE.to_string(), room_steps(Lock::Yes, Lock::Yes, 42000).steps[2].1.clone()] {
            assert!(said.contains("account.microsoft.com/devices/recoverykey"));
            assert!(said.contains("manage-bde -protectors -get C:"));
        }
        assert!(KEY_AT_LINE.ends_with("If the command lists none, Windows has not made one yet: finish setting up device encryption, or turn it off, in Windows Settings."));
        assert!(room_short(42000).starts_with("Back up the files you can’t lose. If Windows uses BitLocker, have its recovery key written down. In Windows, right-click Start"));
    }

    #[test]
    fn a_failed_check_after_copying_keeps_the_key() {
        let m = "The install finished, but a check afterwards failed: The start option is missing. The details are in /run/x.";
        let s = stopped(Failure { message: m, has_key: true, ..after(Some("boot-menu"), "free") });
        assert!(s.case == Stop::Finished && s.show_key && !s.start_over);
        assert_eq!(s.changed[1].1, "The start option is missing.");
        assert_eq!(s.next.len(), 3);
        assert!(!stopped(after(Some("install"), "free")).show_key);
        assert!(stopped(after(Some("verify"), "free")).show_key, "copied: the disk may start");
    }

    #[test]
    fn the_message_box_has_the_last_lines_and_the_other_nizho_its_own_line() {
        for other in [NOT_PUT_BACK, NOT_CHECKED] {
            let m = format!("a\nb\nc\nd\nerror: x\nbootc failed (exit 1).\n\n{other}");
            let s = stopped(Failure { message: &m, ..after(Some("install"), "free") });
            assert_eq!(s.message, "c\nd\nerror: x\nbootc failed (exit 1).");
            assert_eq!(s.changed.last().unwrap(), &("warn", other.to_string()));
            // The check of the other partitions was not done either, and that is not left out.
            assert!(s.changed.iter().any(|(_, l)| l.ends_with("comes after copying. It was not done.")), "{:?}", s.changed);
            assert!(include_str!("../../../nizho-install/src/apply.rs").contains(other), "the backend's words changed");
        }
    }

    #[test]
    fn the_restart_question_does_not_say_nothing_was_installed_after_writing() {
        for case in [Stop::Partitions, Stop::Copying, Stop::Erasing, Stop::EmptyDisk, Stop::Finished] {
            assert!(!restart_body(Some(case)).contains("Nothing"), "{case:?}");
        }
    }

    #[test]
    fn each_step_keeps_its_own_time() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let mut c = StepClock::default();
        assert_eq!(c.start(0, t), None);
        assert_eq!(c.start(0, at(1)), None, "the same step goes on");
        assert_eq!(c.start(1, at(2)), Some((0, Duration::from_secs(2))));
        assert_eq!(c.running(at(9)), Some((1, Duration::from_secs(7))));
        assert_eq!(c.stop(at(254)), Some((1, Duration::from_secs(252))));
        assert_eq!(c.running(at(300)), None);
        assert_eq!(mmss(Duration::from_secs(252)), "4:12");
    }

    #[test]
    fn what_runs_beside_the_steps_is_only_what_holds() {
        assert!(while_it_runs(None, false).len() == 1 && while_it_runs(None, false)[0].contains("charger"));
        assert!(!while_it_runs(Some(true), true)[0].contains("charger"));
        assert!(while_it_runs(Some(true), false)[1].contains("You can close the lid"));
        assert!(while_it_runs(Some(false), false)[1].starts_with("Leave the lid open"));
    }
}
