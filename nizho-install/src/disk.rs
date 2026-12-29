//! Reading the disks: partition tables, free space, filesystems, Windows and BitLocker.
//! Nothing in this file writes to a disk. EFI partitions are mounted read-only to look inside.

use crate::run;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const ESP: &str = "C12A7328-F81F-11D2-BA4B-00A0C93EC93B";
pub const MS_BASIC_DATA: &str = "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7";
pub const MS_RESERVED: &str = "E3C9E316-0B5C-4DB8-817D-F92DF00215AE";
pub const MS_RECOVERY: &str = "DE94BBA4-06D1-4D40-A16A-BFD50179D6AC";
/// A disk Windows uses as "dynamic": its volumes are listed in a database of Windows', not in the table (GPT, then MBR).
const MS_DYNAMIC: &[&str] = &["5808C8AA-7E8F-42E0-85D2-E1E90434CFB3", "AF9B60A0-1431-4F62-BC68-3311714A69AD", "42"];
/// Partition types that mean another Linux system lives on the disk.
pub const LINUX_TYPES: &[&str] = &[
    "0FC63DAF-8483-4772-8E79-3D69D8477DE4", // Linux filesystem
    "4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709", // root (x86-64)
    "933AC7E1-2EB4-4F13-B844-0E14E2AEF915", // /home
    "0657FD6D-A4AB-43C4-84E5-0933C84B4F4F", // swap
    "BC13C2FF-59E6-4262-A352-B275FD6F7172", // XBOOTLDR (/boot)
    "E6D6D379-F507-44C2-A23C-238F2A3DF928", // LVM
    "CA7D7CCB-63ED-4C53-861C-1742536059CC", // LUKS
    "A19D880F-05FC-4D3B-A006-743F0F84911E", // RAID
];
const LINUX_FS: &[&str] = &["ext2", "ext3", "ext4", "xfs", "btrfs", "crypto_LUKS", "LVM2_member", "linux_raid_member", "swap", "f2fs"];

/// systemd-repart places partitions on multiples of this, or of the sector when that is larger.
pub const GRAIN_BYTES: u64 = 4096;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Partition {
    pub node: String,
    pub start: u64,
    pub size: u64,
    #[serde(rename = "type")]
    pub ptype: String,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Table {
    pub label: String,
    #[serde(default)]
    pub id: Option<String>,
    pub device: String,
    #[serde(default)]
    pub firstlba: Option<u64>,
    #[serde(default)]
    pub lastlba: Option<u64>,
    #[serde(default)]
    pub sectorsize: Option<u64>,
    #[serde(default)]
    pub partitions: Vec<Partition>,
}

#[derive(Deserialize)]
struct SfdiskDoc {
    partitiontable: Table,
}

/// Parses `sfdisk --json` output.
pub fn parse_sfdisk(json: &str) -> Result<Table, String> {
    serde_json::from_str::<SfdiskDoc>(json)
        .map(|d| d.partitiontable)
        .map_err(|e| format!("could not read the partition table: {e}"))
}

impl Table {
    pub fn sector(&self) -> u64 {
        self.sectorsize.unwrap_or(512)
    }
}

/// The sector size that partition numbers of a disk are counted in: `drive` is what the kernel uses for it
/// (lsblk's LOG-SEC). 0 when it is not known, or when sfdisk did not count in it. A table made with another
/// size does not show here: sfdisk prints the size it reads with, see `Disk::hidden_gpt`.
fn sector_of(drive: Option<u64>, table: Option<&Table>) -> u64 {
    let drive = drive.unwrap_or(0);
    match table {
        Some(t) if t.sector() != drive => 0,
        _ => drive,
    }
}

/// A free area on a disk, in bytes from the start of the disk.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Gap {
    pub offset: u64,
    pub size: u64,
}

/// Free areas between and after the partitions of a GPT table, with the ends systemd-repart gives them (repart.c
/// v259, context_load_partition_table and determine_current_padding). It fills an area to its last 4 KiB: an end
/// rounded down further would make every plan that reaches it look as if it left the area.
pub fn gaps(t: &Table) -> Vec<Gap> {
    let ss = t.sector();
    let grain = ss.max(GRAIN_BYTES);
    let first = t.firstlba.unwrap_or(34) * ss;
    let end = (t.lastlba.unwrap_or(0) + 1) * ss;
    let mut parts: Vec<(u64, u64)> = t.partitions.iter().map(|p| (p.start * ss, (p.start + p.size) * ss)).collect();
    parts.sort();
    let mut out = Vec::new();
    let mut cursor = first;
    let push = |a: u64, b: u64, out: &mut Vec<Gap>| {
        let a = a.div_ceil(grain) * grain;
        let b = b / grain * grain;
        if b > a {
            out.push(Gap { offset: a, size: b - a });
        }
    };
    for (s, e) in parts {
        if s > cursor {
            push(cursor, s, &mut out);
        }
        cursor = cursor.max(e);
    }
    if end > cursor {
        push(cursor, end, &mut out);
    }
    out
}

