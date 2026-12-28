//! Talking to the installer backend (`nizho-install`, run as root). The screens never touch a
//! disk themselves: they ask the backend to probe, to plan and, after the review, to apply.
//!
//! The backend is started without a shell. By default it is `/usr/libexec/nizho-install`,
//! through `pkexec` when this app is not root (polkit action org.nizho.install: an
//! administrator password, kept for a few minutes so probing and planning ask only once);
//! NIZHO_INSTALL_BACKEND replaces that command (words split on spaces) for previews and tests.

use serde::Deserialize;
use gtk4::prelude::ToVariant;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

pub const BACKEND: &str = "/usr/libexec/nizho-install";
pub const LOG: &str = "/run/nizho-install/install.log";
/// The image bootc installs from: on the live ISO, the OCI directory it carries (the
/// registry's layers as they are, so the first update downloads only what is new);
/// elsewhere, the published image in podman's storage.
pub const LIVE_IMAGE: &str = "/usr/lib/nizho-install/image";
pub const DEFAULT_IMAGE: &str = "ghcr.io/nizho-os/nizho:latest";

pub fn default_image() -> String {
    if std::path::Path::new(LIVE_IMAGE).join("index.json").exists() {
        format!("oci:{LIVE_IMAGE}")
    } else {
        DEFAULT_IMAGE.into()
    }
}

const GIB: u64 = 1 << 30;
const MIB: u64 = 1 << 20;

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Disk {
    pub path: String,
    #[serde(default)]
    pub model: Option<String>,
    /// As the backend read it; `apply` is told it with the disk that was confirmed.
    #[serde(default)]
    pub serial: Option<String>,
    pub size_bytes: u64,
    #[serde(default)]
    pub partitions: Vec<serde_json::Value>,
    /// What is on the disk directly, not in a partition (LVM, RAID, a filesystem).
    #[serde(default)]
    pub fs: Option<String>,
    #[serde(default)]
    pub has_windows: bool,
    #[serde(default)]
    pub in_use: bool,
}

impl Disk {
    /// "Samsung SSD 980", or "Disk" when the disk reports no model.
    pub fn name(&self) -> String {
        self.model.clone().map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).unwrap_or_else(|| "Disk".into())
    }
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Row {
    #[serde(default)]
    pub raw_size: Option<u64>,
    #[serde(default)]
    pub activity: String,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Plan {
    pub mode: String,
    pub disk: Disk,
    pub encrypt: bool,
    #[serde(default)]
    pub tpm: bool,
    pub rows: Vec<Row>,
    pub entry_label: String,
    /// The start partition that is shared, when one is.
    #[serde(default)]
    pub esp_node: Option<String>,
    pub warnings: Vec<String>,
    pub review: Vec<String>,
    /// What Nizho looks like in Windows' Disk Management; shown as given on the last page.
    #[serde(default)]
    pub windows_view: String,
    /// The start menu gets a Windows entry.
    #[serde(default)]
    pub windows_in_menu: bool,
    /// What to know about a Windows on another disk; shown as given.
    #[serde(default)]
    pub windows_note: Option<String>,
}

impl Plan {
    /// Total size of every partition this plan creates (boot, system and, when Nizho makes its
    /// own, the EFI partition). Rows kept as they are do not count.
    pub fn created_size(&self) -> u64 {
        self.rows.iter().filter(|r| r.activity == "create").filter_map(|r| r.raw_size).sum()
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Outcome {
    pub kept_unchanged: bool,
    pub windows_boot_files_unchanged: Option<bool>,
    #[serde(default)]
    pub fallback_unchanged: Option<bool>,
    pub boot_entry: Option<String>,
    /// Shown once on the last page; the backend never logs it.
    pub recovery_key: Option<String>,
    /// The installer's firmware check line; non-empty only when that check passed.
    #[serde(default)]
    pub firmware: String,
    /// Whether the start option of a Nizho on another disk was put back; None when there was none to put back.
    #[serde(default)]
    pub other_nizho_back: Option<bool>,
    /// It could not be checked whether one was lost.
    #[serde(default)]
    pub other_nizho_unchecked: bool,
}

/// One line of "Check this laptop". The backend decides everything; the screen only shows it.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct CheckItem {
    pub title: String,
    /// "fine", "action" or "unknown".
    pub status: String,
    pub detail: String,
    #[serde(default)]
    pub action: String,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Report {
    pub items: Vec<CheckItem>,
}

/// The check's lines under their headings: needs action first, then what could not be checked,
/// then the rest. A status this screen does not know counts as not checked, never as fine.
pub fn grouped(r: &Report) -> Vec<(&'static str, &'static str, Vec<&CheckItem>)> {
    let of = |s: &str| match s {
        "fine" | "action" => s.to_string(),
        _ => "unknown".to_string(),
    };
    [("action", "Needs action"), ("unknown", "Could not check"), ("fine", "Fine")]
        .into_iter()
        .map(|(k, title)| (k, title, r.items.iter().filter(|i| of(&i.status) == k).collect::<Vec<_>>()))
        .filter(|(_, _, v)| !v.is_empty())
        .collect()
}

pub fn check() -> Said<Report> {
    run(&["check"])
}

/// What the failure page says: its first line, and what the person can do next. `last_step` is
/// the last step the backend reported; `mode` and `encrypt` are the plan's.
pub fn after_failure(message: &str, last_step: Option<&str>, mode: &str, encrypt: bool, has_key: bool) -> (&'static str, Vec<String>) {
    const PHOTO: &str = "Photograph this screen before restarting: the install log is lost when the computer restarts.";
    if message.starts_with("The install finished") {
        let mut s = vec![PHOTO.to_string(), "Do not delete or erase anything yet.".into()];
        if mode == "free" {
            s.push("Restart and check that the system that was on this computer before still starts.".into());
        }
        if encrypt && !has_key {
            s.push("No recovery key was shown, so do not keep files on this Nizho install that exist nowhere else.".into());
        }
        return ("Nizho was copied to the disk, but a check afterwards failed.", s);
    }
    // The backend asks for it when this session cannot go on with the disk. This page has no restart of its own.
    const RESTART: &str = "To restart, choose Start over, then Continue, then Restart without installing.";
    let restart = message.contains("Restart from the stick");
    let s = match last_step {
        None | Some("check") => vec!["Nothing was written to any disk.".into(), if restart { RESTART } else { "Choose Start over to read the disks again and make a new plan." }.into()],
        Some(_) if restart => vec![PHOTO.into(), "The disk was being erased: treat what was on it as gone.".into(), RESTART.into()],
        Some(_) => {
            let next = match mode {
                "erase" => "The disk was being erased: treat what was on it as gone. Choose Start over to try the same disk again.",
                "empty" => "Choose Start over to try again. The disk may now have partitions on it, so it may be offered under “Or erase a disk”.",
                _ => "The disk may now hold unfinished Nizho partitions in what was free space. Restart and check that the system that was there before still starts. Before trying again, delete the unfinished partitions (see “Remove Nizho from Windows” in Nizho's documentation).",
            };
            vec![PHOTO.into(), next.into()]
        }
    };
    ("Nizho was not installed. The installer's own message is below.", s)
}

/// What the backend said: a result, or a refusal / error message meant for the person.
#[derive(Debug, Clone, PartialEq)]
pub enum Said<T> {
    Ok(T),
    Refused(String),
    Failed(String),
}

/// Sizes the way Windows' Disk Management shows them (binary units labelled GB), so the
/// numbers match what the person sees there. Same rule as the backend.
pub fn gb(bytes: u64) -> String {
    if bytes >= GIB {
        format!("{:.1} GB", bytes as f64 / GIB as f64)
    } else {
        format!("{} MB", bytes / MIB)
    }
}

fn is_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("Uid:")).map(|l| l.split_whitespace().nth(1) == Some("0")))
        .unwrap_or(false)
}

