//! The Backup page's logic: it runs `nizho-backup` and turns its output into plain words.
//! Nothing here touches the screen, so it can be tested without one.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// How many older copies nizho-backup keeps, in words. Must match KEEP in backup/nizho-backup
/// (--keep-daily 7 --keep-weekly 4 --keep-monthly 6); a test reads that file to check.
pub const KEEP_TEXT: &str = "7 daily, 4 weekly and 6 monthly";

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// False when the tool gave no answer: nothing is known, so nothing is offered.
    pub readable: bool,
    pub configured: bool,
    pub connected: bool,
    /// Plugged in, and not open. The daily backup opens it when it may, and closes it again.
    pub closed: bool,
    pub text: String,
    /// When the last backup was saved, as the tool writes it.
    pub last_ok: String,
    /// The daily backup is on, and the last one was saved a week ago or earlier.
    pub old: bool,
    /// The drive holds something to get back: a finished backup of this computer, or earlier copies.
    pub has_copies: bool,
    /// Another backup left its lock on the drive, and nobody renews it.
    pub lock_left: bool,
    /// Why the latest backup failed. The tool keeps it until one works.
    pub problem: Option<Trouble>,
    /// What the last backup could not read and does not hold.
    pub unsaved: Option<Unsaved>,
    pub drive: Option<Drive>,
}

/// The drive the backup is on, as the tool sees it now or saw it last. Whole gigabytes, so that the page is not
/// drawn again for every file somebody saves.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drive {
    pub name: String,
    /// None when it could not be read, which is not 0.
    pub free_gb: Option<u64>,
    /// The day of that number, only while the drive is away: 2026-12-27.
    pub seen: String,
    /// The backup's folder from the top of the drive; empty when the backup is the whole drive.
    pub folder: String,
    /// The drive is there, the folder is not.
    pub folder_gone: bool,
    pub nearly_full: bool,
}

fn parse_drive(v: &serde_json::Value) -> Option<Drive> {
    let word = |k: &str| v.get(k).and_then(|x| x.as_str()).map(nizho_shell_common::plain_text).unwrap_or_default();
    let is = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
    let name = word("name");
    (!name.trim().is_empty()).then(|| Drive {
        name, free_gb: v.get("free_gb").and_then(|x| x.as_u64()), seen: word("seen"), folder: word("folder"), folder_gone: is("folder_gone"), nearly_full: is("nearly_full"),
    })
}

/// The value of the row "Backup drive"; no row when nothing is known of a drive that is there.
pub fn drive_line(s: &Status, today: (i32, u32, u32)) -> Option<String> {
    let free = |gb: u64| if gb == 0 { "less than 1 GB free".to_string() } else { format!("{gb} GB free") };
    if !s.configured {
        return None;
    }
    let away = if s.closed { "not open" } else { "not connected" };
    Some(match (&s.drive, s.connected) {
        (None, true) => return None,
        (None, false) => "Not connected".into(),
        (Some(d), _) if d.folder_gone => format!("{}, backup folder not found", d.name),
        (Some(d), true) => d.free_gb.map_or(d.name.clone(), |gb| format!("{}, {}", d.name, free(gb))),
        (Some(d), false) => match d.free_gb.zip(friendly_day(&d.seen, today)) {
            Some((gb, day)) => {
                let free = free(gb);
                format!("{}, {away}. {}{} on {day}.", d.name, free[..1].to_uppercase(), &free[1..])
            }
            None => format!("{}, {away}", d.name),
        },
    })
}

/// "27 Dec", with the year when it is another one.
fn friendly_day(iso: &str, today: (i32, u32, u32)) -> Option<String> {
    let mut parts = iso.split('-').map(|p| p.parse::<u32>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let month = MONTHS.get((m as usize).checked_sub(1)?).filter(|_| (1..=31).contains(&d))?;
    Some(if y as i32 == today.0 { format!("{d} {month}") } else { format!("{d} {month} {y}") })
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Unsaved {
    pub text: String,
    /// None when the tool does not know how many.
    pub count: Option<usize>,
    /// Name inside the home folder, and why it could not be read. Not all of them if there are very many.
    pub items: Vec<(String, String)>,
}

impl Unsaved {
    /// "Documents/a.txt, Music and 4 more", for the row.
    pub fn short(&self) -> String {
        let names: Vec<&str> = self.items.iter().take(2).map(|i| i.0.as_str()).collect();
        match self.count.unwrap_or(self.items.len()).saturating_sub(names.len()) {
            0 => names.join(", "),
            more => format!("{} and {more} more", names.join(", ")),
        }
    }

    /// One on each line, for the window.
    pub fn list(&self) -> String {
        let mut lines: Vec<String> = self.items.iter().map(|(name, why)| if why.is_empty() { name.clone() } else { format!("{name}: {why}") }).collect();
        match self.count.unwrap_or(0).saturating_sub(lines.len()) {
            0 => {}
            more => lines.push(format!("and {more} more")),
        }
        lines.join("\n")
    }
}

fn parse_unsaved(v: &serde_json::Value) -> Option<Unsaved> {
    // A line break or another control character in a name would look like a second name.
    let word = |w: &serde_json::Value| w.as_str().map(|s| s.replace(char::is_control, "\u{fffd}"));
    let items = v.get("items")?.as_array()?.iter().filter_map(|i| Some((word(i.get(0)?)?, word(i.get(1)?)?))).collect();
    Some(Unsaved { text: v.get("text")?.as_str()?.to_string(), count: v.get("count").and_then(|c| c.as_u64()).map(|c| c as usize), items })
}

impl Status {
    pub fn unknown() -> Self {
        Status { text: "Couldn't read the backup status.".into(), ..Default::default() }
    }
}

/// What went wrong: a sentence for the page, and the exact words of the program behind it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Trouble {
    pub text: String,
    pub detail: String,
    /// How the tool ended. Only the two below mean something here.
    pub code: i32,
}

/// The chosen folder already holds a backup.
pub const HOLDS: i32 = 4;
/// The recovery key is missing or does not open the backup.
pub const NEED_KEY: i32 = 5;

/// A message about something tried on this page that the tool does not keep, such as another backup
/// that is running. It stands until the state of the backup is a different one.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub trouble: Trouble,
    pub seen: Status,
}