/// Reads `blkid -p -o export` output into key/value pairs (TYPE, LABEL, UUID, ...).
pub fn parse_blkid(export: &str) -> BTreeMap<String, String> {
    export
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PartInfo {
    #[serde(flatten)]
    pub part: Partition,
    /// Filesystem found on the partition by blkid ("vfat", "ntfs", "BitLocker", ...), if any.
    pub fs: Option<String>,
    pub fs_label: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct EspInfo {
    pub node: String,
    pub has_windows_boot: bool,
    pub free_bytes: u64,
    pub size_bytes: u64,
    /// sha256 of every file under EFI/Microsoft, to prove afterwards that Windows' boot files are unchanged.
    pub microsoft_files: BTreeMap<String, String>,
    /// sha256 of every file under EFI/BOOT, the fallback loader firmware starts when it has no
    /// entry for the disk (on a Windows computer, a copy of Windows Boot Manager).
    #[serde(default)]
    pub fallback_files: BTreeMap<String, String>,
    pub other_systems: Vec<String>,
    /// The partition's GPT unique id (lower case), when known.
    #[serde(default)]
    pub partuuid: Option<String>,
    /// The partition's GPT name; `Some("")` is never produced by sfdisk, which omits an empty name.
    #[serde(default)]
    pub name: Option<String>,
    /// sha256 of every file in the ESP, keyed by the path relative to the ESP root in stored case.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

/// Builds an `EspInfo` from what was read off an ESP. Pure: `microsoft_files` and
/// `fallback_files` are the entries of `files` under EFI/Microsoft/ and EFI/BOOT/ (compared
/// ignoring case: FAT), and `other_systems` are the other top-level EFI/ folders that hold files.
pub fn esp_info(node: &str, partuuid: Option<String>, name: Option<String>, size: u64, free: u64, files: BTreeMap<String, String>) -> EspInfo {
    let under = |prefix: &str| -> BTreeMap<String, String> {
        files.iter().filter(|(k, _)| k.to_ascii_lowercase().starts_with(prefix)).map(|(k, v)| (k.clone(), v.clone())).collect()
    };
    let microsoft_files = under("efi/microsoft/");
    let fallback_files = under("efi/boot/");
    let has_windows_boot = microsoft_files.keys().any(|k| k.to_ascii_lowercase().ends_with("/boot/bootmgfw.efi"));
    let mut other_systems: Vec<String> = Vec::new();
    for k in files.keys() {
        let parts: Vec<&str> = k.split('/').collect();
        if parts.len() >= 3 && parts[0].eq_ignore_ascii_case("EFI") {
            let d = parts[1];
            if !d.eq_ignore_ascii_case("Microsoft") && !d.eq_ignore_ascii_case("BOOT") && !other_systems.iter().any(|o| o.eq_ignore_ascii_case(d)) {
                other_systems.push(d.to_string());
            }
        }
    }
    EspInfo {
        node: node.to_string(),
        has_windows_boot,
        free_bytes: free,
        size_bytes: size,
        microsoft_files,
        fallback_files,
        other_systems,
        partuuid,
        name,
        files,
    }
}

/// The ESP Nizho would share: the one holding Windows' boot manager (the one with most free
/// space if several do), else the one with most free space.
pub fn pick_esp(esps: &[EspInfo]) -> Option<&EspInfo> {
    let most_free = |windows_only: bool| esps.iter().filter(|e| e.has_windows_boot || !windows_only).max_by_key(|e| e.free_bytes);
    most_free(true).or_else(|| most_free(false))
}

/// What is known about BitLocker on a disk. blkid knows BitLocker by its own header on the
/// partition ("-FVE-FS-"); "Unread" is a Windows data partition nothing could be read from.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Lock {
    #[default]
    No,
    Yes,
    Unread,
}

pub fn windows_lock(partitions: &[PartInfo], bitlocker: &[String]) -> Lock {
    if !bitlocker.is_empty() {
        Lock::Yes
    } else if partitions.iter().any(|p| p.fs.is_none() && p.part.ptype.eq_ignore_ascii_case(MS_BASIC_DATA)) {
        Lock::Unread
    } else {
        Lock::No
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Disk {
    pub path: String,
    pub model: Option<String>,
    pub serial: Option<String>,
    /// The number the maker gave this one disk (its WWN), when it says one: a dock can give every disk one serial number.
    #[serde(default)]
    pub wwn: Option<String>,
    pub size_bytes: u64,
    pub transport: Option<String>,
    pub removable: bool,
    /// "gpt", "dos", or None for a disk without a partition table.
    pub table: Option<String>,
    pub partitions: Vec<PartInfo>,
    pub gaps: Vec<Gap>,
    /// Every EFI system partition on the disk that holds a FAT filesystem.
    #[serde(default)]
    pub esps: Vec<EspInfo>,
    pub has_windows: bool,
    pub bitlocker: Vec<String>,
    /// Whether BitLocker was found on this disk; see `windows_lock`.
    #[serde(default)]
    pub lock: Lock,
    /// Set when Windows leaves too little free space to install beside it.
    #[serde(default)]
    pub room: Option<crate::plan::Room>,
    pub other_linux: Vec<String>,
    /// Holds the system that is running now (the live medium or this computer's own system).
    pub in_use: bool,
    /// sha256 of `sfdisk --json` output: the plan is refused if this changes before install.
    pub fingerprint: Option<String>,
    /// A filesystem or RAID signature on the whole disk, not inside a partition.
    #[serde(default)]
    pub fs: Option<String>,
    /// Bytes per sector: what the partitions' `start` and `size` count in. 0 when it is not known.
    #[serde(default)]
    pub sector: u64,
    /// Only for a disk that says it has a GPT which sfdisk could not read: neither copy of it was found.
    #[serde(default)]
    pub gpt_gone: bool,
    /// Only for a disk without partitions: sha256 of the places `sample` reads. The plan is refused if it changes.
    #[serde(default)]
    pub sample: Option<String>,
    /// It did not answer: nothing on it is known.
    #[serde(default)]
    pub silent: bool,
}

/// `Disk::fs` for data that no tool knows, and for a disk that could not be read.
pub const UNKNOWN: &str = "unknown";
pub const UNREADABLE: &str = "unreadable";

impl Disk {
    /// Windows uses it as a dynamic disk.
    pub fn dynamic(&self) -> bool {
        self.partitions.iter().any(|p| MS_DYNAMIC.iter().any(|t| p.part.ptype.eq_ignore_ascii_case(t)))
    }

    /// What is on the disk belongs to a RAID set or to LVM, as a whole or in a partition: "RAID", "LVM".
    pub fn volumes(&self) -> Option<&'static str> {
        let all = || self.partitions.iter().map(|p| &p.fs).chain([&self.fs]).flatten();
        if all().any(|f| f.ends_with("_raid_member")) {
            Some("RAID")
        } else {
            all().any(|f| f == "LVM2_member").then_some("LVM")
        }
    }
    /// The disk says that it has a GPT, and sfdisk could not read one: an MBR with a partition of type ee, or no table
    /// and a GPT found by lsblk or wipefs.
    pub fn unread_gpt(&self) -> bool {
        match self.table.as_deref() {
            Some("dos") => self.partitions.iter().any(|p| p.part.ptype.eq_ignore_ascii_case("ee")),
            None => matches!(self.fs.as_deref(), Some("PMBR" | "gpt")),
            _ => false,
        }
    }
    /// The GPT is there, or nobody could look. So it is for a disk set up through an adapter that uses another sector size.
    pub fn hidden_gpt(&self) -> bool {
        self.unread_gpt() && !self.gpt_gone
    }
    /// Only the old MBR is left of the GPT.
    pub fn lost_gpt(&self) -> bool {
        self.unread_gpt() && self.gpt_gone
    }
    pub fn largest_gap(&self) -> Option<&Gap> {
        self.gaps.iter().max_by_key(|g| g.size)
    }
    /// The ESP to share, see `pick_esp`.
    pub fn esp(&self) -> Option<&EspInfo> {
        pick_esp(&self.esps)
    }
}

#[derive(Deserialize)]
struct LsblkDoc {
    blockdevices: Vec<LsblkDev>,
}
#[derive(Serialize, Deserialize)]
struct LsblkDev {
    path: String,
    #[serde(rename = "type")]
    dtype: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    ro: Option<bool>,
    #[serde(default)]
    rm: Option<bool>,
    #[serde(default)]
    tran: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    serial: Option<String>,
    #[serde(default)]
    wwn: Option<String>,
    #[serde(default)]
    fstype: Option<String>,
    #[serde(default)]
    pttype: Option<String>,
    #[serde(default, rename = "log-sec")]
    log_sec: Option<u64>,
    #[serde(default)]
    children: Option<Vec<LsblkDev>>,
}

pub fn sha256(data: &[u8]) -> String {
    // Small, dependency-free: hand the bytes to sha256sum.
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = match Command::new("sha256sum").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(_) => return String::new(),
    };
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(data);
    }
    child
        .wait_with_output()
        .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_string())
        .unwrap_or_default()
}