fn command(args: &[&str]) -> Command {
    let words: Vec<String> = match std::env::var("NIZHO_INSTALL_BACKEND") {
        Ok(v) if !v.trim().is_empty() => v.split_whitespace().map(String::from).collect(),
        _ if is_root() => vec![BACKEND.into()],
        _ => vec!["pkexec".into(), BACKEND.into()],
    };
    let mut c = Command::new(&words[0]);
    c.args(&words[1..]).args(args);
    c
}

/// Reads the backend's last JSON line as T, or its refusal / error event.
pub fn parse<T: for<'de> Deserialize<'de>>(stdout: &str, ok: bool) -> Said<T> {
    let text = stdout.trim();
    if ok {
        return match serde_json::from_str::<T>(text) {
            Ok(v) => Said::Ok(v),
            Err(e) => Said::Failed(format!("The installer gave an answer this screen could not read ({e}). {AGAIN}")),
        };
    }
    let last = text.lines().rev().find(|l| l.trim_start().starts_with('{')).unwrap_or("");
    match serde_json::from_str::<serde_json::Value>(last) {
        Ok(v) => {
            let msg = v["message"].as_str().map(str::to_string).unwrap_or_else(|| format!("The installer stopped without saying why. {AGAIN}"));
            if v["event"] == "refused" {
                Said::Refused(msg)
            } else {
                Said::Failed(msg)
            }
        }
        Err(_) => Said::Failed(format!("The installer could not be started. {AGAIN}")),
    }
}

/// What to try when the installer itself misbehaves.
pub const AGAIN: &str = "Restart the computer and try again. If it happens again, download the installer again and write the USB stick again.";

/// pkexec exits 126 when the password dialog is dismissed or the password is wrong, and 127
/// when this user may not run the installer at all.
const NOT_ALLOWED: &str = "This needs an administrator password. It was not given, so nothing was read or written. Try again and enter it when asked.";

fn denied(code: Option<i32>) -> bool {
    std::env::var("NIZHO_INSTALL_BACKEND").map(|v| v.trim().is_empty()).unwrap_or(true) && !is_root() && matches!(code, Some(126 | 127))
}

