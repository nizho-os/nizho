//! Carrying out a reviewed plan. This is the only part that writes to a disk, and it writes only
//! after re-checking that the disk is exactly as it was when the plan was reviewed.

use crate::disk::{self, EspInfo, Partition};
use crate::plan::{self, EspChoice, Mode, Plan, Row, MIN_ESP_FREE, NEW_ESP_LABEL, PLAN_DIR};
use crate::run::{self, log};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::os::unix::fs::OpenOptionsExt;

const KEY: &str = "/run/nizho-install/key";
const RECOVERY: &str = "/run/nizho-install/recovery";
const TARGET: &str = "/run/nizho-install/target";
const BOOT_RW: &str = "/run/nizho-install/boot";
const LUKS_NAME: &str = "nizho-install-root";

/// Prints a progress line for the screens: {"event":"step","step":"..."}.
fn step(name: &str) {
    run::say(serde_json::json!({"event": "step", "step": name}));
    log(&format!("== {name}"));
}

/// Undoes mounts, closes the encrypted volume and removes the key file, whatever happens.
struct Cleanup {
    mounted_target: bool,
    mounted_boot: bool,
    opened_luks: bool,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if self.mounted_boot {
            let _ = run::capture("umount", &[BOOT_RW]);
        }
        if self.mounted_target {
            let _ = run::capture("umount", &["-R", TARGET]);
        }
        if self.opened_luks {
            let _ = run::capture("cryptsetup", &["close", LUKS_NAME]);
        }
        let _ = std::fs::remove_file(KEY);
        let _ = std::fs::remove_file(RECOVERY);
    }
}

/// An install that was killed leaves its key file, its mounts and the open volume, and the next one would find the
/// names taken after it has written. No other install runs now: this one has the lock.
fn clear_after_a_killed_install() {
    let opened = std::path::Path::new("/dev/mapper").join(LUKS_NAME).exists();
    if opened {
        release_mounts(&format!("/dev/mapper/{LUKS_NAME}"));
    }
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mounted = |at: &str| mounts.lines().any(|l| l.split(' ').nth(4) == Some(at));
    drop(Cleanup { mounted_target: mounted(TARGET), mounted_boot: mounted(BOOT_RW), opened_luks: opened });
}

#[derive(Serialize)]
pub struct Outcome {
    pub kept_unchanged: bool,
    pub windows_boot_files_unchanged: Option<bool>,
    /// Whether EFI/BOOT (the fallback loader) is as it was; None when it was empty before.
    #[serde(default)]
    pub fallback_unchanged: Option<bool>,
    pub created: Vec<String>,
    pub boot_entry: Option<String>,
    /// The recovery key made for the encrypted partition. It goes to the screen through this
    /// result only, never to the log.
    pub recovery_key: Option<String>,
    pub log: String,
    /// Whether the EFI partitions Nizho did not use are exactly as they were; None when there
    /// is no other one.
    pub other_esps_unchanged: Option<bool>,
    /// The firmware check's result line; empty only if the check did not run. apply returns an
    /// error when it fails, so a non-empty line means it passed.
    pub firmware: String,
    /// Whether the "start Windows if /boot is gone" lines were added to the EFI partition's
    /// bootuuid.cfg.
    pub windows_fallback: bool,
    /// Whether the start option of a Nizho on another disk was put back; None when there was none to put back.
    #[serde(default)]
    pub other_nizho_back: Option<bool>,
    /// It could not be checked whether one was lost.
    pub other_nizho_unchecked: bool,
}

/// The start option of a Nizho on another disk after the install. `NotChecked`: it is not known whether one was lost.
#[derive(Clone, Copy, Debug, PartialEq)]
enum OtherNizho { Back, NotBack, NotChecked }

fn read_secret(what: &str) -> Result<String, String> {
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).map_err(|e| format!("could not read the {what}: {e}. Start over and type it again."))?;
    let p = line.trim_end_matches(['\n', '\r']).to_string();
    if p.is_empty() {
        return Err(format!("The {what} is empty. Start over and type it again."));
    }
    Ok(p)
}

/// A one-time key for creating the encrypted partition when the TPM and a PIN unlock it. It is
/// removed from the partition once the TPM key and the recovery key are in place.
fn random_key() -> Result<String, String> {
    use std::io::Read;
    let mut b = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| format!("could not make a key: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Finds the recovery key in systemd-cryptenroll's output: eight groups of eight "modhex"
/// letters joined by dashes.
pub fn find_recovery_key(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace()).map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-')).find(|w| {
        let groups: Vec<&str> = w.split('-').collect();
        groups.len() == 8 && groups.iter().all(|g| g.len() == 8 && g.chars().all(|c| "cbdefghijklnrtuv".contains(c)))
    })
    .map(str::to_string)
}

/// "Key slot 0 unlocked." from `cryptsetup open --test-passphrase -v`.
pub fn unlocked_slot(text: &str) -> Option<String> {
    text.lines().find_map(|l| l.trim().strip_prefix("Key slot ").and_then(|r| r.strip_suffix(" unlocked.")).map(str::to_string))
}

/// Adds the recovery key and, with `pin`, a TPM key that also needs the PIN. The TPM key is
/// bound to PCR 7 (Secure Boot's state and keys) only, so Nizho updates, which change the
/// kernel and the initramfs, keep it working; changing Secure Boot makes Nizho ask for the
/// recovery key instead.
fn enroll(root: &str, pin: Option<&str>) -> Result<String, String> {
    let unlock = format!("--unlock-key-file={KEY}");
    let o = run::capture("systemd-cryptenroll", &[&unlock, "--recovery-key", root])?;
    if !o.ok {
        return Err(run::failed("systemd-cryptenroll", &o));
    }
    let rk = find_recovery_key(&o.stdout).or_else(|| find_recovery_key(&o.stderr)).ok_or("systemd-cryptenroll made a recovery key but did not show it")?;
    // It is shown once, and the day it is needed is too late to learn that it is wrong.
    write_key(RECOVERY, &rk)?;
    let tried = run::capture("cryptsetup", &["open", "--test-passphrase", "--key-file", RECOVERY, root]);
    let _ = std::fs::remove_file(RECOVERY);
    if !tried?.ok {
        return Err("The recovery key that was made does not open the encrypted partition, so the install was stopped.".into());
    }
    log("added a recovery key (not logged); it opens the partition");
    if let Some(pin) = pin {
        let o = run::capture_env(
            "systemd-cryptenroll",
            &[&unlock, "--tpm2-device=auto", "--tpm2-pcrs=7", "--tpm2-with-pin=yes", root],
            &[("NEWPIN", pin)],
        )?;
        if !o.ok {
            return Err(run::failed("systemd-cryptenroll", &o));
        }
        // The one-time key goes next: without this one only the recovery key would open the partition.
        if !run::stdout("systemd-cryptenroll", &[root])?.lines().any(|l| l.split_whitespace().last() == Some("tpm2")) {
            return Err("The key for the TPM chip is not on the encrypted partition, so the install was stopped.".into());
        }
        log("added a TPM key that needs the PIN (bound to PCR 7)");
    }
    Ok(rk)
}

fn write_key(file: &str, pass: &str) -> Result<(), String> {
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(file)
        .map_err(|e| format!("could not write the key file: {e}"))?;
    f.write_all(pass.as_bytes()).map_err(|e| e.to_string())
}

/// Rows that matter for "same plan": Nizho's partitions and where they go.
fn ours(rows: &[Row]) -> Vec<(Option<String>, Option<u64>, Option<u64>, String)> {
    rows.iter()
        .filter(|r| r.file.is_some())
        .map(|r| (r.label.clone(), r.offset, r.raw_size, r.activity.clone()))
        .collect()
}

fn node_of(rows: &[Row], label: &str) -> Result<String, String> {
    rows.iter()
        .find(|r| r.file.is_some() && r.label.as_deref() == Some(label))
        .and_then(|r| r.uuid.clone())
        .map(|u| format!("/dev/disk/by-partuuid/{}", u.to_ascii_lowercase()))
        .ok_or_else(|| format!("repart made no {label} partition"))
}

/// Compares the partitions that must stay with the disk as it is now.
pub fn kept_unchanged(kept: &[Partition], now: &[Partition]) -> Result<(), String> {
    for k in kept {
        let same = now.iter().any(|n| {
            n.node == k.node
                && n.start == k.start
                && n.size == k.size
                && n.ptype.eq_ignore_ascii_case(&k.ptype)
                && n.uuid.as_deref().map(str::to_ascii_lowercase) == k.uuid.as_deref().map(str::to_ascii_lowercase)
        });
        if !same {
            return Err(format!("{} is not the same as before the install", k.node));
        }
    }
    Ok(())
}

const ESP_CHANGED: &str = "The EFI partition changed after the plan was made. Nothing was written; plan again.";

/// Compares the EFI partitions as planned with how they are now: every file the same, and the
/// shared one (`shared_node`) still with room. Pure.
pub fn esps_unchanged(before: &[EspInfo], now: &[EspInfo], shared_node: Option<&str>) -> Result<(), String> {
    for b in before {
        let Some(n) = now.iter().find(|n| n.node == b.node) else { return Err(ESP_CHANGED.into()) };
        if n.files != b.files {
            return Err(ESP_CHANGED.into());
        }
        if shared_node == Some(b.node.as_str()) && n.free_bytes < MIN_ESP_FREE {
            return Err(ESP_CHANGED.into());
        }
    }
    Ok(())
}

/// What the install may change on the EFI partition it shares: files outside `EFI/<vendor>/` and
/// `EFI/BOOT/` must be identical and none missing; new files may appear only under
/// `EFI/<vendor>/`. Changes under `EFI/BOOT/` (the fallback loader) are allowed and returned for
/// the log. Paths are compared ignoring case: FAT. Pure.
pub fn shared_esp_changes(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>, vendor: &str) -> Result<Vec<String>, String> {
    let lower = |m: &BTreeMap<String, String>| -> BTreeMap<String, (String, String)> {
        m.iter().map(|(k, v)| (k.to_ascii_lowercase(), (k.clone(), v.clone()))).collect()
    };
    let (b, a) = (lower(before), lower(after));
    let vendor_dir = format!("efi/{}/", vendor.to_ascii_lowercase());
    let boot_dir = "efi/boot/";
    let mut changes = Vec::new();
    for (k, (name, hash)) in &b {
        match a.get(k) {
            Some((_, h)) if h == hash => {}
            other => {
                if k.starts_with(boot_dir) {
                    changes.push(format!("{} {}", if other.is_some() { "changed" } else { "removed" }, name));
                } else if !k.starts_with(&vendor_dir) {
                    return Err(format!("{name} on the EFI partition {} during the install.", if other.is_some() { "changed" } else { "is missing after" }));
                }
            }
        }
    }
    for (k, (name, _)) in &a {
        if !b.contains_key(k) {
            if k.starts_with(boot_dir) {
                changes.push(format!("added {name}"));
            } else if !k.starts_with(&vendor_dir) {
                return Err(format!("The install added {name} to the EFI partition outside EFI/{vendor}/."));
            }
        }
    }
    Ok(changes)
}