/// The fingerprint of a disk's partition table, or None when it has no table.
pub fn fingerprint(disk: &str) -> Option<String> {
    let o = run::look("sfdisk", &["--json", disk]).ok()?;
    o.ok.then(|| sha256(o.stdout.as_bytes()))
}

/// Disks that hold the running system: they are never offered as a target.
fn disks_in_use() -> Result<Vec<String>, String> {
    let mut sources = Vec::new();
    for m in ["/", "/sysroot", "/boot", "/boot/efi", "/run/initramfs/live", "/var"] {
        // Nothing is mounted there: findmnt fails. One that does not answer stops here: a disk in use would be offered.
        let found = run::look("findmnt", &["-no", "SOURCE", m])?;
        if found.ok {
            for line in found.stdout.lines() {
                let src = line.trim().split('[').next().unwrap_or("").to_string();
                if src.starts_with("/dev/") {
                    sources.push(src);
                }
            }
        }
    }
    let mut disks = Vec::new();
    for src in sources {
        // -s lists the device and everything under it (partition, then disk; through LUKS too).
        let out = run::look("lsblk", &["-J", "-s", "-o", "PATH,TYPE", &src])?;
        if out.ok {
            if let Ok(doc) = serde_json::from_str::<LsblkDoc>(&out.stdout) {
                fn walk(d: &LsblkDev, acc: &mut Vec<String>) {
                    if d.dtype == "disk" {
                        acc.push(d.path.clone());
                    }
                    for c in d.children.iter().flatten() {
                        walk(c, acc);
                    }
                }
                for d in &doc.blockdevices {
                    walk(d, &mut disks);
                }
            }
        }
    }
    disks.sort();
    disks.dedup();
    Ok(disks)
}

/// Looks inside an EFI partition (mounted read-only) for Windows and other systems.
pub fn inspect_esp(node: &str, partuuid: Option<String>, name: Option<String>) -> Result<EspInfo, String> {
    // Already mounted somewhere (a second mount of the same FAT volume is refused): read it there.
    let existing = run::look_stdout("findmnt", &["-no", "TARGET", "--first-only", "--source", node])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let mounted_here = existing.is_none();
    let dir = existing.unwrap_or_else(|| format!("/run/nizho-install/probe-{}", node.trim_start_matches("/dev/").replace('/', "-")));
    if mounted_here {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        run::look_stdout("mount", &["-o", "ro,nodev,nosuid,noexec", "-t", "vfat", node, &dir])?;
    }
    let result = (|| {
        let mut files = BTreeMap::new();
        collect_hashes(Path::new(&dir), &dir, &mut files);
        let df = run::look_stdout("df", &["-B1", "--output=size,avail", &dir])?;
        let nums: Vec<u64> = df.lines().nth(1).unwrap_or("").split_whitespace().filter_map(|n| n.parse().ok()).collect();
        Ok(esp_info(node, partuuid, name, *nums.first().unwrap_or(&0), *nums.get(1).unwrap_or(&0), files))
    })();
    if mounted_here {
        let _ = run::look("umount", &[&dir]);
        let _ = std::fs::remove_dir(&dir);
    }
    result
}

fn collect_hashes(path: &Path, root: &str, out: &mut BTreeMap<String, String>) {
    if path.is_dir() {
        if let Ok(rd) = std::fs::read_dir(path) {
            for e in rd.flatten() {
                collect_hashes(&e.path(), root, out);
            }
        }
    } else if let Ok(data) = std::fs::read(path) {
        let rel = path.strip_prefix(root).map(|p| p.display().to_string()).unwrap_or_default();
        out.insert(rel, sha256(&data));
    }
}

/// Every signature type that `wipefs -n -J` lists (file system, partition table, RAID, LUKS ...).
/// Empty output means nothing was found. Output that cannot be read is an error.
pub fn parse_wipefs(out: &str) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct Doc {
        #[serde(default)]
        signatures: Vec<Sig>,
    }
    #[derive(Deserialize)]
    struct Sig {
        #[serde(rename = "type", default)]
        stype: Option<String>,
    }
    if out.trim().is_empty() {
        return Ok(Vec::new());
    }
    let doc: Doc = serde_json::from_str(out).map_err(|e| format!("could not read the signature list: {e}"))?;
    Ok(doc.signatures.into_iter().map(|s| s.stype.unwrap_or_else(|| UNKNOWN.into())).collect())
}

/// What the whole disk holds, from lsblk's FSTYPE and PTTYPE and the outcome of the signature
/// probe (Err when the tool could not run or failed). None only when every probe found nothing.
/// A probe that failed counts as data: "unreadable". `table` is the partition table that sfdisk read: its own
/// signatures (a GPT also has an MBR) are not data.
pub fn combine_signature(table: Option<&str>, fstype: Option<&str>, pttype: Option<&str>, probe: Result<String, String>) -> Option<String> {
    let data = |t: &String| table.is_none() || !(Some(t.as_str()) == table || matches!(t.as_str(), "gpt" | "PMBR" | "dos"));
    let pttype = pttype.filter(|_| table.is_none());
    let clean = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    if let Some(f) = clean(fstype) {
        return Some(f);
    }
    match probe.and_then(|o| parse_wipefs(&o)) {
        Ok(types) => types.into_iter().find(data).or_else(|| clean(pttype)),
        Err(_) => clean(pttype).or_else(|| Some(UNREADABLE.into())),
    }
}

/// Reads what the whole disk holds with `wipefs -n -J` (no-act: nothing is erased).
pub fn whole_disk_signature(path: &str, table: Option<&str>, fstype: Option<&str>, pttype: Option<&str>) -> Option<String> {
    let probe = run::look("wipefs", &["-n", "-J", path]).and_then(|o| if o.ok { Ok(o.stdout) } else { Err(o.stderr) });
    combine_signature(table, fstype, pttype, probe)
}

/// What some places on a disk hold.
#[derive(Debug, PartialEq)]
pub struct Sample {
    /// Every byte that counts is 0x00, or every one is 0xFF: what a new or a wiped disk gives.
    pub blank: bool,
    pub sum: String,
}