fn run<T: for<'de> Deserialize<'de>>(args: &[&str]) -> Said<T> {
    match command(args).stdin(Stdio::null()).stderr(Stdio::null()).output() {
        Ok(o) if denied(o.status.code()) => Said::Refused(NOT_ALLOWED.into()),
        Ok(o) => parse(&String::from_utf8_lossy(&o.stdout), o.status.success()),
        Err(e) => Said::Failed(format!("The installer could not be started: {e}. {AGAIN}")),
    }
}

pub fn probe() -> Said<Vec<Disk>> {
    run(&["probe"])
}

/// Plans an install; the plan is saved to `out` for apply.
pub fn plan(disk: &str, mode: &str, encrypt: bool, tpm: bool, keymap: &str, image: &str, out: &str) -> Said<Plan> {
    let mut args = vec!["plan", "--disk", disk, "--mode", mode, "--image", image, "--keymap", keymap, "--out", out];
    if !encrypt {
        args.push("--no-encrypt");
    } else if tpm {
        args.push("--tpm");
    }
    run(&args)
}

/// The line under "Installing Nizho", once the backend said whether the lid is held off.
pub fn while_writing(held: bool) -> &'static str {
    if held {
        "This takes a few minutes. You can close the lid, and a short press of the power button does nothing. Holding that button down still turns the computer off and stops the install."
    } else {
        "This takes a few minutes. Leave the lid open and don't press the power button: the computer could go to sleep or turn off, which stops the install."
    }
}

/// The backend's words when an install runs that this window did not start (nizho-install, running.rs).
pub const BUSY: &str = "An install is still running. Leave the computer on.";

/// Whether there is an install that this window did not start and that nobody has seen the end of: the backend keeps
/// what it says in a file that only root can read. Asked before the first page and before a restart.
pub fn unseen() -> bool {
    let file = std::env::var("NIZHO_INSTALL_EVENTS").unwrap_or_else(|_| "/run/nizho-install/events".into());
    std::path::Path::new(&file).exists()
}

/// The person has seen how it ended: the backend forgets it, with the recovery key.
pub fn seen() {
    let _ = command(&["seen"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// One thing apply reported while it ran.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Only from `follow`: the plan that runs, as the person confirmed it.
    Plan(Box<Plan>),
    /// Only from `follow`: there is no install, neither running nor unseen.
    Nothing,
    /// Only from `follow`: one runs, but what it says is not known.
    Busy,
    /// Whether the lid, the power button and sleep are held off while the disk is written.
    Awake(bool),
    Step(String),
    /// A line of the backend's own log, for the details view.
    Log(String),
    /// The recovery key, as soon as it exists.
    Key(String),
    Done(Outcome),
    Failed(String),
}

impl PartialEq for Outcome {
    fn eq(&self, o: &Self) -> bool {
        self.kept_unchanged == o.kept_unchanged
            && self.windows_boot_files_unchanged == o.windows_boot_files_unchanged
            && self.boot_entry == o.boot_entry
            && self.recovery_key == o.recovery_key
            && self.firmware == o.firmware
    }
}

/// One stdout line of `nizho-install apply` as an event.
pub fn event(line: &str) -> Option<Event> {
    let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    match v["event"].as_str()? {
        "step" => Some(Event::Step(v["step"].as_str()?.to_string())),
        "plan" => Some(Event::Plan(serde_json::from_value(v["plan"].clone()).ok()?)),
        "none" => Some(Event::Nothing),
        "busy" => Some(Event::Busy),
        "awake" => Some(Event::Awake(v["held"].as_bool()?)),
        "recovery_key" => Some(Event::Key(v["key"].as_str()?.to_string())),
        "done" => Some(Event::Done(serde_json::from_value(v["result"].clone()).ok()?)),
        "error" | "refused" => Some(Event::Failed(v["message"].as_str().unwrap_or("The install stopped.").to_string())),
        _ => None,
    }
}

/// The words that tell `apply` what was confirmed, from the plan the person saw: the disk, the way
/// to install, encryption and a start partition that is kept. It refuses a plan that differs.
pub fn confirmed_args(sure: &Plan) -> Vec<String> {
    let word = |s: &str| s.to_string();
    let mut args = vec![word("--disk"), sure.disk.path.clone(), word("--size"), sure.disk.size_bytes.to_string()];
    if let Some(s) = sure.disk.serial.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        args.extend([word("--serial"), word(s)]);
    }
    args.extend([word("--mode"), sure.mode.clone(), word("--encrypt"), word(if sure.encrypt { "yes" } else { "no" })]);
    if let Some(node) = &sure.esp_node {
        args.extend([word("--shares"), node.clone()]);
    }
    args
}

/// Runs apply on a thread, sending its events. The passphrase goes to stdin only.
pub fn apply(plan_file: String, sure: &Plan, passphrase: Option<String>, tx: std::sync::mpsc::Sender<Event>) {
    let mut args = vec!["apply".to_string(), "--plan".into(), plan_file];
    args.extend(confirmed_args(sure));
    listen(args, passphrase, tx);
}

/// Everything an install that this window did not start has said and still says, as `apply` sends it.
pub fn follow(tx: std::sync::mpsc::Sender<Event>) {
    listen(vec!["follow".into()], None, tx);
}

fn listen(args: Vec<String>, passphrase: Option<String>, tx: std::sync::mpsc::Sender<Event>) {
    std::thread::spawn(move || {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        // A process group of its own: Ctrl+C on the terminal behind the window does not reach the install.
        let child = std::os::unix::process::CommandExt::process_group(&mut command(&args), 0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(Event::Failed(format!("The installer could not be started: {e}. {AGAIN}")));
                return;
            }
        };
        if let Some(mut stdin) = child.stdin.take() {
            if let Some(p) = passphrase {
                let _ = stdin.write_all(p.as_bytes());
                let _ = stdin.write_all(b"\n");
            }
        }
        if let Some(err) = child.stderr.take() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    let _ = tx.send(Event::Log(line));
                }
            });
        }
        let mut finished = false;
        if let Some(out) = child.stdout.take() {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Some(e) = event(&line) {
                    finished |= matches!(e, Event::Done(_) | Event::Failed(_) | Event::Nothing | Event::Busy);
                    let _ = tx.send(e);
                }
            }
        }
        let status = child.wait();
        if !finished && denied(status.as_ref().ok().and_then(|s| s.code())) {
            let _ = tx.send(Event::Failed(NOT_ALLOWED.into()));
        } else if !finished {
            let code = status.ok().and_then(|s| s.code()).map(|c| format!(" (exit {c})")).unwrap_or_default();
            let _ = tx.send(Event::Failed(format!("The installer stopped without a result{code}.")));
        }
    });
}

