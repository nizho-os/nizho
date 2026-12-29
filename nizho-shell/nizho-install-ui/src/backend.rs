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
use std::path::Path;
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
    #[serde(default)]
    pub wwn: Option<String>,
    pub size_bytes: u64,
    #[serde(default)]
    pub transport: Option<String>,
    #[serde(default)]
    pub partitions: Vec<serde_json::Value>,
    #[serde(default)]
    pub has_windows: bool,
    #[serde(default)]
    pub esps: Vec<serde_json::Value>,
    #[serde(default)]
    pub gaps: Vec<serde_json::Value>,
    #[serde(default)]
    pub other_linux: Vec<String>,
    #[serde(default)]
    pub in_use: bool,
    /// Whether BitLocker was found on it, as the backend read it.
    #[serde(default)]
    pub lock: Lock,
    /// Set by the backend when Windows leaves too little free space to install beside it.
    #[serde(default)]
    pub room: Option<Room>,
    /// A file system, LVM or LUKS signature on the whole disk (no partition table).
    #[serde(default)]
    pub fs: Option<String>,
    /// Bytes per sector: what the backend's `start` and `size` of a partition count in.
    #[serde(default)]
    pub sector: Option<u64>,
}

#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Lock {
    #[default]
    No,
    Yes,
    Unread,
}

/// The planner's numbers for making room in Windows (nizho-install's plan.rs).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub min_gb: u64,
    pub shrink_mb: u64,
    pub after_gb: u64,
}

impl Disk {
    pub fn usb(&self) -> bool {
        self.transport.as_deref() == Some("usb")
    }

    /// The largest free area between the partitions (GPT, 1 MiB steps), in bytes.
    pub fn largest_gap(&self) -> u64 {
        self.gaps.iter().filter_map(|g| g["size"].as_u64()).max().unwrap_or(0)
    }

    /// The size of one of its partitions, in bytes.
    pub fn part_size(&self, node: &str) -> Option<u64> {
        let p = self.partitions.iter().find(|p| p["node"] == node)?;
        Some(p["size"].as_u64()? * self.sector?)
    }

    /// One of its EFI partitions holds Windows' start files: Windows starts from this disk. An
    /// NTFS partition alone (`has_windows`) can be a data disk.
    pub fn starts_windows(&self) -> bool {
        self.esps.iter().any(|e| e["has_windows_boot"] == true)
    }

    /// Something beside Windows is on it.
    pub fn other_system(&self) -> bool {
        !self.other_linux.is_empty()
    }

    /// Data on the disk that a partition list would not show.
    pub fn holds_data(&self) -> bool {
        !self.partitions.is_empty() || self.fs.as_deref().is_some_and(|f| !f.is_empty())
    }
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
    pub offset: Option<u64>,
    #[serde(default)]
    pub label: Option<String>,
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
    #[serde(default)]
    pub lock: Lock,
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
    /// What to do when Nizho is not in the computer's start list or start order, or the list can't be read.
    #[serde(default)]
    pub start_note: Option<String>,
}

/// One line of "Check this laptop". The backend decides everything; the screen only shows it.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct CheckItem {
    #[serde(default)]
    pub id: String,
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

/// The check's headings, in the order they are shown.
pub const GROUPS: [(&str, &str); 3] = [("action", "To do before installing"), ("unknown", "Could not check"), ("fine", "Fine")];

/// The heading a line goes under. A status this screen does not know counts as not checked,
/// never as fine.
pub fn group(i: &CheckItem) -> &'static str {
    match i.status.as_str() {
        "action" => "action",
        "fine" => "fine",
        _ => "unknown",
    }
}

/// How many lines have something to do, could not be checked, and are fine.
pub fn counts(r: &Report) -> String {
    let count = |k: &str| r.items.iter().filter(|i| group(i) == k).count();
    let need = match count("action") {
        n => format!("{n} to do"),
    };
    format!("{need} · {} could not be checked · {} fine", count("unknown"), count("fine"))
}