/// Reads the first and the last 4 MiB of a disk without partitions and 32 places between them. wipefs knows file systems
/// by their marks; a disk that is encrypted as a whole has none, and only looks like random bytes. With `table` there is
/// an empty partition table: the first and the last MiB, where it stands, don't count for `blank`.
pub fn sample(path: &str, size: u64, table: bool) -> std::io::Result<Sample> {
    use std::os::unix::fs::FileExt;
    const ENDS: u64 = 4 << 20;
    const PLACE: u64 = 64 << 10;
    const PLACES: u64 = 32;
    let disk = std::fs::File::open(path)?;
    let own = if table { 1 << 20 } else { 0 };
    let counts = own..size.saturating_sub(own);
    let between = (1..=PLACES).map(|n| (size / (PLACES + 1) * n / 4096 * 4096, PLACE));
    let (mut all, mut first, mut blank) = (Vec::new(), None, true);
    for (at, len) in [(0, ENDS)].into_iter().chain(between).chain([(size.saturating_sub(ENDS), ENDS)]) {
        let mut bytes = vec![0; len.min(size.saturating_sub(at)) as usize];
        disk.read_exact_at(&mut bytes, at)?;
        let (from, to) = (counts.start.max(at) - at, counts.end.clamp(at, at + bytes.len() as u64) - at);
        if let Some(part) = bytes.get(from as usize..to as usize).filter(|p| !p.is_empty()) {
            let first = *first.get_or_insert(part[0]);
            blank &= matches!(first, 0x00 | 0xFF) && part.iter().all(|b| *b == first);
        }
        all.extend(bytes);
    }
    match sha256(&all) {
        sum if sum.is_empty() => Err(std::io::Error::other("sha256sum could not be run")),
        sum => Ok(Sample { blank, sum }),
    }
}

/// What a disk without partitions holds: a signature that a tool knows, else what the sample says.
fn found_on(signature: Option<String>, sample: &std::io::Result<Sample>) -> Option<String> {
    signature.or_else(|| match sample {
        Ok(s) => (!s.blank).then(|| UNKNOWN.into()),
        Err(_) => Some(UNREADABLE.into()),
    })
}

