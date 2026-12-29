//! Planning an install. The plan comes from systemd-repart's own dry run, so what the person
//! reviews is what repart will write. Nothing in this file writes to a disk.

use crate::disk::{self, BootEntry, Disk, EspInfo, Gap, Partition};
use crate::run;
use serde::{Deserialize, Serialize};

pub const GIB: u64 = 1 << 30;
pub const MIB: u64 = 1 << 20;
/// Smallest free area Nizho installs into (image, one update and the person's files).
pub const MIN_FREE: u64 = 40 * GIB;
/// Room Nizho needs on a shared EFI partition: about 8.3 MB measured, plus room for updates.
pub const MIN_ESP_FREE: u64 = 30 * MIB;
/// Size of a separate EFI partition Nizho creates when it cannot share the existing one.
pub const NEW_ESP_SIZE: u64 = 512 * MIB;
/// The page that explains how to remove Nizho from Windows (docs/REMOVE-FROM-WINDOWS.md).
pub const REMOVE_DOC_URL: &str = "https://github.com/nizho-os/nizho/blob/main/docs/REMOVE-FROM-WINDOWS.md";
/// GPT name of the EFI partition Nizho creates when it does not share one.
pub const NEW_ESP_LABEL: &str = "nizho-esp";
pub const BOOT_SIZE: u64 = 2 * GIB;
pub const ESP_SIZE: u64 = 600 * MIB;
pub const PLAN_DIR: &str = "/run/nizho-install";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Into the largest free area, next to whatever is on the disk.
    Free,
    /// A disk with no partitions.
    Empty,
    /// Erase the whole disk.
    Erase,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "free" => Some(Mode::Free),
            "empty" => Some(Mode::Empty),
            "erase" => Some(Mode::Erase),
            _ => None,
        }
    }
    fn empty_arg(self) -> &'static str {
        match self {
            Mode::Free => "refuse",
            Mode::Empty => "allow",
            Mode::Erase => "force",
        }
    }
}

/// One row of `systemd-repart --json` output.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Row {
    #[serde(rename = "type")]
    pub ptype: String,
    pub label: Option<String>,
    pub uuid: Option<String>,
    pub partno: Option<u64>,
    /// The definition file that made or matched this row; null for partitions repart leaves alone.
    pub file: Option<String>,
    pub node: Option<String>,
    pub offset: Option<u64>,
    pub old_size: Option<u64>,
    pub raw_size: Option<u64>,
    pub activity: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Plan {
    pub version: u32,
    pub mode: Mode,
    pub disk: Disk,
    pub encrypt: bool,
    /// Unlock with the TPM chip and a PIN instead of a passphrase (only when encrypting).
    #[serde(default)]
    pub tpm: bool,
    pub keymap: String,
    /// The podman image bootc installs from.
    pub image: String,
    /// Where the installed system takes its updates from.
    pub target_imgref: String,
    pub empty_arg: String,
    pub rows: Vec<Row>,
    /// Partitions that must be exactly the same after the install.
    pub kept: Vec<Partition>,
    /// The existing EFI partition Nizho shares (free mode, only when sharing).
    pub esp_node: Option<String>,
    /// Whether Nizho shares the disk's EFI partition or creates its own (free mode).
    #[serde(default)]
    pub esp_choice: Option<EspChoice>,
    /// The name bootupd gives the firmware boot entry (from the image's /etc/system-release).
    pub entry_label: String,
    /// BitLocker on a Windows that stays and can be started afterwards.
    #[serde(default)]
    pub lock: disk::Lock,
    /// Firmware entries with that name that bootupd deletes before adding its own.
    pub replaces_entries: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub review: Vec<String>,
    /// What Nizho looks like in Windows' Disk Management (free mode); shown after the install.
    #[serde(default)]
    pub windows_view: String,
    /// The start menu gets a Windows entry. A plan of an older installer has none.
    #[serde(default)]
    pub windows_in_menu: bool,
    /// What the person has to know about a Windows on another disk.
    #[serde(default)]
    pub windows_note: Option<String>,
    /// Firmware boot entries before the install (`efibootmgr -v`), to check afterwards that
    /// none was lost.
    #[serde(default)]
    pub firmware_before: Vec<BootEntry>,
    #[serde(default)]
    pub boot_order_before: Option<String>,
    /// The EFI/ folder the image's loader goes to (free mode), e.g. "fedora".
    #[serde(default)]
    pub efi_vendor: String,
}

pub struct Request {
    pub disk: String,
    pub mode: Mode,
    pub encrypt: bool,
    pub tpm: bool,
    pub keymap: String,
    pub image: String,
    pub target_imgref: String,
}

/// True when this computer has a TPM 2.0 chip the kernel can use (what systemd-cryptenroll
/// --tpm2-device=auto needs).
pub fn has_tpm2() -> bool {
    std::fs::read_to_string("/sys/class/tpm/tpm0/tpm_version_major").map(|v| v.trim() == "2").unwrap_or(false)
        && std::path::Path::new("/dev/tpmrm0").exists()
}

/// What to do about legacy BIOS mode (the plan's refusal and the laptop check).
pub const TO_UEFI: &str = "In the BIOS settings, turn off Legacy or CSM boot and start this stick again in UEFI mode. A Windows installed in legacy mode stops starting after that change, so check first (in Windows: System Information, BIOS Mode).";
/// Ends a refusal about the planned change itself.
const PLAN_NEXT: &str = "Nothing was written. Go back and pick another option or disk.";
/// Ends a refusal about the image the installer carries.
const IMAGE_NEXT: &str = "Nothing was written. If you started from the USB stick, download the installer again and write the stick again.";

/// A refusal: the install is not safe or not possible as asked. The message is for the person.
pub struct Refusal(pub String);

/// Sizes in the binary units Windows' Disk Management shows (it labels GiB as "GB"), so the
/// numbers match what the person sees there.
pub fn gb(bytes: u64) -> String {
    if bytes >= GIB {
        format!("{:.1} GB", bytes as f64 / GIB as f64)
    } else {
        format!("{} MB", bytes / MIB)
    }
}

/// Where Nizho puts its boot files.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum EspChoice {
    /// Share the EFI partition already on the disk.
    Shared { node: String, free_bytes: u64 },
    /// Create a separate EFI partition of this size.
    New { size: u64 },
}

/// Decides between sharing the disk's EFI partition and creating a new one. Pure.
/// The candidate is the ESP holding Windows' boot manager (never another ESP while one does),
/// else the one with most free space. It is shared when it has room and no vendor tool folder
/// named `vendor` (case-insensitive) is already on it; otherwise a new partition is made if the
/// largest free area can hold the install plus that partition; otherwise the install is refused.
/// Callers check the table type first: only GPT disks are allowed next to another system.
/// The numbers of the "Make room in Windows first" page, all from the planner's own minimum.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// What Nizho needs, in GB as Windows counts them.
    pub min_gb: u64,
    /// What to type into Windows' Shrink Volume, in MB: enough also when Nizho needs its own EFI partition.
    pub shrink_mb: u64,
    /// The free space that leaves at least, in GB.
    pub after_gb: u64,
}

pub const ROOM: Room = Room {
    min_gb: MIN_FREE / GIB,
    shrink_mb: ((MIN_FREE + NEW_ESP_SIZE) / MIB).div_ceil(1000) * 1000,
    after_gb: (MIN_FREE + NEW_ESP_SIZE).div_ceil(GIB),
};

/// `ROOM` for a disk with Windows that could take Nizho beside it if Windows gave up some space.
pub fn room_needed(d: &Disk) -> Option<Room> {
    let gap = d.largest_gap().map(|g| g.size).unwrap_or(0);
    // Only a disk Windows starts from has a C: to shrink: a data disk (D:) is NTFS too.
    let windows = d.has_windows && d.esps.iter().any(|e| e.has_windows_boot) && !d.in_use && d.size_bytes >= MIN_FREE && d.table.as_deref() == Some("gpt") && readable(d).is_ok();
    (windows && (gap < MIN_FREE || choose_esp(&d.esps, gap, "").is_err())).then_some(ROOM)
}

pub fn choose_esp(esps: &[EspInfo], largest_gap: u64, vendor: &str) -> Result<EspChoice, String> {
    let cand = disk::pick_esp(esps);
    if let Some(e) = cand {
        if e.free_bytes >= MIN_ESP_FREE && !e.other_systems.iter().any(|s| s.eq_ignore_ascii_case(vendor)) {
            return Ok(EspChoice::Shared { node: e.node.clone(), free_bytes: e.free_bytes });
        }
    }
    if largest_gap >= MIN_FREE + NEW_ESP_SIZE {
        return Ok(EspChoice::New { size: NEW_ESP_SIZE });
    }
    let why = match cand {
        Some(e) => format!("The EFI system partition {} has {} free; Nizho needs {} there.", e.node, gb(e.free_bytes), gb(MIN_ESP_FREE)),
        None => "This disk has no EFI system partition Nizho can use.".to_string(),
    };
    Err(format!(
        "{why} The largest free area is {}; Nizho with its own EFI partition needs a free area of {}. Make the free area bigger, for example by shrinking a Windows drive in Disk Management.",
        gb(largest_gap),
        gb(MIN_FREE + NEW_ESP_SIZE)
    ))
}

/// Plain name of a signature found on a whole disk, for messages.
pub fn signature_name(fs: &str) -> String {
    match fs {
        "crypto_LUKS" => "LUKS encryption".into(),
        "LVM2_member" => "LVM volumes".into(),
        "swap" => "swap space".into(),
        f if f.ends_with("_raid_member") => "a RAID member".into(),
        "mac" => "an Apple partition map".into(),
        "dos" => "an MBR partition table".into(),
        "gpt" => "a GPT partition table".into(),
        "atari" => "an Atari partition table".into(),
        "PMBR" => "a GPT partition table".into(),
        "sun" => "a Sun partition table".into(),
        "sgi" => "an SGI partition table".into(),
        "bsd" => "a BSD disklabel".into(),
        "aix" => "an AIX partition table".into(),
        t if is_table_type(t) => format!("a partition table of type {t}"),
        "ntfs" | "vfat" | "exfat" | "xfs" | "btrfs" | "f2fs" | "ext2" | "ext3" | "ext4" => format!("{} {fs} file system", if matches!(fs, "btrfs" | "vfat") { "a" } else { "an" }),
        f => format!("a signature of type {f}"),
    }
}

fn is_table_type(t: &str) -> bool {
    matches!(t, "gpt" | "dos" | "mac" | "atari" | "sun" | "sgi" | "bsd" | "aix" | "PMBR")
}

/// Why an empty-disk install is refused for a disk with a whole-disk signature.
pub fn empty_refusal(fs: &str) -> String {
    const PICK: &str = "Pick another disk, or erase this one if nothing on it is needed.";
    if fs == disk::UNKNOWN {
        format!("This disk is not empty: there is data on it that the installer does not know, for example from deleted partitions or from encryption of the whole disk. {PICK}")
    } else if fs == disk::UNREADABLE {
        format!("The installer could not read what is on this disk, so it is not offered as empty. {PICK}")
    } else if is_table_type(fs) {
        format!("This disk has {} that the installer cannot read. {PICK}", signature_name(fs))
    } else {
        // A file system, LVM or LUKS written straight onto the disk is data, not an empty disk.
        format!("This disk holds data ({}) without a partition table. {PICK}", signature_name(fs))
    }
}

/// The review line for erasing a disk that has a whole-disk signature and no partitions.
pub fn erase_review_line(fs: &str) -> String {
    if fs == disk::UNKNOWN {
        "Erases everything on this disk. There is data on it that the installer does not know.".into()
    } else if fs == disk::UNREADABLE {
        "Erases everything on this disk. What is on it could not be read.".into()
    } else if is_table_type(fs) {
        format!("Erases everything on this disk, including {}.", signature_name(fs))
    } else {
        format!("Erases everything on this disk: it holds data ({}) without a partition table.", signature_name(fs))
    }
}

/// The warning for erasing a disk: Windows on it, or anything else (partitions or a whole-disk signature).
pub fn erase_warning(d: &Disk, mode: Mode) -> Option<String> {
    if mode != Mode::Erase {
        return None;
    }
    if d.has_windows && !d.esps.iter().any(|e| e.has_windows_boot) {
        Some("Windows files are on this disk. Erasing deletes them.".into())
    } else if d.has_windows {
        Some("Windows is on this disk. Erasing deletes Windows and all of its files.".into())
    } else if d.lost_gpt() {
        Some("The partition table of this disk could not be read: only an old entry for it is left. Windows or other files may still be on the disk, and Nizho cannot see them. Erasing deletes them.".into())
    } else if d.partitions.is_empty() && d.fs.as_deref() == Some(disk::UNKNOWN) {
        Some("There is data on this disk that the installer does not know, for example from deleted partitions or from encryption of the whole disk. Erasing deletes everything on it.".into())
    } else if !d.partitions.is_empty() || d.fs.as_deref().is_some_and(|f| !f.is_empty()) {
        Some("Everything on this disk is deleted.".into())
    } else {
        None
    }
}

/// Whether the places on the disk can be trusted: partition tables count in sectors, so with a size Nizho does not
/// know, or a table it cannot read, everything it says about the disk would be wrong. The window looks for the
/// words "so Nizho cannot be installed on it".
pub fn readable(d: &Disk) -> Result<(), String> {
    match d.sector {
        512 | 4096 => {}
        0 => return Err("The sector size of this disk could not be read, so Nizho cannot be installed on it. Pick another disk.".into()),
        n => return Err(format!("This disk uses sectors of {n} bytes, so Nizho cannot be installed on it: it needs sectors of 512 or 4096 bytes. Pick another disk.")),
    }
    if d.hidden_gpt() {
        return Err("This disk has a GPT partition table that cannot be read here, so Nizho cannot be installed on it. It may hold Windows or other files. Connect the disk directly, or with the adapter it was set up with, and read the disks again. If that changes nothing, pick another disk.".into());
    }
    Ok(())
}

/// Why a disk without partitions is not empty, None when nothing was found on it. Pure.
fn data_directly(d: &Disk) -> Option<String> {
    d.fs.as_deref().filter(|f| d.partitions.is_empty() && !f.is_empty()).map(empty_refusal)
}

/// Whether a disk allows a mode, and why not. Pure: used by both the plan and the screens.
pub fn check_mode(d: &Disk, mode: Mode, vendor: &str) -> Result<(), String> {
    if d.in_use {
        return Err("This disk holds the system that is running now. Pick another disk, or start the computer from the Nizho USB stick.".into());
    }
    if d.size_bytes < MIN_FREE {
        return Err(format!("This disk is {}; Nizho needs at least {}. Pick a bigger disk.", gb(d.size_bytes), gb(MIN_FREE)));
    }
    readable(d)?;
    if d.lost_gpt() && mode != Mode::Erase {
        return Err("The partition table of this disk could not be read: only an old entry for it is left. Files may still be on the disk, and Nizho cannot see them. Pick another disk, or erase this one if nothing on it is needed.".into());
    }
    match mode {
        Mode::Erase => Ok(()),
        Mode::Empty => {
            if let Some(why) = data_directly(d) {
                Err(why)
            } else if d.partitions.is_empty() {
                Ok(())
            } else {
                Err("This disk has partitions on it. Pick another disk, or erase this one if nothing on it is needed.".into())
            }
        }
        Mode::Free => {
            // Its partitions can be seen, but they belong to the set: writing here changes one copy or one half.
            if d.fs.as_deref().is_some_and(|f| f.ends_with("_raid_member")) {
                return Err("This disk is part of a RAID set, so Nizho cannot be installed next to what is on it. Pick another disk.".into());
            }
            if d.table.as_deref() != Some("gpt") {
                return Err("This disk is set up the old way (MBR), and Nizho can't share it. To keep what is on it, pick another disk. Or back it up and convert it to GPT in Windows (Microsoft's tool is MBR2GPT).".into());
            }
            // An empty table: the free space is the whole disk, and what was found there would be written over.
            if let Some(why) = data_directly(d) {
                return Err(why);
            }
            let largest = d.largest_gap().map(|g| g.size).unwrap_or(0);
            choose_esp(&d.esps, largest, vendor)?;
            if largest < MIN_FREE {
                return Err(format!(
                    "The largest free area is {}; Nizho needs {}. Shrink a Windows drive in Disk Management to make room.",
                    gb(largest),
                    gb(MIN_FREE)
                ));
            }
            Ok(())
        }
    }
}