pub fn check() -> Said<Report> {
    run(&["check"])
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
/// when this user may not run the installer at all. It is 127 too when the installer is not there: then nobody was asked.
const NOT_ALLOWED: &str = "This needs an administrator password. It was not given, so nothing was read or written. Try again and enter it when asked.";

fn denied(code: Option<i32>) -> bool {
    std::env::var("NIZHO_INSTALL_BACKEND").map(|v| v.trim().is_empty()).unwrap_or(true) && !is_root() && refused(code, std::path::Path::new(BACKEND).exists())
}

fn refused(code: Option<i32>, there: bool) -> bool {
    code == Some(126) || code == Some(127) && there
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

/// Why this computer's chip can't be used for a PIN, or None when it opened a test. Nothing is said about the disk.
pub fn chip() -> Option<String> {
    #[derive(Deserialize)]
    struct Tried {
        works: bool,
        why: Option<String>,
    }
    match run::<Tried>(&["chip"]) {
        Said::Ok(t) if t.works => None,
        Said::Ok(Tried { why: Some(why), .. }) => Some(why),
        _ => Some(NOT_TRIED.into()),
    }
}

pub const NOT_TRIED: &str = "This computer's chip could not be tried out.";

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
            && self.start_note == o.start_note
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
    if let Some(w) = sure.disk.wwn.as_deref().map(str::trim).filter(|w| !w.is_empty()) {
        args.extend([word("--wwn"), word(w)]);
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

/// Below this, installing on battery is asked about first. A round number, not a measured one.
const LOW_BATTERY: u8 = 25;

/// The battery and the charger, as the screens show them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Power {
    pub battery: bool,
    /// None when neither a charger nor the battery says, so it cannot be told.
    pub charger: Option<bool>,
    /// The fullest battery, when there are two.
    pub percent: Option<u8>,
}

impl Power {
    /// A computer without a battery, or one that says nothing either way, is not "on battery".
    pub fn on_battery(&self) -> bool {
        self.battery && self.charger == Some(false)
    }

    /// The battery's percentage when it is low and nothing charges it.
    pub fn low(&self) -> Option<u8> {
        self.percent.filter(|n| self.on_battery() && *n < LOW_BATTERY)
    }
}

/// Reads the battery and the charger afresh. NIZHO_INSTALL_POWER=battery|mains overrides it for
/// previews; a path is read instead of /sys/class/power_supply.
pub fn power() -> Power {
    let set = std::env::var("NIZHO_INSTALL_POWER").unwrap_or_default();
    match set.as_str() {
        "battery" | "mains" => Power { battery: true, charger: Some(set == "mains"), percent: None },
        dir if dir.starts_with('/') => power_in(Path::new(dir)),
        _ => power_in(Path::new("/sys/class/power_supply")),
    }
}

/// The reading behind `power`; "Check this laptop" reads the same way (nizho-install's check.rs).
fn power_in(dir: &Path) -> Power {
    let mut p = Power::default();
    let (mut online, mut charging, mut discharging, mut full) = (None, false, false, false);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let read = |f: &str| std::fs::read_to_string(e.path().join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
        match read("type").as_str() {
            // "Device" is a mouse's or headset's own battery.
            "Battery" if read("scope") != "Device" => {
                p.battery = true;
                p.percent = p.percent.max(read("capacity").parse().ok());
                match read("status").as_str() {
                    "Charging" => charging = true,
                    "Discharging" => discharging = true,
                    "Full" | "Not charging" => full = true,
                    _ => {}
                }
            }
            "Mains" | "USB" => match read("online").as_str() {
                // 2 is a USB-C charger that adjusts its voltage.
                "1" | "2" => online = Some(true),
                "0" => online = online.or(Some(false)),
                _ => {}
            },
            _ => {}
        }
    }
    // A charger can report late or not at all: then the battery's own status tells. Of two
    // batteries the idle one says Full or Not charging even while the other one runs the computer.
    p.charger = match (online, charging, discharging, full) {
        (Some(true), ..) | (_, true, ..) => Some(true),
        (_, _, true, _) => Some(false),
        (.., true) => Some(true),
        _ => online,
    };
    p
}

/// The check's Power line for what was just read, in the backend's words. None when there is no
/// battery to follow.
pub fn power_item(p: &Power) -> Option<CheckItem> {
    if !p.battery {
        return None;
    }
    let level = p.percent.map(|n| format!(" Battery at {n}%.")).unwrap_or_default();
    let (status, detail, action) = match p.charger {
        Some(true) => ("fine", "The charger is connected.", ""),
        Some(false) => ("action", "Running on battery.", "Connect the charger before installing."),
        None => ("unknown", "Whether a charger is connected could not be read.", "Connect the charger before installing."),
    };
    Some(CheckItem { id: "power".into(), title: "Power".into(), status: status.into(), detail: format!("{detail}{level}"), action: action.into() })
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
    /// The plan behind it; None when it was refused.
    pub plan: Option<Plan>,
}

/// The backup reminder at the top of the review's partition list, by install mode. Page 1 says
/// it once; this repeats it where the choice is confirmed. An empty disk has nothing to lose,
/// so it gets no line.
pub fn backup_line(mode: &str) -> Option<&'static str> {
    match mode {
        "erase" => Some("Erasing deletes every file on this disk. Copy the files you want to keep to another disk first."),
        "free" => Some("Changing partitions can go wrong, and files on this disk can be lost. Back them up to another disk first."),
        _ => None,
    }
}

/// The choices for one disk, from the probe and the backend's answer for each mode.
/// A disk that holds the running system gives none. Refused modes are dropped, except
/// "next to Windows", whose refusal says how to make room, and a disk that is in use: without the
/// reason it would only be missing.
pub fn choices(d: &Disk, free: &Said<Plan>, empty: &Said<Plan>, erase: &Said<Plan>) -> Vec<Choice> {
    if d.in_use {
        return vec![];
    }
    let disk_line = format!("{}{} · {} · {}", if d.usb() { "USB disk · " } else { "" }, d.name(), gb(d.size_bytes), d.path);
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
                "Nizho uses all of the largest free space on this disk, {}. Your other partitions stay. To give Nizho less, make less room in Windows first.",
                gb(p.created_size())
            ),
            refused: None,
            warnings: warnings(free),
            destructive: false,
            plan: Some(p.clone()),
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
            plan: None,
        }),
        _ => {}
    }
    let used = |s: &Said<Plan>| match s {
        // apply.rs: "… in use, so it cannot be erased now. …"; plan.rs, `readable`: a disk that could not be read
        Said::Refused(why) if why.contains(" in use, so ") || why.contains(", so Nizho cannot be installed on it") => Some(why.clone()),
        _ => None,
    };
    let plan = |s: &Said<Plan>| match s {
        Said::Ok(p) => Some(p.clone()),
        _ => None,
    };
    // A disk that could not be read is refused in every mode: one card says it.
    let empty_used = used(empty).filter(|_| !d.holds_data());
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
            plan: plan(empty),
        });
    }
    if (matches!(erase, Said::Ok(_)) || used(erase).is_some()) && d.holds_data() {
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
            plan: plan(erase),
        });
    }
    out
}