/// The GPT unique id (lower case) repart gave the EFI partition it created for Nizho.
pub fn new_esp_partuuid(rows: &[Row]) -> Option<String> {
    rows.iter()
        .find(|r| r.file.is_some() && r.label.as_deref() == Some(NEW_ESP_LABEL))
        .and_then(|r| r.uuid.clone())
        .map(|u| u.to_ascii_lowercase())
}

const FALLBACK_BEGIN: &str = "# nizho-install: Windows fallback begin";
const FALLBACK_END: &str = "# nizho-install: Windows fallback end";

/// Adds to `bootuuid.cfg` (which the stub grub.cfg on the EFI partition sources) lines that start
/// Windows Boot Manager when Nizho's /boot (and, if its partuuid is given, its system
/// partition) can no longer be found. Does nothing if they are already there. Refuses a file
/// without BOOT_UUID: bootupd's file is never invented. Pure.
pub fn with_fallback(existing: &str, root_partuuid: Option<&str>) -> Result<String, String> {
    if !existing.contains("BOOT_UUID") {
        return Err("bootuuid.cfg on the EFI partition has no BOOT_UUID; the Windows fallback was not added.".into());
    }
    if existing.contains(FALLBACK_BEGIN) {
        return Ok(existing.to_string());
    }
    let mut out = existing.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(FALLBACK_BEGIN);
    out.push('\n');
    // GRUB's script language has no `!` and no `&&`: plain if/else only (tested with GRUB 2.12,
    // scripts/esp/fallback-boot.sh).
    let windows = "    if search --no-floppy --file --set=nizho_windows /EFI/Microsoft/Boot/bootmgfw.efi; then\n      chainloader ($nizho_windows)/EFI/Microsoft/Boot/bootmgfw.efi\n      boot\n    fi\n";
    match root_partuuid {
        None => {
            out.push_str("if [ -n \"${BOOT_UUID}\" ]; then\n  if search --no-floppy --fs-uuid --set=nizho_boot_probe \"${BOOT_UUID}\"; then\n    set nizho_found=1\n  else\n");
            out.push_str(windows);
            out.push_str("  fi\nfi\n");
        }
        Some(u) => {
            out.push_str(&format!(
                "if [ -n \"${{BOOT_UUID}}\" ]; then\n  set nizho_gone=\n  if search --no-floppy --fs-uuid --set=nizho_boot_probe \"${{BOOT_UUID}}\"; then\n    set nizho_found=1\n  else\n    set nizho_gone=1\n  fi\n  if search --no-floppy --part-uuid --set=nizho_root_probe {u}; then\n    set nizho_found=1\n  else\n    set nizho_gone=1\n  fi\n  if [ -n \"${{nizho_gone}}\" ]; then\n"
            ));
            out.push_str(windows);
            out.push_str("  fi\nfi\n");
        }
    }
    out.push_str(FALLBACK_END);
    out.push('\n');
    Ok(out)
}

/// Whether the shipped grub (Fedora 44's grub2-efi-x64 2.12-66) can test for a partition by its
/// PARTUUID with `search --part-uuid`. It cannot: `strings grubx64.efi | grep -c part-uuid` is 0
/// (scripts/esp/fallback-boot.sh checks this again). So the fallback tests only whether /boot is
/// still there. Set it to true, and `with_fallback` adds the system partition test, if a later
/// grub gains the option.
const GRUB_HAS_PART_UUID: bool = false;

/// The `EFI/<vendor>/bootuuid.cfg` on the mounted EFI partition (names compared ignoring case).
fn find_bootuuid(esp_mount: &std::path::Path, vendor: &str) -> Option<std::path::PathBuf> {
    let sub = |dir: &std::path::Path, name: &str| -> Option<std::path::PathBuf> {
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)))
    };
    let efi = sub(esp_mount, "EFI")?;
    let v = sub(&efi, vendor)?;
    sub(&v, "bootuuid.cfg")
}

