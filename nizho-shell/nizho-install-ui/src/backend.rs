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

#[derive(Deserialize, Clone, Debug, Default)]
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

#[derive(Deserialize, Clone, Debug)]
pub struct Row {
    #[serde(default)]
    pub raw_size: Option<u64>,
    #[serde(default)]
    pub activity: String,
}

#[derive(Deserialize, Clone, Debug)]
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

/// One thing apply reported while it ran.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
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
        "recovery_key" => Some(Event::Key(v["key"].as_str()?.to_string())),
        "done" => Some(Event::Done(serde_json::from_value(v["result"].clone()).ok()?)),
        "error" | "refused" => Some(Event::Failed(v["message"].as_str().unwrap_or("The install stopped.").to_string())),
        _ => None,
    }
}

/// Runs apply on a thread, sending its events. The passphrase goes to stdin only.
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

pub fn apply(plan_file: String, sure: &Plan, passphrase: Option<String>, tx: std::sync::mpsc::Sender<Event>) {
    let sure = confirmed_args(sure);
    std::thread::spawn(move || {
        let mut args = vec!["apply", "--plan", &plan_file];
        args.extend(sure.iter().map(String::as_str));
        let child = command(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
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
                    finished |= matches!(e, Event::Done(_) | Event::Failed(_));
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

/// The keyboard layouts the console knows (`localectl list-keymaps`), or a short fallback.
pub fn keymaps() -> Vec<String> {
    let listed = Command::new("localectl")
        .arg("list-keymaps")
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>())
        .unwrap_or_default();
    if listed.is_empty() {
        ["us", "uk", "de", "fr", "es", "it", "dvorak", "colemak"].iter().map(|s| s.to_string()).collect()
    } else {
        listed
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

/// A readable name for a console keymap: "English (US) · us". Layouts not listed keep their code.
pub fn keymap_name(code: &str) -> String {
    const NAMES: &[(&str, &str)] = &[
        ("us", "English (US)"),
        ("uk", "English (UK)"),
        ("us-acentos", "English (US, international)"),
        ("de", "German"),
        ("de-latin1-nodeadkeys", "German, no dead keys"),
        ("fr", "French"),
        ("fr-latin1", "French (Latin-1)"),
        ("be-latin1", "Belgian"),
        ("es", "Spanish"),
        ("it", "Italian"),
        ("pt-latin1", "Portuguese"),
        ("br-abnt2", "Portuguese (Brazil)"),
        ("nl", "Dutch"),
        ("se-lat6", "Swedish"),
        ("no", "Norwegian"),
        ("dk", "Danish"),
        ("fi", "Finnish"),
        ("pl2", "Polish"),
        ("cz-qwertz", "Czech"),
        ("hu", "Hungarian"),
        ("ru", "Russian"),
        ("ua", "Ukrainian"),
        ("gr", "Greek"),
        ("trq", "Turkish (Q)"),
        ("jp106", "Japanese"),
        ("ch", "Swiss German"),
        ("fr_CH", "Swiss French"),
        ("dvorak", "English (Dvorak)"),
        ("colemak", "English (Colemak)"),
    ];
    match NAMES.iter().find(|(c, _)| *c == code) {
        Some((_, n)) => format!("{n} · {code}"),
        None => code.to_string(),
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
        // apply.rs: "… in use, so it cannot be erased now. …"
        Said::Refused(why) if why.contains(" in use, so ") => Some(why.clone()),
        _ => None,
    };
    if matches!(empty, Said::Ok(_)) || used(empty).is_some() {
        out.push(Choice {
            disk: d.path.clone(),
            mode: "empty",
            title: "Use this empty disk".into(),
            disk_line: disk_line.clone(),
            sub: "The whole disk is used for Nizho.".into(),
            refused: used(empty),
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
    fn keymap_names() {
        assert_eq!(keymap_name("us"), "English (US) · us");
        assert_eq!(keymap_name("de-latin1"), "de-latin1");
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

impl PartialEq for Plan {
    fn eq(&self, o: &Self) -> bool {
        self.review == o.review && self.mode == o.mode
    }
}
impl PartialEq for Disk {
    fn eq(&self, o: &Self) -> bool {
        self.path == o.path
    }
}