/// A keyboard that types the same here and at the PIN question when the computer starts: the image
/// build compared them key by key (system/nizho-keyboards).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Keyboard {
    /// The console keymap, for the kernel command line.
    pub keymap: String,
    pub name: String,
    /// Signs that come out differently on some key.
    pub unsafe_signs: String,
    /// The digits need the Shift key, as on a French keyboard.
    pub shift_digits: bool,
}

pub fn parse_keyboards(list: &str) -> Vec<Keyboard> {
    list.lines()
        .filter_map(|l| match l.split('\t').collect::<Vec<_>>()[..] {
            [keymap, _, _, name, signs, digits] if !keymap.is_empty() => {
                Some(Keyboard { keymap: keymap.into(), name: name.into(), unsafe_signs: signs.into(), shift_digits: digits == "shift" })
            }
            _ => None,
        })
        .collect()
}

/// The keyboards to choose from. Without the list only the US one, which needs no setting.
pub fn keyboards() -> Vec<Keyboard> {
    let path = std::env::var("NIZHO_KEYBOARDS").unwrap_or_else(|_| "/usr/share/nizho/keyboards.tsv".into());
    let listed = parse_keyboards(&std::fs::read_to_string(path).unwrap_or_default());
    if listed.iter().any(|k| k.keymap == "us") {
        listed
    } else {
        vec![Keyboard { keymap: "us".into(), name: "English (US)".into(), unsafe_signs: "<>".into(), shift_digits: false }]
    }
}

/// The keyboard this window types with, where the login script set one or could set one
/// (system/installer/live/live-profile). None when it can't be known, for example on a desktop.
pub fn typing_with() -> Option<String> {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    set("NIZHO_KEYBOARD").or_else(|| set("NIZHO_INSTALL_KEYBOARD_FILE").map(|_| "us".into()))
}

/// Leaves the keyboard's name for the login script, which starts this window again with it.
/// False when nobody would read it.
pub fn ask_for_keyboard(keymap: &str) -> bool {
    std::env::var_os("NIZHO_INSTALL_KEYBOARD_FILE").is_some_and(|f| !f.is_empty() && std::fs::write(f, keymap).is_ok())
}

/// The keyboard this window was started again for, once.
pub fn asked_for_keyboard() -> Option<String> {
    let file = std::env::var_os("NIZHO_INSTALL_KEYBOARD_FILE")?;
    let name = std::fs::read_to_string(&file).ok()?;
    let _ = std::fs::remove_file(&file);
    Some(name.trim().to_string()).filter(|n| !n.is_empty())
}

/// What in a PIN or passphrase could be read differently when the computer starts. `here`: this
/// window types with the same keyboard. If not, only digits are taken.
pub fn typing_problem(p: &str, k: &Keyboard, here: bool) -> Option<String> {
    if !here && p.chars().any(|c| !c.is_ascii_digit()) {
        return Some(format!("Use digits only. This window can't type with the keyboard {}, which is used when the computer starts.", k.name));
    }
    let mut out = String::new();
    for c in p.chars().filter(|c| !(' '..='~').contains(c) || k.unsafe_signs.contains(*c)) {
        if !out.contains(c) {
            out.push(c);
        }
    }
    if out.is_empty() {
        return None;
    }
    let signs = out.chars().map(String::from).collect::<Vec<_>>().join(" ");
    let shift = if k.shift_digits { " Hold Shift for digits." } else { "" };
    Some(format!("Leave out {signs}. It can come out differently when the computer starts.{shift}"))
}