/// What the page explains: the tool's own record first, then what was tried here.
pub fn trouble<'a>(s: &'a Status, kept: Option<&'a Kept>) -> Option<&'a Trouble> {
    s.problem.as_ref().or_else(|| kept.filter(|k| k.seen.last_ok == s.last_ok && k.seen.configured == s.configured).map(|k| &k.trouble))
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetupDone {
    pub key: String,
    pub folder: String,
}

fn bin() -> String {
    std::env::var("NIZHO_BACKUP_BIN").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "nizho-backup".into())
}

/// Where the tool keeps what it knows, as the tool itself finds it.
pub fn state_folder() -> std::path::PathBuf {
    gtk4::glib::user_config_dir().join("nizho")
}

/// The files the tool writes when a backup is set up, waits, starts, fails or ends. Not its lock or the key.
pub fn is_state_file(name: &str) -> bool {
    ["backup.json", "backup.problem", "backup.waiting"].iter().any(|own| name.starts_with(own))
}

/// Runs the tool. On failure returns the tool's own message, without its "nizho-backup: " prefix.
const MISSING: &str = "Backups are not available on this system.";

fn run(args: &[&str]) -> Result<String, String> {
    run_said(args, "").map_err(|t| t.text)
}

/// The calls that only read: how many seconds each may take, and what is said after that. Setting up, opening,
/// backing up, restoring and removing a lock have no limit: stopping one in the middle would lose its work.
fn limit(args: &[&str]) -> Option<(&'static str, String)> {
    let (seconds, words) = match args.first() {
        Some(&"status") => ("30", Status::unknown().text),
        Some(&"snapshots") => ("60", "The list of backups did not load.".into()),
        Some(&"ls") => ("60", "The list of saved files did not load.".into()),
        _ => return None,
    };
    Some((if cfg!(test) { "1" } else { seconds }, words))
}

fn run_said(args: &[&str], input: &str) -> Result<String, Trouble> {
    let missing = |_| Trouble { text: MISSING.into(), ..Default::default() };
    let limit = limit(args);
    let mut command = match &limit {
        // -k: a program that does not stop when asked is ended 5 seconds later.
        Some((seconds, _)) => {
            let mut c = Command::new("timeout");
            c.args(["-k", "5", seconds]).arg(bin());
            c
        }
        None => Command::new(bin()),
    };
    let mut tool = command.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(missing)?;
    if let Some(mut to) = tool.stdin.take() {
        let _ = to.write_all(input.as_bytes());   // a tool that does not read it has closed it
    }
    let out = tool.wait_with_output().map_err(missing)?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    match (limit, out.status.code()) {
        // 124: stopped at the limit. No code, or 137: it had to be killed.
        (Some((_, words)), Some(124 | 137) | None) => return Err(Trouble { text: words, ..Default::default() }),
        // What `timeout` says when there is no such program.
        (Some(_), Some(126 | 127)) => return Err(Trouble { text: MISSING.into(), ..Default::default() }),
        _ => {}
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(Trouble { code: out.status.code().unwrap_or(-1), ..explain(&err) })
}

/// The tool's last line is its sentence, after "nizho-backup: ". What stands before it are the exact words
/// of the program behind it. Without a sentence of the tool, nothing is known.
fn explain(stderr: &str) -> Trouble {
    let said = stderr.trim();
    let (detail, last) = said.rsplit_once('\n').unwrap_or(("", said));
    match last.strip_prefix("nizho-backup: ") {
        Some(text) => Trouble { text: text.trim().into(), detail: detail.trim().into(), code: 0 },
        None => Trouble { text: "The backup did not finish, and Nizho does not know why.".into(), detail: said.into(), code: 0 },
    }
}

/// The status card's large line and, for a backup waiting on a low battery, the line under it.
pub fn card(s: &Status) -> (&str, Option<&str>) {
    match s.text.split_once(". ") {
        Some((first @ "Waiting for the charger", rest)) => (first, Some(rest)),
        _ => (&s.text, None),
    }
}

pub fn parse_status(json: &str) -> Status {
    let v: serde_json::Value = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(_) => return Status::unknown(),
    };
    let configured = v.get("configured").and_then(|x| x.as_bool()).unwrap_or(false);
    let connected = v.get("connected").and_then(|x| x.as_bool()).unwrap_or(false);
    let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("").to_string();
    if text.is_empty() {
        return Status::unknown();
    }
    let word = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let problem = v.get("problem").map(|p| Trouble { text: word(p, "text"), detail: word(p, "detail"), code: 0 }).filter(|p| !p.text.is_empty());
    let lock_left = v.get("lock_left").and_then(|x| x.as_bool()).unwrap_or(false);
    // An older tool does not say it: then only its first words tell.
    let has_copies = v.get("has_copies").and_then(|x| x.as_bool()).unwrap_or_else(|| !text.starts_with("No backup has finished"));
    Status { readable: true, configured, connected, closed: v.get("closed").and_then(|x| x.as_bool()).unwrap_or(false), text, last_ok: word(&v, "last_ok"), old: v.get("old").and_then(|x| x.as_bool()).unwrap_or(false), has_copies, problem, lock_left, unsaved: v.get("unsaved").and_then(parse_unsaved), drive: v.get("drive").and_then(parse_drive) }
}

/// The status card's second line.
pub fn detail(s: &Status) -> &str {
    if let Some(rest) = card(s).1 {
        rest
    } else if s.text == MISSING {
        "The nizho-backup program could not be run."
    } else if s.readable && s.configured {
        "Encrypted, on the drive you chose."
    } else {
        // What the page says of a computer without backups stands in backup_page.rs.
        ""
    }
}

/// The first sentence without its full stop, and what follows it.
fn first_sentence(text: &str) -> (&str, &str) {
    text.split_once(". ").unwrap_or((text.trim_end_matches('.'), ""))
}

/// The large line and the line under it.
pub fn headline(s: &Status) -> (String, String) {
    let first = first_sentence(&s.text).0.replace("Couldn't", "Couldn’t");
    let sub = if let Some(waits) = card(s).1 {
        // Why it waits; what stands after that has a strip of its own.
        format!("{}.", first_sentence(waits).0.trim_end_matches('.'))
    } else if !s.readable || !s.configured {
        detail(s).to_string()
    } else if first.starts_with("No backup from this computer") {
        "The drive holds earlier copies.".to_string()
    } else {
        detail(s).to_string()
    };
    (first, sub)
}

/// The large line of a backup that is a week old or older: with its day, and the page gives it the warning sign.
pub fn old_headline(s: &Status, today: (i32, u32, u32)) -> Option<String> {
    let title = headline(s).0;
    let day = friendly_day(s.last_ok.get(..10)?, today)?;
    (s.old && title.starts_with("Last backup: ")).then(|| format!("{title}, {day}"))
}