/// A serial number or a WWN as compared: trimmed, empty means none.
pub fn norm_serial(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Whether neither copy of a GPT starts where it would with sectors of 512 or of 4096 bytes: in the second sector and
/// in the last. False when the disk could not be read.
fn no_gpt_header(path: &str, size: u64) -> bool {
    use std::os::unix::fs::FileExt;
    let look = || -> std::io::Result<bool> {
        let disk = std::fs::File::open(path)?;
        for at in [512, 4096, size.saturating_sub(4096), size.saturating_sub(512)] {
            let mut head = [0; 8];
            disk.read_exact_at(&mut head, at)?;
            if &head == b"EFI PART" {
                return Ok(false);
            }
        }
        Ok(true)
    };
    look().unwrap_or_else(|e| {
        run::log(&format!("could not look for a GPT on {path}: {e}"));
        false
    })
}

/// A disk's name as it can be shown: the disk itself says it, so it can hold anything, also signs that start a new
/// line or turn the text around them.
fn shown(name: &str) -> String {
    let turns = |c: char| matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let plain: String = name.chars().map(|c| if c.is_control() || turns(c) { ' ' } else { c }).collect();
    let short: String = plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
    short.trim_end().to_string()
}

/// Reads every disk Nizho could be installed on.
pub fn probe() -> Result<Vec<Disk>, String> {
    std::fs::create_dir_all("/run/nizho-install").map_err(|e| e.to_string())?;
    let in_use = disks_in_use()?;
    let out = run::look_stdout("lsblk", &["-J", "-b", "-d", "-o", "PATH,TYPE,SIZE,RO,RM,TRAN,MODEL,SERIAL,WWN,FSTYPE,PTTYPE,LOG-SEC"])?;
    let doc: LsblkDoc = serde_json::from_str(&out).map_err(|e| format!("could not read the disk list: {e}"))?;
    let mut asked = Vec::new();
    for d in doc.blockdevices {
        let name = d.path.trim_start_matches("/dev/");
        if d.dtype != "disk" || d.ro.unwrap_or(false) || d.size.unwrap_or(0) == 0 {
            continue;
        }
        if name.starts_with("zram") || name.starts_with("loop") || name.starts_with("sr") {
            continue;
        }
        asked.push(Asked::new(d, in_use.as_slice()));
    }
    // All of them read at the same time, so several that do not answer take no longer than one.
    let end = std::time::Instant::now() + run::patience();
    let answers: Vec<_> = asked.into_iter().map(|a| std::thread::spawn(move || a.answer(end))).collect();
    answers.into_iter().map(|a| a.join().map_err(|_| "reading the disks stopped".to_string())).collect()
}

/// A disk that is being read, by a second nizho-install: this one can go on without it. A disk can hold a program
/// that reads it inside the kernel, where nothing can end it.
struct Asked {
    dev: LsblkDev,
    in_use: bool,
    child: Result<std::process::Child, String>,
}

impl Asked {
    fn new(dev: LsblkDev, in_use: &[String]) -> Asked {
        use std::os::unix::process::CommandExt;
        let in_use = in_use.contains(&dev.path);
        let ask = || -> std::io::Result<_> {
            let mut c = std::process::Command::new(std::env::current_exe()?);
            c.args(["look", &serde_json::to_string(&dev)?, if in_use { "in-use" } else { "free" }]).process_group(0);
            // Its log goes to the file. A pipe of this one's caller would stay open as long as it.
            c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn()
        };
        let child = match std::fs::read_to_string(silent_file(&dev.path)) {
            Ok(seq) if seq == disk_seq(&dev.path) => Err("it did not answer before".into()),
            _ => ask().map_err(|e| e.to_string()),
        };
        Asked { dev, in_use, child }
    }

    fn answer(self, end: std::time::Instant) -> Disk {
        let (path, asked) = (self.dev.path.clone(), self.child.is_ok());
        let said = self.child.and_then(|c| run::in_time(c, end).ok_or_else(|| "it did not answer in time".into()));
        match said.and_then(|o| serde_json::from_str(&o.stdout).map_err(|e| format!("what was read is not clear: {e}"))) {
            Ok(disk) => disk,
            Err(e) => {
                run::log(&format!("{path}: {e}"));
                if asked {
                    // Not asked again, so not every page waits, until it is connected again or the computer restarts.
                    let _ = std::fs::write(silent_file(&path), disk_seq(&path));
                }
                Disk {
                    silent: true,
                    fs: Some(UNREADABLE.into()),
                    ..described(&self.dev, self.in_use, None)
                }
            }
        }
    }
}

fn silent_file(disk: &str) -> String {
    format!("/run/nizho-install/silent-{}", disk.trim_start_matches("/dev/").replace('/', "-"))
}

/// The kernel's number for this disk, which another one under the same name does not get. Empty when it has none.
fn disk_seq(disk: &str) -> String {
    std::fs::read_to_string(format!("/sys/class/block/{}/diskseq", disk.trim_start_matches("/dev/").replace('/', "!"))).unwrap_or_default()
}

/// Everything about one disk, for `Asked`: `dev` as lsblk said it.
pub fn look(dev: &str, in_use: bool) -> Result<Disk, String> {
    run::no_limit();
    let d: LsblkDev = serde_json::from_str(dev).map_err(|e| e.to_string())?;
    let mut disk = read_disk(&d, in_use);
    disk.fs = if disk.partitions.is_empty() {
        // No table that sfdisk can read, or one that is empty: anything else that is found on the whole disk is data.
        let table = disk.table.as_deref();
        let look = sample(&d.path, disk.size_bytes, table.is_some());
        if let Err(e) = &look {
            run::log(&format!("could not read {}: {e}", d.path));
        }
        let fs = found_on(whole_disk_signature(&d.path, table, d.fstype.as_deref(), d.pttype.as_deref()), &look);
        disk.sample = look.ok().map(|s| s.sum);
        fs
    } else {
        d.fstype
    };
    disk.gpt_gone = disk.unread_gpt() && no_gpt_header(&d.path, disk.size_bytes);
    Ok(disk)
}

/// Partition types that only Windows makes.
fn of_windows(ptype: &str) -> bool {
    [MS_RESERVED, MS_RECOVERY].iter().any(|t| ptype.eq_ignore_ascii_case(t))
}

/// A partition of a Linux system, by its type or by what is on it. LVM and RAID count although the live
/// system does not start them: what is inside them cannot be seen.
fn of_linux(ptype: &str, fs: Option<&str>) -> bool {
    LINUX_TYPES.iter().any(|t| ptype.eq_ignore_ascii_case(t)) || fs.is_some_and(|f| LINUX_FS.contains(&f))
}

/// What lsblk says about a disk, and `table`, before anything on it is read.
fn described(d: &LsblkDev, in_use: bool, table: Option<&Table>) -> Disk {
    Disk {
        path: d.path.clone(),
        model: d.model.as_deref().map(shown),
        serial: norm_serial(d.serial.as_deref()),
        wwn: norm_serial(d.wwn.as_deref()),
        size_bytes: d.size.unwrap_or(0),
        transport: d.tran.clone(),
        removable: d.rm.unwrap_or(false),
        table: table.map(|t| t.label.clone()),
        partitions: Vec::new(),
        gaps: match table {
            Some(t) if t.label == "gpt" => gaps(t),
            _ => Vec::new(),
        },
        esps: Vec::new(),
        has_windows: false,
        bitlocker: Vec::new(),
        lock: Lock::No,
        room: None,
        other_linux: Vec::new(),
        in_use,
        fingerprint: None,
        fs: None,
        sector: sector_of(d.log_sec, table),
        gpt_gone: false,
        sample: None,
        silent: false,
    }
}

fn read_disk(d: &LsblkDev, in_use: bool) -> Disk {
    let path = d.path.as_str();
    let sf = run::look("sfdisk", &["--json", path]).ok().filter(|o| o.ok);
    let table = sf.as_ref().and_then(|o| parse_sfdisk(&o.stdout).ok());
    let fingerprint = sf.as_ref().map(|o| sha256(o.stdout.as_bytes()));
    let mut partitions = Vec::new();
    let (mut has_windows, mut bitlocker, mut other_linux, mut esps) = (false, Vec::new(), Vec::new(), Vec::new());
    if let Some(t) = &table {
        for p in &t.partitions {
            let b = run::look("blkid", &["-p", "-o", "export", &p.node])
                .ok()
                .filter(|o| o.ok)
                .map(|o| parse_blkid(&o.stdout))
                .unwrap_or_default();
            let fs = b.get("TYPE").cloned();
            let ptype = p.ptype.to_ascii_uppercase();
            if fs.as_deref() == Some("BitLocker") {
                bitlocker.push(p.node.clone());
                has_windows = true;
            }
            // 7: the same in an old table (MBR).
            if matches!(ptype.as_str(), MS_BASIC_DATA | "7") && fs.as_deref() == Some("ntfs") || MS_DYNAMIC.contains(&ptype.as_str()) {
                has_windows = true;
            }
            // In the table, but the system does not have it (an install that stopped can leave that): nothing
            // can be looked at, and Windows' own partition types must be enough for the warning.
            has_windows |= !Path::new(&p.node).exists() && of_windows(&ptype);
            if of_linux(&ptype, fs.as_deref()) {
                other_linux.push(p.node.clone());
            }
            if ptype == ESP && fs.as_deref() == Some("vfat") {
                match inspect_esp(&p.node, p.uuid.as_ref().map(|u| u.to_ascii_lowercase()), p.name.clone()) {
                    Ok(info) => {
                        has_windows |= info.has_windows_boot;
                        esps.push(info);
                    }
                    Err(e) => run::log(&format!("could not look inside {}: {e}", p.node)),
                }
            }
            partitions.push(PartInfo { part: p.clone(), fs, fs_label: b.get("LABEL").cloned() });
        }
    }
    let lock = windows_lock(&partitions, &bitlocker);
    let mut disk = Disk { partitions, esps, has_windows, bitlocker, lock, other_linux, fingerprint, ..described(d, in_use, table.as_ref()) };
    disk.room = crate::plan::room_needed(&disk);
    disk
}

/// One firmware boot entry from `efibootmgr -v`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct BootEntry {
    /// "0001": firmware numbers can change, so entries are matched by what they point at.
    pub num: String,
    pub label: String,
    pub active: bool,
    /// The GPT unique id of the partition the entry starts from (lower case), if it has one.
    #[serde(default)]
    pub partuuid: Option<String>,
    /// The loader path on that partition, as efibootmgr prints it (`\EFI\Microsoft\Boot\bootmgfw.efi`).
    #[serde(default)]
    pub path: Option<String>,
}