/// The file name of a definition path repart reports ("/run/nizho-install/repart/10-boot.conf").
fn def_name(r: &Row) -> &str {
    r.file.as_deref().map(|f| f.rsplit('/').next().unwrap_or(f)).unwrap_or("")
}

/// Checks repart's dry run: Nizho partitions are created, nothing else changes, and nothing
/// new overlaps a partition that stays. In free mode every kept partition appears in exactly one
/// row at its own place and size; an ESP kept through a placeholder definition is `unchanged`
/// and keeps its name; with a new ESP exactly one is created, labelled `NEW_ESP_LABEL`; and
/// everything created lies inside `target_gap`. Pure, so it is unit-tested against recorded output.
pub fn validate(mode: Mode, rows: &[Row], kept: &[Partition], sector: u64, esp: Option<&EspChoice>, target_gap: Option<&Gap>) -> Result<(), String> {
    let ours: Vec<&Row> = rows.iter().filter(|r| r.file.is_some()).collect();
    if ours.is_empty() {
        return Err("repart planned no Nizho partitions.".into());
    }
    let is_keep = |r: &Row| def_name(r).starts_with("00-keep-esp-");
    let created: Vec<&Row> = ours.iter().copied().filter(|r| !is_keep(r)).collect();
    for r in &created {
        if r.activity != "create" {
            return Err(format!(
                "A partition of another Linux or of an earlier Nizho is on this disk ({}), and the installer can't tell it apart from its own.",
                r.node.clone().unwrap_or_default()
            ));
        }
    }
    match mode {
        Mode::Free => {
            for r in rows.iter().filter(|r| r.file.is_none()) {
                if r.activity != "unchanged" {
                    return Err(format!("repart would change {} ({}).", r.node.clone().unwrap_or_default(), r.activity));
                }
            }
            // Every kept partition is in exactly one row, at its own place and size.
            for k in kept {
                let (off, len) = (k.start * sector, k.size * sector);
                let at: Vec<&Row> = rows.iter().filter(|r| r.offset == Some(off)).collect();
                if at.len() != 1 || at[0].raw_size != Some(len) {
                    return Err(format!("repart's plan does not keep {} exactly as it is.", k.node));
                }
            }
            // Placeholders: one per kept ESP-type partition, each unchanged and still named the same.
            let esp_parts: Vec<&Partition> = kept.iter().filter(|k| k.ptype.eq_ignore_ascii_case(disk::ESP)).collect();
            let keeps: Vec<&Row> = ours.iter().copied().filter(|r| is_keep(r)).collect();
            let want_keeps = if matches!(esp, Some(EspChoice::New { .. })) { esp_parts.len() } else { 0 };
            if keeps.len() != want_keeps {
                return Err("repart's plan does not keep every EFI partition on the disk.".into());
            }
            let mut matched = vec![false; esp_parts.len()];
            for r in &keeps {
                let i = esp_parts.iter().position(|k| Some(k.start * sector) == r.offset && Some(k.size * sector) == r.raw_size);
                let i = i.filter(|&i| !matched[i]).ok_or("repart's plan changes an EFI partition's place or size.")?;
                matched[i] = true;
                let name = esp_parts[i].name.as_deref().unwrap_or("");
                let label = r.label.as_deref().unwrap_or("");
                let same = if name.is_empty() { label.is_empty() || label == "-" } else { label == name };
                if r.activity != "unchanged" || !same {
                    return Err(format!("repart would change the EFI partition {}.", esp_parts[i].node));
                }
            }
            // Created ESPs: none when sharing, exactly one (ours) with a new one.
            let new_esps: Vec<&&Row> = created.iter().filter(|r| r.ptype.eq_ignore_ascii_case("esp")).collect();
            match esp {
                Some(EspChoice::New { .. }) => {
                    if new_esps.len() != 1 || new_esps[0].label.as_deref() != Some(NEW_ESP_LABEL) {
                        return Err("repart plans the wrong EFI partitions for Nizho.".into());
                    }
                }
                _ => {
                    if !new_esps.is_empty() {
                        return Err("repart plans an EFI partition Nizho did not ask for.".into());
                    }
                }
            }
            for r in &created {
                let (a, len) = (r.offset.unwrap_or(0), r.raw_size.unwrap_or(0));
                for k in kept {
                    let (ks, ke) = (k.start * sector, (k.start + k.size) * sector);
                    if a < ke && ks < a + len {
                        return Err(format!("The planned {} would overlap {}.", r.label.clone().unwrap_or_default(), k.node));
                    }
                }
            }
            for r in &created {
                let (a, len) = (r.offset.unwrap_or(0), r.raw_size.unwrap_or(0));
                if !target_gap.is_some_and(|g| g.offset <= a && a + len <= g.offset + g.size) {
                    return Err(format!(
                        "Nizho's partitions would not all fit in the largest free area (systemd-repart would put {} elsewhere).",
                        r.label.clone().unwrap_or_default()
                    ));
                }
            }
            // boot, root (and the new ESP) sit together from the start of the free area, so a
            // later removal leaves one free area next to the partition before it.
            let mut order: Vec<&&Row> = created.iter().collect();
            order.sort_by_key(|r| r.offset.unwrap_or(0));
            let labels: Vec<&str> = order.iter().map(|r| r.label.as_deref().unwrap_or("")).collect();
            let want: &[&str] = if matches!(esp, Some(EspChoice::New { .. })) { &["nizho-boot", "nizho-root", NEW_ESP_LABEL] } else { &["nizho-boot", "nizho-root"] };
            let mut at = target_gap.map(|g| g.offset);
            let mut together = labels == want;
            for r in &order {
                together &= Some(r.offset.unwrap_or(0)) == at;
                at = Some(r.offset.unwrap_or(0) + r.raw_size.unwrap_or(0));
            }
            if !together {
                return Err("Nizho's partitions would not sit together in the free area.".into());
            }
        }
        Mode::Empty | Mode::Erase => {
            if rows.iter().any(|r| r.file.is_none()) {
                return Err("repart kept a partition on a disk that should be empty.".into());
            }
        }
    }
    Ok(())
}

/// The partition just before a free area, as it is described to the person.
enum Before {
    /// Basic data partition with an NTFS (or BitLocker) filesystem: a Windows partition.
    WindowsData { size: String },
    /// Basic data partition of which the filesystem is unknown.
    UnknownData { size: String },
    /// Anything else; `kind` has its article ("an EFI system partition").
    Other { size: String, kind: &'static str },
}

fn before_gap(d: &Disk, gap: &Gap) -> Option<Before> {
    let p = d.partitions.iter().filter(|p| (p.part.start + p.part.size) * d.sector <= gap.offset).max_by_key(|p| p.part.start + p.part.size)?;
    let size = gb(p.part.size * d.sector);
    Some(if p.part.ptype.eq_ignore_ascii_case(disk::MS_BASIC_DATA) {
        match p.fs.as_deref() {
            Some("ntfs") | Some("BitLocker") => Before::WindowsData { size },
            None => Before::UnknownData { size },
            Some(_) => Before::Other { size, kind: "another kind of partition" },
        }
    } else {
        let kind = match p.part.ptype.to_ascii_uppercase().as_str() {
            disk::ESP => "an EFI system partition",
            disk::MS_RESERVED => "a Microsoft reserved partition",
            disk::MS_RECOVERY => "a Windows recovery partition",
            _ => "another kind of partition",
        };
        Before::Other { size, kind }
    })
}

/// What the person can do about the space later: whether Windows can take it back. Never names
/// a drive letter: those are not known here. "Windows partition" is said only when the
/// filesystem is NTFS or BitLocker.
pub fn reclaim_note(d: &Disk, gap: &Gap) -> String {
    match before_gap(d, gap) {
        None => "No partition sits before this free space, so there is nothing for Windows to extend into it.".into(),
        Some(Before::WindowsData { size }) => format!(
            "If you remove Nizho later, Windows can give this space back to the {size} Windows partition before it (Disk Management, Extend Volume)."
        ),
        Some(Before::UnknownData { size }) => format!(
            "If you remove Nizho later, Windows can give this space back to the {size} partition before it (Disk Management, Extend Volume)."
        ),
        Some(Before::Other { kind, .. }) => format!(
            "If you remove Nizho later, Windows can't add this space to its drive again, because {kind} sits between them. You can make a separate drive in it. This was already so before Nizho."
        ),
    }
}

/// What Nizho looks like in Windows' Disk Management, for the page shown after the install.
/// `created` are the rows repart created. Empty when there is nothing to describe.
pub fn windows_view(d: &Disk, gap: &Gap, created: &[&Row]) -> String {
    let find = |l: &str| created.iter().find(|r| r.label.as_deref() == Some(l)).and_then(|r| r.raw_size);
    let (Some(boot), Some(root)) = (find("nizho-boot"), find("nizho-root")) else { return String::new() };
    let after = match before_gap(d, gap) {
        None => return String::new(),
        Some(Before::WindowsData { size }) => format!("{size} Windows partition"),
        Some(Before::UnknownData { size }) => format!("{size} partition"),
        Some(Before::Other { size, kind }) => match kind.strip_prefix("another kind of ") {
            Some(noun) => format!("{size} {noun}"),
            None => format!("{size} {}", kind.trim_start_matches("an ").trim_start_matches("a ")),
        },
    };
    let esp = find(NEW_ESP_LABEL).map(|e| format!(", and the {} EFI System Partition after them", gb(e))).unwrap_or_default();
    format!(
        "In Windows Disk Management, Nizho is the {} and {} partitions right after the {after}{esp}. To remove Nizho, see “Remove Nizho from Windows” ({REMOVE_DOC_URL}).",
        gb(boot),
        gb(root)
    )
}

/// The EFI partition line of the review (free mode). Pure.
fn esp_review(d: &Disk, mode: Mode, esp: Option<&EspChoice>) -> Vec<String> {
    let mut out = Vec::new();
    if mode == Mode::Free {
        let windows = d.esp().is_some_and(|e| e.has_windows_boot);
        match esp {
            Some(EspChoice::Shared { node, free_bytes }) => out.push(format!(
                "EFI partition: shared with {} ({node}, {} free); Nizho adds about 8 MB.",
                if windows { "Windows" } else { "the system already on this disk" },
                gb(*free_bytes)
            )),
            Some(EspChoice::New { size }) => out.push(match d.esp() {
                Some(e) => format!(
                    "EFI partition: Nizho makes its own ({}) after its other partitions; {} EFI partition ({}) is not changed.",
                    gb(*size),
                    if windows { "Windows'" } else { "the existing" },
                    e.node
                ),
                None => format!("EFI partition: Nizho makes its own ({}) after its other partitions.", gb(*size)),
            }),
            None => {}
        }
    }
    out
}

/// A GPT name as a repart `Label=` value: `%` is a specifier there, so it is doubled. A missing
/// or empty name stays empty, which keeps an unnamed partition unnamed. Names repart or the
/// firmware could mangle are refused rather than rewritten.
fn label_value(name: Option<&str>) -> Result<String, String> {
    let n = name.unwrap_or("");
    if n != n.trim() {
        return Err(format!("The name of an EFI partition on this disk starts or ends with a space ({n:?}); Nizho will not touch it."));
    }
    if n.chars().any(|c| c.is_control()) {
        return Err(format!("The name of an EFI partition on this disk has a control character ({n:?}); Nizho will not touch it."));
    }
    if n.encode_utf16().count() > 36 {
        return Err(format!("The name of an EFI partition on this disk is longer than 36 characters ({n:?}); Nizho will not touch it."));
    }
    Ok(n.replace('%', "%%"))
}

/// Largest root partition size repart is asked for (it fills the free area): see `root_min_for`.
fn root_min_gap(mode: Mode, largest_gap: u64, esp: Option<&EspChoice>) -> u64 {
    let new_esp = if matches!((mode, esp), (Mode::Free, Some(EspChoice::New { .. }))) { NEW_ESP_SIZE } else { 0 };
    match mode {
        // Fill the largest free area: only that area fits a root partition this big.
        Mode::Free => largest_gap.saturating_sub(new_esp + BOOT_SIZE + 64 * MIB).max(20 * GIB),
        _ => 20 * GIB,
    }
}

/// The root partition's minimum size for a plan. Pure.
pub fn root_min_for(mode: Mode, d: &Disk, esp: Option<&EspChoice>) -> u64 {
    root_min_gap(mode, d.largest_gap().map(|g| g.size).unwrap_or(0), esp)
}

/// The repart definition files (name, content) for a plan. Pure.
/// Free + New keeps every existing ESP-type partition as a placeholder definition (same type,
/// size and name, no Format=) so repart matches it and does not create the new ESP there; the
/// new one is then created in the gap by its own definition. Placeholders come from the
/// partition table, not from the ESPs Nizho could read: repart matches by type alone.
/// `parts` count in sectors of `sector` bytes; the definitions are in bytes.
pub fn definitions(mode: Mode, encrypt: bool, root_min: u64, esp: Option<&EspChoice>, parts: &[Partition], sector: u64) -> Result<Vec<(String, String)>, String> {
    let mut files: Vec<(String, String)> = Vec::new();
    match (mode, esp) {
        (Mode::Free, Some(EspChoice::Shared { .. })) => {}
        (Mode::Free, Some(EspChoice::New { size: _ })) => {
            // repart pairs existing partitions with definitions in partition-table order: keep it.
            let parts: Vec<&Partition> = parts.iter().filter(|p| p.ptype.eq_ignore_ascii_case(disk::ESP)).collect();
            for (i, p) in parts.iter().enumerate() {
                let bytes = p.size * sector;
                files.push((
                    format!("00-keep-esp-{:02}.conf", i + 1),
                    format!("[Partition]\nType=esp\nLabel={}\nSizeMinBytes={bytes}\nSizeMaxBytes={bytes}\n", label_value(p.name.as_deref())?),
                ));
            }
        }
        (Mode::Free, None) => return Err("The plan does not say which EFI partition to use.".into()),
        _ => files.push((
            "00-esp.conf".into(),
            format!("[Partition]\nType=esp\nLabel=EFI System Partition\nFormat=vfat\nSizeMinBytes={ESP_SIZE}\nSizeMaxBytes={ESP_SIZE}\n"),
        )),
    }
    files.push((
        "10-boot.conf".into(),
        format!("[Partition]\nType=linux-generic\nLabel=nizho-boot\nFormat=xfs\nSizeMinBytes={BOOT_SIZE}\nSizeMaxBytes={BOOT_SIZE}\n"),
    ));
    files.push((
        "20-root.conf".into(),
        format!(
            "[Partition]\nType=root\nLabel=nizho-root\nFormat=xfs\nEncrypt={}\nSizeMinBytes={root_min}\n",
            if encrypt { "key-file" } else { "off" }
        ),
    ));
    // The new ESP is defined last (30-): with an uncapped root repart then places boot, root and
    // the ESP in that order from the start of the free area, so removing Nizho from Windows
    // leaves one free area right after the Windows partition.
    if let Some(EspChoice::New { size }) = esp.filter(|_| mode == Mode::Free) {
        files.push((
            "30-esp.conf".into(),
            format!("[Partition]\nType=esp\nLabel={NEW_ESP_LABEL}\nFormat=vfat\nSizeMinBytes={size}\nSizeMaxBytes={size}\n"),
        ));
    }
    Ok(files)
}

/// A folder for the partition definitions of one run, of `plan` or of `apply`: made new under a
/// name nobody else has, for root only (0700), as mkdtemp does. It goes when the run is over.
/// No other process writes into it, so what repart reads is what this run wrote.
pub struct OwnDir(std::path::PathBuf);

impl OwnDir {
    pub fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for OwnDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn own_dir_in(base: &std::path::Path) -> Result<OwnDir, String> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::create_dir_all(base).map_err(|e| e.to_string())?;
    for _ in 0..16 {
        let mut name = [0u8; 8];
        std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut name)).map_err(|e| format!("could not read /dev/urandom: {e}"))?;
        let dir = base.join(format!("repart-{}", name.iter().map(|b| format!("{b:02x}")).collect::<String>()));
        // Fails when the name is taken: a folder somebody else made is never used.
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(OwnDir(dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("could not make a folder for the partition definitions: {e}")),
        }
    }
    Err("could not make a folder for the partition definitions.".into())
}