/// One strip on the page. `calm`: nothing went wrong.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub calm: bool,
    /// The sign of a calm one.
    pub icon: &'static str,
    pub title: String,
    pub text: String,
}

/// Messages whose first sentence says what happened.
const TITLED: [&str; 7] = ["Another backup", "Another recovery key", "Part of that backup", "Part of the saved backup", "That key", "Backups are set up, but", "The lock was not"];

/// What the page explains: why it did not work or why it cannot, and what was left out.
pub fn notices(s: &Status, trouble: Option<&Trouble>) -> Vec<Notice> {
    let strip = |calm: bool, title: &str, text: &str| Notice { calm, icon: if calm { "hard-drives" } else { "warning-circle" }, title: title.into(), text: text.into() };
    let mut out = Vec::new();
    let failed = ["The latest scheduled backup failed", "The latest backup failed"].into_iter().find(|f| s.text.contains(f));
    match trouble {
        Some(t) if t.text == "The backup on that drive was not changed." => out.push(strip(true, "Backups are not set up", &t.text)),
        Some(t) => {
            let (first, rest) = first_sentence(&t.text);
            if let Some(failed) = failed.filter(|_| !s.lock_left) {
                out.push(strip(false, failed, &t.text));
            } else if s.lock_left || TITLED.iter().any(|start| t.text.starts_with(start)) {
                out.push(strip(false, first, rest));
            } else if !s.configured {
                out.push(strip(false, "Backups could not be set up", &t.text));
            } else if rest.is_empty() {
                out.push(strip(false, first, rest));
            } else {
                out.push(strip(false, "The latest backup failed", &t.text));
            }
        }
        None if s.configured && s.drive.as_ref().is_some_and(|d| d.folder_gone) => out.push(strip(true, "The backup folder was not found", "The drive is connected, but the folder may have been renamed, moved or deleted.")),
        None if s.configured && s.closed => out.push(strip(true, "The backup drive is not open", "Open it in Files to back up now, or to get a file back.")),
        None if s.configured && !s.connected => out.push(strip(true, "The backup drive is not connected", "Connect it to back up, or to get a file back.")),
        None => {}
    }
    if let Some(u) = s.unsaved.as_ref().filter(|_| s.configured) {
        out.push(strip(false, "Some files were not saved", &u.text));
    }
    if let Some(d) = s.drive.as_ref().filter(|d| s.configured && s.connected && d.nearly_full) {
        // Which folder it is: another computer's can stand beside it, and a backup that was opened again keeps its own name.
        let keep = if d.folder.is_empty() { "the backup itself".to_string() } else { format!("the folder {}", d.folder.replace('-', "\u{2011}")) };
        let text = format!("Backups stop when no space is left. Delete files you no longer need from the drive, but keep {keep}.");
        out.push(Notice { icon: "warning-circle", ..strip(true, "The backup drive is nearly full", &text) });
    }
    out
}

pub fn status() -> Status {
    run(&["status", "--json"]).map(|s| parse_status(&s)).unwrap_or_else(|e| Status { text: e, ..Default::default() })
}

/// Where the backup goes for a chosen drive or folder: a folder of its own, or the chosen one if it is itself a backup.
pub fn place_for(chosen: &Path) -> std::path::PathBuf {
    if chosen.join("config").is_file() && chosen.join("keys").is_dir() { chosen.into() } else { chosen.join("nizho-backup") }
}

/// Goes on with the backup in `folder`. The key goes in on standard input, where no other program sees it.
/// Without a key the tool tries the one that is still on this computer.
pub fn open(folder: &Path, key: &str) -> Result<(), Trouble> {
    run_said(&["open", "--from", &folder.to_string_lossy()], &format!("{}\n", key.trim())).map(|_| ())
}

/// The tool writes the key into this file before it says anything, so the key is not lost.
const KEY_NOT_SHOWN: &str = "Backups are set up, but the recovery key could not be shown. Copy .config/nizho/backup.key from your home folder to a place away from this computer.";

/// The recovery key is the indented line after the "Recovery key" line.
pub fn parse_recovery_key(stdout: &str) -> Option<String> {
    let mut lines = stdout.lines();
    while let Some(l) = lines.next() {
        if l.starts_with("Recovery key") {
            return lines.next().map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        }
    }
    None
}

pub fn setup(folder: &Path) -> Result<SetupDone, Trouble> {
    let f = folder.to_string_lossy().into_owned();
    let out = run_said(&["setup", "--to", &f], "")?;
    let key = parse_recovery_key(&out).ok_or_else(|| Trouble { text: KEY_NOT_SHOWN.into(), ..Default::default() })?;
    Ok(SetupDone { key, folder: f })
}

pub fn backup_now() -> Result<(), Trouble> {
    run_said(&["now"], "").map(|_| ())
}

/// A path inside the home folder, written relative to it, such as Documents/report.odt.
pub fn valid_restore_path(p: &str) -> bool {
    let p = p.trim();
    !p.is_empty() && !p.starts_with('/') && !p.starts_with('~') && !p.split('/').any(|c| c == "..")
}

/// Restores from one chosen backup (its id), or the newest when there is none. The path goes after
/// `--`, so a name that starts with a dash is never read as an option.
/// Restores every one of `paths` into the one empty folder `target`, in a single run of the tool (it
/// refuses a folder that is not empty, so the items cannot be restored one call at a time).
pub fn restore(paths: &[&str], target: &Path, snapshot: Option<&str>) -> Result<String, String> {
    if paths.is_empty() || !paths.iter().all(|p| valid_restore_path(p)) {
        return Err("The path starts in your home folder, for example Documents/report.odt.".into());
    }
    let t = target.to_string_lossy().into_owned();
    let mut args = vec!["restore", "--to", &t];
    if let Some(id) = snapshot {
        args.extend(["--snapshot", id]);
    }
    args.push("--");
    args.extend(paths); // as they are: a name can begin or end with a space, and without it another file can be meant
    let out = run(&args)?;
    let done: Vec<&str> = out.lines().filter(|l| l.starts_with("Restored to ")).collect();
    Ok(match done.as_slice() {
        [one] => one.to_string(),
        [] => "Restored.".to_string(),
        many => format!("Restored {} items to {}. Your current files were not changed.", many.len(), t),
    })
}

// ── Browsing a backup ───────────────────────────────────────────────────────

/// One thing inside a folder of a backup.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: String,
}