/// Writes the Windows fallback into bootuuid.cfg on the EFI partition mounted at `esp_mount`,
/// then reads it back. Returns the file's sha256.
fn write_fallback(esp_mount: &std::path::Path, vendor: &str, root_partuuid: Option<&str>) -> Result<String, String> {
    let path = find_bootuuid(esp_mount, vendor).ok_or_else(|| format!("there is no EFI/{vendor}/bootuuid.cfg on the EFI partition; the Windows fallback was not added."))?;
    let existing = std::fs::read_to_string(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let new = with_fallback(&existing, root_partuuid)?;
    // bootc may have left the partition read-only.
    let _ = run::capture("mount", &["-o", "remount,rw", &esp_mount.display().to_string()]);
    {
        let mut f = std::fs::OpenOptions::new().write(true).truncate(true).open(&path).map_err(|e| format!("could not write {}: {e}", path.display()))?;
        f.write_all(new.as_bytes()).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    let back = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if back != new {
        return Err(format!("{} does not read back as written.", path.display()));
    }
    Ok(disk::sha256(back.as_bytes()))
}

/// (size in bytes, serial number) from `lsblk -bdJ -o SIZE,SERIAL`.
fn read_now(json: &str) -> Option<(u64, Option<String>)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let d = v["blockdevices"].as_array()?.first()?;
    // Older lsblk prints the size as text.
    let size = d["size"].as_u64().or_else(|| d["size"].as_str()?.trim().parse().ok())?;
    let serial = d["serial"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    Some((size, serial))
}

/// The size and the serial number of the disk that is at `path` now.
fn disk_now(path: &str) -> Result<(u64, Option<String>), String> {
    let o = run::stdout("lsblk", &["-bdJ", "-o", "SIZE,SERIAL", path])?;
    read_now(&o).ok_or_else(|| format!("{path} could not be read again before writing. Nothing was written; plan again."))
}

/// The disk at `path` must have the planned size and serial number.
fn still_the_disk(path: &str, size: u64, serial: Option<&str>, now: &(u64, Option<String>)) -> Result<(), String> {
    let planned = serial.map(str::trim).filter(|s| !s.is_empty());
    if now.0 != size || now.1.as_deref() != planned {
        return Err(format!("{path} is no longer the disk that was planned (another size or serial number). Nothing was written; plan again."));
    }
    Ok(())
}

/// The last look at the disk, right before the first write: the name must still stand for the planned
/// disk. Only then is the "partition" step said: the window goes by the last step, and a refusal here
/// has written nothing.
fn begin_writing(planned: &disk::Disk, now: Result<(u64, Option<String>), String>, say: impl FnOnce(&str)) -> Result<(), String> {
    still_the_disk(&planned.path, planned.size_bytes, planned.serial.as_deref(), &now?)?;
    say("partition");
    Ok(())
}

const DISK_CHANGED: &str = "The disk changed after the plan was made. Nothing was written; plan again.";

/// What is on the disk must be what was planned: its partition table, and for a disk without partitions
/// also the places that were read. Two disks of one size, in a dock that gives no serial number, differ only here.
fn still_holds(planned: &disk::Disk, m: &dyn Machine) -> Result<(), String> {
    let (table, sample) = m.holds(planned);
    if table != planned.fingerprint || sample != planned.sample {
        return Err(DISK_CHANGED.into());
    }
    Ok(())
}

/// What is asked of the machine around the first write. The tests put a made-up one in its place.
trait Machine {
    /// The size and the serial number of the disk that is at `disk` now.
    fn now(&self, disk: &str) -> Result<(u64, Option<String>), String>;
    /// The fingerprint of the partition table on this disk now and, if it was planned without partitions, of
    /// the places that `disk::sample` reads.
    fn holds(&self, planned: &disk::Disk) -> (Option<String>, Option<String>);
    /// The disk's partitions that the kernel has (sda1, ...).
    fn parts(&self, disk: &str) -> Vec<String>;
    /// The partitions in the table that is on the disk.
    fn table(&self, disk: &str) -> Vec<String>;
    /// What stands directly on the disk, not on a partition of it (LVM, an open LUKS volume, RAID).
    fn holders(&self, disk: &str) -> Vec<String>;
    /// Whether nothing on the disk is in use: neither the whole disk nor a partition of it.
    fn unused(&self, disk: &str) -> bool;
    fn run(&self, prog: &str, args: &[&str]) -> Result<run::Output, String>;
    fn pause(&self);
}

struct Computer;

impl Computer {
    fn sys(disk: &str) -> std::path::PathBuf {
        let real = std::fs::canonicalize(disk).unwrap_or_else(|_| disk.into());
        std::path::Path::new("/sys/class/block").join(real.file_name().unwrap_or_default())
    }
    fn names(dir: &std::path::Path, keep: impl Fn(&std::path::Path) -> bool) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| keep(&e.path())).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
}

impl Machine for Computer {
    fn now(&self, disk: &str) -> Result<(u64, Option<String>), String> {
        disk_now(disk)
    }
    fn holds(&self, planned: &disk::Disk) -> (Option<String>, Option<String>) {
        // From the disk itself, not from what the kernel remembers of it.
        let _ = run::capture("blockdev", &["--flushbufs", &planned.path]);
        let table = disk::fingerprint(&planned.path);
        let sample = planned.partitions.is_empty().then(|| disk::sample(&planned.path, planned.size_bytes, table.is_some()));
        (table, sample.and_then(|s| s.map_err(|e| log(&format!("could not read {}: {e}", planned.path))).ok()).map(|s| s.sum))
    }
    fn parts(&self, disk: &str) -> Vec<String> {
        Self::names(&Self::sys(disk), |p| p.join("partition").exists())
    }
    fn table(&self, disk: &str) -> Vec<String> {
        let o = run::capture("sfdisk", &["--json", disk]).ok().filter(|o| o.ok);
        let t = o.and_then(|o| disk::parse_sfdisk(&o.stdout).ok());
        t.iter().flat_map(|t| &t.partitions).map(|p| p.node.trim_start_matches("/dev/").to_string()).collect()
    }
    fn holders(&self, disk: &str) -> Vec<String> {
        Self::names(&Self::sys(disk).join("holders"), |_| true)
    }
    /// The kernel lets a disk be opened "exclusively" only when no mount, swap, LVM, LUKS or RAID holds it
    /// or a partition of it. Opened for reading, and closed again at once.
    fn unused(&self, disk: &str) -> bool {
        const O_EXCL: i32 = 0o200;
        let r = std::fs::OpenOptions::new().read(true).custom_flags(O_EXCL).open(disk);
        if let Err(e) = &r {
            log(&format!("{disk} is not free: {e}"));
        }
        r.is_ok()
    }
    fn run(&self, prog: &str, args: &[&str]) -> Result<run::Output, String> {
        run::capture(prog, args)
    }
    fn pause(&self) {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// Why a disk that is in use is refused, and what the person can do. `so` is what follows from it.
/// Volumes that are in use are never stopped here: something in this session uses them.
fn in_use(disk: &str, m: &dyn Machine, so: &str) -> String {
    let on_it = m.run("lsblk", &["-nro", "TYPE,NAME,MOUNTPOINTS", disk]).map(|o| o.stdout).unwrap_or_default();
    log(&format!("{disk} is in use:\n{}", on_it.trim_end()));
    let kind = |k: &str| on_it.lines().any(|l| l.starts_with(k));
    let what = if kind("raid") || kind("md ") || kind("container") {
        "RAID"
    } else if kind("lvm") {
        "LVM"
    } else {
        return format!("{disk} is in use, so {so}. Restart from the stick and try again.");
    };
    // The live system does not start them by itself (system/installer/live/Containerfile).
    format!("{disk} holds {what} volumes that are in use, so {so}. Restart from the stick and try again. If they are in use again, pick another disk.")
}

/// For the plan of an install that takes the whole disk: a disk that is in use is refused when it is
/// picked, not only after everything has been typed in. Nothing is changed.
pub fn not_in_use(disk: &str) -> Result<(), String> {
    can_be_taken(disk, &Computer)
}

fn can_be_taken(disk: &str, m: &dyn Machine) -> Result<(), String> {
    for n in 0..5 {
        if n > 0 {
            // Another plan, or a mount that just ended, can hold the disk for a moment.
            m.pause();
        }
        if m.unused(disk) {
            return Ok(());
        }
    }
    Err(in_use(disk, m, "it cannot be erased now"))
}

/// Makes the kernel drop the old partitions of a disk that is about to be erased. The disk itself is
/// not written. systemd-repart writes everything first and only then hands the kernel the new
/// partitions one by one; the kernel refuses one that overlaps an old partition it still has ("Device
/// or resource busy"), and the install would stop on a disk that is already erased. systemd-repart also
/// writes to a disk that is in use as a whole; that is refused here, before the first write.
fn let_go(disk: &str, m: &dyn Machine) -> Result<(), String> {
    for _ in 0..5 {
        let _ = m.run("udevadm", &["settle", "--timeout=5"]);
        let left = !m.parts(disk).is_empty();
        if !left && m.unused(disk) {
            return Ok(());
        }
        // udev or a mount that just ended can hold the disk for a moment.
        if !left || !m.run("partx", &["--delete", disk])?.ok {
            m.pause();
        }
    }
    if m.parts(disk).is_empty() && m.unused(disk) {
        return Ok(());
    }
    Err(in_use(disk, m, "nothing was written"))
}

/// Gives the kernel the partitions back that are on the disk, after an install that stopped: without
/// them the next plan cannot look inside (it would not see Windows). partx says nothing when the kernel
/// refuses one, so what counts is what the kernel has afterwards. Returns what to add to the message.
fn take_back(disk: &str, m: &dyn Machine) -> &'static str {
    let said = m.run("partx", &["--update", disk]);
    let _ = m.run("udevadm", &["settle", "--timeout=5"]);
    let have = m.parts(disk);
    let missing: Vec<String> = m.table(disk).into_iter().filter(|p| !have.contains(p)).collect();
    if missing.is_empty() {
        log(&format!("partitions of {disk} the system has again: {}", if have.is_empty() { "none, and none are on the disk".into() } else { have.join(" ") }));
        return "";
    }
    let why = said.map_or_else(|e| e, |o| o.stderr.trim().to_string());
    log(&format!("partitions of {disk} the system does not have again: {} ({why})", missing.join(" ")));
    " Restart from the stick before you try again: until then the installer cannot see everything that is on this disk."
}

/// Everything between the last check and the first write. The disk is looked at twice: before the kernel
/// is told anything about it, so that another disk under this name is left alone, and right before the
/// first write.
fn start_writing(p: &Plan, m: &dyn Machine, say: impl FnOnce(&str)) -> Result<(), String> {
    let path = p.disk.path.as_str();
    still_the_disk(path, p.disk.size_bytes, p.disk.serial.as_deref(), &m.now(path)?)?;
    still_holds(&p.disk, m)?;
    if p.mode == Mode::Free {
        // Partitions beside the free space may be in use; the whole disk may not.
        if !m.holders(path).is_empty() {
            return Err(in_use(path, m, "nothing was written"));
        }
        return begin_writing(&p.disk, m.now(path), say);
    }
    let_go(path, m).and_then(|()| still_holds(&p.disk, m)).and_then(|()| begin_writing(&p.disk, m.now(path), say)).map_err(|e| e + take_back(path, m))
}

pub fn apply(p: &Plan) -> Result<Outcome, String> {
    if !run::is_root() {
        return Err("nizho-install apply must run as root. Run it with sudo, or install through Install Nizho.".into());
    }
    std::fs::create_dir_all(PLAN_DIR).map_err(|e| e.to_string())?;
    // Before `cleanup`, so it is let go after the disk is unmounted.
    let awake = run::Awake::hold("systemd-inhibit");
    run::say(serde_json::json!({"event": "awake", "held": awake.is_some()}));
    clear_after_a_killed_install();
    let mut cleanup = Cleanup { mounted_target: false, mounted_boot: false, opened_luks: false };

    step("check");
    // A plan that does not say the sector size stops here too.
    plan::readable(&p.disk)?;
    still_holds(&p.disk, &Computer)?;
    // The definitions are written again from this plan's own settings, into a folder that only
    // this run uses, for the dry run here and for the real run: no other plan can change them.
    // The install goes ahead only if repart still plans exactly what was reviewed.
    let defs_dir = plan::definitions_of(p, std::path::Path::new(PLAN_DIR))?;
    let again = plan::dry_run(defs_dir.path(), &p.disk.path, &p.empty_arg)?;
    if ours(&again) != ours(&p.rows) {
        return Err("systemd-repart now plans something different from what was reviewed. Nothing was written; plan again.".into());
    }
    // Every EFI partition read again, read-only: the plan's file lists must still be true.
    if !p.disk.esps.is_empty() {
        let mut now = Vec::new();
        for e in &p.disk.esps {
            now.push(disk::inspect_esp(&e.node, e.partuuid.clone(), e.name.clone()).map_err(|_| ESP_CHANGED.to_string())?);
        }
        let shared = p.esp_node.as_deref().filter(|_| matches!(p.esp_choice, Some(EspChoice::Shared { .. })));
        esps_unchanged(&p.disk.esps, &now, shared)?;
    }

    // With the TPM, the secret on stdin is the PIN and the partition is made with a one-time
    // key; without it, the secret is the passphrase and is the key.
    let pin = if p.encrypt && p.tpm {
        let pin = read_secret("PIN")?;
        write_key(KEY, &random_key()?)?;
        Some(pin)
    } else {
        if p.encrypt {
            write_key(KEY, &read_secret("passphrase")?)?;
        }
        None
    };

    start_writing(p, &Computer, step)?;
    let defs = format!("--definitions={}", defs_dir.path().display());
    let empty = format!("--empty={}", p.empty_arg);
    // --seed=random: partition and volume IDs must differ between installs (by default repart
    // derives them from this system's machine ID, so two installs from one live session match).
    let mut args = vec!["--dry-run=no", "--discard=no", "--seed=random", defs.as_str(), empty.as_str(), "--json=short", "--no-pager"];
    let keyarg = format!("--key-file={KEY}");
    if p.encrypt {
        args.push(&keyarg);
    }
    args.push(&p.disk.path);
    // It can also stop before it writes anything: then the old system is still there, and the next plan
    // must be able to say so.
    let out = run::stdout("systemd-repart", &args).map_err(|e| if p.mode == Mode::Free { e } else { e + take_back(&p.disk.path, &Computer) })?;
    let done: Vec<Row> = serde_json::from_str(out.trim()).map_err(|e| format!("could not read repart's result: {e}"))?;
    let _ = run::capture("udevadm", &["settle"]);

    let boot = node_of(&done, "nizho-boot")?;
    let root = node_of(&done, "nizho-root")?;
    // The EFI partition Nizho puts its loader on, and its PARTUUID: the firmware entry must
    // point at it.
    let (esp, esp_partuuid) = match (&p.mode, &p.esp_choice) {
        (Mode::Free, Some(EspChoice::New { .. })) => (
            node_of(&done, NEW_ESP_LABEL)?,
            new_esp_partuuid(&done).ok_or("repart gave the new EFI partition no id")?,
        ),
        (Mode::Free, _) => {
            let node = p.esp_node.clone().ok_or("the plan names no EFI partition")?;
            let id = p.disk.esps.iter().find(|e| e.node == node).and_then(|e| e.partuuid.clone()).ok_or("the plan does not know the EFI partition's id")?;
            (node, id)
        }
        _ => {
            let id = done
                .iter()
                .find(|r| r.file.is_some() && r.label.as_deref() == Some("EFI System Partition"))
                .and_then(|r| r.uuid.clone())
                .map(|u| u.to_ascii_lowercase())
                .ok_or("repart gave the EFI partition no id")?;
            (node_of(&done, "EFI System Partition")?, id)
        }
    };
    let root_partuuid = done.iter().find(|r| r.file.is_some() && r.label.as_deref() == Some("nizho-root")).and_then(|r| r.uuid.clone()).map(|u| u.to_ascii_lowercase());

    let recovery_key = if p.encrypt {
        step("keys");
        let key = enroll(&root, pin.as_deref())?;
        // Sent at once, not only with the final result: a later step can fail on a system that is
        // already installed, and the key cannot be shown again. Never logged.
        run::say(serde_json::json!({"event": "recovery_key", "key": key}));
        Some(key)
    } else {
        None
    };
    drop(pin);

    step("mount");
    // repart made the filesystem inside the encrypted volume; open it with the same key, then
    // (TPM) remove the one-time key from the partition and delete the key file at once.
    let (root_dev, luks_uuid) = if p.encrypt {
        let uuid = run::stdout("cryptsetup", &["luksUUID", &root])?.trim().to_string();
        let slot = if p.tpm {
            let t = run::capture("cryptsetup", &["open", "--test-passphrase", "-v", "--key-file", KEY, &root])?;
            Some(unlocked_slot(&t.stdout).or_else(|| unlocked_slot(&t.stderr)).ok_or("could not find the one-time key's slot")?)
        } else {
            None
        };
        let opened = run::stdout("cryptsetup", &["open", "--key-file", KEY, &root, LUKS_NAME]);
        if let (Ok(_), Some(s)) = (&opened, &slot) {
            // Batch mode: no remaining key is asked for; the TPM and recovery keys stay.
            if let Err(e) = run::stdout("cryptsetup", &["luksKillSlot", "-q", &root, s]) {
                let _ = std::fs::remove_file(KEY);
                return Err(format!("could not remove the one-time key: {e}"));
            }
            log(&format!("removed the one-time key (slot {s})"));
        }
        let _ = std::fs::remove_file(KEY);
        opened?;
        cleanup.opened_luks = true;
        (format!("/dev/mapper/{LUKS_NAME}"), Some(uuid))
    } else {
        (root.clone(), None)
    };
    mount_all(&root_dev, &boot, &esp, &mut cleanup)?;
    let result = install_and_finish(p, &root_dev, &boot, &esp, &esp_partuuid, root_partuuid.as_deref(), luks_uuid.as_deref(), recovery_key, &mut cleanup);
    let (mut outcome, other) = after_install(result, |finished| {
        put_back_other_disks(&p.firmware_before, p.boot_order_before.as_deref(), &p.replaces_entries, &p.entry_label, &esp_partuuid, &p.disk.path, finished, &mut run::stdout)
    })?;
    outcome.other_nizho_back = other.filter(|o| *o != OtherNizho::NotChecked).map(|o| o == OtherNizho::Back);
    outcome.other_nizho_unchecked = other == Some(OtherNizho::NotChecked);
    Ok(outcome)
}

/// Installs the boot files on Nizho's own EFI partition. bootc runs bootupd with the disk, and
/// bootupd 0.3 then picks the disk's first EFI partition: Windows' one. Run with no device,
/// bootupd uses the EFI partition mounted at <root>/boot/efi instead, which here is Nizho's.
/// The installed system mounts that partition at /boot/efi too (fstab), because bootupd's
/// updates otherwise write to every EFI partition on the disk.
fn install_boot_files_own_esp(esp: &str, disk: &str) -> Result<(), String> {
    // bootc remounted the root and /boot read-only when it finished.
    run::stdout("mount", &["-o", "remount,rw", TARGET])?;
    run::stdout("mount", &["-o", "remount,rw", &format!("{TARGET}/boot")])?;
    let deploy = deployment_dir()?;
    run::stream("bootupctl", &["backend", "install", "--write-uuid", "--component", "EFI", "--src-root", &deploy, TARGET])?;
    // bootupctl creates the firmware entry only when it is told the disk, and then it may pick
    // another EFI partition on it (Windows'). Create the entry for ours, by partition number.
    let partn = run::stdout("lsblk", &["-dno", "PARTN", esp])?.trim().to_string();
    if partn.is_empty() || !partn.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("could not read the EFI partition's number ({partn:?})"));
    }
    run::stream("efibootmgr", &["--create", "--disk", disk, "--part", &partn, "--loader", "\\EFI\\fedora\\shimx64.efi", "--label", "Nizho"])?;
    let uuid = run::stdout("blkid", &["-s", "UUID", "-o", "value", esp])?.trim().to_string();
    if uuid.is_empty() || !uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(format!("could not read the EFI partition's UUID ({uuid:?})"));
    }
    let fstab = format!("{deploy}/etc/fstab");
    let mut f = std::fs::OpenOptions::new().append(true).open(&fstab).map_err(|e| format!("could not open {fstab}: {e}"))?;
    writeln!(f, "UUID={uuid} /boot/efi vfat umask=0077,shortname=winnt 0 2").map_err(|e| format!("could not write {fstab}: {e}"))?;
    log(&format!("installed the boot files on EFI partition {esp} and added it to /etc/fstab at /boot/efi"));
    Ok(())
}