fn write_definitions(dir: &std::path::Path, mode: Mode, encrypt: bool, root_min: u64, esp: Option<&EspChoice>, parts: &[Partition], sector: u64) -> Result<(), String> {
    for (name, body) in definitions(mode, encrypt, root_min, esp, parts, sector)? {
        std::fs::write(dir.join(name), body).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The definitions of a plan, written again from the plan itself into a folder of their own.
/// `apply` uses only these, for its dry run and for the real run.
pub fn definitions_of(p: &Plan, base: &std::path::Path) -> Result<OwnDir, String> {
    let dir = own_dir_in(base)?;
    let parts: Vec<Partition> = p.disk.partitions.iter().map(|x| x.part.clone()).collect();
    write_definitions(dir.path(), p.mode, p.encrypt, root_min_for(p.mode, &p.disk, p.esp_choice.as_ref()), p.esp_choice.as_ref(), &parts, p.disk.sector)?;
    Ok(dir)
}

/// Runs repart's dry run and returns its rows. Shared by `plan` and by `apply`'s re-check.
pub fn dry_run(defs: &std::path::Path, disk: &str, empty_arg: &str) -> Result<Vec<Row>, String> {
    let defs = format!("--definitions={}", defs.display());
    let empty = format!("--empty={empty_arg}");
    let o = run::capture("systemd-repart", &["--dry-run=yes", "--discard=no", "--seed=random", &defs, &empty, "--json=short", "--no-pager", disk])?;
    let rows: Vec<Row> = serde_json::from_str(o.stdout.trim()).map_err(|_| {
        format!("systemd-repart could not plan this disk: {}", o.stderr.trim())
    })?;
    Ok(rows)
}

/// The command that lists where an image keeps its shim, for `efi_vendor`: bootupd looks in
/// /usr/lib/efi (images from Fedora 44 on) first, then /usr/lib/bootupd/updates (older images).
pub const SHIM_LISTING: &str = "find /usr/lib/efi /usr/lib/bootupd/updates -name shimx64.efi 2>/dev/null || true";

/// The vendor folder (e.g. "fedora") from a listing of shimx64.efi paths such as
/// /usr/lib/efi/shim/16.1-7/EFI/fedora/shimx64.efi: the folder holding the shim, the way
/// bootupd finds it (the first of /usr/lib/efi, /usr/lib/bootupd/updates that has one). Two
/// versions of one vendor's shim are fine; refuses when the vendors differ or there is none:
/// it is never guessed.
pub fn parse_efi_vendor(listing: &str) -> Result<String, String> {
    let paths: Vec<&str> = listing.lines().map(str::trim).filter(|l| l.ends_with("/shimx64.efi")).collect();
    let src: Vec<&str> = match paths.iter().any(|p| p.starts_with("/usr/lib/efi/")) {
        true => paths.iter().copied().filter(|p| p.starts_with("/usr/lib/efi/")).collect(),
        false => paths,
    };
    let mut vendors: Vec<&str> = src
        .iter()
        .filter_map(|p| p.rsplit('/').nth(1))
        .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("BOOT") && !v.eq_ignore_ascii_case("EFI"))
        .collect();
    vendors.sort();
    vendors.dedup();
    match vendors.as_slice() {
        [one] => Ok(one.to_string()),
        [] => Err("Could not tell which EFI folder this Nizho image installs its boot files into.".into()),
        _ => Err("This Nizho image has more than one boot loader; Nizho cannot tell which EFI folder it uses.".into()),
    }
}

/// The EFI/ folder the image's boot files go to. For an `oci:DIR` image the ISO build saves the
/// `SHIM_LISTING` output as DIR.efi-vendor (as it does DIR.system-release).
pub fn efi_vendor(image: &str) -> Result<String, String> {
    let s = match image.strip_prefix("oci:") {
        Some(dir) => {
            let f = format!("{}.efi-vendor", dir.trim_end_matches('/'));
            std::fs::read_to_string(&f).map_err(|e| format!("could not read {f}: {e}"))?
        }
        None => run::stdout("podman", &["run", "--rm", "--net=none", "--entrypoint", "sh", image, "-c", SHIM_LISTING])?,
    };
    parse_efi_vendor(&s)
}

/// The name bootupd uses for the firmware entry: /etc/system-release without " release ...".
/// For an `oci:DIR` image (how the live ISO carries it, with the registry's layers as they
/// are) the ISO build saves the image's /etc/system-release as DIR.system-release, because
/// reading one file out of the layers would mean unpacking all of them.
pub fn entry_label(image: &str) -> Result<String, String> {
    let s = match image.strip_prefix("oci:") {
        Some(dir) => {
            let f = format!("{}.system-release", dir.trim_end_matches('/'));
            std::fs::read_to_string(&f).map_err(|e| format!("could not read {f}: {e}"))?
        }
        None => run::stdout("podman", &["run", "--rm", "--net=none", "--entrypoint", "cat", image, "/etc/system-release"])?,
    };
    let s = s.trim();
    Ok(s.split(" release").next().unwrap_or(s).trim().to_string())
}

pub fn make(req: &Request) -> Result<Plan, Refusal> {
    let r = |e: String| Refusal(e);
    // The keyboard layout ends up on the kernel command line: allow layout names only.
    if req.keymap.is_empty() || !req.keymap.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Err(Refusal(format!("\"{}\" is not a keyboard layout name. Go back to the first page and pick one from the list.", req.keymap)));
    }
    if req.tpm && !req.encrypt {
        return Err(Refusal("Unlocking with the TPM chip needs encryption. Turn encryption on, or do not ask for the TPM chip.".into()));
    }
    if req.tpm && !has_tpm2() {
        return Err(Refusal("This computer has no TPM 2.0 chip Nizho can use. Go back and choose a passphrase instead.".into()));
    }
    if !std::path::Path::new("/sys/firmware/efi").exists() {
        return Err(Refusal(format!("This computer was started in legacy BIOS mode. Nizho installs only on computers started in UEFI mode. {TO_UEFI}")));
    }
    let plan_err = |e: String| Refusal(format!("{e} {PLAN_NEXT}"));
    let image_err = |e: String| Refusal(format!("The installer image could not be read: {e} {IMAGE_NEXT}"));
    let disks = disk::probe().map_err(|e| Refusal(format!("{e}. Nothing was written. Restart the computer and try again.")))?;
    let d = disks
        .iter()
        .find(|d| d.path == req.disk)
        .cloned()
        .ok_or_else(|| Refusal(format!("{} is not a disk Nizho can install to. If it was unplugged, plug it in, then go back and read the disks again.", req.disk)))?;
    let vendor = if req.mode == Mode::Free { efi_vendor(&req.image).map_err(image_err)? } else { String::new() };
    check_mode(&d, req.mode, &vendor).map_err(r)?;
    if req.mode != Mode::Free {
        crate::apply::not_in_use(&d.path).map_err(r)?;
    }

    let largest = d.largest_gap().map(|g| g.size).unwrap_or(0);
    let esp_choice = if req.mode == Mode::Free { Some(choose_esp(&d.esps, largest, &vendor).map_err(r)?) } else { None };
    let root_min = root_min_for(req.mode, &d, esp_choice.as_ref());
    let parts: Vec<Partition> = d.partitions.iter().map(|p| p.part.clone()).collect();
    // This plan's own folder: another plan that runs at the same time has another one.
    let defs = own_dir_in(std::path::Path::new(PLAN_DIR)).map_err(plan_err)?;
    write_definitions(defs.path(), req.mode, req.encrypt, root_min, esp_choice.as_ref(), &parts, d.sector).map_err(plan_err)?;
    let empty_arg = req.mode.empty_arg();
    let rows = dry_run(defs.path(), &d.path, empty_arg).map_err(plan_err)?;
    drop(defs);
    let kept: Vec<Partition> = match req.mode {
        Mode::Free => d.partitions.iter().map(|p| p.part.clone()).collect(),
        _ => Vec::new(),
    };
    validate(req.mode, &rows, &kept, d.sector, esp_choice.as_ref(), d.largest_gap()).map_err(|e| {
        // What repart would do is for the log; a person can only pick another disk.
        run::log(&format!("plan refused: {e}"));
        plan_err(if e.starts_with("repart") { "Nizho could not plan this disk without touching something that is there, so it stopped.".into() } else { e })
    })?;

    let entry_label = entry_label(&req.image).map_err(image_err)?;
    let efi_out = run::stdout("efibootmgr", &["-v"]).unwrap_or_default();
    let entries = disk::parse_efibootmgr(&efi_out);
    let (firmware_before, boot_order_before) = disk::parse_efibootmgr_v(&efi_out);
    let replaces: Vec<(String, String)> = entries.into_iter().filter(|(_, l)| *l == entry_label).collect();
    if !replaces.is_empty() && entry_label != "Nizho" {
        return Err(Refusal(format!(
            "Installing would remove the firmware boot entry \"{}\" (Boot{}), which may belong to another system. This Nizho image still names its entry \"{}\". Nothing was written. Get a newer Nizho installer.",
            entry_label, replaces[0].0, entry_label
        )));
    }

    let mut warnings = Vec::new();
    warnings.extend(erase_warning(&d, req.mode));
    if req.mode == Mode::Erase {
        warnings.extend(other_disks_note(&d).map(String::from));
    }
    if !d.bitlocker.is_empty() && req.mode == Mode::Free {
        warnings.push("Windows locks this disk with BitLocker. Have the BitLocker recovery key written down before you install: Windows can ask for it when it starts, perhaps more than once, above all from the Nizho menu. If Windows asks and you don't have it, you can't open Windows or its files.".into());
    }
    let others: Vec<&Disk> = disks.iter().filter(|o| o.path != d.path).collect();
    if let Some(o) = others.iter().find(|o| starts_windows(o) && !o.bitlocker.is_empty()) {
        warnings.push(format!("Windows on {} uses BitLocker. Have the BitLocker recovery key written down before you install: Windows can ask for it when it is started from the Nizho menu.", disk_words(o)));
    }
    warnings.extend(other_lock_warning(&others));
    if !d.other_linux.is_empty() && req.mode == Mode::Free {
        warnings.push("Another Linux system is on this disk. It is left as it is.".into());
    }
    let (replaces, note) = earlier_entries(replaces, matches!(esp_choice, Some(EspChoice::New { .. })), &firmware_before, &others);
    warnings.extend(note);
    warnings.extend(not_connected(&replaces, &firmware_before, run::stdout("lsblk", PARTITION_IDS).ok().as_deref()));
    if !req.encrypt {
        warnings.push("Encryption is off: anyone with this computer or its disk can read your files.".into());
    }

    let lock = stays_lock(&d, req.mode, &others);
    let (windows_in_menu, windows_note) = windows_menu(&d, req.mode, &others);
    let mut review = review_for(&d, req.mode, req.encrypt, &rows, esp_choice.as_ref());
    review.extend(windows_note.clone());
    let windows_view = match (req.mode, d.largest_gap()) {
        (Mode::Free, Some(g)) => {
            let mut created: Vec<&Row> = rows.iter().filter(|r| r.file.is_some() && r.activity == "create").collect();
            created.sort_by_key(|r| r.offset);
            windows_view(&d, g, &created)
        }
        _ => String::new(),
    };

    Ok(Plan {
        version: 1,
        mode: req.mode,
        esp_node: match &esp_choice {
            Some(EspChoice::Shared { node, .. }) => Some(node.clone()),
            _ => None,
        },
        esp_choice: esp_choice.clone(),
        disk: d,
        encrypt: req.encrypt,
        tpm: req.tpm,
        keymap: req.keymap.clone(),
        image: req.image.clone(),
        target_imgref: req.target_imgref.clone(),
        empty_arg: empty_arg.into(),
        rows,
        kept,
        entry_label,
        lock,
        replaces_entries: replaces,
        warnings,
        review,
        windows_view,
        windows_in_menu,
        windows_note,
        firmware_before,
        boot_order_before,
        efi_vendor: vendor,
    })
}

/// "Samsung SSD 980, 465.8 GB"
fn disk_words(d: &Disk) -> String {
    let name = d.model.as_deref().filter(|m| !m.is_empty()).unwrap_or(&d.path);
    format!("{name}, {}", gb(d.size_bytes))
}

/// A disk that stays in the computer and whose EFI partition holds Windows' boot manager: what the
/// menu entry looks for.
fn starts_windows(d: &Disk) -> bool {
    stays(d) && d.esps.iter().any(|e| e.has_windows_boot)
}

fn stays(d: &Disk) -> bool {
    !d.in_use && !d.removable && d.transport.as_deref() != Some("usb")
}

/// A disk that stays and is locked with BitLocker although Windows' start files are on another
/// disk. Pure.
fn other_lock_warning(others: &[&Disk]) -> Option<String> {
    let o = others.iter().find(|o| stays(o) && !starts_windows(o) && o.lock == disk::Lock::Yes)?;
    Some(format!("Another disk ({}) is locked with BitLocker. Have its recovery key written down before you install.", disk_words(o)))
}

/// What is known about BitLocker on the Windows installs that are still there afterwards: this
/// disk's when Nizho goes beside it, and Windows on another disk inside the computer. Pure.
pub fn stays_lock(d: &Disk, mode: Mode, others: &[&Disk]) -> disk::Lock {
    let here = (mode == Mode::Free && d.has_windows).then_some(d.lock);
    let locks: Vec<disk::Lock> = others.iter().filter(|o| stays(o) && (starts_windows(o) || o.lock == disk::Lock::Yes)).map(|o| o.lock).chain(here).collect();
    [disk::Lock::Yes, disk::Lock::Unread].into_iter().find(|l| locks.contains(l)).unwrap_or_default()
}