/// One saved backup: its id, when it was made and whether it is certainly not from this computer as it is set up now.
#[derive(Debug, Clone, PartialEq)]
pub struct Snap {
    pub id: String,
    pub time: String,
    pub other: bool,
}

/// The line in the list of backups.
pub fn snap_label(s: &Snap, today: (i32, u32, u32)) -> String {
    let when = friendly_time(&s.time, today);
    if s.other { format!("{when} (other computer or setup)") } else { when }
}

/// The newest that is not from elsewhere, or else the newest. The list is newest first.
pub fn first_choice(snaps: &[Snap]) -> usize {
    snaps.iter().position(|s| !s.other).unwrap_or(0)
}

pub fn parse_entries(json: &str) -> Result<Vec<Entry>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| "The list of saved files could not be read.".to_string())?;
    let items = v.as_array().ok_or("The list of saved files could not be read.")?;
    Ok(items
        .iter()
        .filter_map(|e| {
            let name = e.get("name")?.as_str()?.to_string();
            if name.is_empty() || name.contains('/') {
                return None;
            }
            Some(Entry {
                name,
                is_dir: e.get("type").and_then(|t| t.as_str()) == Some("dir"),
                size: e.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
                mtime: e.get("mtime").and_then(|m| m.as_str()).unwrap_or("").to_string(),
            })
        })
        .collect())
}

/// Newest first, as the tool sorts them.
pub fn parse_snaps(json: &str) -> Result<Vec<Snap>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| "The list of backups could not be read.".to_string())?;
    let items = v.as_array().ok_or("The list of backups could not be read.")?;
    Ok(items
        .iter()
        .filter_map(|s| {
            let other = s.get("other").and_then(|o| o.as_bool()).unwrap_or(false);
            Some(Snap { id: s.get("id")?.as_str()?.to_string(), time: s.get("time")?.as_str()?.to_string(), other })
        })
        .collect())
}

/// Takes away the lock that another backup left. The tool looks once more whether it is still the same one.
pub fn unlock() -> Result<(), Trouble> {
    run_said(&["unlock"], "").map(|_| ())
}

pub fn snapshots() -> Result<Vec<Snap>, String> {
    parse_snaps(&run(&["snapshots", "--json"])?)
}

/// A folder inside the home folder, written relative to it. The empty string is the home folder.
pub fn valid_browse_path(p: &str) -> bool {
    !p.starts_with('/') && !p.split('/').any(|c| c == "..")
}

/// What is directly inside `path` ("" for the home folder) in the backup `snapshot`.
/// The path goes after `--`, so a folder name that starts with a dash is not read as an option.
pub fn list(path: &str, snapshot: &str) -> Result<Vec<Entry>, String> {
    if !valid_browse_path(path) {
        return Err("That folder is outside your home folder.".into());
    }
    let p = if path.is_empty() { "." } else { path };
    parse_entries(&run(&["ls", "--json", "--snapshot", snapshot, "--", p])?)
}

pub fn child_path(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") }
}

pub fn parent_path(folder: &str) -> String {
    folder.rsplit_once('/').map(|(p, _)| p.to_string()).unwrap_or_default()
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// "Today 14:05", "Yesterday 09:30", "3 Nov, 14:05" or, from another year, "3 Nov 2025, 14:05".
/// `today` is (year, month, day) of the current day. `iso` is the time as the tool prints it.
pub fn friendly_time(iso: &str, today: (i32, u32, u32)) -> String {
    let num = |a: usize, b: usize| iso.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi)) = (num(0, 4), num(5, 7), num(8, 10), num(11, 13), num(14, 16)) else {
        return "Unknown time".into();
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return "Unknown time".into();
    }
    let clock = format!("{h:02}:{mi:02}");
    let ago = days_from_civil(today.0 as i64, today.1 as i64, today.2 as i64) - days_from_civil(y, mo, d);
    match ago {
        0 => format!("Today {clock}"),
        1 => format!("Yesterday {clock}"),
        _ if y == today.0 as i64 => format!("{d} {}, {clock}", MONTHS[(mo - 1) as usize]),
        _ => format!("{d} {} {y}, {clock}", MONTHS[(mo - 1) as usize]),
    }
}

pub fn friendly_size(n: u64) -> String {
    if n < 1000 {
        return if n == 1 { "1 byte".into() } else { format!("{n} bytes") };
    }
    let mut v = n as f64 / 1000.0;
    for unit in ["KB", "MB", "GB"] {
        if v < 1000.0 || unit == "GB" {
            return format!("{v:.1} {unit}");
        }
        v /= 1000.0;
    }
    unreachable!()
}