/// The line under an empty or good PIN field. `here` is false when this window types with another keyboard.
pub fn typing_hint(k: &Keyboard, here: bool) -> &'static str {
    match (k.shift_digits, here) {
        (true, true) => " On this keyboard, hold Shift for digits.",
        (true, false) => " At the start, hold Shift for digits.",
        _ => "",
    }
}

/// True when the computer has a battery and no charger is connected (read from
/// /sys/class/power_supply). A desktop without a battery is never "on battery".
/// NIZHO_INSTALL_POWER=battery|mains overrides it for previews.
pub fn on_battery() -> bool {
    match std::env::var("NIZHO_INSTALL_POWER").as_deref() {
        Ok("battery") => return true,
        Ok("mains") => return false,
        _ => {}
    }
    let read = |p: &std::path::Path, f: &str| std::fs::read_to_string(p.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
    let (mut battery, mut charger) = (false, false);
    if let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") {
        for e in dir.flatten() {
            let p = e.path();
            match read(&p, "type").as_str() {
                "Battery" if read(&p, "scope") != "Device" => battery = true,
                "Mains" | "USB" if read(&p, "online") == "1" => charger = true,
                _ => {}
            }
        }
    }
    battery && !charger
}

impl Keyboard {
    /// "French · fr"
    pub fn shown(&self) -> String {
        format!("{} · {}", self.name, self.keymap)
    }
}

/// One choice on the "Where to install" page.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub disk: String,
    pub mode: &'static str,
    pub title: String,
    /// "Samsung SSD 980 · 476.9 GB · /dev/nvme0n1"
    pub disk_line: String,
    pub sub: String,
    /// Why this choice can't be used; shown greyed out with the reason.
    pub refused: Option<String>,
    pub warnings: Vec<String>,
    pub destructive: bool,
}

/// The choices for one disk, from the probe and the backend's answer for each mode.
/// A disk that holds the running system gives none. Refused modes are dropped, except
/// "next to Windows", whose refusal says how to make room, and a disk that is in use: without the
/// reason it would only be missing.
pub fn choices(d: &Disk, free: &Said<Plan>, empty: &Said<Plan>, erase: &Said<Plan>) -> Vec<Choice> {
    if d.in_use {
        return vec![];
    }
    let disk_line = format!("{} · {} · {}", d.name(), gb(d.size_bytes), d.path);
    let warnings = |s: &Said<Plan>| match s {
        Said::Ok(p) => p.warnings.clone(),
        _ => vec![],
    };
    let mut out = vec![];
    let besides = if d.has_windows { "Next to Windows" } else { "In the free space on this disk" };
    match free {
        Said::Ok(p) => out.push(Choice {
            disk: d.path.clone(),
            mode: "free",
            title: besides.into(),
            disk_line: disk_line.clone(),
            sub: format!(
                "Nizho gets {} of free space. The partitions already on this disk are kept as they are.",
                gb(p.created_size())
            ),
            refused: None,
            warnings: warnings(free),
            destructive: false,
        }),
        Said::Refused(why) if d.has_windows => out.push(Choice {
            disk: d.path.clone(),
            mode: "free",
            title: besides.into(),
            disk_line: disk_line.clone(),
            sub: String::new(),
            refused: Some(why.clone()),
            warnings: vec![],
            destructive: false,
        }),
        _ => {}
    }
    let used = |s: &Said<Plan>| match s {
        // apply.rs: "… in use, so it cannot be erased now. …"; plan.rs, `readable`: a disk that could not be read
        Said::Refused(why) if why.contains(" in use, so ") || why.contains(", so Nizho cannot be installed on it") => Some(why.clone()),
        _ => None,
    };
    // A disk that could not be read is refused in every mode: one card says it.
    let empty_used = used(empty).filter(|_| d.partitions.is_empty() && d.fs.is_none());
    if matches!(empty, Said::Ok(_)) || empty_used.is_some() {
        out.push(Choice {
            disk: d.path.clone(),
            mode: "empty",
            title: "Use this empty disk".into(),
            disk_line: disk_line.clone(),
            sub: "The whole disk is used for Nizho.".into(),
            refused: empty_used,
            warnings: warnings(empty),
            destructive: false,
        });
    }
    if (matches!(erase, Said::Ok(_)) || used(erase).is_some()) && !(d.partitions.is_empty() && d.fs.is_none()) {
        out.push(Choice {
            disk: d.path.clone(),
            mode: "erase",
            title: "Erase this disk".into(),
            disk_line: disk_line.clone(),
            // The backend's warning names Windows when it is on the disk.
            sub: "Deletes everything on this disk, then installs Nizho on all of it.".into(),
            refused: used(erase),
            warnings: warnings(erase),
            destructive: true,
        });
    }
    out
}

/// Passphrase rules: at least 8 characters, typed the same twice. None when it is fine.
pub fn passphrase_problem(p: &str, again: &str) -> Option<&'static str> {
    if p.chars().count() < 8 {
        Some("Use at least 8 characters.")
    } else if p != again {
        Some("The two passphrases are different.")
    } else {
        None
    }
}