/// The one deployment bootc made: <root>/ostree/deploy/<stateroot>/deploy/<checksum>.<n>.
fn deployment_dir() -> Result<String, String> {
    let mut found = Vec::new();
    for st in std::fs::read_dir(format!("{TARGET}/ostree/deploy")).map_err(|e| e.to_string())?.flatten() {
        if let Ok(ds) = std::fs::read_dir(st.path().join("deploy")) {
            found.extend(ds.flatten().map(|d| d.path()).filter(|d| d.is_dir()));
        }
    }
    match found.as_slice() {
        [one] => Ok(one.to_string_lossy().into_owned()),
        _ => Err(format!("expected one deployment, found {}", found.len())),
    }
}

fn mount_all(root_dev: &str, boot: &str, esp: &str, c: &mut Cleanup) -> Result<(), String> {
    std::fs::create_dir_all(TARGET).map_err(|e| e.to_string())?;
    run::stdout("mount", &[root_dev, TARGET])?;
    c.mounted_target = true;
    std::fs::create_dir_all(format!("{TARGET}/boot")).map_err(|e| e.to_string())?;
    run::stdout("mount", &[boot, &format!("{TARGET}/boot")])?;
    std::fs::create_dir_all(format!("{TARGET}/boot/efi")).map_err(|e| e.to_string())?;
    run::stdout("mount", &[esp, &format!("{TARGET}/boot/efi")])?;
    Ok(())
}

/// Unmounts every mount of the new root filesystem that is left anywhere. When bootc runs
/// on the live system itself (not in a container) it leaves /run/bootc/storage mounted from
/// the new root. That mount keeps the encrypted volume open, and, because it is the same
/// read-only filesystem, makes a second mount of it read-only too.
fn release_mounts(device: &str) {
    let list = run::capture("findmnt", &["-rno", "TARGET", "-S", device]).map(|o| o.stdout).unwrap_or_default();
    for target in list.lines().rev().map(str::trim).filter(|t| !t.is_empty()) {
        let _ = run::capture("umount", &["-R", target]);
    }
}