/// For the tests: a script that stands in for a program. Another program writes it. Were it written
/// here, a program that another test starts at that moment could still hold it open for writing, and
/// Linux does not start such a file ("Text file busy").
#[cfg(test)]
pub fn stand_in(path: &Path, text: &str) {
    let done = Command::new("sh").args(["-c", r#"printf %s "$2" > "$1" && chmod 755 "$1""#, "sh"]).arg(path).arg(text).status();
    assert!(done.unwrap().success());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // The tests below point NIZHO_BACKUP_BIN at a stand-in script, so they cannot run side by side.
    static LOCK: Mutex<()> = Mutex::new(());

    fn fake(script: &str) -> (tempdir::Dir, std::sync::MutexGuard<'static, ()>) {
        let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = tempdir::Dir::new();
        let p = d.path().join("nizho-backup");
        stand_in(&p, &format!("#!/bin/sh\n{script}\n"));
        std::env::set_var("NIZHO_BACKUP_BIN", &p);
        (d, g)
    }

    mod tempdir {
        pub struct Dir(std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                let p = std::env::temp_dir().join(format!("nizho-backup-test-{}-{:?}", std::process::id(), std::thread::current().id()));
                let _ = std::fs::remove_dir_all(&p);
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
            pub fn path(&self) -> &std::path::Path { &self.0 }
        }
        impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    }

    fn on(drive: &str, connected: bool) -> Status {
        parse_status(&format!(r#"{{"configured": true, "connected": {connected}, "last_ok": "2026-12-27T10:00:00", "text": "Last backup: just now.", "drive": {drive}}}"#))
    }

    #[test]
    fn the_drive_row_says_what_is_known_and_no_more() {
        let line = |drive: &str, connected: bool| drive_line(&on(drive, connected), (2026, 12, 29));
        let t7 = r#"{"name": "Samsung PSSD T7", "free_gb": 412, "folder": "nizho-backup", "nearly_full": false}"#;
        assert_eq!(line(t7, true).unwrap(), "Samsung PSSD T7, 412 GB free");
        assert_eq!(line(r#"{"name": "T7", "free_gb": 0, "nearly_full": true}"#, true).unwrap(), "T7, less than 1 GB free");
        assert_eq!(line(r#"{"name": "T7"}"#, true).unwrap(), "T7", "a number that could not be read is not 0");
        assert_eq!(line(r#"{"name": "T7", "free_gb": 412, "seen": "2026-12-27"}"#, false).unwrap(), "T7, not connected. 412 GB free on 27 Dec.");
        assert_eq!(line(r#"{"name": "T7", "free_gb": 0, "seen": "2025-01-03"}"#, false).unwrap(), "T7, not connected. Less than 1 GB free on 3 Jan 2025.");
        for no_day in ["", "yesterday", "2026-13-01", "2026-00-01", "2026-12-40"] {
            assert_eq!(line(&format!(r#"{{"name": "T7", "free_gb": 4, "seen": "{no_day}"}}"#), false).unwrap(), "T7, not connected");
        }
        assert_eq!(line(r#"{"name": "T7", "folder_gone": true}"#, false).unwrap(), "T7, backup folder not found");
        assert_eq!(line("{}", false).unwrap(), "Not connected");
        // An older tool, or one that knows nothing: no row.
        assert_eq!(line("{}", true), None);
        assert_eq!(drive_line(&Status { configured: false, ..on(t7, true) }, (2026, 12, 29)), None);
        assert_eq!(line("{\"name\": \"a\u{202e}b\\nc\"}", true).unwrap(), "abc", "nothing in a name turns the line round or breaks it");
    }

    #[test]
    fn a_nearly_full_drive_is_said_with_the_folder_to_keep() {
        let said = |drive: &str, connected: bool| notices(&on(drive, connected), None);
        let full = said(r#"{"name": "T7", "free_gb": 3, "folder": "old/nizho-backup", "nearly_full": true}"#, true);
        assert_eq!(full.len(), 1);
        assert_eq!((full[0].calm, full[0].title.as_str()), (true, "The backup drive is nearly full"));
        assert_eq!(full[0].text, "Backups stop when no space is left. Delete files you no longer need from the drive, but keep the folder old/nizho\u{2011}backup.");
        assert!(said(r#"{"name": "T7", "free_gb": 3, "folder": "", "nearly_full": true}"#, true)[0].text.ends_with("but keep the backup itself."));
        assert!(said(r#"{"name": "T7", "free_gb": 300, "folder": "nizho-backup", "nearly_full": false}"#, true).is_empty());
        let gone = said(r#"{"name": "T7", "folder_gone": true}"#, false);
        assert_eq!((gone.len(), gone[0].title.as_str()), (1, "The backup folder was not found"));
        assert_eq!(said(r#"{"name": "T7"}"#, false)[0].title, "The backup drive is not connected");
        let closed = parse_status(r#"{"configured": true, "connected": false, "closed": true, "text": "Last backup: 2 hours ago. The backup drive is not open.", "drive": {"name": "T7", "free_gb": 412, "seen": "2026-12-29"}}"#);
        assert_eq!(notices(&closed, None)[0].title, "The backup drive is not open");
        assert_eq!(drive_line(&closed, (2026, 12, 29)).unwrap(), "T7, not open. 412 GB free on 29 Dec.");
    }

    #[test]
    fn only_the_tools_own_state_files_make_the_page_read_again() {
        for (name, own) in [("backup.json", true), ("backup.json.tmp", true), ("backup.problem", true), ("backup.waiting", true),
                            ("backup.lock", false), ("backup.key", false), ("backup.runs", false), ("settings.json", false)] {
            assert_eq!(is_state_file(name), own, "{name}");
        }
    }

    #[test]
    fn status_json_becomes_plain_words() {
        let s = parse_status(r#"{"configured": true, "connected": true, "text": "Last backup: 2 hours ago."}"#);
        assert_eq!(s, Status { readable: true, configured: true, connected: true, text: "Last backup: 2 hours ago.".into(), has_copies: true, ..Default::default() });
        let n = parse_status(r#"{"configured": false, "text": "Backups are not set up."}"#);
        assert!(!n.configured && !n.connected);
    }

    #[test]
    fn files_that_were_not_saved_are_named_and_counted() {
        let s = parse_status(r#"{"configured": true, "text": "Last backup: just now. Some files were not saved.",
            "unsaved": {"count": 5, "text": "5 files or folders could not be read.", "items": [["a & b", "permission denied"], ["c\nd", ""], ["e", ""]]}}"#);
        let u = s.unsaved.clone().unwrap();
        let said = |s: &Status, t: Option<&Trouble>| notices(s, t).into_iter().map(|n| (n.title, n.text)).collect::<Vec<_>>();
        let left = ("Some files were not saved".to_string(), "5 files or folders could not be read.".to_string());
        let s = Status { configured: true, connected: true, ..s };
        assert_eq!(said(&s, None), [left.clone()]);
        assert_eq!(u.short(), "a & b, c\u{fffd}d and 3 more");
        assert_eq!(u.list(), "a & b: permission denied\nc\u{fffd}d\ne\nand 2 more");
        let failed = Trouble { text: "The backup drive is full.".into(), ..Default::default() };
        assert_eq!(said(&s, Some(&failed)), [("The backup drive is full".to_string(), String::new()), left]);
        assert_eq!(Unsaved { count: Some(1), items: vec![("a".into(), "".into())], ..u }.short(), "a");
        assert_eq!(parse_status(r#"{"text": "x"}"#).unsaved, None);
    }

    #[test]
    fn older_copies_that_are_damaged_do_not_make_the_latest_backup_a_failed_one() {
        let tool = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../backup/nizho-backup")).unwrap();
        let text = "Part of the saved backup could not be read. It may be damaged.";
        assert!(tool.contains(text));
        let s = parse_status(&format!(r#"{{"configured": true, "connected": true, "text": "Last backup: just now.", "problem": {{"kind": "damaged", "text": "{text} Do not delete anything on the drive.", "detail": "x"}}}}"#));
        let n = notices(&s, trouble(&s, None));
        assert_eq!((n.len(), n[0].title.as_str(), n[0].text.as_str()), (1, "Part of the saved backup could not be read", "It may be damaged. Do not delete anything on the drive."));
    }

    #[test]
    fn a_backup_that_is_a_week_old_is_a_warning_with_its_day() {
        let s = |old: bool, last: &str, text: &str| parse_status(&format!(r#"{{"configured": true, "connected": false, "old": {old}, "last_ok": "{last}", "text": "{text}"}}"#));
        let away = "Last backup: 9 days ago. The backup drive is not connected.";
        let today = (2026, 12, 29);
        assert_eq!(old_headline(&s(true, "2026-12-20T10:00:00", away), today).as_deref(), Some("Last backup: 9 days ago, 20 Dec"));
        assert_eq!(old_headline(&s(true, "2025-12-20T10:00:00", "Last backup: 374 days ago."), today).as_deref(), Some("Last backup: 374 days ago, 20 Dec 2025"));
        assert_eq!(old_headline(&s(false, "2026-12-20T10:00:00", away), today), None, "no schedule, or not that old");
        assert_eq!(old_headline(&s(true, "", away), today), None);
        assert_eq!(old_headline(&parse_status(r#"{"configured": true, "last_ok": "2026-12-20T10:00:00", "text": "Last backup: 9 days ago."}"#), today), None, "an older tool");
    }

    #[test]
    fn a_waiting_backup_is_said_in_two_lines() {
        let s = parse_status(r#"{"configured": true, "connected": true, "text": "Waiting for the charger. Battery is at 20 % or less."}"#);
        assert_eq!(card(&s), ("Waiting for the charger", Some("Battery is at 20 % or less.")));
        let n = parse_status(r#"{"configured": true, "text": "Last backup: just now."}"#);
        assert_eq!(card(&n), ("Last backup: just now.", None));
    }

    #[test]
    fn unreadable_status_says_so_instead_of_claiming_something() {
        assert_eq!(parse_status("not json"), Status::unknown());
        assert_eq!(parse_status(r#"{"configured": true}"#), Status::unknown());
    }

    #[test]
    fn recovery_key_is_the_line_after_its_heading() {
        let out = "Backups are set up.\nBackup folder: /x\nRecovery key (write this down or keep a copy somewhere other than this computer):\n  abc_DEF-123\nIf this computer is lost...\n";
        assert_eq!(parse_recovery_key(out), Some("abc_DEF-123".into()));
        assert_eq!(parse_recovery_key("Backups are set up.\n"), None);
    }

    #[test]
    fn restore_paths_must_stay_inside_the_home_folder() {
        assert!(valid_restore_path("Documents/report.odt"));
        assert!(valid_restore_path("  Pictures  "));
        for bad in ["", "  ", "/etc/passwd", "~/x", "../x", "a/../../b"] {
            assert!(!valid_restore_path(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_failed_run_shows_the_tools_own_message_without_its_prefix() {
        let (_d, _g) = fake("echo 'nizho-backup: The backup drive is not connected: /run/media/x' >&2; exit 1");
        assert_eq!(backup_now(), Err(Trouble { text: "The backup drive is not connected: /run/media/x".into(), detail: "".into(), code: 1 }));
    }

    #[test]
    fn the_exact_words_come_apart_from_the_sentence_and_nothing_is_guessed() {
        assert_eq!(explain("Fatal: a\nb\nnizho-backup: The backup drive is full.\n"),
                   Trouble { text: "The backup drive is full.".into(), detail: "Fatal: a\nb".into(), code: 0 });
        for odd in ["", "Traceback (most recent call last):\nValueError: x", "nizho-backup now: error: unknown option"] {
            let t = explain(odd);
            assert_eq!(t.text, "The backup did not finish, and Nizho does not know why.");
            assert_eq!(t.detail, odd);
        }
    }

    #[test]
    fn the_reason_the_tool_kept_is_shown_and_one_from_this_page_only_while_nothing_changed() {
        let failed = parse_status(r#"{"configured": true, "connected": true, "last_ok": "2026-12-23T10:00:00", "text": "Last backup: 3 days ago. The latest backup failed.",
            "problem": {"kind": "full", "text": "The backup drive is full.", "detail": "no space left on device"}}"#);
        let here = Kept { trouble: Trouble { text: "Another backup is already running.".into(), ..Default::default() },
                          seen: Status { problem: None, ..failed.clone() } };
        assert_eq!(trouble(&failed, None).unwrap().detail, "no space left on device");
        assert_eq!(trouble(&failed, Some(&here)).unwrap().text, "The backup drive is full.");
        assert_eq!(trouble(&here.seen, Some(&here)).unwrap().text, "Another backup is already running.");
        let worked = Status { last_ok: "2026-12-26T10:00:00".into(), ..here.seen.clone() };
        assert_eq!(trouble(&worked, Some(&here)), None);
        assert_eq!(trouble(&worked, None), None);
        let waits = Status { text: "Waiting for the charger. Battery is at 20 % or less. The latest scheduled backup failed.".into(), ..failed };
        assert_eq!(headline(&waits), ("Waiting for the charger".into(), "Battery is at 20 % or less.".into()));
        assert_eq!(notices(&waits, trouble(&waits, None)), [Notice { calm: false, icon: "warning-circle", title: "The latest scheduled backup failed".into(), text: "The backup drive is full.".into() }]);
        assert_eq!(headline(&worked), ("Last backup: 3 days ago".into(), "Encrypted, on the drive you chose.".into()));
        assert_eq!(notices(&worked, None), []);
    }

    #[test]
    fn what_was_tried_here_is_titled_by_what_happened() {
        let s = |configured: bool, lock_left: bool| Status { readable: true, configured, connected: true, lock_left, text: "Last backup: 2 days ago.".into(), ..Default::default() };
        let one = |s: &Status, text: &str| {
            let t = Trouble { text: text.into(), ..Default::default() };
            let n = notices(s, Some(&t)).remove(0);
            (n.calm, n.title, n.text)
        };
        assert_eq!(one(&s(false, false), "That drive is full."), (false, "Backups could not be set up".into(), "That drive is full.".into()));
        assert_eq!(one(&s(true, false), "Another backup or restore is already running. Wait until it is finished."),
                   (false, "Another backup or restore is already running".into(), "Wait until it is finished.".into()));
        assert_eq!(one(&s(true, true), "Another backup on this drive did not finish. Remove the lock."),
                   (false, "Another backup on this drive did not finish".into(), "Remove the lock.".into()));
        assert_eq!(one(&s(false, false), "The backup on that drive was not changed."),
                   (true, "Backups are not set up".into(), "The backup on that drive was not changed.".into()));
    }

    #[test]
    fn a_call_that_only_reads_is_not_waited_for_without_an_end() {
        let (_d, _g) = fake("sleep 4; echo '{\"text\": \"x\"}'");
        let started = std::time::Instant::now();
        assert_eq!(status(), Status::unknown());
        assert_eq!(snapshots(), Err("The list of backups did not load.".into()));
        assert_eq!(list("", "abc"), Err("The list of saved files did not load.".into()));
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn a_backup_and_a_restore_are_never_cut_off() {
        let (_d, _g) = fake("sleep 2");
        assert_eq!(backup_now(), Ok(()));
        for args in [["setup"], ["open"], ["now"], ["restore"], ["unlock"]] {
            assert_eq!(limit(&args), None, "{args:?}");
        }
    }

    #[test]
    fn a_missing_tool_is_reported_plainly() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("NIZHO_BACKUP_BIN", "/nonexistent/nizho-backup");
        assert_eq!(backup_now().unwrap_err().text, "Backups are not available on this system.");
        // Nothing is offered that cannot work, and the card says why.
        let s = status();
        assert!(!s.configured && !s.readable);
        assert_eq!(detail(&s), "The nizho-backup program could not be run.");
    }

    #[test]
    fn a_refused_setup_keeps_its_sentence_and_the_exact_words() {
        let (_d, _g) = fake("printf 'write x: no space left on device\\nnizho-backup: That drive is full.\\n' >&2; exit 1");
        assert_eq!(setup(Path::new("/x")), Err(Trouble { text: "That drive is full.".into(), detail: "write x: no space left on device".into(), code: 1 }));
    }

    #[test]
    fn a_backup_from_before_is_opened_with_a_key_that_is_no_argument() {
        let (d, _g) = fake("d=$(dirname \"$0\"); echo \"$@\" > \"$d/args\"; read -r k; echo \"$k\" > \"$d/key\"; \
                            [ \"$k\" = KEY-1 ] || { echo 'nizho-backup: That key does not open this backup.' >&2; exit 5; }");
        let no = open(Path::new("/drive/nizho-backup"), "x").unwrap_err();
        assert_eq!((no.code, no.text.as_str()), (NEED_KEY, "That key does not open this backup."));
        assert_eq!(open(Path::new("/drive/nizho-backup"), " KEY-1 \n"), Ok(()));
        assert_eq!(std::fs::read_to_string(d.path().join("args")).unwrap(), "open --from /drive/nizho-backup\n");
        assert_eq!(std::fs::read_to_string(d.path().join("key")).unwrap(), "KEY-1\n");
    }

    #[test]
    fn a_folder_that_is_a_backup_is_not_given_another_one_inside() {
        let d = tempdir::Dir::new();
        assert_eq!(place_for(d.path()), d.path().join("nizho-backup"));
        std::fs::write(d.path().join("config"), "").unwrap();
        assert_eq!(place_for(d.path()), d.path().join("nizho-backup"), "a file named config is not a backup");
        std::fs::create_dir(d.path().join("keys")).unwrap();
        assert_eq!(place_for(d.path()), d.path());
    }

    #[test]
    fn setup_returns_the_key_and_folder() {
        let (_d, _g) = fake("printf 'Backups are set up.\\nBackup folder: %s\\nRecovery key (keep a copy):\\n  KEY-1\\nOK\\n' \"$3\"");
        let done = setup(Path::new("/media/drive/nizho-backup")).unwrap();
        assert_eq!(done, SetupDone { key: "KEY-1".into(), folder: "/media/drive/nizho-backup".into() });
    }

    #[test]
    fn restore_reports_where_the_file_went_and_refuses_bad_paths_without_running_anything() {
        let (d, _g) = fake("echo ran >> \"$(dirname \"$0\")/ran\"; echo 'Restored to /tmp/r/home/u/Documents/a.txt'; echo 'Your existing files were not touched.'");
        assert!(restore(&["/etc/passwd"], Path::new("/tmp/r"), None).is_err());
        assert!(restore(&["../x"], Path::new("/tmp/r"), None).is_err());
        assert!(restore(&["Documents/a.txt", "../x"], Path::new("/tmp/r"), None).is_err(), "one bad path refuses all");
        assert!(restore(&[], Path::new("/tmp/r"), None).is_err());
        assert!(!d.path().join("ran").exists(), "a refused path never reaches the tool");
        assert_eq!(restore(&["Documents/a.txt"], Path::new("/tmp/r"), None).unwrap(), "Restored to /tmp/r/home/u/Documents/a.txt");
        assert!(d.path().join("ran").exists());
    }

    #[test]
    fn entries_parse_from_the_tools_json() {
        let j = r#"[{"name":"Old","type":"dir","size":0,"mtime":"2026-11-09T10:00:00+05:30"},
                    {"name":"Ärger notes.txt","type":"file","size":2,"mtime":"2026-11-09T10:01:00+05:30"},
                    {"type":"file"}, {"name":"a/b","type":"file"}]"#;
        let e = parse_entries(j).unwrap();
        assert_eq!(e.len(), 2, "entries without a usable name are skipped");
        assert_eq!(e[0], Entry { name: "Old".into(), is_dir: true, size: 0, mtime: "2026-11-09T10:00:00+05:30".into() });
        assert_eq!(e[1].name, "Ärger notes.txt");
        assert!(!e[1].is_dir && e[1].size == 2);
        assert_eq!(parse_entries("[]").unwrap(), vec![]);
        assert!(parse_entries("oops").is_err());
        assert!(parse_entries(r#"{"name":"x"}"#).is_err());
    }

    #[test]
    fn snapshots_parse_in_the_order_given() {
        let s = parse_snaps(r#"[{"id":"b2","time":"2026-11-09T10:00:00+05:30"},{"id":"a1","time":"2026-11-08T10:00:00+05:30"},{"id":"x"}]"#).unwrap();
        assert_eq!(s.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["b2", "a1"]);
        assert!(parse_snaps("nope").is_err());
    }

    #[test]
    fn copies_from_elsewhere_are_named_and_not_chosen_first() {
        let both = parse_snaps(r#"[{"id":"b","time":"2026-11-09T18:00:00+05:30","other":true},{"id":"a","time":"2026-11-09T09:00:00+05:30","other":false}]"#).unwrap();
        assert_eq!(first_choice(&both), 1);
        assert_eq!(first_choice(&both[..1]), 0, "after a new installation there are only those from before");
        let today = (2026, 11, 9);
        assert_eq!(snap_label(&both[0], today), format!("{} (other computer or setup)", friendly_time(&both[0].time, today)));
        assert_eq!(snap_label(&both[1], today), friendly_time(&both[1].time, today));
    }

    #[test]
    fn browse_paths_stay_inside_the_home_folder() {
        assert!(valid_browse_path("") && valid_browse_path("Documents/Old") && valid_browse_path("-rf") && valid_browse_path("~x"));
        for bad in ["/etc", "../x", "a/../b", ".."] {
            assert!(!valid_browse_path(bad), "{bad:?}");
        }
        assert_eq!(child_path("", "Documents"), "Documents");
        assert_eq!(child_path("Documents", "Old"), "Documents/Old");
        assert_eq!(parent_path("Documents/Old"), "Documents");
        assert_eq!(parent_path("Documents"), "");
        assert_eq!(parent_path(""), "");
    }

    #[test]
    fn dates_are_in_plain_words() {
        let today = (2026, 11, 10);
        assert_eq!(friendly_time("2026-11-10T14:05:33.5+05:30", today), "Today 14:05");
        assert_eq!(friendly_time("2026-11-09T09:30:00Z", today), "Yesterday 09:30");
        assert_eq!(friendly_time("2026-11-03T07:00:00Z", today), "3 Nov, 07:00");
        assert_eq!(friendly_time("2025-12-31T23:59:00Z", today), "31 Dec 2025, 23:59");
        assert_eq!(friendly_time("2026-10-31T10:00:00Z", (2026, 11, 1)), "Yesterday 10:00", "across a month end");
        assert_eq!(friendly_time("garbage", today), "Unknown time");
        assert_eq!(friendly_time("2026-13-01T10:00:00Z", today), "Unknown time");
    }

    #[test]
    fn sizes_are_in_plain_words() {
        assert_eq!(friendly_size(0), "0 bytes");
        assert_eq!(friendly_size(1), "1 byte");
        assert_eq!(friendly_size(999), "999 bytes");
        assert_eq!(friendly_size(5000), "5.0 KB");
        assert_eq!(friendly_size(2_500_000), "2.5 MB");
    }

    #[test]
    fn listing_asks_the_tool_with_the_path_after_double_dash() {
        let (d, _g) = fake("echo \"$@\" > \"$(dirname \"$0\")/args\"; echo '[{\"name\":\"a.txt\",\"type\":\"file\",\"size\":3,\"mtime\":\"2026-11-09T10:00:00Z\"}]'");
        let e = list("-rf/sub", "abc123").unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(std::fs::read_to_string(d.path().join("args")).unwrap().trim(), "ls --json --snapshot abc123 -- -rf/sub");
        list("", "abc123").unwrap();
        assert_eq!(std::fs::read_to_string(d.path().join("args")).unwrap().trim(), "ls --json --snapshot abc123 -- .");
    }

    #[test]
    fn a_bad_listing_path_never_reaches_the_tool() {
        let (d, _g) = fake("echo ran > \"$(dirname \"$0\")/ran\"; echo '[]'");
        assert!(list("../x", "abc").is_err());
        assert!(list("/etc", "abc").is_err());
        assert!(!d.path().join("ran").exists());
    }

    #[test]
    fn listing_errors_show_the_tools_own_words() {
        let (d, _g) = fake("echo \"nizho-backup: $(cat \"$(dirname \"$0\")/msg\")\" >&2; exit 1");
        std::fs::write(d.path().join("msg"), "Documents/x was not found in that backup.").unwrap();
        assert_eq!(list("Documents/x", "abc"), Err("Documents/x was not found in that backup.".into()));
        std::fs::write(d.path().join("msg"), "The backup drive is not connected: /run/media/x").unwrap();
        assert_eq!(snapshots(), Err("The backup drive is not connected: /run/media/x".into()));
    }

    #[test]
    fn restoring_from_a_chosen_backup_passes_its_id_and_the_path_after_double_dash() {
        let (d, _g) = fake("echo \"$@\" > \"$(dirname \"$0\")/args\"; echo 'Restored to /tmp/r/x'");
        restore(&["Documents/a.txt"], Path::new("/tmp/r"), Some("abc123")).unwrap();
        assert_eq!(std::fs::read_to_string(d.path().join("args")).unwrap().trim(), "restore --to /tmp/r --snapshot abc123 -- Documents/a.txt");
        restore(&["Pictures"], Path::new("/tmp/r"), None).unwrap();
        assert_eq!(std::fs::read_to_string(d.path().join("args")).unwrap().trim(), "restore --to /tmp/r -- Pictures");
    }

    #[test]
    fn a_name_that_ends_with_a_space_is_not_taken_for_another() {
        let (d, _g) = fake("for a in \"$@\"; do echo \"[$a]\"; done > \"$(dirname \"$0\")/args\"; echo 'Restored to /tmp/r/x'");
        restore(&["Documents/letter ", " list"], Path::new("/tmp/r"), Some("abc123")).unwrap();
        let args = std::fs::read_to_string(d.path().join("args")).unwrap();
        assert!(args.ends_with("[--]\n[Documents/letter ]\n[ list]\n"), "{args}");
    }

    #[test]
    fn several_items_go_to_the_tool_in_one_call_and_are_counted() {
        let (d, _g) = fake("echo \"$@\" > \"$(dirname \"$0\")/args\"; echo 'Restored to /tmp/r/Documents/a.txt'; echo 'Restored to /tmp/r/Pictures'");
        let msg = restore(&["Documents/a.txt", "Pictures"], Path::new("/tmp/r"), Some("abc123")).unwrap();
        assert_eq!(std::fs::read_to_string(d.path().join("args")).unwrap().trim(),
                   "restore --to /tmp/r --snapshot abc123 -- Documents/a.txt Pictures");
        assert_eq!(msg, "Restored 2 items to /tmp/r. Your current files were not changed.");
    }

    #[test]
    fn the_kept_copies_text_matches_what_nizho_backup_keeps() {
        let tool = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../backup/nizho-backup"))
            .expect("backup/nizho-backup");
        let line = tool.lines().find(|l| l.starts_with("KEEP = ")).expect("KEEP line");
        assert_eq!(line, r#"KEEP = ["--keep-daily", "7", "--keep-weekly", "4", "--keep-monthly", "6"]"#);
        assert!(KEEP_TEXT.contains("7 daily") && KEEP_TEXT.contains("4 weekly") && KEEP_TEXT.contains("6 monthly"));
    }
}