/// Disk password rules: at least 8 characters, not one of the first that are tried, typed the same twice. None when it
/// is fine.
pub fn passphrase_problem(p: &str, again: &str) -> Option<&'static str> {
    if p.chars().count() < 8 {
        Some("Use at least 8 characters.")
    } else if let Some(why) = easy_guess(p) {
        Some(why)
    } else if p != again {
        Some("The two disk passwords are different.")
    } else {
        None
    }
}

/// Said under a disk password that is taken but could be better.
pub const NUMBER_ALONE: &str = "A number alone is quicker to guess. Adding a word makes it much stronger.";

/// A number of 8 to 11 digits.
pub fn number_alone(p: &str) -> bool {
    (8..=11).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit())
}

/// Why a disk password would be among the very first tries. Only what is really common: nobody has to use capitals or signs.
fn easy_guess(p: &str) -> Option<&'static str> {
    let p = p.to_lowercase();
    if p.chars().all(|c| p.starts_with(c)) {
        Some("This is one character again and again, which is among the first tries. Use two or three unrelated words.")
    } else if in_a_row(&p) {
        Some("This is a plain row of keys or numbers, which is among the first tries. Use two or three unrelated words.")
    } else if common(&p) {
        Some("This is one of the most used passwords, which are tried first. Use two or three unrelated words.")
    } else {
        None
    }
}