/// PIN rules (the TPM chip unlocks the disk only with it): at least 6 characters, typed the
/// same twice.
pub fn pin_problem(p: &str, again: &str) -> Option<&'static str> {
    if p.chars().count() < 6 {
        Some("Use at least 6 characters.")
    } else if p != again {
        Some("The two PINs are different.")
    } else {
        None
    }
}

/// True when this computer has a TPM 2.0 chip (the same test as the backend's).
pub fn has_tpm2() -> bool {
    std::fs::read_to_string("/sys/class/tpm/tpm0/tpm_version_major").map(|v| v.trim() == "2").unwrap_or(false)
        && std::path::Path::new("/dev/tpmrm0").exists()
}

/// Asks logind to restart the computer over D-Bus. No program is started, so this still works
/// when the USB stick the installer runs from has been taken out.
pub fn restart() -> Result<(), String> {
    let bus = gtk4::gio::bus_get_sync(gtk4::gio::BusType::System, gtk4::gio::Cancellable::NONE).map_err(|e| e.to_string())?;
    bus.call_sync(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
        "Reboot",
        Some(&gtk4::glib::Variant::tuple_from_iter([false.to_variant()])),
        None,
        gtk4::gio::DBusCallFlags::NONE,
        10_000,
        gtk4::gio::Cancellable::NONE,
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(windows: bool, parts: usize, _gap: u64) -> Disk {
        Disk {
            path: "/dev/vdb".into(),
            model: Some("QEMU disk ".into()),
            size_bytes: 80 * GIB,
            partitions: vec![serde_json::Value::Null; parts],
            has_windows: windows,
            ..Default::default()
        }
    }
    fn plan(root: u64) -> Said<Plan> {
        Said::Ok(Plan {
            mode: "free".into(),
            disk: disk(true, 4, 0),
            encrypt: true,
            tpm: false,
            rows: vec![
                Row { raw_size: Some(2 * GIB), activity: "create".into() },
                Row { raw_size: Some(root), activity: "create".into() },
                Row { raw_size: Some(24 * GIB), activity: "unchanged".into() },
            ],
            entry_label: "Nizho".into(),
            esp_node: None,
            warnings: vec![],
            review: vec![],
            windows_view: String::new(),
            windows_in_menu: true,
            windows_note: None,
        })
    }

    #[test]
    fn subtitle_counts_every_created_partition() {
        let mut p = plan(48 * GIB);
        if let Said::Ok(p) = &mut p {
            p.rows.push(Row { raw_size: Some(512 << 20), activity: "create".into() });
            // a kept partition (placeholder) is not counted
            p.rows.push(Row { raw_size: Some(100 << 20), activity: "unchanged".into() });
            assert_eq!(p.created_size(), 50 * GIB + (512 << 20));
        }
        let c = choices(&disk(true, 4, 50 * GIB), &p, &Said::Refused("x".into()), &plan(77 * GIB));
        assert!(c[0].sub.starts_with("Nizho gets 50.5 GB of free space"), "{}", c[0].sub);
    }

    #[test]
    fn windows_disk_offers_free_space_and_erase() {
        let c = choices(&disk(true, 4, 50 * GIB), &plan(48 * GIB), &Said::Refused("has partitions".into()), &plan(77 * GIB));
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].title, "Next to Windows");
        assert_eq!(c[0].disk_line, "QEMU disk · 80.0 GB · /dev/vdb");
        assert!(c[0].sub.starts_with("Nizho gets 50.0 GB"));
        assert!(c[1].destructive);
    }

    #[test]
    fn too_little_room_next_to_windows_explains_itself() {
        let why = "The largest free area is 16.7 GB; Nizho needs 40.0 GB.".to_string();
        let c = choices(&disk(true, 4, 16 * GIB), &Said::Refused(why.clone()), &Said::Refused("x".into()), &plan(77 * GIB));
        assert_eq!(c[0].refused.as_deref(), Some(why.as_str()));
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn empty_disk_offers_only_empty() {
        let c = choices(&disk(false, 0, 0), &Said::Refused("no gpt".into()), &plan(77 * GIB), &plan(77 * GIB));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].mode, "empty");
    }

    #[test]
    fn a_disk_in_use_is_shown_with_the_reason() {
        let no = |why: &str| Said::Refused(why.to_string());
        let used = "/dev/vdb holds LVM volumes that are in use, so it cannot be erased now. Restart from the stick and try again. If they are in use again, pick another disk.";
        let lvm = Disk { fs: Some("LVM2_member".into()), ..disk(false, 0, 0) };
        let c = choices(&lvm, &no("no gpt"), &no("This disk is not empty"), &no(used));
        assert_eq!(c.iter().map(|c| (c.mode, c.refused.as_deref())).collect::<Vec<_>>(), [("erase", Some(used))]);
        // Not in use: the old volumes can be erased, and the disk is not called empty.
        let c = choices(&lvm, &no("no gpt"), &no("This disk is not empty"), &plan(77 * GIB));
        assert_eq!(c.iter().map(|c| (c.mode, c.refused.is_some(), c.destructive)).collect::<Vec<_>>(), [("erase", false, true)]);
        let c = choices(&disk(false, 0, 0), &no("no gpt"), &no(used), &no(used));
        assert_eq!(c.iter().map(|c| (c.mode, c.refused.is_some())).collect::<Vec<_>>(), [("empty", true)]);
        // Any other refusal gives no card, as before.
        assert!(choices(&disk(false, 2, 0), &no("no gpt"), &no("has partitions"), &no("This disk is 8.0 GB; Nizho needs at least 40.0 GB.")).is_empty());
    }

    #[test]
    fn a_disk_that_cannot_be_read_is_shown_once_with_the_reason() {
        let no = |why: &str| Said::Refused(why.to_string());
        for why in [
            "This disk has a GPT partition table that cannot be read here, so Nizho cannot be installed on it. It may hold Windows or other files.",
            "The sector size of this disk could not be read, so Nizho cannot be installed on it. Pick another disk.",
            "This disk uses sectors of 520 bytes, so Nizho cannot be installed on it: it needs sectors of 512 or 4096 bytes. Pick another disk.",
        ] {
            for (parts, mode) in [(1, "erase"), (0, "empty")] {
                let c = choices(&disk(false, parts, 0), &no(why), &no(why), &no(why));
                assert_eq!(c.iter().map(|c| (c.mode, c.refused.as_deref())).collect::<Vec<_>>(), [(mode, Some(why))]);
            }
        }
    }

    #[test]
    fn running_system_disk_offers_nothing() {
        let mut d = disk(true, 4, 50 * GIB);
        d.in_use = true;
        assert!(choices(&d, &plan(48 * GIB), &plan(1), &plan(1)).is_empty());
    }

    #[test]
    fn backend_answers_are_read() {
        assert_eq!(
            parse::<Vec<Disk>>("{\"event\":\"refused\",\"message\":\"This disk has partitions on it.\"}", false),
            Said::Refused("This disk has partitions on it.".into())
        );
        assert!(matches!(parse::<Vec<Disk>>("not json", false), Said::Failed(_)));
        assert_eq!(event("{\"event\":\"step\",\"step\":\"install\"}"), Some(Event::Step("install".into())));
        assert_eq!(event("{\"event\":\"awake\",\"held\":true}"), Some(Event::Awake(true)));
        assert!(while_writing(true).contains("You can close the lid") && while_writing(false).contains("Leave the lid open"));
        let done = event("{\"event\":\"done\",\"result\":{\"boot_entry\":\"Boot0005 Nizho\",\"created\":[],\"kept_unchanged\":true,\"log\":\"x\",\"windows_boot_files_unchanged\":true}}");
        assert!(matches!(done, Some(Event::Done(o)) if o.kept_unchanged && o.windows_boot_files_unchanged == Some(true)));
    }

    #[test]
    fn check_lines_are_grouped_by_status() {
        let r: Report = serde_json::from_str(
            r#"{"items":[{"id":"a","title":"A","status":"fine","detail":"d","action":""},{"id":"b","title":"B","status":"action","detail":"d","action":"do"},{"id":"c","title":"C","status":"new-kind","detail":"d","action":""}]}"#,
        )
        .unwrap();
        let g: Vec<(&str, Vec<&str>)> = grouped(&r).iter().map(|(_, h, v)| (*h, v.iter().map(|i| i.title.as_str()).collect())).collect();
        assert_eq!(g, [("Needs action", vec!["B"]), ("Could not check", vec!["C"]), ("Fine", vec!["A"])]);
    }

    #[test]
    fn failure_page_says_what_next() {
        let (sub, s) = after_failure("The disk changed", Some("check"), "free", true, false);
        assert!(sub.starts_with("Nizho was not installed") && s[0] == "Nothing was written to any disk." && s.len() == 2);
        let (_, s) = after_failure("bootc failed", Some("install"), "free", true, false);
        assert!(s[0].contains("log is lost") && s[1].contains("unfinished Nizho partitions"), "{s:?}");
        let (_, s) = after_failure("bootc failed", Some("install"), "erase", true, false);
        assert!(s[1].contains("treat what was on it as gone"));
        let (sub, s) = after_failure("The install finished, but a check afterwards failed: x.", Some("boot-menu"), "free", true, false);
        assert!(sub.starts_with("Nizho was copied"), "{sub}");
        assert!(s.iter().any(|l| l.contains("No recovery key was shown")));
        // With the key on the screen, the page must not also say none was shown.
        let (_, s) = after_failure("The install finished, but a check afterwards failed: x.", Some("boot-menu"), "free", true, true);
        assert!(!s.iter().any(|l| l.contains("No recovery key")));
        assert_eq!(event(r#"{"event":"recovery_key","key":"abc"}"#), Some(Event::Key("abc".into())));
    }

    #[test]
    fn a_refusal_at_the_last_look_leads_to_nothing_was_written() {
        // What apply says until then (apply.rs `begin_writing`): the step "check" and the refusal.
        let said = [r#"{"event":"step","step":"check"}"#, r#"{"event":"error","message":"/dev/sdb is no longer the disk that was planned (another size or serial number). Nothing was written; plan again."}"#];
        let [Some(Event::Step(step)), Some(Event::Failed(message))] = said.map(event) else { panic!("not read") };
        for mode in ["free", "empty", "erase"] {
            let (_, next) = after_failure(&message, Some(&step), mode, true, false);
            assert_eq!(next, ["Nothing was written to any disk.", "Choose Start over to read the disks again and make a new plan."], "{mode}");
        }
    }

    #[test]
    fn a_restart_is_asked_for_only_when_the_backend_needs_one() {
        // apply.rs: a disk in use; systemd-repart stopped, and the partitions did not come back.
        let used = "/dev/sdb is in use, so nothing was written. Restart from the stick and try again.";
        let (_, next) = after_failure(used, Some("check"), "erase", true, false);
        assert_eq!(next, ["Nothing was written to any disk.", "To restart, choose Start over, then Continue, then Restart without installing."]);
        let gone = "systemd-repart failed (exit 1): x Restart from the stick before you try again: until then the installer cannot see everything that is on this disk.";
        for mode in ["erase", "empty"] {
            let (_, next) = after_failure(gone, Some("partition"), mode, true, false);
            assert!(next[1].contains("treat what was on it as gone") && next[2].starts_with("To restart") && !next.concat().contains("try the same disk"), "{next:?}");
        }
        let (_, next) = after_failure("/dev/sdb is no longer the disk that was planned.", Some("check"), "erase", true, false);
        assert!(next[1].starts_with("Choose Start over"));
    }

    #[test]
    fn apply_is_told_what_was_confirmed() {
        let plan = |serial: &str, mode: &str, encrypt: bool, shares: &str| -> Plan {
            serde_json::from_str(&format!(
                r#"{{"mode":"{mode}","disk":{{"path":"/dev/sdb","size_bytes":250000000000,"serial":{serial}}},"encrypt":{encrypt},"esp_node":{shares},"rows":[],"entry_label":"Nizho","warnings":[],"review":[]}}"#
            ))
            .unwrap()
        };
        assert_eq!(
            confirmed_args(&plan(r#"" S3Z9 ""#, "erase", true, "null")),
            ["--disk", "/dev/sdb", "--size", "250000000000", "--serial", "S3Z9", "--mode", "erase", "--encrypt", "yes"]
        );
        assert_eq!(confirmed_args(&plan("null", "empty", false, "null")), ["--disk", "/dev/sdb", "--size", "250000000000", "--mode", "empty", "--encrypt", "no"]);
        assert_eq!(
            confirmed_args(&plan(r#"" ""#, "free", true, r#""/dev/sdb1""#)),
            ["--disk", "/dev/sdb", "--size", "250000000000", "--mode", "free", "--encrypt", "yes", "--shares", "/dev/sdb1"]
        );
    }

    #[test]
    fn keyboards_come_from_the_compared_list() {
        let k = parse_keyboards("us\tus\t\tEnglish (US)\t<>\t\nfr\tfr\t\tFrench\t\"'^`\tshift\nbroken line\n");
        assert_eq!(k.iter().map(|k| (k.shown(), k.shift_digits)).collect::<Vec<_>>(),
            [("English (US) · us".into(), false), ("French · fr".into(), true)]);
        assert_eq!(k[1].unsafe_signs, "\"'^`");
    }

    #[test]
    fn a_pin_has_only_what_types_the_same_at_the_start() {
        let k = |signs: &str, shift| Keyboard { keymap: "x".into(), name: "French".into(), unsafe_signs: signs.into(), shift_digits: shift };
        let (us, fr) = (k("<>", false), k("\"'^`", true));
        assert_eq!(typing_problem("abc 123 !?", &us, true), None);
        // The French digit row without Shift.
        assert_eq!(typing_problem("&é\"'é", &fr, true).unwrap(),
            "Leave out é \" '. It can come out differently when the computer starts. Hold Shift for digits.");
        assert_eq!(typing_problem("a<b", &us, true).unwrap(), "Leave out <. It can come out differently when the computer starts.");
        assert_eq!(typing_problem("123456", &fr, false), None);
        assert!(typing_problem("a12345", &fr, false).unwrap().starts_with("Use digits only."));
        // This window types with another keyboard: Shift is needed only later.
        assert_eq!((typing_hint(&fr, false), typing_hint(&us, false)), (" At the start, hold Shift for digits.", ""));
        assert!(typing_hint(&fr, true).contains("On this keyboard") && typing_hint(&us, true).is_empty());
    }

    #[test]
    fn passphrases() {
        assert!(passphrase_problem("short", "short").is_some());
        assert!(passphrase_problem("long enough", "long enougH").is_some());
        assert_eq!(passphrase_problem("long enough", "long enough"), None);
        assert!(pin_problem("12345", "12345").is_some());
        assert!(pin_problem("123456", "123457").is_some());
        assert_eq!(pin_problem("123456", "123456"), None);
    }
}