/// Entries and BootOrder from `efibootmgr -v` output. The label runs up to the tab; the device
/// path after it is read for `HD(n,GPT,<guid>,..)` and the loader path, written either as
/// `)/\EFI\..` or as `)/File(\EFI\..)`. Entries without an `HD(` have neither.
pub fn parse_efibootmgr_v(out: &str) -> (Vec<BootEntry>, Option<String>) {
    let mut entries = Vec::new();
    let mut order = None;
    for l in out.lines() {
        if let Some(o) = l.strip_prefix("BootOrder:") {
            order = Some(o.trim().to_string());
            continue;
        }
        let Some(rest) = l.strip_prefix("Boot") else { continue };
        let Some(num) = rest.get(0..4).filter(|n| n.chars().all(|c| c.is_ascii_hexdigit())) else { continue };
        let Some(after) = rest.get(4..) else { continue };
        let active = after.starts_with('*');
        let Some(body) = after.strip_prefix('*').or_else(|| after.strip_prefix(' ')) else { continue };
        let (label, dev) = body.trim_start().split_once('\t').unwrap_or((body.trim(), ""));
        let (mut partuuid, mut path) = (None, None);
        if let Some(i) = dev.find("HD(") {
            let inner = &dev[i + 3..];
            if let Some(close) = inner.find(')') {
                let f: Vec<&str> = inner[..close].split(',').collect();
                if f.len() >= 3 && f[1].eq_ignore_ascii_case("GPT") {
                    partuuid = Some(f[2].to_ascii_lowercase());
                }
                let tail = &inner[close + 1..];
                let p = if let Some(t) = tail.strip_prefix("/File(") {
                    t.split(')').next().map(str::to_string)
                } else {
                    tail.strip_prefix('/').map(|t| t.split_whitespace().next().unwrap_or("").to_string())
                };
                path = p.filter(|p| !p.is_empty());
            }
        }
        if partuuid.is_none() {
            path = None;
        }
        entries.push(BootEntry { num: num.to_string(), label: label.trim().to_string(), active, partuuid, path });
    }
    (entries, order)
}

/// Firmware boot entries, as (number, label) pairs, from `efibootmgr` output.
pub fn parse_efibootmgr(out: &str) -> Vec<(String, String)> {
    out.lines()
        .filter_map(|l| {
            let rest = l.strip_prefix("Boot")?;
            let num = rest.get(0..4)?;
            if !num.chars().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            let label = rest.get(5..)?.split('\t').next()?.trim();
            Some((num.to_string(), label.to_string()))
        })
        .collect()
}

/// Test helpers: the recorded ESP layouts in tests/fixtures (esp-<layout>.{esps,sfdisk}.json).
#[cfg(test)]
pub mod testfx {
    use super::*;

    pub const LAYOUTS: [&str; 10] = ["hp100", "hp100-endgap", "small100-room", "win260", "win512", "win-last", "two-esp", "two-esp-roomy", "win260-4k", "win260-4k-full"];