/// Whether the start menu gets a Windows entry, and what to say about a Windows on another disk.
/// The other disks are only read. Pure.
pub fn windows_menu(d: &Disk, mode: Mode, others: &[&Disk]) -> (bool, Option<String>) {
    const BOOT_MENU: &str = "the computer's own boot menu; the key for it differs by maker";
    let here = mode == Mode::Free && d.has_windows;
    let mut found: Vec<String> = others.iter().filter(|o| starts_windows(o)).map(|o| disk_words(o)).collect();
    if mode == Mode::Free && d.esps.iter().any(|e| e.has_windows_boot) {
        found.insert(0, disk_words(d));
        if found.len() == 1 {
            return (true, None);
        }
    }
    match found.as_slice() {
        [] => {
            let unsure = others.iter().find(|o| stays(o) && o.has_windows);
            (here, unsure.map(|o| {
                format!("Another disk ({}) holds Windows files, but nothing there that the Nizho menu can start. If Windows is on it, start it from {BOOT_MENU}.", disk_words(o))
            }))
        }
        [one] => (true, Some(format!("Windows starts from another disk ({one}). That disk is not changed, and Windows is added to the menu Nizho shows at start-up."))),
        more => (true, Some(format!(
            "Windows starts from more than one disk ({}). The Nizho menu has one Windows entry and starts one of them. Start the other from {BOOT_MENU}.",
            more.join("; ")
        ))),
    }
}

/// Erasing this disk can take files with it that are on other disks. Pure.
fn other_disks_note(d: &Disk) -> Option<&'static str> {
    match d.volumes()? {
        "RAID" => Some("This disk is part of a RAID set. Files on the set's other disks can be lost with it."),
        _ => Some("This disk holds LVM volumes. If one of them also uses another disk, its files there can be lost too."),
    }
}

/// The review lines, in order: the disk, the EFI partition (free mode), what stays, what is
/// created and, last, whether Windows can take the space back later. Pure.
pub fn review_for(d: &Disk, mode: Mode, encrypt: bool, rows: &[Row], esp: Option<&EspChoice>) -> Vec<String> {
    let name = d.model.clone().filter(|m| !m.is_empty()).unwrap_or_else(|| "Disk".into());
    let mut review = vec![format!("{} ({}, {})", name, gb(d.size_bytes), d.path)];
    review.extend(esp_review(d, mode, esp));
    match mode {
        Mode::Free => {
            for p in &d.partitions {
                let what = match p.part.ptype.to_ascii_uppercase().as_str() {
                    disk::ESP if matches!(esp, Some(EspChoice::New { .. })) => "EFI system partition",
                    disk::ESP => {
                        review.push(format!("Uses the small start partition that is there ({}, {}) too, and adds about 8 MB. {}The spare start file (EFI\\BOOT\\BOOTX64.EFI) can become Nizho's.", p.part.node, gb(p.part.size * d.sector), if d.has_windows { "Windows' own start files are left alone. " } else { "" }));
                        continue;
                    }
                    disk::MS_RESERVED => "Microsoft reserved",
                    disk::MS_RECOVERY => "Windows recovery",
                    disk::MS_BASIC_DATA if p.fs.as_deref() == Some("BitLocker") => "Windows data, BitLocker",
                    disk::MS_BASIC_DATA => "Windows data",
                    _ => "other partition",
                };
                review.push(format!("Keeps {} ({}, {}): not changed", p.part.node, gb(p.part.size * d.sector), what));
            }
        }
        Mode::Empty => review.push("No partitions and no data were found on this disk. The installer looked at its start, its end and some places between, not at all of it. Anything on it is lost.".into()),
        Mode::Erase if d.lost_gpt() => review.push("Erases everything on this disk. What is on it could not be read.".into()),
        Mode::Erase if d.partitions.is_empty() && d.fs.as_deref().is_some_and(|f| !f.is_empty()) => review.push(erase_review_line(d.fs.as_deref().unwrap_or(""))),
        Mode::Erase => review.push(format!(
            "Erases everything on this disk: {} partition(s), {} in total.",
            d.partitions.len(),
            gb(d.partitions.iter().map(|p| p.part.size * d.sector).sum())
        )),
    }
    for row in rows.iter().filter(|r| r.file.is_some() && r.activity == "create") {
        let what = match row.label.as_deref() {
            Some(NEW_ESP_LABEL) => "EFI system partition for Nizho".to_string(),
            Some("nizho-boot") => "Nizho boot".to_string(),
            Some("nizho-root") if encrypt => "Nizho system and files, encrypted".to_string(),
            Some("nizho-root") => "Nizho system and files, not encrypted".to_string(),
            Some(l) => l.to_string(),
            None => "partition".to_string(),
        };
        review.push(format!("Creates {} ({}, {})", row.node.clone().unwrap_or_default(), gb(row.raw_size.unwrap_or(0)), what));
    }
    if mode == Mode::Free {
        if let Some(g) = d.largest_gap() {
            review.push(reclaim_note(d, g));
        }
    }
    review
}

/// The entry of this install among all with its name: by the id of the EFI partition, and if several
/// start from there, the one the firmware tries first. Pure.
pub fn our_entry<'a>(entries: &'a [BootEntry], order: Option<&str>, entry_label: &str, esp_partuuid: &str) -> Option<&'a BootEntry> {
    let order: Vec<&str> = order.unwrap_or("").split(',').map(str::trim).collect();
    entries
        .iter()
        .filter(|e| e.label == entry_label && e.partuuid.as_deref().is_some_and(|u| u.eq_ignore_ascii_case(esp_partuuid)))
        .min_by_key(|e| order.iter().position(|n| *n == e.num).unwrap_or(usize::MAX))
}

/// What happens to entries an earlier Nizho left, and what to say about it. With an EFI partition of
/// its own the installer only adds an entry. Otherwise bootupd deletes every entry with the name
/// before it adds one, also that of a Nizho on another disk, which the installer then puts back. Pure.
fn earlier_entries(named: Vec<(String, String)>, own_esp: bool, before: &[BootEntry], others: &[&Disk]) -> (Vec<(String, String)>, Option<String>) {
    if named.is_empty() {
        return (named, None);
    }
    if own_esp {
        return (Vec::new(), Some("An earlier Nizho install has a start option with the same name. It stays, so the computer's boot menu shows Nizho twice.".into()));
    }
    let elsewhere = before.iter().filter(|e| named.iter().any(|(n, _)| *n == e.num)).any(|e| {
        others.iter().flat_map(|d| &d.partitions).any(|p| matches!((&p.part.uuid, &e.partuuid), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b)))
    });
    let more = if elsewhere { " After the install, that of the Nizho on your other disk is put back behind the new one, so the computer's boot menu shows Nizho twice. If that fails, the last page says so. The other disk is not changed." } else { "" };
    (named, Some(format!("The start option of an earlier Nizho install will be replaced.{more}")))
}

/// An entry that was deleted, and where its partition is now.
pub struct Lost {
    pub entry: BootEntry,
    pub disk: String,
    pub part: String,
}

/// The entries bootupd deleted that start from a disk other than the one just installed to.
/// `lsblk` is the output of `lsblk -rpno PATH,PKNAME,PARTN,PARTUUID`. Pure.
pub fn lost_entries(before: &[BootEntry], after: &[BootEntry], replaced: &[(String, String)], lsblk: &str, installed_to: &str) -> Vec<Lost> {
    let mut lost: Vec<Lost> = before
        .iter()
        .filter(|b| replaced.iter().any(|(n, _)| *n == b.num) && b.path.is_some() && !after.iter().any(|a| same_target(a, b)))
        .filter_map(|b| {
            let [_, disk, part, _] = lsblk
                .lines()
                .filter_map(|l| <[&str; 4]>::try_from(l.split_whitespace().collect::<Vec<_>>()).ok())
                .find(|r| b.partuuid.as_deref().is_some_and(|u| u.eq_ignore_ascii_case(r[3])))?;
            (disk != installed_to).then(|| Lost { entry: b.clone(), disk: disk.into(), part: part.into() })
        })
        .collect();
    // Two identical old entries are one start option: it is made again once.
    let mut seen: Vec<BootEntry> = Vec::new();
    lost.retain(|l| !seen.iter().any(|s| same_target(s, &l.entry)) && { seen.push(l.entry.clone()); true });
    lost
}

/// `lsblk` with every partition that is connected now: its disk, number and id.
pub const PARTITION_IDS: &[&str] = &["-rpno", "PATH,PKNAME,PARTN,PARTUUID"];

/// bootupd also deletes the entry of a Nizho whose disk is not connected, and then there is nothing to make it
/// again from. Said before the install; nothing when the connected partitions (`lsblk`) are not known. Pure.
fn not_connected(replaced: &[(String, String)], before: &[BootEntry], lsblk: Option<&str>) -> Option<String> {
    let lsblk = lsblk?;
    let mut away: Vec<&BootEntry> = Vec::new();
    for e in before.iter().filter(|e| e.path.is_some() && replaced.iter().any(|(n, _)| *n == e.num)) {
        let Some(id) = &e.partuuid else { continue };
        let here = lsblk.lines().any(|l| l.split_whitespace().last().is_some_and(|i| i.eq_ignore_ascii_case(id)));
        if !here && !away.iter().any(|a| same_target(a, e)) {
            away.push(e);
        }
    }
    match away.len() {
        0 => None,
        1 => Some("The start option of an earlier Nizho install can't be put back after this install, because no connected disk has the partition it starts from. If that Nizho is on a disk that is not connected now, connect the disk later and try picking it in the computer's boot menu.".into()),
        n => Some(format!("{n} start options of earlier Nizho installs can't be put back after this install, because no connected disk has the partitions they start from. If such a Nizho is on a disk that is not connected now, connect the disk later and try picking it in the computer's boot menu.")),
    }
}

pub fn same_target(a: &BootEntry, b: &BootEntry) -> bool {
    a.label == b.label
        && a.partuuid == b.partuuid
        && a.path.as_deref().map(str::to_ascii_lowercase) == b.path.as_deref().map(str::to_ascii_lowercase)
}

/// The number of `entry` in the list as it is now. Pure.
pub fn number_now(now: &[BootEntry], entry: &BootEntry) -> Option<String> {
    now.iter().find(|a| same_target(a, entry)).map(|a| a.num.clone())
}

/// The start order with `ours` first, or last when the install did not finish, and every entry that was put back (old number, new number) in
/// front of what it was in front of before. None when there is nothing to write. Pure.
pub fn order_with(now: Option<&str>, before: Option<&str>, ours: Option<&str>, finished: bool, put_back: &[(String, String)]) -> Option<String> {
    let split = |o: &str| o.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect::<Vec<_>>();
    let (mut order, before) = (split(now?), split(before?));
    let mut changed = false;
    for (old, new) in put_back {
        // Two old numbers of one start option have one new number, which is in the order once.
        let Some(at) = before.iter().position(|n| n == old).filter(|_| !order.contains(new)) else { continue };
        let place = before[at + 1..].iter().filter(|n| Some(n.as_str()) != ours).find_map(|n| order.iter().position(|o| o == n));
        order.insert(place.unwrap_or(order.len()), new.clone());
        changed = true;
    }
    if let Some(ours) = ours {
        order.retain(|n| n != ours);
        order.insert(if finished { 0 } else { order.len() }, ours.to_string());
    }
    changed.then(|| order.join(","))
}