/// Neighbours in the alphabet, in counting, or on the keys of a US, German or French keyboard, in either direction.
fn in_a_row(p: &str) -> bool {
    const ROWS: [&str; 5] = ["01234567890123456789", "abcdefghijklmnopqrstuvwxyz", "qwertyuiopasdfghjklzxcvbnm", "qwertzuiopasdfghjklyxcvbnm", "azertyuiopqsdfghjklmwxcvbn"];
    let back: String = p.chars().rev().collect();
    ROWS.iter().any(|r| r.contains(p) || r.contains(&back))
}

/// Short lists on purpose: the passwords at the top of every published list, also with something short behind them.
fn common(p: &str) -> bool {
    const WHOLE: &[&str] = &[
        "11111112", "11112222", "11223344", "1122334455", "12121212", "12341234", "12344321", "1234554321", "123123123", "123321123", "123454321", "147258369", "147852369",
        "741852963", "789456123", "987654321", "10203040", "1q2w3e4r", "1q2w3e4r5t", "q1w2e3r4", "q1w2e3r4t5", "1qaz2wsx", "1qaz2wsx3edc", "1qazxsw2", "zaq12wsx", "qazwsxedc", "a1b2c3d4",
        "a1b2c3d4e5", "1234qwer", "12345qwert", "123qweasd", "123456ab", "123456abc", "aa123456", "asdfasdf", "abcabcabc", "passpass", "p@ssword",
    ];
    const WORDS: &[&str] = &[
        "password", "passw0rd", "passwort", "passcode", "motdepasse", "contraseña", "contrasena", "qwerty", "qwertyuiop", "qwertz", "azerty", "asdf", "asdfgh", "asdfghjkl", "qwer", "zxcvbnm", "abc",
        "abcd", "abcdef", "admin", "administrator", "root", "user", "guest", "login", "test", "default", "secret", "changeme", "letmein", "welcome", "hello", "iloveyou", "iloveu", "trustno",
        "computer", "internet", "samsung", "google", "linux", "nizho", "windows", "india", "bharat", "krishna", "ganesh", "sairam", "jaihind", "sunshine", "princess", "football", "baseball",
        "basketball", "cricket", "liverpool", "chelsea", "barcelona", "pokemon", "superman", "batman", "spiderman", "starwars", "naruto", "minecraft", "dragon", "monkey", "master", "shadow", "butterfly",
        "chocolate", "babygirl", "lovely", "flower", "freedom", "whatever",
    ];
    let word = p.trim_end_matches(|c: char| !c.is_alphabetic());
    let behind = &p[word.len()..];
    // P@ssw0rd is no better than password.
    let plain: String = word.chars().map(|c| match c { '@' => 'a', '0' => 'o', '1' => 'i', '3' => 'e', '$' | '5' => 's', c => c }).collect();
    WHOLE.contains(&p) || (WORDS.contains(&word) || WORDS.contains(&plain.as_str())) && (behind.chars().count() <= 4 || in_a_row(behind))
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

    #[test]
    fn a_missing_installer_is_not_called_a_missing_password() {
        assert!(refused(Some(126), true) && refused(Some(126), false) && refused(Some(127), true));
        assert!(!refused(Some(127), false), "pkexec asked nobody");
        assert!(!refused(Some(1), true) && !refused(None, true));
    }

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
            lock: Default::default(),
            rows: vec![
                Row { raw_size: Some(2 * GIB), activity: "create".into(), offset: None, label: None },
                Row { raw_size: Some(root), activity: "create".into(), offset: None, label: None },
                Row { raw_size: Some(24 * GIB), activity: "unchanged".into(), offset: None, label: None },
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
            p.rows.push(Row { raw_size: Some(512 << 20), activity: "create".into(), offset: None, label: None });
            // a kept partition (placeholder) is not counted
            p.rows.push(Row { raw_size: Some(100 << 20), activity: "unchanged".into(), offset: None, label: None });
            assert_eq!(p.created_size(), 50 * GIB + (512 << 20));
        }
        let c = choices(&disk(true, 4, 50 * GIB), &p, &Said::Refused("x".into()), &plan(77 * GIB));
        assert!(c[0].sub.starts_with("Nizho uses all of the largest free space on this disk, 50.5 GB."), "{}", c[0].sub);
    }

    #[test]
    fn the_review_repeats_the_backup_warning_for_erase_and_for_installing_beside() {
        let erase = backup_line("erase").unwrap();
        let beside = backup_line("free").unwrap();
        assert_ne!(erase, beside);
        assert!(erase.contains("deletes every file on this disk") && erase.contains("another disk first"));
        assert!(beside.contains("Changing partitions can go wrong") && beside.contains("Back them up to another disk first"));
        // An empty disk holds nothing to back up; an unknown mode gets no made-up line.
        assert_eq!(backup_line("empty"), None);
        assert_eq!(backup_line(""), None);
        for line in [erase, beside] {
            assert!(line.len() <= 110, "one short line: {line}");
            let l = line.to_lowercase();
            for word in ["safe", "secure", "protected", "verified", "100%", "guarantee"] {
                assert!(!l.contains(word), "{word} in {line}");
            }
        }
    }

    #[test]
    fn windows_disk_offers_free_space_and_erase() {
        let c = choices(&disk(true, 4, 50 * GIB), &plan(48 * GIB), &Said::Refused("has partitions".into()), &plan(77 * GIB));
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].title, "Next to Windows");
        assert_eq!(c[0].disk_line, "QEMU disk · 80.0 GB · /dev/vdb");
        assert!(c[0].sub.contains("on this disk, 50.0 GB. Your other partitions stay."));
        let mut stick = disk(true, 4, 0);
        stick.transport = Some("usb".into());
        assert_eq!(choices(&stick, &plan(48 * GIB), &Said::Refused("x".into()), &plan(77 * GIB))[1].disk_line, "USB disk · QEMU disk · 80.0 GB · /dev/vdb");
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
    fn disk_with_a_signature_is_erase_only() {
        let mut d = disk(false, 0, 0);
        d.fs = Some("ext4".into());
        // The backend refuses "empty" for it; erase is offered, with its confirmation.
        let c = choices(&d, &Said::Refused("no gpt".into()), &Said::Refused("holds data".into()), &plan(77 * GIB));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].mode, "erase");
        assert!(c[0].destructive);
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
        let done = event("{\"event\":\"done\",\"result\":{\"boot_entry\":\"Boot0005 Nizho\",\"created\":[],\"kept_unchanged\":true,\"log\":\"x\",\"windows_boot_files_unchanged\":true}}");
        assert!(matches!(done, Some(Event::Done(o)) if o.kept_unchanged && o.windows_boot_files_unchanged == Some(true)));
    }

    #[test]
    fn check_lines_are_grouped_by_status() {
        let r: Report = serde_json::from_str(
            r#"{"items":[{"id":"a","title":"A","status":"fine","detail":"d","action":""},{"id":"b","title":"B","status":"action","detail":"d","action":"do"},{"id":"c","title":"C","status":"new-kind","detail":"d","action":""}]}"#,
        )
        .unwrap();
        assert_eq!(r.items.iter().map(group).collect::<Vec<_>>(), ["fine", "action", "unknown"]);
        assert_eq!(counts(&r), "1 to do · 1 could not be checked · 1 fine");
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

    /// A made-up /sys/class/power_supply: each supply's name with its files. The same trees are
    /// in nizho-install's check.rs.
    fn on_battery_with(supplies: &[(&str, &[(&str, &str)])]) -> bool {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("nizho-power-{}-{n}", std::process::id()));
        for (name, files) in supplies {
            std::fs::create_dir_all(root.join(name)).unwrap();
            for (f, v) in *files {
                std::fs::write(root.join(name).join(f), format!("{v}\n")).unwrap();
            }
        }
        let on = power_in(&root).on_battery();
        let _ = std::fs::remove_dir_all(&root);
        on
    }
    const AC_OFF: (&str, &[(&str, &str)]) = ("AC", &[("type", "Mains"), ("online", "0")]);
    const PORT_OFF: (&str, &[(&str, &str)]) = ("ucsi1", &[("type", "USB"), ("online", "0"), ("status", "Not charging")]);

    #[test]
    fn a_charging_battery_means_a_charger_even_when_none_reports_online() {
        for status in ["Charging", "Full", "Not charging"] {
            assert!(!on_battery_with(&[AC_OFF, ("BAT0", &[("type", "Battery"), ("status", status)])]), "{status}");
        }
        assert!(on_battery_with(&[AC_OFF, ("BAT0", &[("type", "Battery"), ("status", "Discharging")])]));
    }

    #[test]
    fn of_two_batteries_the_one_in_use_tells() {
        let bat = |status| [("type", "Battery"), ("status", status)];
        let (run, up) = (bat("Discharging"), bat("Charging"));
        for idle in [bat("Not charging"), bat("Full")] {
            assert!(on_battery_with(&[AC_OFF, ("BAT0", &idle), ("BAT1", &run)]), "{idle:?}");
            assert!(on_battery_with(&[AC_OFF, ("BAT0", &run), ("BAT1", &idle)]), "{idle:?}");
            assert!(!on_battery_with(&[AC_OFF, ("BAT0", &idle), ("BAT1", &up)]));
            assert!(!on_battery_with(&[("AC", &[("type", "Mains"), ("online", "1")]), ("BAT0", &idle), ("BAT1", &run)]));
        }
    }

    #[test]
    fn a_low_battery_counts_only_without_a_charger() {
        let p = |charger, percent| Power { battery: true, charger, percent }.low();
        assert_eq!(p(Some(false), Some(8)), Some(8));
        assert_eq!((p(Some(false), Some(24)), p(Some(false), Some(25))), (Some(24), None));
        assert_eq!((p(Some(true), Some(8)), p(None, Some(8)), p(Some(false), None)), (None, None, None));
    }

    #[test]
    fn the_power_line_uses_the_checks_own_words() {
        // The backend writes this line once; the page then keeps it true with the same words.
        let check = include_str!("../../../nizho-install/src/check.rs");
        for charger in [Some(true), Some(false), None] {
            let i = power_item(&Power { battery: true, charger, percent: Some(8) }).unwrap();
            let words = i.detail.strip_suffix(" Battery at 8%.").unwrap();
            let status = format!("Status::{}{}", i.status[..1].to_uppercase(), &i.status[1..]);
            let line = format!("{status}, format!(\"{words}{{level}}\"), \"{}\")", i.action);
            assert!(check.contains(&line), "check.rs has no {line}");
        }
        assert!(check.contains("format!(\" Battery at {n}%.\")"));
        assert_eq!(power_item(&Power::default()), None);
    }

    #[test]
    fn a_refusal_at_the_last_look_leads_to_nothing_was_written() {
        // What apply says until then (apply.rs `begin_writing`): the step "check" and the refusal.
        let said = [r#"{"event":"step","step":"check"}"#, r#"{"event":"error","message":"/dev/sdb is no longer the disk that was planned (another size, serial number or disk number). Nothing was written; plan again."}"#];
        let [Some(Event::Step(step)), Some(Event::Failed(message))] = said.map(event) else { panic!("not read") };
        for mode in ["free", "empty", "erase"] {
            let page = crate::screens::stopped(crate::screens::Failure { message: &message, step: Some((&step, "Checking the disk again")), mode, windows: true, encrypt: true, ..Default::default() });
            assert_eq!(page.case, crate::screens::Stop::Nothing, "{mode}");
            assert_eq!(page.changed, [("", "Nothing was written to any disk.".to_string())], "{mode}");
            assert!(page.start_over);
        }
    }

    #[test]
    fn a_restart_is_asked_for_only_when_the_backend_needs_one() {
        // apply.rs: a disk in use; systemd-repart stopped, and the partitions did not come back.
        let page = |message: &str, step, mode| crate::screens::stopped(crate::screens::Failure { message, step: Some((step, "Words")), mode, encrypt: true, ..Default::default() });
        let says = "Choose Restart the computer, leave the USB stick in, and start from it again.";
        let used = page("/dev/sdb is in use, so nothing was written. Restart from the stick and try again.", "check", "erase");
        assert_eq!((used.case, used.next.as_slice()), (crate::screens::Stop::Nothing, [says.to_string()].as_slice()));
        assert!(used.start_over, "for another disk");
        let gone = "systemd-repart failed (exit 1): x Restart from the stick before you try again: until then the installer cannot see everything that is on this disk.";
        for mode in ["erase", "empty"] {
            let s = page(gone, "partition", mode);
            assert!(s.next[1] == says && !s.next.concat().contains("Start over") && !s.start_over, "{:?}", s.next);
            assert!(apply_says(" Restart from the stick before you try again: until then"));
        }
        // Another disk under this name: nothing here asks for a restart.
        let other = page("/dev/sdb is no longer the disk that was planned.", "check", "erase");
        assert!(other.start_over && other.next[0].starts_with("Choose Start over"));
        assert!(apply_says("is in use, so {so}. Restart from the stick and try again."));
    }
    fn apply_says(words: &str) -> bool {
        include_str!("../../../nizho-install/src/apply.rs").contains(words)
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
        let mut numbered = plan("null", "empty", true, "null");
        numbered.disk.wwn = Some("0x5000c500a1b2c3d4".into());
        assert!(confirmed_args(&numbered).join(" ").contains(" --wwn 0x5000c500a1b2c3d4 --mode empty"));
        assert_eq!(confirmed_args(&plan("null", "empty", false, "null")), ["--disk", "/dev/sdb", "--size", "250000000000", "--mode", "empty", "--encrypt", "no"]);
        assert_eq!(
            confirmed_args(&plan(r#"" ""#, "free", true, r#""/dev/sdb1""#)),
            ["--disk", "/dev/sdb", "--size", "250000000000", "--mode", "free", "--encrypt", "yes", "--shares", "/dev/sdb1"]
        );
    }

    #[test]
    fn a_charger_on_either_usb_c_port_counts() {
        let bat: (&str, &[(&str, &str)]) = ("BAT0", &[("type", "Battery"), ("status", "Discharging")]);
        assert!(!on_battery_with(&[PORT_OFF, ("ucsi2", &[("type", "USB"), ("online", "1")]), bat]));
        assert!(!on_battery_with(&[PORT_OFF, ("ucsi2", &[("type", "USB"), ("online", "2")]), bat]), "adjustable voltage");
        // A port's own "Not charging" says nothing about the battery.
        assert!(on_battery_with(&[PORT_OFF, ("ucsi2", &[("type", "USB"), ("online", "0")]), bat]));
    }

    #[test]
    fn an_unknown_status_leaves_it_to_the_charger() {
        let bat: (&str, &[(&str, &str)]) = ("BAT0", &[("type", "Battery"), ("status", "Unknown")]);
        assert!(on_battery_with(&[AC_OFF, bat]));
        assert!(!on_battery_with(&[("AC", &[("type", "Mains"), ("online", "1")]), bat]));
        // No charger is listed and the battery does not say: no warning.
        assert!(!on_battery_with(&[bat]));
    }

    #[test]
    fn no_warning_without_a_battery_or_without_an_answer() {
        assert!(!on_battery_with(&[AC_OFF, PORT_OFF]));
        assert!(!on_battery_with(&[AC_OFF, ("hidpp", &[("type", "Battery"), ("scope", "Device"), ("status", "Discharging")])]));
        assert!(!on_battery_with(&[("BAT0", &[("type", "Battery")])]));
        assert_eq!(power_in(Path::new("/nonexistent-nizho-power")), Power::default());
    }

    #[test]
    fn a_mouse_battery_does_not_count() {
        let mouse = |status| ("hidpp", [("type", "Battery"), ("scope", "Device"), ("status", status)]);
        let (up, down) = (mouse("Charging"), mouse("Discharging"));
        assert!(on_battery_with(&[AC_OFF, (up.0, &up.1), ("BAT0", &[("type", "Battery"), ("status", "Discharging")])]));
        assert!(!on_battery_with(&[AC_OFF, (down.0, &down.1), ("BAT0", &[("type", "Battery"), ("status", "Charging")])]));
    }

    #[test]
    fn disk_passwords() {
        let ok = |p: &str| passphrase_problem(p, p);
        assert!(ok("short").is_some());
        assert_eq!(passphrase_problem("long enough", "long enougH"), Some("The two disk passwords are different."));
        // Allowed as they are: no capitals, no signs, and a number that is nobody's favourite.
        for p in ["long enough", "river lamp", "elephant", "48159273", "19940712", "07121994583", "correct horse battery staple", "password and more", "football583920174", "aaaaaaab", "123456789a", "Xk7#mQ2p"] {
            assert_eq!(ok(p), None, "{p}");
        }
        for (why, all) in [
            ("one character again and again", &["aaaaaaaa", "00000000", "        "][..]),
            ("a plain row", &["12345678", "123456789012", "87654321", "abcdefgh", "qwertyui", "QWERTYUIOP", "poiuytrewq", "azertyui", "qwertzui"][..]),
            ("one of the most used", &["password", "password1", "Password1234", "P@ssw0rd", "passw0rd!", "password123456", "qwerty123", "iloveyou12", "sunshine2024", "Welcome@123", "India@123", "admin123", "11223344", "1q2w3e4r"][..]),
        ] {
            for p in all {
                assert!(ok(p).is_some_and(|w| w.contains(why)), "{p}: {:?}", ok(p));
                assert!(passphrase_problem(p, "").unwrap().contains(why), "said before it is typed again");
            }
        }
        for (p, alone) in [("48159273", true), ("48159273465", true), ("481592734651", false), ("4815927", false), ("4815927a", false), ("", false)] {
            assert_eq!(number_alone(p), alone, "{p}");
        }
        assert!(pin_problem("12345", "12345").is_some());
        assert!(pin_problem("123456", "123457").is_some());
        assert_eq!(pin_problem("123456", "123456"), None);
    }

    #[test]
    fn signs_that_the_start_screen_could_not_type() {
        let list = parse_keyboards("us\tus\t\tEnglish (US)\t<>\t\nde\tde\t\tGerman\t^`\t\nfr\tfr\t\tFrench\t\"'^`\tshift\n");
        let says = |p: &str, k: usize, here: bool| typing_problem(p, &list[k], here);
        assert_eq!(says("zwei Gelbe Tueren", 1, true), None);
        assert_eq!(says("zwei gelbe Türen ^", 1, true).unwrap(), "Leave out ü ^. It can come out differently when the computer starts.");
        assert_eq!(says("நிழல்", 0, true).unwrap().split('.').next(), Some("Leave out ந ி ழ ல ்"));
        // Typed here with another keyboard than at the start: z and y change places, so only a number.
        assert!(says("zwei gelbe", 1, false).unwrap().starts_with("Use digits only."));
        assert_eq!(says("48159273", 1, false), None);
    }
}