    /// repart's dry run for the layout, as recorded by scripts/esp/dry-run.sh.
    pub fn repart(layout: &str) -> &'static str {
        macro_rules! l {
            ($n:literal) => {
                include_str!(concat!("../tests/fixtures/esp-", $n, ".repart.json"))
            };
        }
        match layout {
            "hp100" => l!("hp100"),
            "hp100-endgap" => l!("hp100-endgap"),
            "small100-room" => l!("small100-room"),
            "win260" => l!("win260"),
            "win512" => l!("win512"),
            "win-last" => l!("win-last"),
            "two-esp" => l!("two-esp"),
            "two-esp-roomy" => l!("two-esp-roomy"),
            "win260-4k" => l!("win260-4k"),
            "win260-4k-full" => l!("win260-4k-full"),
            _ => panic!("no fixture {layout}"),
        }
    }

    pub fn raw(layout: &str) -> (&'static str, &'static str) {
        macro_rules! l {
            ($n:literal) => {
                (include_str!(concat!("../tests/fixtures/esp-", $n, ".esps.json")), include_str!(concat!("../tests/fixtures/esp-", $n, ".sfdisk.json")))
            };
        }
        match layout {
            "hp100" => l!("hp100"),
            "hp100-endgap" => l!("hp100-endgap"),
            "small100-room" => l!("small100-room"),
            "win260" => l!("win260"),
            "win512" => l!("win512"),
            "win-last" => l!("win-last"),
            "two-esp" => l!("two-esp"),
            "two-esp-roomy" => l!("two-esp-roomy"),
            "win260-4k" => l!("win260-4k"),
            "win260-4k-full" => l!("win260-4k-full"),
            _ => panic!("no fixture {layout}"),
        }
    }

    #[derive(Deserialize)]
    struct Rec {
        node: String,
        partuuid: String,
        name: String,
        size_bytes: u64,
        free_bytes: u64,
        files: BTreeMap<String, String>,
    }

    /// The layout's ESPs, built through `esp_info` as `inspect_esp` does.
    pub fn esps(layout: &str) -> Vec<EspInfo> {
        let recs: Vec<Rec> = serde_json::from_str(raw(layout).0).unwrap();
        recs.into_iter().map(|r| esp_info(&r.node, Some(r.partuuid), Some(r.name), r.size_bytes, r.free_bytes, r.files)).collect()
    }

    /// The layout's largest free area, as `gaps` finds it.
    pub fn largest_gap(layout: &str) -> u64 {
        gaps(&parse_sfdisk(raw(layout).1).unwrap()).iter().map(|g| g.size).max().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_without_partitions_is_empty_only_when_its_bytes_say_so() {
        use std::os::unix::fs::FileExt;
        const SIZE: u64 = 40 << 30;
        let file = std::env::temp_dir().join(format!("nizho-sample-{}", std::process::id()));
        let path = file.to_str().unwrap();
        // What the probe makes of a disk on which wipefs finds nothing.
        let found = |table: bool| found_on(None, &sample(path, SIZE, table));
        let disk = |bytes: &[(u64, Vec<u8>)]| {
            let f = std::fs::File::create(&file).unwrap();
            f.set_len(SIZE).unwrap();
            bytes.iter().for_each(|(at, b)| f.write_all_at(b, *at).unwrap());
        };
        let noise = |n: usize| (0..n).map(|i| (i * 7 + i / 251) as u8).collect::<Vec<u8>>();
        disk(&[]);
        assert_eq!((found(false), found(true)), (None, None));
        // Encrypted as a whole; only its end; only one of the places between, where the ends were wiped.
        disk(&[(0, noise(8 << 20))]);
        assert_eq!((found(false).as_deref(), found(true).as_deref()), (Some("unknown"), Some("unknown")));
        disk(&[(SIZE - 4096, noise(4096))]);
        assert_eq!(found(false).as_deref(), Some("unknown"));
        for n in [1, 15, 32] {
            disk(&[(SIZE / 33 * n / 4096 * 4096, noise(512))]);
            assert_eq!((found(false).as_deref(), found(true).as_deref()), (Some("unknown"), Some("unknown")), "place {n}");
        }
        // One byte that differs is data. An empty table at the ends is not.
        disk(&[(9, vec![1])]);
        assert_eq!((found(false).as_deref(), found(true)), (Some("unknown"), None));
        disk(&[(512, b"EFI PART".to_vec()), (SIZE - 512, b"EFI PART".to_vec())]);
        assert_eq!(found(true), None);
        disk(&[(1 << 20, b"x".to_vec())]);
        assert_eq!(found(true).as_deref(), Some("unknown"));
        // Erased flash gives 0xFF; a mix of both is not what a new disk gives.
        let small = std::fs::File::create(&file).unwrap();
        small.write_all_at(&vec![0xFF; 16 << 20], 0).unwrap();
        assert!(sample(path, 16 << 20, false).unwrap().blank);
        small.write_all_at(&vec![0; 1 << 20], 0).unwrap();
        assert!(!sample(path, 16 << 20, false).unwrap().blank);
        // Another content gives another sum; a disk that ends too early could not be read.
        let one = sample(path, 16 << 20, false).unwrap().sum;
        small.write_all_at(b"x", 5).unwrap();
        assert_ne!(sample(path, 16 << 20, false).unwrap().sum, one);
        assert_eq!(found_on(None, &sample(path, SIZE, false)).as_deref(), Some("unreadable"));
        assert_eq!(found_on(Some("ext4".into()), &sample(path, SIZE, false)).as_deref(), Some("ext4"));
        std::fs::remove_file(&file).unwrap();
        // An empty table's own marks are not data, LVM behind it is.
        let marks = |t: &str| Ok(format!(r#"{{"signatures":[{{"type":"gpt"}},{{"type":"PMBR"}}{t}]}}"#));
        assert_eq!(combine_signature(Some("gpt"), None, Some("gpt"), marks("")), None);
        assert_eq!(combine_signature(Some("gpt"), None, Some("gpt"), marks(r#",{"type":"LVM2_member"}"#)).as_deref(), Some("LVM2_member"));
        assert_eq!(combine_signature(None, None, Some("gpt"), marks("")).as_deref(), Some("gpt"));
    }

    #[test]
    fn whatever_is_found_on_a_disk_without_a_table_counts_as_data() {
        let wipefs = |s: &str| Ok(s.to_string());
        // An Apple partition map: sfdisk reads no table and lsblk names no file system.
        let mac = include_str!("../tests/fixtures/wipefs-mac.json");
        assert_eq!(combine_signature(None, None, None, wipefs(mac)).as_deref(), Some("mac"));
        assert_eq!(combine_signature(None, Some("ext4"), None, wipefs("")).as_deref(), Some("ext4"));
        assert_eq!(combine_signature(None, None, Some("PMBR"), wipefs("")).as_deref(), Some("PMBR"));
        // Only a probe that ran and found nothing makes a disk empty.
        assert_eq!(combine_signature(None, None, Some(" "), wipefs("")), None);
        assert_eq!(combine_signature(None, None, None, wipefs("no json")).as_deref(), Some("unreadable"));
        assert_eq!(combine_signature(None, None, None, Err("wipefs: cannot open".into())).as_deref(), Some("unreadable"));
    }

    #[test]
    fn a_gpt_is_looked_for_at_both_ends_and_with_both_sector_sizes() {
        use std::os::unix::fs::FileExt;
        let path = std::env::temp_dir().join(format!("nizho-gpt-{}", std::process::id()));
        let name = path.to_str().unwrap();
        let size = 80 << 30;
        let with = |at: Option<u64>| {
            let f = std::fs::File::create(&path).unwrap();
            f.set_len(size).unwrap();
            if let Some(at) = at {
                f.write_all_at(b"EFI PART", at).unwrap();
            }
            no_gpt_header(name, size)
        };
        // Where windows-disk.sh's disks have them: 512 and 85899345408 with 512, 4096 and 85899341824 with 4096.
        for at in [512, 4096, 85899341824, 85899345408] {
            assert!(!with(Some(at)), "{at}");
        }
        assert!(with(None));
        // Not read to the end, or not at all: not said to be gone.
        assert!(!no_gpt_header(name, size + 4096));
        std::fs::remove_file(&path).unwrap();
        assert!(!no_gpt_header(name, size));
    }

    #[test]
    fn windows_is_known_by_its_partition_types() {
        let t = parse_sfdisk(WIN_FREE).unwrap();
        assert!(t.partitions.iter().any(|p| of_windows(&p.ptype)));
        assert!(!LINUX_TYPES.iter().chain(&[ESP, MS_BASIC_DATA]).any(|t| of_windows(t)));
    }

    const WIN_FREE: &str = include_str!("../tests/fixtures/sfdisk-windows-free.json");

    #[test]
    fn gaps_between_windows_partitions() {
        let t = parse_sfdisk(WIN_FREE).unwrap();
        let g = gaps(&t);
        // The 34.7 GB area between the Windows data partition and the recovery partition.
        let big = g.iter().max_by_key(|g| g.size).unwrap();
        assert_eq!(big.offset, 50898944 * 512);
        assert_eq!(big.size, (123729920 - 50898944) * 512);
        for x in &g {
            assert_eq!((x.offset % GRAIN_BYTES, x.size % GRAIN_BYTES), (0, 0));
        }
    }

    #[test]
    fn the_sector_size_is_the_drives_and_the_tables() {
        let t = |l: &str| parse_sfdisk(testfx::raw(l).1).unwrap();
        // An empty disk: only the drive says it.
        assert_eq!((sector_of(Some(512), None), sector_of(Some(4096), None), sector_of(None, None)), (512, 4096, 0));
        assert_eq!((sector_of(Some(512), Some(&t("win260"))), sector_of(Some(4096), Some(&t("win260-4k")))), (512, 4096));
        // The drive says nothing: not known.
        assert_eq!(sector_of(None, Some(&t("win260"))), 0);
        // sfdisk left it out: such a table is counted in 512.
        let mut old = t("win260");
        old.sectorsize = None;
        assert_eq!((sector_of(Some(512), Some(&old)), sector_of(Some(4096), Some(&old))), (512, 0));
        let dev: LsblkDev = serde_json::from_str(r#"{"path":"/dev/x","type":"disk","log-sec":4096}"#).unwrap();
        assert_eq!(dev.log_sec, Some(4096));
    }

    /// The largest free area is where systemd-repart puts boot and root: its first and last byte in dry runs of
    /// systemd-repart 259.10 on image files, with a root partition that fills the area.
    #[test]
    fn a_free_area_ends_where_repart_ends_it() {
        // Windows' partitions without a recovery partition, in 512-byte sectors.
        const WIN: [(u64, u64); 3] = [(2048, 532480), (534528, 32768), (567296, 50331648)];
        // C: ends off every boundary; a recovery partition behind the free area, on 1 MiB and off 4 KiB.
        const ODD: [(u64, u64); 3] = [WIN[0], WIN[1], (567296, 50328647)];
        let with = |p: &[(u64, u64); 3], r: u64| [p[0], p[1], p[2], (r, 2097152)].to_vec();
        // name, sector, first and last usable sector, partitions, what repart used
        let cases = [
            ("80 GiB", 512u64, 34u64, 167772126u64, WIN.to_vec(), (26060259328u64, 85899325440u64)),
            ("512 GB", 512u64, 34u64, 1000215182u64, WIN.to_vec(), (26060259328u64, 512110170112u64)),
            ("500 GB", 512u64, 34u64, 976773134u64, WIN.to_vec(), (26060259328u64, 500107841536u64)),
            ("7 sectors more than 80 GiB", 512u64, 34u64, 167772133u64, WIN.to_vec(), (26060259328u64, 85899329536u64)),
            ("4096-byte sectors", 4096u64, 256u64, 20971514u64, WIN.to_vec(), (26060259328u64, 85899325440u64)),
            ("4096-byte sectors, 3 more than 80 GiB", 4096u64, 256u64, 20971517u64, WIN.to_vec(), (26060259328u64, 85899337728u64)),
            ("C: off 4 KiB", 512u64, 34u64, 167772126u64, ODD.to_vec(), (26058723328u64, 85899325440u64)),
            ("C: off 4 KiB, a recovery partition", 512u64, 34u64, 167772126u64, with(&ODD, 163577856), (26058723328u64, 83751862272u64)),
            ("a recovery partition off 4 KiB", 512u64, 34u64, 167772126u64, with(&WIN, 163579091), (26060259328u64, 83752493056u64)),
        ];
        for (name, sector, first, last, parts, used) in cases {
            let parts: Vec<String> = parts.iter().enumerate().map(|(i, (s, n))| format!(r#"{{"node":"/dev/x{}","start":{},"size":{},"type":"x"}}"#, i + 1, s * 512 / sector, n * 512 / sector)).collect();
            let t = parse_sfdisk(&format!(
                r#"{{"partitiontable":{{"label":"gpt","device":"/dev/x","firstlba":{first},"lastlba":{last},"sectorsize":{sector},"partitions":[{}]}}}}"#,
                parts.join(",")
            ))
            .unwrap();
            let g = gaps(&t).into_iter().max_by_key(|g| g.size).unwrap();
            assert_eq!((g.offset, g.offset + g.size), used, "{name}");
        }
    }

    #[test]
    fn empty_gpt_is_one_gap() {
        let t = parse_sfdisk(
            r#"{"partitiontable":{"label":"gpt","device":"/dev/x","unit":"sectors","firstlba":2048,"lastlba":125829086,"sectorsize":512,"partitions":[]}}"#,
        )
        .unwrap();
        let g = gaps(&t);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].offset, 2048 * 512);
    }

    #[test]
    fn blkid_bitlocker() {
        let b = parse_blkid("DEVNAME=/dev/vdb3\nVERSION=2\nTYPE=BitLocker\nUSAGE=crypto\n");
        assert_eq!(b.get("TYPE").map(String::as_str), Some("BitLocker"));
    }

    #[test]
    fn efibootmgr_labels() {
        let out = "BootCurrent: 0004\nTimeout: 0 seconds\nBootOrder: 0004,0002\nBoot0002* UEFI Misc Device\tPciRoot(0x0)\nBoot0004* Fedora\tHD(1,GPT,e7a7929d)/\\EFI\\fedora\\shimx64.efi\nBoot0005  Windows Boot Manager\tHD(1)\n";
        let e = parse_efibootmgr(out);
        assert_eq!(
            e,
            vec![
                ("0002".into(), "UEFI Misc Device".into()),
                ("0004".into(), "Fedora".into()),
                ("0005".into(), "Windows Boot Manager".into())
            ]
        );
    }

    #[test]
    fn efibootmgr_v_windows_v18() {
        let (e, order) = parse_efibootmgr_v(include_str!("../tests/fixtures/efibootmgr-v-windows-v18.txt"));
        assert_eq!(order.as_deref(), Some("0001,0000"));
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].label, "UEFI: PXE IPv4 Realtek PCIe GBE Family Controller");
        assert!(e[0].active && e[0].partuuid.is_none() && e[0].path.is_none());
        assert_eq!(e[1].label, "Windows Boot Manager");
        assert_eq!(e[1].partuuid.as_deref(), Some("5e1a6c40-8f31-4b52-9c0d-1a2b3c4d5e6f"));
        assert_eq!(e[1].path.as_deref(), Some("\\EFI\\Microsoft\\Boot\\bootmgfw.efi"));
        // an inactive entry, with an upper-case guid
        assert!(!e[2].active);
        assert_eq!(e[2].partuuid.as_deref(), Some("5e1a6c40-8f31-4b52-9c0d-1a2b3c4d5e6f"));
    }

    #[test]
    fn efibootmgr_v_file_form() {
        let (e, order) = parse_efibootmgr_v(include_str!("../tests/fixtures/efibootmgr-v-nizho-file.txt"));
        assert_eq!(order.as_deref(), Some("0003,0001,0004"));
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].path.as_deref(), Some("\\EFI\\Microsoft\\Boot\\bootmgfw.efi"));
        assert_eq!(e[1].label, "Nizho");
        assert_eq!(e[1].partuuid.as_deref(), Some("a4a40000-0000-4000-8000-000000000106"));
        assert_eq!(e[1].path.as_deref(), Some("\\EFI\\fedora\\shimx64.efi"));
        // a USB entry whose HD() is an MBR partition has no GPT guid and no path
        assert_eq!(e[2].label, "USB HDD: Example Stick");
        assert!(e[2].partuuid.is_none() && e[2].path.is_none());
    }

    #[test]
    fn esp_info_reads_an_hp_esp() {
        let e = &testfx::esps("hp100")[0];
        assert!(e.has_windows_boot);
        assert_eq!(e.other_systems, vec!["HP".to_string()]);
        assert_eq!(e.microsoft_files.len(), 1);
        assert!(e.microsoft_files.contains_key("EFI/Microsoft/Boot/bootmgfw.efi"));
        assert_eq!(e.fallback_files.len(), 1);
        assert!(e.files.contains_key("EFI/HP/filler.bin"));
    }

    #[test]
    fn a_linux_on_lvm_or_raid_is_seen() {
        // By the partition type alone, and by what is on it under the plain Linux data or Windows data type.
        assert!(of_linux("e6d6d379-f507-44c2-a23c-238f2a3df928", None) && of_linux("A19D880F-05FC-4D3B-A006-743F0F84911E", None));
        assert!(of_linux(MS_BASIC_DATA, Some("LVM2_member")) && of_linux(MS_BASIC_DATA, Some("linux_raid_member")));
        assert!(!of_linux(MS_BASIC_DATA, Some("ntfs")) && !of_linux(ESP, Some("vfat")) && !of_linux(MS_RECOVERY, None));
    }

    #[test]
    fn second_esp_has_an_empty_name() {
        let v = testfx::esps("two-esp");
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].node, "/dev/vda5");
        assert_eq!(v[1].name, Some(String::new()));
        assert!(!v[1].has_windows_boot);
    }

    #[test]
    fn esp_prefers_windows_then_free_space() {
        let v = testfx::esps("two-esp");
        // p1 holds bootmgfw (and is nearly full); p5 is empty and bigger.
        let d = pick_esp(&v).unwrap();
        assert_eq!(d.node, "/dev/vda1");
    }
}