/// Checks the firmware boot entries after an install: every entry that was there before (and was
/// not meant to be replaced) is still there, pointing at the same place; and there is an entry
/// named `entry_label` on the EFI partition Nizho installed its loader to. Others with that name
/// may be there too: a Nizho installed earlier, for example on another disk. Entries are
/// matched by label, partition and path, not by number: firmware may renumber. Returns a log line.
pub fn firmware_check(
    before: &[BootEntry],
    after: &[BootEntry],
    after_order: Option<&str>,
    replaced: &[(String, String)],
    entry_label: &str,
    esp_partuuid: &str,
) -> Result<String, String> {
    let mut kept = 0;
    for b in before.iter().filter(|b| !replaced.iter().any(|(n, _)| *n == b.num)) {
        if !after.iter().any(|a| same_target(a, b)) {
            return Err(format!("The firmware boot entry \"{}\" (Boot{}) is missing after the install.", b.label, b.num));
        }
        kept += 1;
    }
    if !after.iter().any(|a| a.label == entry_label) {
        return Err(format!("There is no firmware boot entry named \"{entry_label}\"."));
    }
    let Some(ours) = our_entry(after, after_order, entry_label, esp_partuuid) else {
        return Err(format!("No firmware boot entry \"{entry_label}\" starts from the EFI partition Nizho installed to."));
    };
    let twins = after.iter().filter(|a| a.label == entry_label).count() - 1;
    Ok(format!(
        "firmware: {kept} earlier entries kept, \"{entry_label}\" is Boot{} ({twins} more with this name); BootOrder {}",
        ours.num,
        after_order.unwrap_or("(not shown)")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(json: &str) -> Vec<Row> {
        serde_json::from_str(json).unwrap()
    }
    fn vfree(r: &[Row]) -> Result<(), String> {
        let t = disk::parse_sfdisk(include_str!("../tests/fixtures/sfdisk-windows-free.json")).unwrap();
        let gap = disk::gaps(&t).into_iter().max_by_key(|g| g.size).unwrap();
        let sh = EspChoice::Shared { node: "/dev/vdb1".into(), free_bytes: 1 };
        validate(Mode::Free, r, &t.partitions, 512, Some(&sh), Some(&gap))
    }
    const SPIKE: &str = include_str!("../tests/fixtures/repart-windows-free.json");

    #[test]
    fn spike_plan_is_valid() {
        assert!(vfree(&rows(SPIKE)).is_ok());
    }

    #[test]
    fn reused_partition_is_refused() {
        let mut r = rows(SPIKE);
        r[1].activity = "unchanged".into(); // another Linux root matched our definition
        let e = vfree(&r).unwrap_err();
        assert!(e.contains("another Linux"), "{e}");
    }

    #[test]
    fn changed_windows_partition_is_refused() {
        let mut r = rows(SPIKE);
        r[4].activity = "resize".into();
        assert!(vfree(&r).is_err());
    }

    #[test]
    fn overlap_is_refused() {
        let mut r = rows(SPIKE);
        r[0].offset = Some(567296 * 512 + (1 << 20)); // inside the Windows data partition
        let e = vfree(&r).unwrap_err();
        assert!(e.contains("overlap"), "{e}");
    }

    #[test]
    fn erase_must_keep_nothing() {
        assert!(validate(Mode::Erase, &rows(SPIKE), &[], 512, None, None).is_err());
        let ours: Vec<Row> = rows(SPIKE).into_iter().filter(|r| r.file.is_some()).collect();
        assert!(validate(Mode::Erase, &ours, &[], 512, None, None).is_ok());
    }

    fn blank_disk() -> Disk {
        let mut d: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        d.partitions.clear();
        d.gaps.clear();
        d.table = None;
        d.has_windows = false;
        d.fingerprint = None;
        d.size_bytes = 100 * GIB;
        d.fs = None;
        d
    }

    #[test]
    fn mac_partition_map_is_data_not_an_empty_disk() {
        let mut d = blank_disk();
        d.fs = disk::combine_signature(None, None, Some("mac"), Ok(include_str!("../tests/fixtures/wipefs-mac.json").to_string()));
        assert_eq!(d.fs.as_deref(), Some("mac"));
        let e = check_mode(&d, Mode::Empty, "fedora").unwrap_err();
        assert!(e.contains("an Apple partition map that the installer cannot read") && e.contains("erase this one"), "{e}");
        assert!(check_mode(&d, Mode::Erase, "fedora").is_ok());
        // lsblk alone (the probe printed nothing) is enough too
        assert_eq!(disk::combine_signature(None, None, Some("mac"), Ok(String::new())).as_deref(), Some("mac"));
    }

    #[test]
    fn wording_follows_the_kind_of_signature() {
        assert_eq!(empty_refusal("ext4"), "This disk holds data (an ext4 file system) without a partition table. Pick another disk, or erase this one if nothing on it is needed.");
        assert_eq!(erase_review_line("ext4"), "Erases everything on this disk: it holds data (an ext4 file system) without a partition table.");
        assert_eq!(empty_refusal("mac"), "This disk has an Apple partition map that the installer cannot read. Pick another disk, or erase this one if nothing on it is needed.");
        assert_eq!(erase_review_line("mac"), "Erases everything on this disk, including an Apple partition map.");
        assert_eq!(erase_review_line("PMBR"), "Erases everything on this disk, including a GPT partition table.");
        assert_eq!(empty_refusal("PMBR"), "This disk has a GPT partition table that the installer cannot read. Pick another disk, or erase this one if nothing on it is needed.");
        assert_eq!(signature_name("sgi"), "an SGI partition table");
        assert_eq!(signature_name("aix"), "an AIX partition table");
        assert_eq!(signature_name("bsd"), "a BSD disklabel");
        assert_eq!(empty_refusal("iso9660"), "This disk holds data (a signature of type iso9660) without a partition table. Pick another disk, or erase this one if nothing on it is needed.");
        assert_eq!(signature_name("dos"), "an MBR partition table");
        assert_eq!(signature_name("gpt"), "a GPT partition table");
        assert_eq!(signature_name("atari"), "an Atari partition table");
        assert_eq!(signature_name("sun"), "a Sun partition table");
        assert_eq!(empty_refusal("unreadable"), "The installer could not read what is on this disk, so it is not offered as empty. Pick another disk, or erase this one if nothing on it is needed.");
        assert_eq!(erase_review_line("unreadable"), "Erases everything on this disk. What is on it could not be read.");
    }

    #[test]
    fn nothing_found_is_an_empty_disk() {
        for out in ["", "  \n", "{\"signatures\": []}"] {
            let mut d = blank_disk();
            d.fs = disk::combine_signature(None, None, None, Ok(out.to_string()));
            assert!(d.fs.is_none(), "{out:?}");
            assert!(check_mode(&d, Mode::Empty, "fedora").is_ok());
        }
    }

    #[test]
    fn a_failed_probe_counts_as_data() {
        let mut d = blank_disk();
        for probe in [Err("could not start wipefs".to_string()), Ok("not json".to_string())] {
            d.fs = disk::combine_signature(None, None, None, probe);
            assert_eq!(d.fs.as_deref(), Some("unreadable"));
            let e = check_mode(&d, Mode::Empty, "fedora").unwrap_err();
            assert!(e.starts_with("The installer could not read what is on this disk, so it is not offered as empty."), "{e}");
            assert!(check_mode(&d, Mode::Erase, "fedora").is_ok());
        }
    }

    #[test]
    fn signature_only_disk_gets_the_deleted_warning() {
        let d = blank_disk();
        assert_eq!(erase_warning(&d, Mode::Erase), None);
        let mut d = blank_disk();
        d.fs = Some("mac".into());
        assert_eq!(erase_warning(&d, Mode::Erase).as_deref(), Some("Everything on this disk is deleted."));
        assert_eq!(erase_warning(&d, Mode::Empty), None);
        // A disk of files from Windows is not Windows.
        d.has_windows = true;
        assert!(erase_warning(&d, Mode::Erase).unwrap().starts_with("Windows is on this disk"));
        d.esps.clear();
        assert_eq!(erase_warning(&d, Mode::Erase).as_deref(), Some("Windows files are on this disk. Erasing deletes them."));
    }

    #[test]
    fn whole_disk_signature_is_not_an_empty_disk() {
        let fed = "fedora";
        let mut d: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        d.partitions.clear();
        d.gaps.clear();
        d.table = None;
        d.has_windows = false;
        d.size_bytes = 100 * GIB;
        // A truly blank disk is allowed.
        d.fs = None;
        assert!(check_mode(&d, Mode::Empty, fed).is_ok());
        d.fs = Some(String::new());
        assert!(check_mode(&d, Mode::Empty, fed).is_ok());
        // ext4 without partitions: refused, named, and Erase stays allowed.
        d.fs = Some("ext4".into());
        let e = check_mode(&d, Mode::Empty, fed).unwrap_err();
        assert!(e.contains("an ext4 file system") && e.contains("erase this one"), "{e}");
        assert!(check_mode(&d, Mode::Erase, fed).is_ok());
        for (fs, name) in [("crypto_LUKS", "LUKS"), ("LVM2_member", "LVM"), ("linux_raid_member", "RAID")] {
            d.fs = Some(fs.into());
            let e = check_mode(&d, Mode::Empty, fed).unwrap_err();
            assert!(e.contains(name), "{e}");
            assert!(check_mode(&d, Mode::Erase, fed).is_ok());
        }
        // The erase review names what is lost instead of "0 partition(s)".
        d.fs = Some("ext4".into());
        let review = review_for(&d, Mode::Erase, false, &[], None);
        assert!(review.iter().any(|l| l.starts_with("Erases") && l.contains("ext4")), "{review:?}");
        // The existing partition case is unchanged.
        let mut w: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        w.fs = None;
        assert!(check_mode(&w, Mode::Empty, fed).unwrap_err().contains("has partitions"));
    }

    #[test]
    fn modes_follow_the_disk() {
        let mut d: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        // The fixture's free area is 34.7 GiB: below the minimum.
        let fed = "fedora";
        assert!(check_mode(&d, Mode::Free, fed).unwrap_err().contains("Disk Management"));
        d.gaps[0].size = 50 * GIB;
        assert!(check_mode(&d, Mode::Free, fed).is_ok());
        assert!(check_mode(&d, Mode::Empty, fed).is_err());
        assert!(check_mode(&d, Mode::Erase, fed).is_ok());
        // A full ESP is refused when the free area cannot also hold a new ESP of our own.
        d.esps[0].free_bytes = 5 * MIB;
        d.gaps[0].size = MIN_FREE + 100 * MIB;
        assert!(check_mode(&d, Mode::Free, fed).unwrap_err().contains("EFI system partition"));
        // With room for a new ESP it is allowed.
        d.gaps[0].size = 50 * GIB;
        assert!(check_mode(&d, Mode::Free, fed).is_ok());
        d.esps[0].free_bytes = 200 * MIB;
        d.gaps.clear();
        assert!(check_mode(&d, Mode::Free, fed).unwrap_err().contains("Disk Management"));
        d.in_use = true;
        assert!(check_mode(&d, Mode::Erase, fed).is_err());
    }

    #[test]
    fn a_disk_that_is_lvm_or_raid_as_a_whole_can_only_be_erased() {
        let mut d: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        d.gaps[0].size = 50 * GIB;
        assert_eq!((check_mode(&d, Mode::Free, "fedora"), other_disks_note(&d)), (Ok(()), None));
        // One disk of a mirror: Windows and the free area can be seen, but the set's other disk has them too.
        d.fs = Some("isw_raid_member".into());
        assert!(check_mode(&d, Mode::Free, "fedora").unwrap_err().starts_with("This disk is part of a RAID set"));
        assert_eq!(check_mode(&d, Mode::Erase, "fedora"), Ok(()));
        (d.partitions, d.table) = (vec![], None);
        for (fs, note) in [("LVM2_member", "LVM volumes"), ("linux_raid_member", "RAID set")] {
            d.fs = Some(fs.into());
            assert!(check_mode(&d, Mode::Empty, "fedora").unwrap_err().starts_with(&format!("This disk holds data ({})", signature_name(fs))));
            assert_eq!(check_mode(&d, Mode::Erase, "fedora"), Ok(()));
            assert!(other_disks_note(&d).unwrap().contains(note));
            assert!(review_for(&d, Mode::Erase, true, &[], None).iter().any(|l| l.contains(&format!("it holds data ({})", signature_name(fs)))));
        }
        d.fs = None;
        assert_eq!(check_mode(&d, Mode::Empty, "fedora"), Ok(()));
        // In a partition it is named too.
        let mut d = disk_with("win512", Some("linux_raid_member"));
        assert!(other_disks_note(&d).unwrap().contains("RAID set"));
        d.partitions.clear();
        assert_eq!(other_disks_note(&d), None);
    }

    fn choice(layout: &str) -> Result<EspChoice, String> {
        choose_esp(&disk::testfx::esps(layout), disk::testfx::largest_gap(layout), "fedora")
    }
    fn shared(node: &str, r: &Result<EspChoice, String>) {
        match r {
            Ok(EspChoice::Shared { node: n, .. }) => assert_eq!(n, node),
            other => panic!("expected Shared {node}, got {other:?}"),
        }
    }
    fn new(r: &Result<EspChoice, String>) {
        assert_eq!(*r, Ok(EspChoice::New { size: NEW_ESP_SIZE }));
    }

    #[test]
    fn choose_esp_layouts() {
        new(&choice("hp100"));
        new(&choice("hp100-endgap"));
        shared("/dev/vda1", &choice("small100-room"));
        shared("/dev/vda1", &choice("win260"));
        shared("/dev/vda1", &choice("win512"));
        shared("/dev/vda1", &choice("win-last"));
        new(&choice("two-esp"));
        shared("/dev/vda1", &choice("two-esp-roomy"));
    }

    #[test]
    fn choose_esp_refuses_when_nothing_fits() {
        let e = choose_esp(&disk::testfx::esps("hp100"), 10 * GIB, "fedora").unwrap_err();
        assert!(e.contains("EFI") && e.contains("free area"), "{e}");
        assert!(e.contains("/dev/vda1") && e.contains("30") && e.contains("10.0") && e.contains("40.5"), "{e}");
    }

    #[test]
    fn choose_esp_avoids_a_vendor_clash() {
        let mut v = disk::testfx::esps("small100-room");
        v[0].other_systems.push("Fedora".into());
        new(&choose_esp(&v, disk::testfx::largest_gap("small100-room"), "fedora"));
    }

    #[test]
    fn choose_esp_with_no_esp_makes_one_or_refuses() {
        new(&choose_esp(&[], 50 * GIB, "fedora"));
        assert!(choose_esp(&[], 10 * GIB, "fedora").unwrap_err().contains("no EFI"));
    }

    #[test]
    fn choose_esp_never_picks_a_non_windows_esp() {
        // two-esp: the empty second ESP has room, but the Windows one is the candidate.
        let v = disk::testfx::esps("two-esp");
        assert!(v[1].free_bytes > MIN_ESP_FREE);
        assert!(!matches!(choose_esp(&v, 10 * GIB, "fedora"), Ok(EspChoice::Shared { .. })));
    }

    // The files as they were before definitions() existed, copied as literals.
    const OLD_ESP: &str = "[Partition]\nType=esp\nLabel=EFI System Partition\nFormat=vfat\nSizeMinBytes=629145600\nSizeMaxBytes=629145600\n";
    const OLD_BOOT: &str = "[Partition]\nType=linux-generic\nLabel=nizho-boot\nFormat=xfs\nSizeMinBytes=2147483648\nSizeMaxBytes=2147483648\n";
    fn old_root(enc: &str, min: u64) -> String {
        format!("[Partition]\nType=root\nLabel=nizho-root\nFormat=xfs\nEncrypt={enc}\nSizeMinBytes={min}\n")
    }
    fn names(f: &[(String, String)]) -> Vec<&str> {
        f.iter().map(|(n, _)| n.as_str()).collect()
    }
    fn parts(layout: &str) -> Vec<Partition> {
        disk::parse_sfdisk(disk::testfx::raw(layout).1).unwrap().partitions
    }
    fn sector(layout: &str) -> u64 {
        disk::parse_sfdisk(disk::testfx::raw(layout).1).unwrap().sector()
    }

    #[test]
    fn a_second_plan_in_between_does_not_change_the_first_ones_definitions() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("nizho-defs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = |d: &OwnDir| std::fs::read_to_string(d.path().join("20-root.conf")).unwrap();
        // The confirmed plan: erase, encrypted.
        let first = own_dir_in(&base).unwrap();
        write_definitions(first.path(), Mode::Erase, true, 111, None, &[], 512).unwrap();
        let confirmed = root(&first);
        assert!(confirmed.contains("Encrypt=key-file") && confirmed.contains("SizeMinBytes=111"));
        // Another plan runs before the first one is carried out: not encrypted, another size.
        let second = own_dir_in(&base).unwrap();
        write_definitions(second.path(), Mode::Empty, false, 222, None, &[], 512).unwrap();
        assert_ne!(first.path(), second.path(), "two runs share one folder");
        assert_eq!(root(&first), confirmed, "the second plan changed the first one's definitions");
        assert!(root(&second).contains("Encrypt=off"));
        for d in [&first, &second] {
            assert_eq!(std::fs::metadata(d.path()).unwrap().permissions().mode() & 0o777, 0o700);
        }
        // Each folder goes with its run, and only that one.
        let gone = second.path().to_path_buf();
        drop(second);
        assert!(!gone.exists() && first.path().is_dir());
        drop(first);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn definitions_empty_and_erase_are_unchanged() {
        for m in [Mode::Empty, Mode::Erase] {
            let f = definitions(m, true, 20 * GIB, None, &[], 512).unwrap();
            assert_eq!(names(&f), ["00-esp.conf", "10-boot.conf", "20-root.conf"]);
            assert_eq!(f[0].1, OLD_ESP);
            assert_eq!(f[1].1, OLD_BOOT);
            assert_eq!(f[2].1, old_root("key-file", 20 * GIB));
        }
        let f = definitions(Mode::Erase, false, 20 * GIB, None, &[], 512).unwrap();
        assert_eq!(f[2].1, old_root("off", 20 * GIB));
    }

    #[test]
    fn definitions_shared_has_no_esp_file() {
        let sh = EspChoice::Shared { node: "/dev/vda1".into(), free_bytes: 1 };
        let f = definitions(Mode::Free, true, 123, Some(&sh), &parts("win260"), 512).unwrap();
        assert_eq!(names(&f), ["10-boot.conf", "20-root.conf"]);
        assert_eq!(f[0].1, OLD_BOOT);
        assert_eq!(f[1].1, old_root("key-file", 123));
        assert!(definitions(Mode::Free, true, 123, None, &[], 512).is_err());
    }

    #[test]
    fn definitions_new_keeps_the_hp_esp() {
        let new = EspChoice::New { size: NEW_ESP_SIZE };
        let f = definitions(Mode::Free, true, 123, Some(&new), &parts("hp100"), 512).unwrap();
        assert_eq!(names(&f), ["00-keep-esp-01.conf", "10-boot.conf", "20-root.conf", "30-esp.conf"]);
        assert_eq!(f[0].1, "[Partition]\nType=esp\nLabel=EFI System Partition\nSizeMinBytes=104857600\nSizeMaxBytes=104857600\n");
        assert_eq!(f[3].1, "[Partition]\nType=esp\nLabel=nizho-esp\nFormat=vfat\nSizeMinBytes=536870912\nSizeMaxBytes=536870912\n");
        assert_eq!(f[1].1, OLD_BOOT);
    }

    #[test]
    fn definitions_new_keeps_both_esps_and_the_unnamed_one() {
        let new = EspChoice::New { size: NEW_ESP_SIZE };
        let f = definitions(Mode::Free, true, 123, Some(&new), &parts("two-esp"), 512).unwrap();
        assert_eq!(names(&f), ["00-keep-esp-01.conf", "00-keep-esp-02.conf", "10-boot.conf", "20-root.conf", "30-esp.conf"]);
        assert!(f[0].1.contains("Label=EFI System Partition\n"));
        assert!(f[1].1.contains("\nLabel=\nSizeMinBytes=272629760\n"), "{}", f[1].1);
    }

    #[test]
    fn label_rules() {
        assert_eq!(label_value(None).unwrap(), label_value(Some("")).unwrap());
        assert_eq!(label_value(None).unwrap(), "");
        assert_eq!(label_value(Some("50%")).unwrap(), "50%%");
        assert!(label_value(Some(" x")).is_err());
        assert!(label_value(Some("x ")).is_err());
        assert!(label_value(Some("a\tb")).is_err());
        assert!(label_value(Some(&"x".repeat(36))).is_ok());
        assert!(label_value(Some(&"x".repeat(37))).is_err());
        assert!(label_value(Some(&"é".repeat(36))).is_ok());
    }

    #[test]
    fn root_min_follows_the_esp_choice() {
        let new = EspChoice::New { size: NEW_ESP_SIZE };
        let sh = EspChoice::Shared { node: "x".into(), free_bytes: 1 };
        assert_eq!(root_min_gap(Mode::Free, 60 * GIB, Some(&sh)), 60 * GIB - (BOOT_SIZE + 64 * MIB));
        assert_eq!(root_min_gap(Mode::Free, 60 * GIB, Some(&new)), 60 * GIB - (NEW_ESP_SIZE + BOOT_SIZE + 64 * MIB));
        assert_eq!(root_min_gap(Mode::Free, 10 * GIB, Some(&new)), 20 * GIB);
        assert_eq!(root_min_gap(Mode::Erase, 60 * GIB, None), 20 * GIB);
    }

    #[test]
    fn refusal_text() {
        let e = choose_esp(&disk::testfx::esps("hp100"), 10 * GIB, "fedora").unwrap_err();
        assert_eq!(
            e,
            "The EFI system partition /dev/vda1 has 4 MB free; Nizho needs 30 MB there. The largest free area is 10.0 GB; Nizho with its own EFI partition needs a free area of 40.5 GB. Make the free area bigger, for example by shrinking a Windows drive in Disk Management."
        );
    }

    /// Writes every layout's definitions to $NIZHO_DEFS_OUT/<layout>/ for a repart check on the host.
    #[test]
    #[ignore]
    fn dump_definitions() {
        let out = std::env::var("NIZHO_DEFS_OUT").expect("set NIZHO_DEFS_OUT");
        for l in disk::testfx::LAYOUTS {
            let gap = disk::testfx::largest_gap(l);
            let choice = choose_esp(&disk::testfx::esps(l), gap, "fedora").unwrap();
            let f = definitions(Mode::Free, true, root_min_gap(Mode::Free, gap, Some(&choice)), Some(&choice), &parts(l), sector(l)).unwrap();
            let dir = format!("{out}/{l}");
            std::fs::create_dir_all(&dir).unwrap();
            for (n, b) in f {
                std::fs::write(format!("{dir}/{n}"), b).unwrap();
            }
        }
    }

    fn layout_rows(l: &str) -> Vec<Row> {
        rows(disk::testfx::repart(l))
    }
    fn vlayout(l: &str, r: &[Row]) -> Result<(), String> {
        let t = disk::parse_sfdisk(disk::testfx::raw(l).1).unwrap();
        let gap = disk::gaps(&t).into_iter().max_by_key(|g| g.size);
        let choice = choose_esp(&disk::testfx::esps(l), gap.as_ref().map(|g| g.size).unwrap_or(0), "fedora").unwrap();
        validate(Mode::Free, r, &t.partitions, t.sector(), Some(&choice), gap.as_ref())
    }

    #[test]
    fn validate_accepts_the_recorded_layouts() {
        for l in ["hp100", "small100-room", "win260", "win512", "win-last", "two-esp", "two-esp-roomy", "win260-4k", "win260-4k-full"] {
            vlayout(l, &layout_rows(l)).unwrap_or_else(|e| panic!("{l}: {e}"));
        }
    }

    #[test]
    fn a_disk_with_4096_byte_sectors_beside_windows() {
        let d = disk_with("win260-4k", Some("ntfs"));
        assert_eq!((d.sector, check_mode(&d, Mode::Free, "fedora")), (4096, Ok(())));
        // The same disk with 512-byte sectors has the same sizes in the review, and the same free area after C:.
        let small = disk_with("win260", Some("ntfs"));
        let gap = |d: &Disk| d.largest_gap().unwrap().offset;
        assert_eq!(gap(&d), gap(&small));
        let sh = choose_esp(&d.esps, d.largest_gap().unwrap().size, "fedora").unwrap();
        assert!(matches!(sh, EspChoice::Shared { .. }));
        let review = |d: &Disk, l: &str| -> Vec<String> { review_for(d, Mode::Free, true, &layout_rows(l), Some(&sh)).split_off(2) };
        assert_eq!(review(&d, "win260-4k"), review(&small, "win260"));
        assert!(review(&d, "win260-4k").last().unwrap().contains("the 24.0 GB Windows partition before it"));
        assert_eq!(review_for(&d, Mode::Erase, true, &[], None)[1], review_for(&small, Mode::Erase, true, &[], None)[1]);
        // A full EFI partition: it is kept at its own size, and Nizho makes its own, big enough for FAT32 with
        // 4096-byte clusters (65525 of them).
        let new = choose_esp(&disk::testfx::esps("win260-4k-full"), 50 * GIB, "fedora").unwrap();
        let EspChoice::New { size } = new else { panic!("{new:?}") };
        assert!(size.min(ESP_SIZE) / 4096 > 65525 + 1000);
        let f = definitions(Mode::Free, true, 123, Some(&new), &parts("win260-4k-full"), 4096).unwrap();
        assert!(f[0].1.contains("SizeMinBytes=272629760\nSizeMaxBytes=272629760\n"), "{}", f[0].1);
        // Everything repart makes is on whole sectors.
        for r in ["win260-4k", "win260-4k-full"].iter().flat_map(|l| layout_rows(l)) {
            assert_eq!((r.offset.unwrap() % 4096, r.raw_size.unwrap() % 4096), (0, 0));
        }
        // Counted in sectors of another size, the same plan is refused.
        let t = disk::parse_sfdisk(disk::testfx::raw("win260-4k").1).unwrap();
        for wrong in [512, 0, 8192] {
            assert!(validate(Mode::Free, &layout_rows("win260-4k"), &t.partitions, wrong, Some(&sh), d.largest_gap()).unwrap_err().contains("exactly as it is"));
        }
    }

    #[test]
    fn an_empty_disk_with_4096_byte_sectors() {
        let mut d = disk_of("win260-4k");
        (d.partitions, d.gaps, d.table, d.has_windows) = (Vec::new(), Vec::new(), None, false);
        assert_eq!(check_mode(&d, Mode::Empty, "fedora"), Ok(()));
        // repart 259.10 on an empty 80 GiB image, told that its sectors have 4096 bytes.
        let r = rows(include_str!("../tests/fixtures/repart-empty-4k.json"));
        assert_eq!(validate(Mode::Empty, &r, &[], d.sector, None, None), Ok(()));
        let made: Vec<(u64, u64)> = r.iter().map(|r| (r.offset.unwrap(), r.raw_size.unwrap())).collect();
        assert_eq!(made, [(MIB, ESP_SIZE), (MIB + ESP_SIZE, BOOT_SIZE), (MIB + ESP_SIZE + BOOT_SIZE, 83121647616)]);
        assert!(made.iter().all(|(a, n)| a % 4096 == 0 && n % 4096 == 0));
    }

    #[test]
    fn a_disk_with_anything_on_it_is_not_empty() {
        let mut d = disk_of("win260");
        (d.partitions, d.gaps, d.table, d.has_windows) = (Vec::new(), Vec::new(), None, false);
        assert_eq!(check_mode(&d, Mode::Empty, "fedora"), Ok(()));
        for (fs, says, review) in [("mac", "an Apple partition map that the installer cannot read", "including an Apple partition map"), ("unreadable", "could not read what is on this disk", "What is on it could not be read.")] {
            d.fs = Some(fs.into());
            assert!(check_mode(&d, Mode::Empty, "fedora").unwrap_err().contains(says));
            assert_eq!(check_mode(&d, Mode::Erase, "fedora"), Ok(()));
            assert_eq!(erase_warning(&d, Mode::Erase).as_deref(), Some("Everything on this disk is deleted."));
            assert!(review_for(&d, Mode::Erase, true, &[], None)[1].contains(review));
        }
        // Random bytes, also behind an empty table: no way to install that would write over them without a word.
        d.fs = Some(disk::UNKNOWN.into());
        for table in [None, Some("gpt")] {
            (d.table, d.gaps) = (table.map(String::from), vec![Gap { offset: MIB, size: 80 * GIB }]);
            for mode in [Mode::Empty, Mode::Free] {
                let why = check_mode(&d, mode, "fedora").expect_err("offered as empty or free");
                assert!(table.is_none() && mode == Mode::Free || why.starts_with("This disk is not empty: there is data on it that the installer does not know"), "{why}");
            }
            assert_eq!(check_mode(&d, Mode::Erase, "fedora"), Ok(()));
            assert!(erase_warning(&d, Mode::Erase).unwrap().ends_with("Erasing deletes everything on it."));
            assert_eq!(review_for(&d, Mode::Erase, true, &[], None)[1], "Erases everything on this disk. There is data on it that the installer does not know.");
        }
        // Nothing found: what was looked at is said, not that the disk is empty.
        d.fs = None;
        assert!(review_for(&d, Mode::Empty, true, &[], None)[1].starts_with("No partitions and no data were found on this disk."));
    }

    fn only_erase(d: &Disk) {
        for mode in [Mode::Free, Mode::Empty] {
            assert!(check_mode(d, mode, "fedora").unwrap_err().contains("Files may still be on the disk"));
        }
        assert_eq!(check_mode(d, Mode::Erase, "fedora"), Ok(()));
        assert!(erase_warning(d, Mode::Erase).unwrap().contains("Windows or other files may still be on the disk"));
        assert_eq!(review_for(d, Mode::Erase, true, &[], None)[1], "Erases everything on this disk. What is on it could not be read.");
    }

    /// sfdisk 2.42.2 on image files. It prints the size it was told to read with, never the one the table was made with.
    #[test]
    fn a_gpt_disk_read_with_the_wrong_sector_size_is_refused_in_every_mode() {
        let read = |json: &str| {
            let t = disk::parse_sfdisk(json).unwrap();
            let mut d = disk_of("win260");
            // As read_disk leaves it: nothing on the disk could be looked at.
            (d.sector, d.has_windows, d.esps, d.gaps) = (t.sector(), false, Vec::new(), Vec::new());
            d.table = Some(t.label.clone());
            d.partitions = t.partitions.iter().map(|p| disk::PartInfo { part: p.clone(), fs: None, fs_label: None }).collect();
            d
        };
        for (json, sector) in [
            (include_str!("../tests/fixtures/sfdisk-512-read-as-4096.json"), 4096),
            (include_str!("../tests/fixtures/sfdisk-4096-read-as-512.json"), 512),
            // The same with a hybrid MBR, which names other partitions too.
            (include_str!("../tests/fixtures/sfdisk-hybrid-read-as-4096.json"), 4096),
        ] {
            let d = read(json);
            assert_eq!((d.sector, d.table.as_deref()), (sector, Some("dos")));
            for mode in [Mode::Free, Mode::Empty, Mode::Erase] {
                let why = check_mode(&d, mode, "fedora").unwrap_err();
                assert!(why.contains("It may hold Windows") && !why.contains("convert"), "{why}");
            }
        }
        // The same when sfdisk gives no table and only lsblk or wipefs names one.
        for fs in ["PMBR", "gpt"] {
            let mut d = read(include_str!("../tests/fixtures/sfdisk-gpt-gone.json"));
            (d.table, d.partitions, d.fs) = (None, Vec::new(), Some(fs.into()));
            for mode in [Mode::Free, Mode::Empty, Mode::Erase] {
                assert!(check_mode(&d, mode, "fedora").unwrap_err().contains("It may hold Windows"));
            }
            d.gpt_gone = true;
            only_erase(&d);
        }
        // Both copies of the GPT were overwritten: sfdisk says the same as for a wrong sector size.
        let mut gone = read(include_str!("../tests/fixtures/sfdisk-gpt-gone.json"));
        assert!(check_mode(&gone, Mode::Erase, "fedora").is_err(), "nobody has looked");
        gone.gpt_gone = true;
        only_erase(&gone);
        // A hybrid MBR beside a GPT that can be read, and a disk that has only an MBR: as before.
        let mut hybrid = read(include_str!("../tests/fixtures/sfdisk-hybrid.json"));
        hybrid.fs = Some("PMBR".into());
        assert_eq!((hybrid.table.as_deref(), readable(&hybrid)), (Some("gpt"), Ok(())));
        let mut mbr = hybrid;
        mbr.table = Some("dos".into());
        mbr.partitions.iter_mut().for_each(|p| p.part.ptype = "7".into());
        assert_eq!(check_mode(&mbr, Mode::Erase, "fedora"), Ok(()));
        assert!(check_mode(&mbr, Mode::Free, "fedora").unwrap_err().contains("set up the old way (MBR)"));
    }

    #[test]
    fn sectors_of_another_size_are_refused_in_every_mode() {
        for (sector, says) in [(0, "could not be read"), (520, "sectors of 520 bytes"), (1024, "sectors of 1024 bytes"), (8192, "sectors of 8192 bytes")] {
            let mut d = disk_with("win260", Some("ntfs"));
            d.sector = sector;
            for mode in [Mode::Free, Mode::Empty, Mode::Erase] {
                assert!(check_mode(&d, mode, "fedora").unwrap_err().contains(says));
            }
        }
        // A plan that does not say it is not taken as one with 512: `apply` asks `readable` too.
        let mut plan: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        assert_eq!(readable(&serde_json::from_value(plan.clone()).unwrap()), Ok(()));
        plan.as_object_mut().unwrap().remove("sector");
        assert!(readable(&serde_json::from_value(plan).unwrap()).unwrap_err().contains("could not be read"));
    }

    #[test]
    fn a_plan_that_leaves_the_free_area_is_refused_at_the_end_of_the_disk_too() {
        // Windows without a recovery partition: the free area ends where the disk's usable part ends.
        let mut r = layout_rows("win-last");
        vlayout("win-last", &r).unwrap();
        let root = r.iter_mut().find(|r| r.label.as_deref() == Some("nizho-root")).unwrap();
        root.raw_size = root.raw_size.map(|n| n + disk::GRAIN_BYTES);
        assert!(vlayout("win-last", &r).unwrap_err().contains("put nizho-root elsewhere"));
    }

    #[test]
    fn validate_refuses_when_repart_puts_the_new_esp_elsewhere() {
        let e = vlayout("hp100-endgap", &layout_rows("hp100-endgap")).unwrap_err();
        assert!(e.contains("elsewhere") && e.contains("nizho-esp"), "{e}");
    }

    #[test]
    fn validate_refuses_mutated_plans() {
        let ok = layout_rows("hp100");
        assert!(vlayout("hp100", &ok).is_ok());
        // a placeholder's label changed
        let mut r = ok.clone();
        r[0].label = Some("Other".into());
        assert!(vlayout("hp100", &r).is_err());
        // a placeholder's size changed
        let mut r = ok.clone();
        r[0].raw_size = Some(r[0].raw_size.unwrap() - 512);
        assert!(vlayout("hp100", &r).is_err());
        // a kept row is missing
        let mut r = ok.clone();
        let i = r.iter().position(|x| x.file.is_none()).unwrap();
        r.remove(i);
        assert!(vlayout("hp100", &r).is_err());
        // a second created esp row
        let mut r = ok.clone();
        let mut extra = r[1].clone();
        extra.offset = Some(extra.offset.unwrap() + 3 * GIB);
        r.push(extra);
        assert!(vlayout("hp100", &r).is_err());
        // a created row on top of C:
        let mut r = ok.clone();
        let c = disk::parse_sfdisk(disk::testfx::raw("hp100").1).unwrap().partitions[2].start * 512;
        let boot = r.iter().position(|x| x.label.as_deref() == Some("nizho-boot")).unwrap();
        r[boot].offset = Some(c + MIB);
        assert!(vlayout("hp100", &r).unwrap_err().contains("overlap"));
        // a placeholder that repart would change
        let mut r = ok;
        r[0].activity = "resize".into();
        assert!(vlayout("hp100", &r).is_err());
    }

    #[test]
    fn placeholders_follow_table_order() {
        let mk = |node: &str, start: u64, size: u64, name: &str| Partition {
            node: node.into(),
            start,
            size,
            ptype: disk::ESP.into(),
            uuid: None,
            name: Some(name.into()),
        };
        // p2 comes earlier on the disk than p1, but is listed second: repart pairs by table order.
        let parts = [mk("/dev/vda1", 100_000, 2048, "second-on-disk"), mk("/dev/vda2", 4096, 4096, "first-on-disk")];
        let new = EspChoice::New { size: NEW_ESP_SIZE };
        let f = definitions(Mode::Free, true, 1, Some(&new), &parts, 512).unwrap();
        assert!(f[0].1.contains("Label=second-on-disk\nSizeMinBytes=1048576\n"), "{}", f[0].1);
        assert!(f[1].1.contains("Label=first-on-disk\nSizeMinBytes=2097152\n"), "{}", f[1].1);
    }

    #[test]
    fn efi_vendor_listing() {
        // images from Fedora 44 on: /usr/lib/efi/<name>/<version>/EFI/<vendor>/shimx64.efi
        assert_eq!(parse_efi_vendor("/usr/lib/efi/shim/16.1-7/EFI/fedora/shimx64.efi\n").unwrap(), "fedora");
        // older images: /usr/lib/bootupd/updates/EFI/<vendor>/shimx64.efi
        assert_eq!(parse_efi_vendor("/usr/lib/bootupd/updates/EFI/fedora/shimx64.efi\n").unwrap(), "fedora");
        // /usr/lib/efi wins when both exist, as in bootupd
        assert_eq!(
            parse_efi_vendor("/usr/lib/bootupd/updates/EFI/old/shimx64.efi\n/usr/lib/efi/shim/1/EFI/fedora/shimx64.efi\n").unwrap(),
            "fedora"
        );
        assert!(parse_efi_vendor("").is_err());
        assert!(parse_efi_vendor("/usr/lib/efi/shim/1/EFI/BOOT/shimx64.efi\n").is_err());
        assert!(parse_efi_vendor("/usr/lib/efi/shim/1/EFI/a/shimx64.efi\n/usr/lib/efi/shim/2/EFI/b/shimx64.efi\n").is_err());
        // two versions of one vendor's shim are fine; two vendors are not
        assert_eq!(
            parse_efi_vendor("/usr/lib/efi/shim/1/EFI/fedora/shimx64.efi\n/usr/lib/efi/shim/2/EFI/fedora/shimx64.efi\n").unwrap(),
            "fedora"
        );
        assert!(parse_efi_vendor("/usr/lib/efi/shim/1/EFI/fedora/shimx64.efi\n/usr/lib/efi/shim/2/EFI/redhat/shimx64.efi\n").is_err());
    }

    const REMOVE_DOC: &str = include_str!("../../docs/REMOVE-FROM-WINDOWS.md");

    #[test]
    fn remove_page_matches_what_the_installer_makes() {
        assert!(REMOVE_DOC.starts_with("# Remove Nizho from Windows\n"));
        assert!(REMOVE_DOC.contains("##")); // sections
        assert!(REMOVE_DOC_URL.ends_with("/docs/REMOVE-FROM-WINDOWS.md"));
        // every command block says it has not been run on Windows
        assert_eq!(REMOVE_DOC.matches("Status: not yet run on a real Windows installation.").count(), REMOVE_DOC.matches("```").count() / 2);
        // the partition type ids on the page are the ones repart uses
        let mut ids: Vec<String> = Vec::new();
        let b = REMOVE_DOC.as_bytes();
        let mut i = 0;
        while i + 38 <= b.len() {
            if b[i] == b'{' && b[i + 37] == b'}' && b[i + 9] == b'-' && b[i + 14] == b'-' && b[i + 19] == b'-' && b[i + 24] == b'-' {
                ids.push(REMOVE_DOC[i + 1..i + 37].to_ascii_lowercase());
                i += 38;
            } else {
                i += 1;
            }
        }
        ids.sort();
        ids.dedup();
        let mut want: Vec<String> = [disk::ESP, disk::LINUX_TYPES[0], disk::LINUX_TYPES[1]].iter().map(|g| g.to_ascii_lowercase()).collect();
        want.sort();
        assert_eq!(ids, want);
    }

    fn disk_of(layout: &str) -> Disk {
        let t = disk::parse_sfdisk(disk::testfx::raw(layout).1).unwrap();
        let mut d: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        d.partitions = t.partitions.iter().map(|p| disk::PartInfo { part: p.clone(), fs: None, fs_label: None }).collect();
        d.gaps = disk::gaps(&t);
        d.sector = t.sector();
        d
    }

    fn disk_with(layout: &str, fs: Option<&str>) -> Disk {
        let mut d = disk_of(layout);
        d.esps = disk::testfx::esps(layout);
        for p in d.partitions.iter_mut().filter(|p| p.part.ptype.eq_ignore_ascii_case(disk::MS_BASIC_DATA)) {
            p.fs = fs.map(str::to_string);
        }
        d
    }

    #[test]
    fn reclaim_note_by_the_partition_before_the_gap() {
        // NTFS: a Windows partition
        let d = disk_with("hp100", Some("ntfs"));
        assert_eq!(
            reclaim_note(&d, d.largest_gap().unwrap()),
            "If you remove Nizho later, Windows can give this space back to the 24.0 GB Windows partition before it (Disk Management, Extend Volume)."
        );
        // filesystem unknown: not called a Windows partition
        let d = disk_with("hp100", None);
        assert_eq!(
            reclaim_note(&d, d.largest_gap().unwrap()),
            "If you remove Nizho later, Windows can give this space back to the 24.0 GB partition before it (Disk Management, Extend Volume)."
        );
        // another filesystem: Extend Volume is not on offer
        let d = disk_with("hp100", Some("exfat"));
        assert!(reclaim_note(&d, d.largest_gap().unwrap()).contains("because another kind of partition sits between them"));
        let d = disk_with("two-esp", Some("ntfs"));
        assert_eq!(
            reclaim_note(&d, d.largest_gap().unwrap()),
            "If you remove Nizho later, Windows can't add this space to its drive again, because an EFI system partition sits between them. You can make a separate drive in it. This was already so before Nizho."
        );
        let mut d = disk_with("hp100", Some("ntfs"));
        d.partitions[2].part.ptype = disk::MS_RECOVERY.into();
        assert!(reclaim_note(&d, d.largest_gap().unwrap()).contains("because a Windows recovery partition sits between them"));
        for l in disk::testfx::LAYOUTS {
            let d = disk_with(l, Some("ntfs"));
            assert!(!reclaim_note(&d, d.largest_gap().unwrap()).contains("C:"));
        }
    }

    fn view(l: &str) -> String {
        let d = disk_with(l, Some("ntfs"));
        let mut c: Vec<Row> = layout_rows(l).into_iter().filter(|r| r.file.is_some() && r.activity == "create").collect();
        c.sort_by_key(|r| r.offset);
        let refs: Vec<&Row> = c.iter().collect();
        windows_view(&d, d.largest_gap().unwrap(), &refs)
    }

    #[test]
    fn windows_view_describes_disk_management() {
        assert_eq!(
            view("hp100"),
            "In Windows Disk Management, Nizho is the 2.0 GB and 57.5 GB partitions right after the 24.0 GB Windows partition, and the 512 MB EFI System Partition after them. To remove Nizho, see “Remove Nizho from Windows” (https://github.com/nizho-os/nizho/blob/main/docs/REMOVE-FROM-WINDOWS.md)."
        );
        let w = view("win260");
        assert!(w.starts_with("In Windows Disk Management, Nizho is the 2.0 GB and ") && w.contains("partitions right after the 24.0 GB Windows partition. To remove Nizho"), "{w}");
        assert!(!w.contains("EFI System Partition"), "{w}");
        // an unknown filesystem before the gap is not called a Windows partition
        let d = disk_with("win260", None);
        assert!(!windows_view(&d, d.largest_gap().unwrap(), &[]).contains("Windows partition"));
    }

    #[test]
    fn review_names_the_efi_partition_and_the_firmware_entry() {
        let new = EspChoice::New { size: NEW_ESP_SIZE };
        let d = disk_with("hp100", Some("ntfs"));
        let r = review_for(&d, Mode::Free, true, &layout_rows("hp100"), Some(&new));
        assert_eq!(r[1], "EFI partition: Nizho makes its own (512 MB) after its other partitions; Windows' EFI partition (/dev/vda1) is not changed.");
        // the reclaim note is last, after the Creates lines
        assert!(r.last().unwrap().starts_with("If you remove Nizho later"));
        assert!(r[r.len() - 2].starts_with("Creates "));
        assert!(!r.iter().any(|l| l.starts_with("Firmware boot entry")));
        let sh = choose_esp(&disk::testfx::esps("win260"), 50 * GIB, "fedora").unwrap();
        let d = disk_with("win260", Some("ntfs"));
        let r = review_for(&d, Mode::Free, true, &layout_rows("win260"), Some(&sh));
        assert_eq!(r[1], "EFI partition: shared with Windows (/dev/vda1, 253 MB free); Nizho adds about 8 MB.");
        assert!(r.iter().any(|l| l.starts_with("Creates ")));
        // placeholders are kept rows, not created ones
        assert!(r.iter().any(|l| l.contains("adds about 8 MB") && !l.starts_with("Keeps")), "{r:?}");
        assert!(!r.iter().any(|l| l.contains("adds about 8 MB") && l.ends_with(": not changed")));
        let r = review_for(&disk_with("hp100", Some("ntfs")), Mode::Free, true, &layout_rows("hp100"), Some(&new));
        assert_eq!(r.iter().filter(|l| l.starts_with("Creates ")).count(), 3);
        assert!(r.iter().any(|l| l.contains("EFI system partition for Nizho")));
        // an erase has no EFI partition line, but still the firmware line
        let r = review_for(&d, Mode::Erase, true, &[], None);
        assert!(!r.iter().any(|l| l.starts_with("EFI partition") || l.starts_with("Firmware boot entry")));
    }

    fn be(num: &str, label: &str, uuid: Option<&str>, path: Option<&str>) -> BootEntry {
        BootEntry { num: num.into(), label: label.into(), active: true, partuuid: uuid.map(str::to_string), path: path.map(str::to_string) }
    }
    const WIN: &str = "5e1a6c40-8f31-4b52-9c0d-1a2b3c4d5e6f";
    const OURS: &str = "a4a40000-0000-4000-8000-000000000106";

    fn fw_before() -> Vec<BootEntry> {
        disk::parse_efibootmgr_v(include_str!("../tests/fixtures/efibootmgr-v-windows-v18.txt")).0
    }

    #[test]
    fn firmware_check_keeps_every_earlier_entry() {
        let before = fw_before();
        let mut after = before.clone();
        after.push(be("0005", "Nizho", Some(WIN), Some("\\EFI\\fedora\\shimx64.efi")));
        // numbers may change; the case of the path does not matter
        after[1].num = "0007".into();
        after[1].path = after[1].path.as_ref().map(|p| p.to_ascii_uppercase());
        let line = firmware_check(&before, &after, Some("0005,0007"), &[], "Nizho", WIN).unwrap();
        assert!(line.contains("BootOrder 0005,0007") && line.contains("3 earlier entries kept"), "{line}");
        // the Windows entry is gone
        let mut gone = after.clone();
        gone.retain(|e| e.label != "Windows Boot Manager");
        let e = firmware_check(&before, &gone, None, &[], "Nizho", WIN).unwrap_err();
        assert!(e.contains("Windows Boot Manager"), "{e}");
        // a separate ESP was made, but our entry still points at Windows' one
        assert!(firmware_check(&before, &after, None, &[], "Nizho", OURS).is_err());
        assert!(firmware_check(&before, &before, None, &[], "Nizho", WIN).is_err());
    }

    #[test]
    fn windows_on_another_disk_is_found_and_said() {
        let win: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        assert!(win.esps[0].has_windows_boot && !win.removable);
        let mut other = win.clone();
        (other.path, other.model) = ("/dev/nvme1n1".into(), Some("Second SSD".into()));
        let mut blank = blank_disk();
        blank.esps.clear();
        // Windows on the disk Nizho goes to: as before.
        assert_eq!(windows_menu(&win, Mode::Free, &[&blank]), (true, None));
        // No Windows anywhere, and Windows only on the disk that is erased.
        assert_eq!(windows_menu(&blank, Mode::Empty, &[]), (false, None));
        assert_eq!(windows_menu(&win, Mode::Erase, &[&blank]), (false, None));
        // On another disk, whatever happens to this one.
        for (d, mode) in [(&blank, Mode::Empty), (&win, Mode::Erase)] {
            let (menu, note) = windows_menu(d, mode, &[&other]);
            let note = note.unwrap();
            assert!(menu && note.contains("another disk (Second SSD, ") && note.contains("is not changed"), "{note}");
        }
        // On both.
        let (menu, note) = windows_menu(&win, Mode::Free, &[&other]);
        assert!(menu && note.unwrap().contains("more than one disk"));
        // Windows files without a boot manager (an old install, or a disk of files): no promise.
        let mut files = other.clone();
        files.esps.clear();
        let (menu, note) = windows_menu(&blank, Mode::Empty, &[&files]);
        assert!(!menu && note.unwrap().contains("nothing there that the Nizho menu can start"));
        // A stick is taken out again.
        let mut usb = other.clone();
        usb.transport = Some("usb".into());
        assert_eq!(windows_menu(&blank, Mode::Empty, &[&usb]), (false, None));
    }

    #[test]
    fn a_second_nizho_entry_is_not_a_fault() {
        let shim = Some("\\EFI\\fedora\\shimx64.efi");
        // An earlier Nizho on another disk; this install made its own EFI partition and entry.
        let mut before = fw_before();
        before.push(be("0009", "Nizho", Some(WIN), shim));
        let mut after = before.clone();
        after.push(be("0004", "Nizho", Some(OURS), shim));
        let line = firmware_check(&before, &after, Some("0004,0009"), &[], "Nizho", OURS).unwrap();
        assert!(line.contains("\"Nizho\" is Boot0004") && line.contains("4 earlier entries kept"), "{line}");
        // The earlier one is still not allowed to go, and one of this disk has to be there.
        let gone: Vec<BootEntry> = after.iter().filter(|e| e.num != "0009").cloned().collect();
        assert!(firmware_check(&before, &gone, None, &[], "Nizho", OURS).is_err());
        assert!(firmware_check(&before, &before, None, &[], "Nizho", OURS).is_err());
        // Two of this disk: the one the firmware tries first.
        after.push(be("0002", "Nizho", Some(OURS), shim));
        assert_eq!(our_entry(&after, Some("0002,0004,0009"), "Nizho", OURS).unwrap().num, "0002");
        assert_eq!(our_entry(&after, Some("0004,0009"), "Nizho", OURS).unwrap().num, "0004");
        assert_eq!(our_entry(&after, None, "Nizho", &OURS.to_ascii_uppercase()).unwrap().num, "0004");
    }

    #[test]
    fn what_happens_to_an_earlier_entry_is_said() {
        let win: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        let id = win.partitions[0].part.uuid.clone().unwrap();
        let named = vec![("0009".to_string(), "Nizho".to_string())];
        let before = [be("0009", "Nizho", Some(&id.to_ascii_lowercase()), None)];
        assert_eq!(earlier_entries(vec![], false, &before, &[&win]), (vec![], None));
        let (gone, note) = earlier_entries(named.clone(), true, &before, &[&win]);
        assert!(gone.is_empty() && note.unwrap().contains("It stays"));
        let (gone, note) = earlier_entries(named.clone(), false, &before, &[&win]);
        assert!(gone == named && note.unwrap().contains("put back behind the new one"));
        assert_eq!(earlier_entries(named, false, &before, &[]).1.unwrap(), "The start option of an earlier Nizho install will be replaced.");
    }

    const FAR: &str = "0f2b1a7c-0000-4000-8000-00000000beef";
    const LSBLK: &str = "/dev/sdb  \n/dev/sdb2 /dev/sdb 2 0F2B1A7C-0000-4000-8000-00000000BEEF\n/dev/vda1 /dev/vda 1 11111111-1111-1111-1111-111111111111\n";

    #[test]
    fn only_the_deleted_entry_of_another_disk_is_put_back() {
        let shim = Some("\\EFI\\fedora\\shimx64.efi");
        let far = be("0003", "Nizho", Some(FAR), shim);
        let replaced = vec![("0003".to_string(), "Nizho".to_string())];
        let lost = |before: &[BootEntry], after: &[BootEntry], replaced: &[(String, String)], disk: &str| {
            lost_entries(before, after, replaced, LSBLK, disk).into_iter().map(|l| (l.entry.num, l.disk, l.part)).collect::<Vec<_>>()
        };
        assert_eq!(lost(&[far.clone()], &[], &replaced, "/dev/vda"), [("0003".to_string(), "/dev/sdb".to_string(), "2".to_string())]);
        // It is still there, it was not one to replace, it is of the disk just installed to, or its partition is gone.
        assert!(lost(&[far.clone()], &[far.clone()], &replaced, "/dev/vda").is_empty());
        assert!(lost(&[far.clone()], &[], &[], "/dev/vda").is_empty());
        assert!(lost(&[far.clone()], &[], &replaced, "/dev/sdb").is_empty());
        assert!(lost(&[be("0003", "Nizho", Some("dead"), shim)], &[], &replaced, "/dev/vda").is_empty());
        assert!(lost(&[be("0003", "Nizho", Some(FAR), None)], &[], &replaced, "/dev/vda").is_empty());
    }

    /// Its entry is deleted too, and nothing can put it back.
    #[test]
    fn an_entry_of_a_disk_that_is_not_connected_is_said() {
        let path = Some("\\EFI\\fedora\\shimx64.efi");
        let named = |n: &[&str]| n.iter().map(|n| (n.to_string(), "Nizho".to_string())).collect::<Vec<_>>();
        let (away, here) = (be("0003", "Nizho", Some("dead"), path), be("0005", "Nizho", Some(FAR), path));
        let one = not_connected(&named(&["0003", "0005"]), &[away.clone(), here.clone()], Some(LSBLK)).unwrap();
        assert_eq!(one, "The start option of an earlier Nizho install can't be put back after this install, because no connected disk has the partition it starts from. If that Nizho is on a disk that is not connected now, connect the disk later and try picking it in the computer's boot menu.");
        // The same entry twice is one Nizho.
        let twice = BootEntry { num: "0007".into(), ..away.clone() };
        assert_eq!(not_connected(&named(&["0003", "0007"]), &[away.clone(), twice], Some(LSBLK)).as_deref(), Some(one.as_str()));
        let two = not_connected(&named(&["0003", "0006"]), &[away.clone(), be("0006", "Nizho", Some("beef"), path)], Some(LSBLK)).unwrap();
        assert!(two.starts_with("2 start options of earlier Nizho installs can't be put back after this install, because no connected disk has the partitions they start from. If such a Nizho"), "{two}");
        // It is connected, the entry is not of a disk, the partitions could not be read, or it is not deleted.
        assert_eq!(not_connected(&named(&["0005"]), &[here], Some(LSBLK)), None);
        assert_eq!(not_connected(&named(&["0003"]), &[be("0003", "Nizho", None, path)], Some(LSBLK)), None);
        assert_eq!(not_connected(&named(&["0003"]), &[away.clone()], None), None);
        assert_eq!(not_connected(&[], &[away], Some(LSBLK)), None);
    }

    #[test]
    fn the_new_entry_is_first_and_the_others_keep_their_order() {
        let put = [("0003".to_string(), "0007".to_string())];
        // Before: old Nizho, Windows, stick. The old one goes back to its place, behind the new one.
        assert_eq!(order_with(Some("0004,0000,0001"), Some("0003,0000,0001"), Some("0004"), true, &put).as_deref(), Some("0004,0007,0000,0001"));
        assert_eq!(order_with(Some("0000,0004,0001"), Some("0000,0003,0001"), Some("0004"), true, &put).as_deref(), Some("0004,0000,0007,0001"));
        assert_eq!(order_with(Some("0004,0000"), Some("0000,0003"), Some("0004"), true, &put).as_deref(), Some("0004,0000,0007"));
        // Not finished: every system that was there is where it was, and the new one is last.
        assert_eq!(order_with(Some("0004,0000,0001"), Some("0003,0000,0001"), Some("0004"), false, &put).as_deref(), Some("0007,0000,0001,0004"));
        assert_eq!(order_with(Some("0004,0000"), Some("0000,0003"), Some("0004"), false, &put).as_deref(), Some("0000,0007,0004"));
        // The new entry got the old number: that number says nothing about the place any more.
        assert_eq!(order_with(Some("0003,0000"), Some("0003,0000"), Some("0003"), true, &put).as_deref(), Some("0003,0007,0000"));
        // It was not in the order before: it is not put into it. No order known: none is written.
        assert_eq!(order_with(Some("0004,0000"), Some("0000"), Some("0004"), true, &put), None);
        assert_eq!(order_with(None, Some("0003,0000"), Some("0004"), true, &put), None);
    }

    #[test]
    fn firmware_check_allows_replacing_an_earlier_nizho_entry() {
        let mut before = fw_before();
        before.push(be("0009", "Nizho", Some(WIN), Some("\\EFI\\fedora\\shimx64.efi")));
        let mut after = fw_before();
        after.push(be("0004", "Nizho", Some(OURS), Some("\\EFI\\fedora\\shimx64.efi")));
        let replaced = [("0009".to_string(), "Nizho".to_string())];
        assert!(firmware_check(&before, &after, None, &replaced, "Nizho", OURS).is_ok());
        // without saying it is replaced, its absence is an error
        assert!(firmware_check(&before, &after, None, &[], "Nizho", OURS).is_err());
    }

    fn created_order(l: &str) -> Vec<String> {
        let mut c: Vec<Row> = layout_rows(l).into_iter().filter(|r| r.file.is_some() && r.activity == "create").collect();
        c.sort_by_key(|r| r.offset);
        c.into_iter().map(|r| r.label.unwrap()).collect()
    }

    #[test]
    fn created_partitions_sit_together_from_the_gap_start() {
        for l in ["hp100", "two-esp"] {
            assert_eq!(created_order(l), ["nizho-boot", "nizho-root", "nizho-esp"], "{l}");
        }
        for l in ["small100-room", "win260", "win512", "two-esp-roomy"] {
            assert_eq!(created_order(l), ["nizho-boot", "nizho-root"], "{l}");
        }
        // the first created row starts exactly at the free area
        let t = disk::parse_sfdisk(disk::testfx::raw("hp100").1).unwrap();
        let gap = disk::gaps(&t).into_iter().max_by_key(|g| g.size).unwrap();
        let mut r = layout_rows("hp100");
        let boot = r.iter().find(|x| x.label.as_deref() == Some("nizho-boot")).unwrap().offset.unwrap();
        assert_eq!(boot, gap.offset);
        // the ESP first is refused
        let esp = r.iter().position(|x| x.label.as_deref() == Some("nizho-esp")).unwrap();
        let root = r.iter().position(|x| x.label.as_deref() == Some("nizho-root")).unwrap();
        let (a, b) = (r[esp].offset, r[root].offset);
        r[esp].offset = b;
        r[root].offset = a;
        assert!(vlayout("hp100", &r).is_err());
        // a hole after boot is refused
        let mut r = layout_rows("hp100");
        let root = r.iter().position(|x| x.label.as_deref() == Some("nizho-root")).unwrap();
        r[root].offset = Some(r[root].offset.unwrap() + MIB);
        assert!(vlayout("hp100", &r).unwrap_err().contains("sit together"));
    }

    /// Writes a plan and a probe answer for hp100 (a new ESP after boot and root) to
    /// $NIZHO_PLAN_OUT/{plan,probe}.json, for previewing the installer screens.
    #[test]
    #[ignore]
    fn dump_plan_json() {
        let out = std::env::var("NIZHO_PLAN_OUT").expect("set NIZHO_PLAN_OUT");
        let mut d = disk_with("hp100", Some("ntfs"));
        d.path = "/dev/vdb".into();
        d.has_windows = true;
        d.table = Some("gpt".into());
        d.size_bytes = 87158 * MIB;
        d.model = Some("Example NVMe".into());
        let rows = layout_rows("hp100");
        let new = EspChoice::New { size: NEW_ESP_SIZE };
        let review = review_for(&d, Mode::Free, true, &rows, Some(&new));
        let mut created: Vec<&Row> = rows.iter().filter(|r| r.file.is_some() && r.activity == "create").collect();
        created.sort_by_key(|r| r.offset);
        let view = windows_view(&d, d.largest_gap().unwrap(), &created);
        let plan = Plan {
            version: 1,
            mode: Mode::Free,
            disk: d.clone(),
            encrypt: true,
            tpm: false,
            keymap: "us".into(),
            image: "x".into(),
            target_imgref: "x".into(),
            empty_arg: "refuse".into(),
            rows,
            kept: Vec::new(),
            esp_node: None,
            esp_choice: Some(new),
            entry_label: "Nizho".into(),
            lock: Default::default(),
            replaces_entries: Vec::new(),
            warnings: vec![],
            review,
            windows_view: view,
            windows_in_menu: true,
            windows_note: None,
            firmware_before: Vec::new(),
            boot_order_before: None,
            efi_vendor: "fedora".into(),
        };
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(format!("{out}/plan.json"), serde_json::to_string_pretty(&plan).unwrap()).unwrap();
        std::fs::write(format!("{out}/probe.json"), serde_json::to_string_pretty(&vec![d]).unwrap()).unwrap();
    }

    #[test]
    fn the_numbers_for_making_room_come_from_the_minimum() {
        assert_eq!(ROOM, Room { min_gb: 40, shrink_mb: 42000, after_gb: 41 });
        // What the page asks for is enough for the planner even with an EFI partition of its own.
        assert!(ROOM.shrink_mb * MIB >= MIN_FREE + NEW_ESP_SIZE);
        assert!(matches!(choose_esp(&[], ROOM.shrink_mb * MIB, "fedora"), Ok(EspChoice::New { .. })));
    }

    #[test]
    fn room_is_asked_for_only_where_windows_leaves_too_little() {
        let base: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        let with = |gap: u64| {
            let mut d = base.clone();
            d.gaps = vec![Gap { offset: MIB, size: gap }];
            d.size_bytes = d.size_bytes.max(500 * GIB);
            room_needed(&d)
        };
        assert_eq!(with(0), Some(ROOM));
        assert_eq!(with(MIN_FREE - MIB), Some(ROOM));
        assert_eq!(with(MIN_FREE), None, "the ESP can be shared");
        let mut d = base.clone();
        d.gaps.clear();
        d.has_windows = false;
        assert_eq!(room_needed(&d), None);
        d.has_windows = true;
        d.table = Some("dos".into());
        assert_eq!(room_needed(&d), None, "an MBR disk is not helped by shrinking");
        d.table = Some("gpt".into());
        assert_eq!(room_needed(&d), Some(ROOM));
        d.sector = 520;
        assert_eq!(room_needed(&d), None, "nor is one with sectors Nizho does not know");
        // A data disk (D:) with no Windows start files: there is no C: on it to shrink.
        let mut data = base.clone();
        data.gaps.clear();
        assert_eq!(room_needed(&data), Some(ROOM));
        data.esps.iter_mut().for_each(|e| e.has_windows_boot = false);
        assert_eq!(room_needed(&data), None);
        data.esps.clear();
        assert_eq!(room_needed(&data), None);
    }

    #[test]
    fn what_is_known_about_bitlocker() {
        let part = |fs: Option<&str>, ptype: &str| disk::PartInfo {
            part: Partition { node: "/dev/x3".into(), start: 0, size: 1, ptype: ptype.into(), uuid: None, name: None },
            fs: fs.map(String::from),
            fs_label: None,
        };
        let found = vec!["/dev/x3".to_string()];
        assert_eq!(disk::windows_lock(&[part(Some("BitLocker"), disk::MS_BASIC_DATA)], &found), disk::Lock::Yes);
        assert_eq!(disk::windows_lock(&[part(Some("ntfs"), disk::MS_BASIC_DATA), part(None, disk::MS_RESERVED)], &[]), disk::Lock::No);
        assert_eq!(disk::windows_lock(&[part(None, disk::MS_BASIC_DATA)], &[]), disk::Lock::Unread);
    }

    #[test]
    fn bitlocker_counts_only_for_a_windows_that_stays() {
        let mut win: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        for lock in [disk::Lock::Yes, disk::Lock::Unread, disk::Lock::No] {
            win.lock = lock;
            assert_eq!(stays_lock(&win, Mode::Free, &[]), lock);
            assert_eq!(stays_lock(&win, Mode::Erase, &[]), disk::Lock::No, "that Windows is erased");
            let target = Disk { path: "/dev/x".into(), lock: disk::Lock::No, has_windows: false, esps: vec![], ..win.clone() };
            assert_eq!(stays_lock(&target, Mode::Erase, &[&win]), lock, "Windows on the other disk stays");
        }
        // The start files on the disk Nizho takes, a locked C: on a second disk.
        let data = Disk { path: "/dev/y".into(), esps: vec![], lock: disk::Lock::Yes, ..win.clone() };
        let target = Disk { path: "/dev/x".into(), lock: disk::Lock::No, has_windows: false, ..win.clone() };
        assert_eq!(stays_lock(&target, Mode::Erase, &[&data]), disk::Lock::Yes);
        let stick = Disk { transport: Some("usb".into()), ..data.clone() };
        assert_eq!(stays_lock(&target, Mode::Erase, &[&stick]), disk::Lock::No, "a USB disk does not stay");
        let said = other_lock_warning(&[&win, &data]).unwrap();
        assert!(said.starts_with("Another disk (") && said.ends_with(") is locked with BitLocker. Have its recovery key written down before you install."), "{said}");
        assert_eq!(other_lock_warning(&[&win, &stick]), None, "the disk with the start files has its own warning");
    }
}