/// Closes the encrypted volume. Right after an unmount something (udev, a file manager) can
/// hold the device for a moment, and on the live system it did: "still in use". Retry for a
/// few seconds; if it still will not close, say what holds it and ask for a deferred close
/// (the kernel closes it when the last user lets go). The install itself is already done and
/// checked, and the next steps use other partitions, so this must not fail it.
fn close_luks(c: &mut Cleanup) {
    if !c.opened_luks {
        return;
    }
    release_mounts(&format!("/dev/mapper/{LUKS_NAME}"));
    for _ in 0..15 {
        let _ = run::capture("udevadm", &["settle", "--timeout=3"]);
        if run::capture("cryptsetup", &["close", LUKS_NAME]).map(|o| o.ok).unwrap_or(false) {
            c.opened_luks = false;
            return;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    let holders = run::capture("sh", &["-c", &format!("dmsetup info {LUKS_NAME}; ls -l /sys/block/dm-*/holders 2>&1; findmnt -R -S /dev/mapper/{LUKS_NAME}; grep {LUKS_NAME} /proc/*/mountinfo 2>/dev/null | head -5")])
        .map(|o| o.stdout)
        .unwrap_or_default();
    log(&format!("the encrypted volume would not close after 15 tries; what holds it:\n{holders}"));
    if run::capture("cryptsetup", &["close", "--deferred", LUKS_NAME]).map(|o| o.ok).unwrap_or(false) {
        log("asked for a deferred close");
        c.opened_luks = false;
    }
}

const NOT_PUT_BACK: &str = "The start option of the Nizho on your other disk could not be put back. That disk is not changed. To start it, try picking that disk in the computer's boot menu.";
const NOT_CHECKED: &str = "Nizho could not check whether a Nizho on another disk still has its start option. Other disks are not changed. If that Nizho is missing from the computer's boot menu, try picking its disk there.";

/// bootupd deletes every start option named Nizho before it adds the new one. This puts back those of a Nizho on
/// another disk, behind the new one, or in front of it when the install did not finish. It changes the computer's list of start options only, never a disk. None when
/// there was nothing to put back. What could not be done is said and is not a failed install.
#[allow(clippy::too_many_arguments)]
fn put_back_other_disks(
    before: &[disk::BootEntry], before_order: Option<&str>, replaced: &[(String, String)], label: &str, esp_partuuid: &str, installed_to: &str, finished: bool,
    call: &mut dyn FnMut(&str, &[&str]) -> Result<String, String>,
) -> Option<OtherNizho> {
    if replaced.is_empty() {
        return None;
    }
    let mut failed = OtherNizho::NotChecked;
    let mut steps = || -> Result<Option<OtherNizho>, String> {
        let (after, _) = disk::parse_efibootmgr_v(&call("efibootmgr", &["-v"])?);
        let lost = plan::lost_entries(before, &after, replaced, &call("lsblk", plan::PARTITION_IDS)?, installed_to);
        if lost.is_empty() {
            return Ok(None);
        }
        failed = OtherNizho::NotBack;
        for l in &lost {
            let loader = l.entry.path.as_deref().unwrap_or_default();
            call("efibootmgr", &["--create-only", "--disk", &l.disk, "--part", &l.part, "--loader", loader, "--label", &l.entry.label])?;
        }
        let (now, order) = disk::parse_efibootmgr_v(&call("efibootmgr", &["-v"])?);
        let mut put_back = Vec::new();
        for l in &lost {
            let num = plan::number_now(&now, &l.entry).ok_or("a start option that was put back is not in the list")?;
            let olds = before.iter().filter(|b| replaced.iter().any(|(n, _)| *n == b.num) && plan::same_target(b, &l.entry));
            put_back.extend(olds.map(|b| (b.num.clone(), num.clone())));
        }
        let ours = plan::our_entry(&now, order.as_deref(), label, esp_partuuid).map(|e| e.num.clone());
        if let Some(wanted) = plan::order_with(order.as_deref(), before_order, ours.as_deref(), finished, &put_back) {
            call("efibootmgr", &["--bootorder", &wanted])?;
        }
        Ok(Some(OtherNizho::Back))
    };
    steps().unwrap_or_else(|e| {
        log(&match failed {
            OtherNizho::NotBack => format!("the start option of the Nizho on another disk could not be put back: {e}"),
            _ => format!("could not check the start option of a Nizho on another disk: {e}"),
        });
        Some(failed)
    })
}

/// The last step of every install, finished or not: bootupd may have deleted the start option of a Nizho on another
/// disk before the step that failed. `put_back` is told whether the install finished.
fn after_install<T>(result: Result<T, String>, put_back: impl FnOnce(bool) -> Option<OtherNizho>) -> Result<(T, Option<OtherNizho>), String> {
    let other = put_back(result.is_ok());
    match (result, other) {
        (Ok(done), other) => Ok((done, other)),
        (Err(e), Some(OtherNizho::NotBack)) => Err(format!("{e}\n\n{NOT_PUT_BACK}")),
        (Err(e), Some(OtherNizho::NotChecked)) => Err(format!("{e}\n\n{NOT_CHECKED}")),
        (Err(e), _) => Err(e),
    }
}

#[allow(clippy::too_many_arguments)]
fn install_and_finish(p: &Plan, root_dev: &str, boot: &str, esp: &str, esp_partuuid: &str, root_partuuid: Option<&str>, luks_uuid: Option<&str>, recovery_key: Option<String>, c: &mut Cleanup) -> Result<Outcome, String> {
    step("install");
    let vol = format!("{TARGET}:/target");
    let mut kargs: Vec<String> = Vec::new();
    if let Some(u) = luks_uuid {
        kargs.push(format!("rd.luks.uuid=luks-{u}"));
        if p.tpm {
            // Try the TPM (with the PIN) first; without it, or if it refuses, systemd-cryptsetup
            // asks for the recovery key.
            kargs.push("rd.luks.options=tpm2-device=auto".into());
        }
    }
    kargs.push(format!("rd.vconsole.keymap={}", p.keymap));
    kargs.push(format!("vconsole.keymap={}", p.keymap));
    // With its own EFI partition Nizho installs the boot files itself, after bootc (see
    // install_boot_files_own_esp); bootc would put them on the disk's first EFI partition.
    let own_esp = matches!(p.esp_choice, Some(EspChoice::New { .. }));
    let bootloader = if own_esp { "none" } else { "grub" };
    let common = ["install", "to-filesystem", "--skip-fetch-check", "--bootloader", bootloader, "--target-imgref", &p.target_imgref];
    let karg_args = kargs.iter().flat_map(|k| ["--karg".to_string(), k.clone()]);
    if p.image.starts_with("oci:") {
        // The live ISO: the image is an OCI directory on the ISO and this system is that
        // image, so bootc runs here and reads the layers from the directory.
        let mut args: Vec<String> = common.iter().map(|s| s.to_string()).collect();
        args.splice(2..2, ["--source-imgref".to_string(), p.image.clone()]);
        args.extend(karg_args);
        args.push(TARGET.into());
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        run::stream("bootc", &refs)?;
    } else {
        let mut args: Vec<String> = [
            "run", "--rm", "--privileged", "--pid=host", "--security-opt", "label=type:unconfined_t",
            "-v", "/dev:/dev", "-v", "/var/lib/containers:/var/lib/containers", "-v", &vol, &p.image, "bootc",
        ]
        .iter()
        .chain(common.iter())
        .map(|s| s.to_string())
        .collect();
        args.extend(karg_args);
        args.push("/target".into());
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        run::stream("podman", &refs)?;
    }
    if own_esp {
        install_boot_files_own_esp(esp, &p.disk.path)?;
    }

    step("verify");
    let mut failures: Vec<String> = Vec::new();
    let now = run::stdout("sfdisk", &["--json", &p.disk.path]).and_then(|s| disk::parse_sfdisk(&s))?;
    let kept_ok = kept_unchanged(&p.kept, &now.partitions);
    match &kept_ok {
        Ok(()) => log("verify: every partition that was kept is unchanged"),
        Err(e) => {
            log(&format!("verify FAILED: {e}"));
            failures.push(e.clone());
        }
    }
    let mut esp_after = BTreeMap::new();
    hash_tree(std::path::Path::new(&format!("{TARGET}/boot/efi")), &format!("{TARGET}/boot/efi"), &mut esp_after);
    let windows_esp = p.disk.esp().filter(|e| e.has_windows_boot);
    let (mut ms_ok, mut fallback_ok) = (None, None);
    let shared = matches!(p.esp_choice, Some(EspChoice::Shared { .. }));
    if shared {
        let before = p.disk.esps.iter().find(|e| Some(e.node.as_str()) == p.esp_node.as_deref());
        if let Some(before) = before {
            match shared_esp_changes(&before.files, &esp_after, &p.efi_vendor) {
                Ok(changes) => {
                    log("verify: the shared EFI partition changed only under its own vendor folder and EFI/BOOT");
                    if !changes.is_empty() {
                        log(&format!("verify: EFI/BOOT (the fallback loader) changed: {changes:?}"));
                    }
                    ms_ok = (!before.microsoft_files.is_empty()).then_some(true);
                    fallback_ok = (!before.fallback_files.is_empty()).then_some(changes.is_empty());
                }
                Err(e) => {
                    log(&format!("verify FAILED: {e}"));
                    failures.push(e);
                }
            }
        }
    }
    // Every other EFI partition, mounted read-only again, must be file for file as it was.
    let others: Vec<&EspInfo> = p.disk.esps.iter().filter(|e| !(shared && Some(e.node.as_str()) == p.esp_node.as_deref())).collect();
    let mut other_esps_unchanged = None;
    if p.mode == Mode::Free && !others.is_empty() {
        let mut now_others = Vec::new();
        let mut read_ok = true;
        for e in &others {
            match disk::inspect_esp(&e.node, e.partuuid.clone(), e.name.clone()) {
                Ok(i) => now_others.push(i),
                Err(err) => {
                    read_ok = false;
                    log(&format!("verify FAILED: could not read {} again: {err}", e.node));
                }
            }
        }
        let before: Vec<EspInfo> = others.iter().map(|e| (*e).clone()).collect();
        let same = read_ok && esps_unchanged(&before, &now_others, None).is_ok();
        log(&format!("verify: the other EFI partitions are {}", if same { "unchanged" } else { "CHANGED" }));
        if !same {
            failures.push("An EFI partition Nizho did not use is not the same as before the install.".into());
        }
        other_esps_unchanged = Some(same);
        if !shared {
            ms_ok = windows_esp.map(|_| same);
            fallback_ok = windows_esp.filter(|e| !e.fallback_files.is_empty()).map(|_| same);
        }
    }
    let (after_entries, after_order) = run::stdout("efibootmgr", &["-v"]).map(|o| disk::parse_efibootmgr_v(&o)).unwrap_or_default();
    let ours = plan::our_entry(&after_entries, after_order.as_deref(), &p.entry_label, esp_partuuid);
    let boot_entry = ours.map(|e| format!("Boot{} {}", e.num, e.label));
    log(&format!("firmware entry: {:?}, boot order: {:?}", boot_entry, after_order));
    let firmware = match plan::firmware_check(&p.firmware_before, &after_entries, after_order.as_deref(), &p.replaces_entries, &p.entry_label, esp_partuuid) {
        Ok(line) => {
            log(&format!("verify: {line}"));
            line
        }
        Err(e) => {
            log(&format!("verify FAILED: {e}"));
            failures.push(e);
            String::new()
        }
    };

    // The tools said that they wrote the system. These two are what the computer starts it with.
    if let Err(e) = starts(ours.and_then(|e| e.path.as_deref()), &esp_after, std::path::Path::new(&format!("{TARGET}/boot"))) {
        log(&format!("verify FAILED: {e}"));
        failures.push(e);
    }

    // Next to Windows: if /boot (or the system partition) is ever deleted, the loader on the EFI
    // partition starts Windows Boot Manager instead of stopping at an error. bootuuid.cfg is a file
    // bootupd wrote and does not update.
    let windows_kept = p.mode == Mode::Free && p.disk.has_windows;
    let mut windows_fallback = false;
    if windows_kept && failures.is_empty() {
        let root_for_fallback = root_partuuid.filter(|_| GRUB_HAS_PART_UUID);
        match write_fallback(std::path::Path::new(&format!("{TARGET}/boot/efi")), &p.efi_vendor, root_for_fallback) {
            Ok(sha) => {
                windows_fallback = true;
                log(&format!("added the Windows fallback to EFI/{}/bootuuid.cfg (sha256 {sha})", p.efi_vendor));
            }
            Err(e) => {
                log(&format!("verify FAILED: {e}"));
                failures.push(e);
            }
        }
    }

    // From here on no error may leave without what the checks found.
    let after = (|| -> Result<(), String> {
        run::stdout("umount", &["-R", TARGET])?;
        c.mounted_target = false;
        release_mounts(root_dev);
        // bootc leaves the root filesystem read-only too: mount it again on its own to give the
        // installed system's /var a copy of the log.
        run::stdout("mount", &[root_dev, TARGET])?;
        c.mounted_target = true;
        let mut copied = false;
        if let Ok(deploys) = std::fs::read_dir(format!("{TARGET}/ostree/deploy")) {
            for d in deploys.flatten() {
                let dir = d.path().join("var/log");
                if std::fs::create_dir_all(&dir).is_ok() && std::fs::copy(run::LOG, dir.join("nizho-install.log")).is_ok() {
                    copied = true;
                }
            }
        }
        if !copied {
            log(&format!(
                "could not copy the install log into the installed system (deploy dir readable: {})",
                std::path::Path::new(&format!("{TARGET}/ostree/deploy")).is_dir()
            ));
        }
        run::stdout("umount", &[TARGET])?;
        c.mounted_target = false;
        close_luks(c);

        step("boot-menu");
        // bootc leaves /boot read-only; mount it on its own to add the Windows entry.
        std::fs::create_dir_all(BOOT_RW).map_err(|e| e.to_string())?;
        run::stdout("mount", &[boot, BOOT_RW])?;
        c.mounted_boot = true;
        let custom = format!("{BOOT_RW}/grub2/custom.cfg");
        // Only with a Windows that stays, on this disk or another one: otherwise there is nothing for the entry to find.
        if (windows_kept || p.windows_in_menu) && std::path::Path::new(&format!("{BOOT_RW}/grub2")).is_dir() && !std::path::Path::new(&custom).exists() {
            std::fs::write(&custom, WINDOWS_ENTRY).map_err(|e| format!("could not write the Windows menu entry: {e}"))?;
            log("added the Windows boot menu entry (shown only when Windows' boot manager is found)");
        }
        run::stdout("umount", &[BOOT_RW])?;
        c.mounted_boot = false;
        Ok(())
    })();
    let _ = esp;
    keep_finding(&failures, after)?;
    Ok(Outcome {
        kept_unchanged: true,
        windows_boot_files_unchanged: ms_ok,
        fallback_unchanged: fallback_ok,
        created: p.rows.iter().filter(|r| r.file.is_some()).filter_map(|r| r.label.clone()).collect(),
        boot_entry,
        recovery_key,
        log: run::LOG.into(),
        other_esps_unchanged,
        firmware,
        windows_fallback,
        // Known once the start option of a Nizho on another disk is put back, which comes last.
        other_nizho_back: None,
        other_nizho_unchecked: false,
    })
}

/// Whether the file that the firmware's entry starts is on the EFI partition, and an entry for GRUB on the boot
/// partition. Without a firmware entry only the second: the firmware check says the first.
fn starts(loader: Option<&str>, esp: &BTreeMap<String, String>, boot: &std::path::Path) -> Result<(), String> {
    let loader = loader.map(|l| l.replace('\\', "/").trim_start_matches('/').to_string());
    if loader.is_some_and(|l| !esp.keys().any(|k| k.eq_ignore_ascii_case(&l))) {
        return Err("the start file of Nizho is not on the EFI partition".into());
    }
    let entries = std::fs::read_dir(boot.join("loader/entries")).into_iter().flatten().flatten();
    if !entries.map(|e| e.path()).any(|e| e.extension().is_some_and(|x| x == "conf") && std::fs::metadata(&e).is_ok_and(|m| m.len() > 0)) {
        return Err("the boot partition has nothing that starts Nizho".into());
    }
    Ok(())
}

fn hash_tree(path: &std::path::Path, root: &str, out: &mut std::collections::BTreeMap<String, String>) {
    if path.is_dir() {
        if let Ok(rd) = std::fs::read_dir(path) {
            for e in rd.flatten() {
                hash_tree(&e.path(), root, out);
            }
        }
    } else if let Ok(data) = std::fs::read(path) {
        let rel = path.strip_prefix(root).map(|p| p.display().to_string()).unwrap_or_default();
        out.insert(rel, disk::sha256(&data));
    }
}

// No insmod: Fedora's signed GRUB has part_gpt, fat and chain built in, and with Secure Boot on
// it refuses to load modules ("prohibited by secure boot policy").
// The start menu shows the title beside a picture that says Windows, chosen by the class.
const WINDOWS_ENTRY: &str = "# Added by the Nizho installer: Windows, when its boot manager is on any disk.
if search --no-floppy --file --set=windows /EFI/Microsoft/Boot/bootmgfw.efi; then
  menuentry 'Windows Boot Manager' --class windows --class os {
    set root=$windows
    chainloader /EFI/Microsoft/Boot/bootmgfw.efi
  }
fi
";

/// What a check found goes first, also when a later step failed too: the page then says not to
/// delete anything.
fn keep_finding(failures: &[String], after: Result<(), String>) -> Result<(), String> {
    let Some(first) = failures.first() else { return after };
    let dot = |s: &str| if s.ends_with('.') { "" } else { "." };
    let then = after.err().map(|e| format!(" Then the installer stopped too: {e}{}", dot(&e))).unwrap_or_default();
    Err(format!("The install finished, but a check afterwards failed: {first}{}{then} The details are in {}.", dot(first), run::LOG))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failed_check_is_not_lost_behind_a_later_error() {
        let found = vec!["Partition 3 (Windows) is not the same as before the install".to_string()];
        let busy = Err("umount: /run/nizho-install/target: target is busy.".to_string());
        assert_eq!(
            keep_finding(&found, busy.clone()).unwrap_err(),
            format!("The install finished, but a check afterwards failed: Partition 3 (Windows) is not the same as before the install. Then the installer stopped too: umount: /run/nizho-install/target: target is busy. The details are in {}.", run::LOG)
        );
        assert_eq!(
            keep_finding(&found, Ok(())).unwrap_err(),
            format!("The install finished, but a check afterwards failed: Partition 3 (Windows) is not the same as before the install. The details are in {}.", run::LOG)
        );
        assert_eq!(keep_finding(&[], busy.clone()), busy);
        assert_eq!(keep_finding(&[], Ok(())), Ok(()));
    }

    use super::*;
    use std::cell::RefCell;

    /// A computer's list of start options, as efibootmgr shows and changes it.
    struct Firmware { entries: Vec<(String, String, String, String)>, order: Vec<String>, refuse: &'static str, calls: Vec<String> }

    impl Firmware {
        fn new(refuse: &'static str) -> Self {
            let e = |n: &str, l: &str, id: &str, p: &str| (n.into(), l.into(), id.into(), p.into());
            let entries = vec![e("0000", "Windows Boot Manager", "aa", "\\EFI\\Microsoft\\Boot\\bootmgfw.efi"), e("0004", "Nizho", "cc", SHIM)];
            Firmware { entries, order: vec!["0004".into(), "0000".into()], refuse, calls: Vec::new() }
        }
        fn show(&self) -> String {
            let rows: String = self.entries.iter().map(|(n, l, id, p)| format!("Boot{n}* {l}\tHD(2,GPT,{id},0x800,0x32000)/{p}\n")).collect();
            format!("BootOrder: {}\n{rows}", self.order.join(","))
        }
        fn run(&mut self, prog: &str, args: &[&str]) -> Result<String, String> {
            let line = format!("{prog} {}", args.join(" "));
            let changes = prog == "efibootmgr" && args != ["-v"];
            if changes { self.calls.push(line.clone()); }
            if !self.refuse.is_empty() && line.contains(self.refuse) { return Err("refused".into()); }
            match (prog, args) {
                ("lsblk", _) => Ok("/dev/sdb  \n/dev/sdb2 /dev/sdb 2 BB\n/dev/vda2 /dev/vda 2 cc\n".into()),
                (_, ["-v"]) => Ok(self.show()),
                (_, ["--create-only", "--disk", "/dev/sdb", "--part", "2", "--loader", loader, "--label", label]) => {
                    self.entries.push(("0005".into(), label.to_string(), "bb".into(), loader.to_string()));
                    Ok(String::new())
                }
                (_, ["--bootorder", order]) => { self.order = order.split(',').map(String::from).collect(); Ok(String::new()) }
                _ => panic!("not expected: {line}"),
            }
        }
    }
    const SHIM: &str = "\\EFI\\fedora\\shimx64.efi";

    fn put_back(f: &mut Firmware, finished: bool) -> Option<OtherNizho> {
        let (before, order) = disk::parse_efibootmgr_v(&format!(
            "BootOrder: 0003,0000\nBoot0000* Windows Boot Manager\tHD(2,GPT,aa,0x800,0x32000)/\\EFI\\Microsoft\\Boot\\bootmgfw.efi\nBoot0003* Nizho\tHD(2,GPT,bb,0x800,0x32000)/{SHIM}\n"));
        put_back_other_disks(&before, order.as_deref(), &[("0003".into(), "Nizho".into())], "Nizho", "cc", "/dev/vda", finished, &mut |p, a| f.run(p, a))
    }

    #[test]
    fn a_failed_install_puts_the_start_option_back_too() {
        let failed = || Err::<(), String>("bootc failed.".into());
        let mut f = Firmware::new("");
        assert_eq!(after_install(failed(), |done| put_back(&mut f, done)), Err("bootc failed.".into()));
        // The one that is not finished goes last, not in front of the systems that start.
        assert_eq!(f.order, ["0005", "0000", "0004"]);
        let mut f = Firmware::new("--create-only");
        assert_eq!(after_install(failed(), |done| put_back(&mut f, done)), Err(format!("bootc failed.\n\n{NOT_PUT_BACK}")));
        // Not known whether one was lost: a loss is not said.
        let mut f = Firmware::new("lsblk");
        assert_eq!(after_install(failed(), |done| put_back(&mut f, done)), Err(format!("bootc failed.\n\n{NOT_CHECKED}")));
        assert!(!NOT_CHECKED.contains("put back"));
        // A finished install: the new one is first.
        let mut f = Firmware::new("");
        assert_eq!(after_install(Ok(1), |done| put_back(&mut f, done)), Ok((1, Some(OtherNizho::Back))));
        assert_eq!(f.order, ["0004", "0005", "0000"]);
    }

    /// The window can die while the disk is written: nobody reads what the installer says any more. It has to go on,
    /// or the last step never runs. This test starts itself, and its other half says things nobody reads.
    #[test]
    fn the_last_step_runs_when_the_window_is_gone() {
        use std::process::{Command, Stdio};
        const HALF: &str = "NIZHO_TEST_WINDOW_GONE";
        if let Ok(mark) = std::env::var(HALF) {
            std::io::stdin().read_line(&mut String::new()).unwrap();
            step("install");
            let _ = after_install(Err::<(), _>("bootc failed.".into()), |_| { std::fs::write(&mark, "put back").unwrap(); None });
            return;
        }
        let mark = std::env::temp_dir().join(format!("nizho-window-gone-{}", std::process::id()));
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "apply::tests::the_last_step_runs_when_the_window_is_gone", "--nocapture"])
            .env(HALF, &mark)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // It runs once it has said a line; then both pipes close, and only after that it goes on.
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        while !{ let mut l = String::new(); out.read_line(&mut l).unwrap(); l }.contains("running 1 test") {}
        drop((out, child.stderr.take()));
        drop(child.stdin.take());
        let _ = child.wait();
        let ran = std::fs::remove_file(&mark).is_ok();
        assert!(ran, "the installer stopped before its last step");
    }

    /// The installer's window says the same words on its last page.
    #[test]
    fn both_programs_say_the_same_about_another_nizho() {
        let window = include_str!("../../nizho-shell/nizho-install-ui/src/main.rs");
        for said in [NOT_PUT_BACK, NOT_CHECKED] { assert!(window.contains(said), "{said}"); }
        assert!(NOT_CHECKED.ends_with(" If that Nizho is missing from the computer's boot menu, try picking its disk there."));
    }

    #[test]
    fn the_start_option_of_a_nizho_on_another_disk_is_put_back() {
        let mut f = Firmware::new("");
        assert_eq!(put_back(&mut f, true), Some(OtherNizho::Back));
        assert_eq!(f.order, ["0004", "0005", "0000"]);
        assert_eq!(f.calls, [format!("efibootmgr --create-only --disk /dev/sdb --part 2 --loader {SHIM} --label Nizho"), "efibootmgr --bootorder 0004,0005,0000".into()]);
        // A second time there is nothing to do.
        assert_eq!(put_back(&mut f, true), None);
        assert_eq!(f.calls.len(), 2);
    }

    #[test]
    fn two_identical_old_entries_are_put_back_as_one() {
        let row = |n: &str| format!("Boot{n}* Nizho\tHD(2,GPT,bb,0x800,0x32000)/{SHIM}\n");
        let (before, order) = disk::parse_efibootmgr_v(&format!(
            "BootOrder: 0002,0003,0000\nBoot0000* Windows Boot Manager\tHD(2,GPT,aa,0x800,0x32000)/\\EFI\\Microsoft\\Boot\\bootmgfw.efi\n{}{}", row("0002"), row("0003")));
        // One of the two is the one in front, and only the other: it keeps that place too.
        for before_order in [order.clone(), Some("0003,0000".to_string())] {
            let mut f = Firmware::new("");
            let replaced = [("0002".into(), "Nizho".into()), ("0003".into(), "Nizho".into())];
            assert_eq!(put_back_other_disks(&before, before_order.as_deref(), &replaced, "Nizho", "cc", "/dev/vda", true, &mut |p, a| f.run(p, a)), Some(OtherNizho::Back));
            assert_eq!(f.calls.iter().filter(|c| c.contains("--create-only")).count(), 1, "{:?}", f.calls);
            assert_eq!(f.order, ["0004", "0005", "0000"]);
        }
    }

    #[test]
    fn a_start_option_that_cant_be_put_back_is_only_said() {
        // Before the list is read it is not known whether anything was lost, so no loss is said.
        for (refuse, said) in [("--create-only", OtherNizho::NotBack), ("--bootorder", OtherNizho::NotBack), ("lsblk", OtherNizho::NotChecked), ("-v", OtherNizho::NotChecked)] {
            let mut f = Firmware::new(refuse);
            assert_eq!(put_back(&mut f, true), Some(said), "{refuse}");
            assert_eq!(f.order, ["0004", "0000"], "{refuse}");
        }
    }

    fn planned_blank() -> disk::Disk {
        let mut d: disk::Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        d.partitions.clear();
        d.gaps.clear();
        d.table = None;
        d.fingerprint = None;
        d.fs = None;
        d.serial = Some("SN1".into());
        d
    }

    #[test]
    fn recovery_key_is_found() {
        let key = "fbfrhjru-ilfvtbtb-bdedlguu-lbdfngcd-nvjgchfh-eckfikbk-ekudhjlf-jvtbtfle";
        assert_eq!(find_recovery_key(&format!("{key}\n")).as_deref(), Some(key));
        assert_eq!(find_recovery_key(&format!("A secret recovery key has been generated:\n\n    \u{1f510} {key}\n")).as_deref(), Some(key));
        assert_eq!(find_recovery_key("New TPM2 token enrolled as key slot 2."), None);
        assert_eq!(find_recovery_key("abcdefgh-abcdefgh-abcdefgh-abcdefgh-abcdefgh-abcdefgh-abcdefgh-abcdefgh"), None);
    }

    #[test]
    fn slot_is_read() {
        assert_eq!(unlocked_slot("Key slot 0 unlocked.\nCommand successful.\n").as_deref(), Some("0"));
        assert_eq!(unlocked_slot("No key available with this passphrase."), None);
    }

    #[test]
    fn kept_partitions_compare() {
        let before = disk::parse_sfdisk(include_str!("../tests/fixtures/sfdisk-windows-free.json")).unwrap().partitions;
        let mut after = before.clone();
        after.push(Partition { node: "/dev/vdb5".into(), start: 50898944, size: 4194304, ptype: "x".into(), uuid: None, name: None });
        assert!(kept_unchanged(&before, &after).is_ok());
        after[2].size -= 2048; // Windows data partition shrunk
        assert!(kept_unchanged(&before, &after).is_err());
    }

    fn m(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }
    const BU: &str = "set BOOT_UUID=\"11111111-2222-3333-4444-555555555555\"\n";
    const ROOT: &str = "a4a40000-0000-4000-8000-000000000106";

    #[test]
    fn fallback_is_appended_once() {
        let a = with_fallback(BU, None).unwrap();
        assert!(a.starts_with(BU) && a.contains("# nizho-install: Windows fallback begin\n") && a.trim_end().ends_with("# nizho-install: Windows fallback end"));
        assert!(a.contains("search --no-floppy --file --set=nizho_windows /EFI/Microsoft/Boot/bootmgfw.efi"));
        assert!(a.contains("chainloader ($nizho_windows)/EFI/Microsoft/Boot/bootmgfw.efi\n      boot"));
        assert!(!a.contains("part-uuid"));
        assert_eq!(with_fallback(&a, None).unwrap(), a); // idempotent
        assert_eq!(with_fallback(&a, Some(ROOT)).unwrap(), a); // even with a different variant
        // a file without a final newline still gets the block on its own line
        assert!(with_fallback("set BOOT_UUID=x", None).unwrap().starts_with("set BOOT_UUID=x\n# nizho-install"));
    }

    #[test]
    fn fallback_with_the_root_partuuid() {
        let a = with_fallback(BU, Some(ROOT)).unwrap();
        assert!(a.contains(&format!("search --no-floppy --part-uuid --set=nizho_root_probe {ROOT}")));
        assert!(a.contains("--fs-uuid --set=nizho_boot_probe"));
        assert_eq!(with_fallback(&a, Some(ROOT)).unwrap(), a);
    }

    #[test]
    fn fallback_needs_bootupds_file() {
        assert!(with_fallback("", None).is_err());
        assert!(with_fallback("# nothing here\n", Some(ROOT)).is_err());
    }

    #[test]
    fn shared_esp_may_only_grow_under_its_vendor_folder() {
        let before = m(&[
            ("EFI/Microsoft/Boot/bootmgfw.efi", "a"),
            ("EFI/BOOT/bootx64.efi", "b"),
            ("EFI/HP/filler.bin", "c"),
        ]);
        let mut after = before.clone();
        after.insert("EFI/fedora/shimx64.efi".into(), "z".into());
        after.insert("efi/fedora/grub.cfg".into(), "y".into());
        assert_eq!(shared_esp_changes(&before, &after, "fedora").unwrap(), Vec::<String>::new());
        // a vendor file in another case is not "new elsewhere"
        let mut bad = after.clone();
        bad.insert("EFI/HP/filler.bin".into(), "changed".into());
        assert!(shared_esp_changes(&before, &bad, "fedora").is_err());
        let mut gone = after.clone();
        gone.remove("EFI/Microsoft/Boot/bootmgfw.efi");
        assert!(shared_esp_changes(&before, &gone, "fedora").is_err());
        let mut stray = after.clone();
        stray.insert("EFI/other/x.efi".into(), "q".into());
        assert!(shared_esp_changes(&before, &stray, "fedora").is_err());
        // EFI/BOOT (the fallback loader) may change, and is reported
        let mut boot = after.clone();
        boot.insert("EFI/BOOT/bootx64.efi".into(), "new".into());
        assert_eq!(shared_esp_changes(&before, &boot, "fedora").unwrap(), vec!["changed EFI/BOOT/bootx64.efi".to_string()]);
    }

    fn hp100_esps() -> Vec<EspInfo> {
        disk::testfx::esps("hp100")
    }

    #[test]
    fn esps_unchanged_sees_one_changed_hash() {
        let before = hp100_esps();
        // hp100's ESP has only 4.6 MB free, so as the shared one it is refused even unchanged
        assert!(esps_unchanged(&before, &before.clone(), Some("/dev/vda1")).is_err());
        // no shared ESP: only the files matter
        assert!(esps_unchanged(&before, &before.clone(), None).is_ok());
        let mut now = before.clone();
        let k = now[0].files.keys().next().unwrap().clone();
        now[0].files.insert(k, "0".repeat(64));
        assert!(esps_unchanged(&before, &now, None).unwrap_err().contains("changed after the plan was made"));
        let mut now = before.clone();
        now[0].files.insert("EFI/new.bin".into(), "1".into());
        assert!(esps_unchanged(&before, &now, None).is_err());
        // a vanished partition
        assert!(esps_unchanged(&before, &[], None).is_err());
        // the shared one now has too little room
        let mut tight = hp100_esps();
        tight[0].free_bytes = MIN_ESP_FREE - 1;
        assert!(esps_unchanged(&tight, &tight.clone(), Some("/dev/vda1")).is_err());
    }

    #[test]
    fn new_esp_partuuid_is_the_created_rows_uuid() {
        let rows: Vec<Row> = serde_json::from_str(include_str!("../tests/fixtures/esp-hp100.repart.json")).unwrap();
        let u = new_esp_partuuid(&rows).unwrap();
        assert_eq!(u, u.to_ascii_lowercase());
        assert_eq!(u.len(), 36);
        // not the kept ESP's id
        assert_ne!(Some(u.clone()), rows[0].uuid.as_ref().map(|k| k.to_ascii_lowercase()));
        assert!(rows.iter().filter(|r| r.file.is_some() && r.label.as_deref() == Some(NEW_ESP_LABEL)).count() == 1);
        assert_eq!(new_esp_partuuid(&rows[..1]), None);
    }

    /// Writes bootuuid.cfg with the fallback to $NIZHO_FB_OUT/bootuuid.cfg for the boot test.
    /// NIZHO_FB_BOOT_UUID is the /boot filesystem uuid; NIZHO_FB_ROOT_PARTUUID is optional.
    #[test]
    #[ignore]
    fn dump_fallback() {
        let out = std::env::var("NIZHO_FB_OUT").expect("set NIZHO_FB_OUT");
        let uuid = std::env::var("NIZHO_FB_BOOT_UUID").unwrap_or_else(|_| "11111111-2222-3333-4444-555555555555".into());
        let root = std::env::var("NIZHO_FB_ROOT_PARTUUID").ok();
        let text = with_fallback(&format!("set BOOT_UUID=\"{uuid}\"\n"), root.as_deref()).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(format!("{out}/bootuuid.cfg"), text).unwrap();
        // applying it again changes nothing
        let again = with_fallback(&std::fs::read_to_string(format!("{out}/bootuuid.cfg")).unwrap(), root.as_deref()).unwrap();
        std::fs::write(format!("{out}/bootuuid.again.cfg"), again).unwrap();
    }

    #[test]
    fn the_disk_is_read_again_before_the_first_write() {
        let now = super::read_now(r#"{"blockdevices":[{"size":250059350016,"serial":"S3Z9NB0K"}]}"#).expect("read");
        assert_eq!(now, (250_059_350_016, Some("S3Z9NB0K".to_string())));
        assert_eq!(super::read_now(r#"{"blockdevices":[{"size":"250059350016","serial":null}]}"#), Some((250_059_350_016, None)));
        assert_eq!(super::read_now(r#"{"blockdevices":[]}"#), None);
        assert_eq!(super::read_now("lsblk: /dev/sdb: not a block device"), None);
        assert_eq!(super::still_the_disk("/dev/sdb", 250_059_350_016, Some(" S3Z9NB0K"), &now), Ok(()));
        // Another disk has taken the name since the plan was made.
        const GONE: &str = "/dev/sdb is no longer the disk that was planned (another size or serial number). Nothing was written; plan again.";
        assert_eq!(super::still_the_disk("/dev/sdb", 500_107_862_016, Some("S3Z9NB0K"), &now).unwrap_err(), GONE);
        assert_eq!(super::still_the_disk("/dev/sdb", 250_059_350_016, Some("OTHER"), &now).unwrap_err(), GONE);
        assert_eq!(super::still_the_disk("/dev/sdb", 250_059_350_016, None, &now).unwrap_err(), GONE);
        assert_eq!(super::still_the_disk("/dev/sdb", 250_059_350_016, Some(""), &(250_059_350_016, None)), Ok(()));
    }

    #[test]
    fn a_refusal_at_the_last_look_comes_before_the_step_that_writes() {
        let planned = disk::Disk { path: "/dev/sdb".into(), size_bytes: 250_059_350_016, serial: Some("S3Z9NB0K".into()), ..planned_blank() };
        let said = |now| {
            let mut steps = vec![];
            let r = super::begin_writing(&planned, now, |s| steps.push(s.to_string()));
            (r.is_ok(), steps)
        };
        assert_eq!(said(Ok((250_059_350_016, Some("S3Z9NB0K".into())))), (true, vec!["partition".to_string()]));
        for now in [Ok((500_107_862_016, Some("S3Z9NB0K".into()))), Ok((250_059_350_016, Some("OTHER".into()))), Ok((250_059_350_016, None)), Err("lsblk failed (exit 32)".into())] {
            assert_eq!(said(now), (false, vec![]), "the window would say that the disk may hold unfinished partitions");
        }
    }

    /// A made-up machine with one disk: what the kernel has of it, what is in use, and every command.
    struct Kernel {
        parts: RefCell<BTreeMap<u64, (u64, u64)>>,
        table: Vec<u64>,
        /// A partition in use; 0 stands for the whole disk.
        used: Option<u64>,
        lsblk: &'static str,
        /// What the disk says at each look; the last answer stays.
        serials: RefCell<Vec<&'static str>>,
        /// partx --update gives nothing back (it says nothing about that).
        stuck: bool,
        /// Another disk with this content is there from this look on (counted from 0).
        other: Option<(usize, &'static str)>,
        looks: std::cell::Cell<usize>,
        ran: RefCell<Vec<String>>,
    }

    /// Windows' partitions on the live ISO test's disk, where the install stopped on 27 December 2026.
    const WINDOWS: [(u64, (u64, u64)); 4] = [(1, (1, 260)), (2, (261, 16)), (3, (277, 24576)), (4, (80895, 1025))];

    impl Kernel {
        fn windows() -> Self {
            Kernel { parts: RefCell::new(WINDOWS.into()), table: vec![1, 2, 3, 4], used: None, lsblk: "disk vdb \n", serials: RefCell::new(vec!["NIZHOTEST1"]), stuck: false, other: None, looks: Default::default(), ran: Default::default() }
        }
        /// A disk that is LVM, LUKS or a filesystem as a whole.
        fn whole(lsblk: &'static str) -> Self {
            Kernel { parts: Default::default(), table: vec![], used: Some(0), lsblk, ..Self::windows() }
        }
        /// How often the kernel was told something about the disk.
        fn told(&self) -> usize {
            self.ran.borrow().iter().filter(|c| c.starts_with("partx")).count()
        }
        /// systemd 259's reread_partition_table() with the kernel's rules: a new or larger partition may
        /// not overlap another one the kernel has, and leftovers go only when all of that worked.
        fn reread(&self, table: &[(u64, (u64, u64))]) -> Result<(), &'static str> {
            let mut k = self.parts.borrow_mut();
            let mut r = Ok(());
            for &(n, want) in table {
                let have = k.get(&n).copied();
                if have == Some(want) {
                    continue;
                }
                if have.is_some_and(|h| h.0 != want.0) {
                    k.remove(&n);
                }
                if k.iter().any(|(o, h)| *o != n && want.0 < h.0 + h.1 && want.0 + want.1 > h.0) {
                    r = Err("Device or resource busy");
                } else {
                    k.insert(n, want);
                }
            }
            if r.is_ok() {
                k.retain(|n, _| table.iter().any(|t| t.0 == *n));
            }
            r
        }
    }

    impl super::Machine for Kernel {
        fn now(&self, _: &str) -> Result<(u64, Option<String>), String> {
            let mut s = self.serials.borrow_mut();
            let now = if s.len() > 1 { s.remove(0) } else { s[0] };
            Ok((85_899_345_920, Some(now.into()).filter(|s: &String| !s.is_empty())))
        }
        fn holds(&self, planned: &disk::Disk) -> (Option<String>, Option<String>) {
            let n = self.looks.replace(self.looks.get() + 1);
            match self.other {
                Some((from, what)) if n >= from && planned.partitions.is_empty() => (planned.fingerprint.clone(), Some(what.into())),
                Some((from, what)) if n >= from => (Some(what.into()), None),
                _ => (planned.fingerprint.clone(), planned.sample.clone()),
            }
        }
        fn parts(&self, _: &str) -> Vec<String> {
            self.parts.borrow().keys().map(|n| format!("vdb{n}")).collect()
        }
        fn table(&self, _: &str) -> Vec<String> {
            self.table.iter().map(|n| format!("vdb{n}")).collect()
        }
        fn holders(&self, _: &str) -> Vec<String> {
            self.used.filter(|n| *n == 0).map(|_| "dm-0".to_string()).into_iter().collect()
        }
        fn unused(&self, _: &str) -> bool {
            self.used.is_none()
        }
        fn run(&self, prog: &str, args: &[&str]) -> Result<crate::run::Output, String> {
            self.ran.borrow_mut().push(format!("{prog} {}", args.join(" ")));
            let mut ok = true;
            match (prog, args[0]) {
                ("partx", "--delete") => {
                    self.parts.borrow_mut().retain(|n, _| Some(*n) == self.used);
                    ok = self.parts.borrow().is_empty();
                }
                ("partx", "--update") if !self.stuck => *self.parts.borrow_mut() = WINDOWS.into_iter().filter(|w| self.table.contains(&w.0)).collect(),
                _ => {}
            }
            Ok(crate::run::Output { ok, code: Some(!ok as i32), stdout: if prog == "lsblk" { self.lsblk.into() } else { String::new() }, stderr: String::new() })
        }
        fn pause(&self) {}
    }

    fn plan_of(mode: &str) -> Plan {
        let disk: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        let mut p: Plan = serde_json::from_value(serde_json::json!({
            "version": 1, "mode": mode, "encrypt": true, "tpm": true, "keymap": "us", "image": "", "target_imgref": "", "empty_arg": "force",
            "disk": disk, "rows": [], "kept": [], "esp_node": null, "esp_choice": null, "entry_label": "Nizho", "replaces_entries": [],
            "warnings": [], "review": [], "windows_view": "", "firmware_before": [], "boot_order_before": "", "efi_vendor": ""
        }))
        .expect("a plan");
        p.disk.path = "/dev/vdb".into();
        (p.disk.size_bytes, p.disk.serial) = (85_899_345_920, Some("NIZHOTEST1".into()));
        p
    }

    fn start(k: &Kernel, mode: &str) -> (Result<(), String>, Vec<String>) {
        let mut steps = vec![];
        let r = super::start_writing(&plan_of(mode), k, |s| steps.push(s.to_string()));
        (r, steps)
    }

    /// The disk was refused before the step that writes; the message.
    fn refused(k: &Kernel, mode: &str) -> String {
        let (r, steps) = start(k, mode);
        assert_eq!(steps, Vec::<String>::new(), "it said that it writes");
        r.expect_err("the disk was not refused")
    }

    #[test]
    fn an_erased_windows_disk_takes_the_new_partitions() {
        let new = [(1, (1, 600)), (2, (601, 2048)), (3, (2649, 79270))];
        // Without letting go first: busy, and busy again on every later try.
        let k = Kernel::windows();
        assert_eq!([k.reread(&new), k.reread(&new), k.reread(&new)], [Err("Device or resource busy"); 3]);
        assert_eq!(start(&k, "erase"), (Ok(()), vec!["partition".to_string()]));
        assert_eq!(k.reread(&new), Ok(()));
        assert_eq!(k.parts.borrow().len(), 3);
    }

    const RESTART: &str = "/dev/vdb is in use, so nothing was written. Restart from the stick and try again.";

    #[test]
    fn a_partition_in_use_is_refused_before_the_first_write() {
        let k = Kernel { used: Some(3), ..Kernel::windows() };
        assert_eq!(refused(&k, "erase"), RESTART);
        assert_eq!(k.parts.borrow().len(), 4, "the disk cannot be planned again without its partitions");
    }

    #[test]
    fn a_disk_in_use_as_a_whole_is_refused_before_the_first_write() {
        for mode in ["erase", "empty", "free"] {
            // A filesystem on the whole disk, mounted; an open LUKS volume.
            for lsblk in ["disk vdb \ncrypt luks-1 /mnt\n", "disk vdb /run/media/data\n"].into_iter().take(if mode == "free" { 1 } else { 2 }) {
                assert_eq!(refused(&Kernel::whole(lsblk), mode), RESTART, "{mode}");
            }
            // LVM and RAID are named: nothing else on the screen says why the disk is in use.
            for (lsblk, what) in [("disk vdb \nlvm vg-root \n", "LVM"), ("disk vdb \nraid1 md127 \n", "RAID"), ("disk vdb \nraid1 md127 \nlvm vg-root \n", "RAID")] {
                let why = refused(&Kernel::whole(lsblk), mode);
                assert!(why.starts_with(&format!("/dev/vdb holds {what} volumes that are in use, so nothing was written. Restart from the stick")) && why.ends_with("pick another disk."), "{mode}: {why}");
            }
        }
    }

    #[test]
    fn a_disk_in_use_is_refused_when_it_is_picked() {
        let k = Kernel::windows();
        assert_eq!(super::can_be_taken("/dev/vdb", &k), Ok(()));
        assert!(k.ran.borrow().is_empty(), "a free disk is only looked at");
        let k = Kernel { used: Some(3), ..Kernel::windows() };
        assert_eq!(super::can_be_taken("/dev/vdb", &k).unwrap_err(), "/dev/vdb is in use, so it cannot be erased now. Restart from the stick and try again.");
        // Its partitions stay with the kernel: nothing is changed for a plan.
        assert_eq!((k.told(), k.parts.borrow().len()), (0, 4));
        for (lsblk, what) in [("disk vdb \nlvm vg-root \n", "LVM"), ("disk vdb \nraid1 md127 \n", "RAID")] {
            let why = super::can_be_taken("/dev/vdb", &Kernel::whole(lsblk)).unwrap_err();
            assert!(why.starts_with(&format!("/dev/vdb holds {what} volumes that are in use, so it cannot be erased now.")), "{why}");
        }
    }

    #[test]
    fn another_disk_under_the_same_name_is_left_alone() {
        for mode in ["erase", "empty", "free"] {
            let k = Kernel { serials: RefCell::new(vec!["NIZHOTEST3"]), ..Kernel::windows() };
            assert!(refused(&k, mode).contains("is no longer the disk that was planned"));
            assert_eq!((k.told(), k.parts.borrow().len()), (0, 4), "{mode}");
        }
        // It took the name after the first look: seen before the first write, and it has its partitions.
        let k = Kernel { serials: RefCell::new(vec!["NIZHOTEST1", "NIZHOTEST3"]), ..Kernel::windows() };
        assert!(refused(&k, "erase").ends_with("Nothing was written; plan again."));
        assert_eq!(k.parts.borrow().len(), 4);
    }

    #[test]
    fn another_disk_of_the_same_size_without_a_serial_number_is_left_alone() {
        const CHANGED: &str = "The disk changed after the plan was made. Nothing was written; plan again.";
        for mode in ["erase", "empty", "free"] {
            for blank in [false, true] {
                let mut p = plan_of(mode);
                p.disk.serial = None;
                if blank {
                    (p.disk.partitions, p.disk.fingerprint, p.disk.sample) = (vec![], None, Some("zeros".into()));
                }
                for from in [0, 1] {
                    let k = Kernel { serials: RefCell::new(vec![""]), other: Some((from, "photos")), ..Kernel::windows() };
                    let mut steps = vec![];
                    let r = super::start_writing(&p, &k, |s| steps.push(s.to_string()));
                    // Beside Windows nothing happens between the two looks: one is enough.
                    if mode == "free" && from == 1 {
                        assert_eq!(r, Ok(()));
                        continue;
                    }
                    assert_eq!((r, steps), (Err(CHANGED.to_string()), vec![]), "{mode}, blank {blank}, look {from}");
                    assert_eq!(k.parts.borrow().len(), 4);
                }
            }
        }
    }

    #[test]
    fn partitions_that_do_not_come_back_are_named() {
        let k = Kernel { used: Some(3), stuck: true, ..Kernel::windows() };
        let why = refused(&k, "erase");
        assert!(why.starts_with(RESTART) && why.ends_with("until then the installer cannot see everything that is on this disk."), "{why}");
        // systemd-repart stopped: before it wrote, or after it left a disk without a table.
        let k = Kernel::windows();
        k.parts.borrow_mut().clear();
        assert_eq!((super::take_back("/dev/vdb", &k), k.parts.borrow().len()), ("", 4));
        assert_eq!(super::take_back("/dev/vdb", &Kernel { used: None, ..Kernel::whole("") }), "");
    }

    #[test]
    fn beside_windows_no_partition_is_let_go() {
        // A partition beside the free space may be in use.
        let k = Kernel { used: Some(3), ..Kernel::windows() };
        assert_eq!(start(&k, "free"), (Ok(()), vec!["partition".to_string()]));
        assert_eq!((k.parts.borrow().len(), k.told()), (4, 0));
    }
}
