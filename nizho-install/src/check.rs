//! "Check this laptop": what can be read about this computer before installing. Nothing here
//! writes to a disk. `collect` reads sysfs and procfs (and reuses the disk probe); `evaluate`
//! turns those facts into lines for the person, and is pure so it is tested from fixtures.
//!
//! A line says only what was read. `Fine` means that one check found nothing to do; it never
//! means Nizho has been tested on this computer.

use crate::disk::{self, Disk};
use crate::plan::{self, gb, Mode, MIN_FREE};
use crate::run;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// The EFI/ folder Nizho's image installs into (apply.rs writes the same one into the firmware
/// entry). The plan reads it from the image; the check has no image to read.
const VENDOR: &str = "fedora";

/// Below this much usable memory a computer has less than the 4 GB Fedora recommends (a 4 GB
/// machine reports less than 4 GiB, because firmware and graphics keep some).
const LOW_MEMORY_KIB: u64 = 3200 * 1024;

const SWITCH_STORAGE: &str = "In the BIOS settings, change the storage mode from RAID, Intel RST or VMD to AHCI, then start this stick again. If Windows is on this laptop, first find the laptop maker's steps for making that change (Windows can stop starting after it) and save the BitLocker recovery key.";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Fine,
    Action,
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub status: Status,
    /// What was read.
    pub detail: String,
    /// What the person can do; empty when there is nothing to do.
    pub action: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Report {
    pub items: Vec<Item>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Pci {
    pub address: String,
    /// Class, subclass and programming interface, as in sysfs (0x030000).
    pub class: u32,
    pub vendor: u16,
    pub device: u16,
    /// From lspci, when it is there.
    pub name: Option<String>,
    pub driver: Option<String>,
    /// A network interface exists under this device.
    pub has_netdev: bool,
    /// NVMe disks the ahci driver found hidden behind Intel RST (it cannot use them).
    pub remapped_nvme: u32,
}

impl Pci {
    fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| format!("PCI device {:04x}:{:04x}", self.vendor, self.device))
    }
    /// A RAID-class storage controller, or Intel's VMD.
    fn is_raid_or_vmd(&self) -> bool {
        self.class >> 8 == 0x0104 || self.driver.as_deref() == Some("vmd")
    }
}

/// A network interface that is not on PCI (USB, SDIO).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct NetIf {
    pub name: String,
    pub bus: String,
    pub driver: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Power {
    pub battery: bool,
    /// None when neither a charger nor the battery says, so it cannot be told.
    pub charger: Option<bool>,
    /// The fullest battery, when there are two.
    pub percent: Option<u8>,
}

/// Everything the check reads. `None` means it could not be read.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Facts {
    pub uefi: Option<bool>,
    pub secure_boot: Option<bool>,
    pub disks: Option<Vec<Disk>>,
    pub disk_error: String,
    pub pci: Option<Vec<Pci>>,
    pub other_net: Vec<NetIf>,
    pub power: Option<Power>,
    pub mem_kib: Option<u64>,
}

// ── reading ──

fn text(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn hex(p: &Path) -> Option<u32> {
    u32::from_str_radix(text(p)?.trim_start_matches("0x"), 16).ok()
}

fn link_name(p: &Path) -> Option<String> {
    std::fs::read_link(p).ok()?.file_name().map(|n| n.to_string_lossy().into_owned())
}

fn entries(p: &Path) -> Option<Vec<std::path::PathBuf>> {
    let mut v: Vec<_> = std::fs::read_dir(p).ok()?.flatten().map(|e| e.path()).collect();
    v.sort();
    Some(v)
}

fn has_netdev(dev: &Path) -> bool {
    let net = |p: &Path| entries(&p.join("net")).is_some_and(|v| !v.is_empty());
    // virtio and some others put the interface one level down.
    net(dev) || entries(dev).is_some_and(|v| v.iter().any(|c| c.is_dir() && !c.is_symlink() && net(c)))
}

/// `lspci -D -mm` output: address, then quoted class, vendor and device names.
pub fn parse_lspci(out: &str) -> BTreeMap<String, String> {
    out.lines()
        .filter_map(|l| {
            let address = l.split_whitespace().next()?;
            let quoted: Vec<&str> = l.split('"').skip(1).step_by(2).collect();
            let (vendor, device) = (quoted.get(1)?, quoted.get(2)?);
            Some((address.to_string(), format!("{vendor} {device}")))
        })
        .collect()
}

/// Reads the facts that live in files under `root` ("/" on a real system).
pub fn read_system(root: &Path) -> Facts {
    let firmware = root.join("sys/firmware");
    let uefi = firmware.is_dir().then(|| firmware.join("efi").is_dir());
    // An EFI variable is 4 bytes of attributes, then its value.
    let secure_boot = std::fs::read(firmware.join("efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c"))
        .ok()
        .and_then(|b| b.get(4).map(|v| *v == 1));
    let pci = entries(&root.join("sys/bus/pci/devices")).map(|v| {
        v.iter()
            .filter_map(|d| {
                Some(Pci {
                    address: d.file_name()?.to_string_lossy().into_owned(),
                    class: hex(&d.join("class"))?,
                    vendor: hex(&d.join("vendor"))? as u16,
                    device: hex(&d.join("device"))? as u16,
                    name: None,
                    driver: link_name(&d.join("driver")),
                    has_netdev: has_netdev(d),
                    remapped_nvme: text(&d.join("remapped_nvme")).and_then(|s| s.parse().ok()).unwrap_or(0),
                })
            })
            .collect()
    });
    let other_net = entries(&root.join("sys/class/net"))
        .unwrap_or_default()
        .iter()
        .filter_map(|n| {
            let bus = link_name(&n.join("device/subsystem"))?;
            matches!(bus.as_str(), "usb" | "sdio").then(|| NetIf {
                name: n.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                bus,
                driver: link_name(&n.join("device/driver")),
            })
        })
        .collect();
    // The installer's screens read it the same way (power_in in nizho-install-ui).
    let power = entries(&root.join("sys/class/power_supply")).map(|v| {
        let mut p = Power::default();
        let (mut online, mut charging, mut discharging, mut full) = (None, false, false, false);
        for s in v {
            let read = |f: &str| text(&s.join(f)).unwrap_or_default();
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
    });
    let mem_kib = text(&root.join("proc/meminfo"))
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse().ok()));
    Facts { uefi, secure_boot, disks: None, disk_error: String::new(), pci, other_net, power, mem_kib }
}

/// Reads this computer. Read-only: the disk probe mounts EFI partitions read-only.
pub fn collect() -> Facts {
    let mut f = read_system(Path::new("/"));
    match disk::probe() {
        Ok(d) => f.disks = Some(d),
        Err(e) => f.disk_error = e,
    }
    let names = run::look_stdout("lspci", &["-D", "-mm"]).map(|o| parse_lspci(&o)).unwrap_or_default();
    for p in f.pci.iter_mut().flatten() {
        p.name = names.get(&p.address).cloned();
    }
    f
}

// ── judging ──

fn item(id: impl Into<String>, title: impl Into<String>, status: Status, detail: impl Into<String>, action: impl Into<String>) -> Item {
    Item { id: id.into(), title: title.into(), status, detail: detail.into(), action: action.into() }
}

/// "1 partition", "4 partitions".
fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn visible(n: usize) -> String {
    format!("{} {} visible", count(n, "internal disk"), if n == 1 { "is" } else { "are" })
}

fn internal(d: &Disk) -> bool {
    !d.removable && d.transport.as_deref() != Some("usb")
}

fn boot_items(f: &Facts) -> [Item; 2] {
    let mode = match f.uefi {
        Some(true) => item("boot-mode", "Boot mode", Status::Fine, "This stick was started in UEFI mode, which Nizho needs.", ""),
        Some(false) => item("boot-mode", "Boot mode", Status::Action, "This stick was started in legacy BIOS mode. Nizho installs only in UEFI mode.", plan::TO_UEFI),
        None => item("boot-mode", "Boot mode", Status::Unknown, "The firmware information could not be read.", "Look in the BIOS settings: Nizho installs only when started in UEFI mode."),
    };
    let secure = match (f.uefi, f.secure_boot) {
        (Some(true), Some(true)) => item("secure-boot", "Secure Boot", Status::Fine, "Secure Boot is on, and this system started with it on.", ""),
        (Some(true), Some(false)) => item(
            "secure-boot",
            "Secure Boot",
            Status::Fine,
            "Secure Boot is off. The installer does not need it.",
            "If you want it on, turn it on and start this stick again before installing: that shows whether the stick starts that way, and unlocking with the TPM chip is tied to this setting.",
        ),
        _ => item("secure-boot", "Secure Boot", Status::Unknown, "The Secure Boot state could not be read.", "Look for it in the BIOS settings."),
    };
    [mode, secure]
}

fn storage_item(f: &Facts) -> Item {
    const T: &str = "Storage mode";
    let id = "storage";
    let Some(disks) = &f.disks else {
        return item(id, T, Status::Unknown, format!("The disks could not be read: {}", f.disk_error), "Restart the computer and run the check again.");
    };
    let pci = f.pci.as_deref().unwrap_or_default();
    let hidden: u32 = pci.iter().map(|p| p.remapped_nvme).sum();
    if hidden > 0 {
        return item(id, T, Status::Action, format!("{} hidden behind Intel RST, where Linux cannot use {}.", if hidden == 1 { "1 NVMe disk is".to_string() } else { format!("{hidden} NVMe disks are") }, if hidden == 1 { "it" } else { "them" }), SWITCH_STORAGE);
    }
    let raid: Vec<&Pci> = pci.iter().filter(|p| p.is_raid_or_vmd()).collect();
    let seen = disks.iter().filter(|d| internal(d)).count();
    if seen == 0 {
        let why = if let Some(r) = raid.first() {
            format!(" A storage controller in RAID or Intel VMD mode is present ({}).", r.label())
        } else if let Some(c) = pci.iter().find(|p| p.class >> 16 == 0x01 && p.driver.is_none()) {
            format!(" A storage controller has no driver ({}).", c.label())
        } else {
            String::new()
        };
        return item(
            id,
            T,
            Status::Action,
            format!("No internal disk is visible.{why}"),
            format!("Check that the BIOS settings list the disk. {SWITCH_STORAGE}"),
        );
    }
    if disks.iter().any(|d| d.fs.as_deref().is_some_and(|t| t.ends_with("_raid_member"))) {
        return item(
            id,
            T,
            Status::Action,
            "A disk belongs to a firmware or software RAID set. Installing to a RAID set has not been tested.",
            "Back up what is on the set before changing anything: leaving RAID mode can make its contents unreadable.",
        );
    }
    if let Some(r) = raid.iter().find(|p| p.driver.is_none()) {
        return item(id, T, Status::Action, format!("A storage controller in RAID mode has no driver ({}). A disk behind it would be missing here.", r.label()), SWITCH_STORAGE);
    }
    if f.pci.is_none() {
        return item(id, T, Status::Unknown, format!("{}. The storage controllers could not be read.", visible(seen)), "Compare the disks listed here with what you expect to be in the laptop.");
    }
    match raid.first() {
        Some(r) => item(
            id,
            T,
            Status::Fine,
            format!(
                "A RAID or Intel VMD storage controller is present (driver {}), and {}.",
                r.driver.as_deref().unwrap_or("unknown"),
                visible(seen)
            ),
            "If a disk you expect is not listed here, change the storage mode to AHCI in the BIOS settings, after reading the laptop maker's steps for doing that with Windows installed.",
        ),
        None => item(id, T, Status::Fine, format!("{}. No RAID or Intel VMD storage controller was found.", visible(seen)), ""),
    }
}

fn disk_item(d: &Disk) -> Option<Item> {
    // The USB stick this system runs from.
    if d.in_use && !internal(d) {
        return None;
    }
    let id = format!("disk:{}", d.path);
    let name = d.model.clone().filter(|m| !m.trim().is_empty()).unwrap_or_else(|| "Disk".into());
    let kind = if internal(d) { "" } else { ", USB or removable" };
    let title = format!("{} · {} ({}{kind})", name.trim(), gb(d.size_bytes), d.path);
    let table = match d.table.as_deref() {
        Some("gpt") => "GPT partition table",
        Some("dos") => "MBR partition table",
        Some(_) => "partition table of another kind",
        None => "no partition table found",
    };
    let what = if d.silent {
        "What is on this disk is not known.".to_string()
    } else if d.unread_gpt() {
        "The partition table could not be read.".to_string()
    } else {
        format!(
            "{}{}, {}{}.",
            table[..1].to_uppercase(),
            &table[1..],
            count(d.partitions.len(), "partition"),
            if d.has_windows { ", Windows found" } else { "" }
        )
    };
    if d.in_use {
        return Some(item(id, title, Status::Action, format!("{what} The system running now is on it, so the installer does not offer it."), "To install on this disk, start the computer from the Nizho USB stick."));
    }
    if d.size_bytes < MIN_FREE {
        return Some(item(id, title, Status::Action, format!("{what} Nizho needs a disk of at least {}.", gb(MIN_FREE)), "Use a bigger disk."));
    }
    if let Err(why) = plan::readable(d) {
        return Some(item(id, title, Status::Action, format!("{what} Nizho cannot be installed on it."), why));
    }
    if d.lost_gpt() {
        return Some(item(id, title, Status::Action, format!("{what} Only an old entry for it is left, so Nizho can be installed here only by erasing the whole disk."), "Files may still be on this disk. If anything on it is needed, use another disk."));
    }
    if d.partitions.is_empty() {
        return Some(match &d.fs {
            Some(fs) => item(id, title, Status::Action, format!("{what} The disk holds {fs} data directly."), "Look at what is on this disk before choosing it: installing there replaces it."),
            None => item(id, title, Status::Fine, format!("{what} The installer can use the whole disk."), ""),
        });
    }
    let largest = d.largest_gap().map(|g| g.size).unwrap_or(0);
    let unread = d.partitions.iter().filter(|p| p.part.ptype.eq_ignore_ascii_case(disk::ESP) && p.fs.as_deref() == Some("vfat")).count() > d.esps.len();
    if unread {
        return Some(item(id, title, Status::Unknown, format!("{what} An EFI partition on it could not be opened, so room for installing next to it is not known."), "Restart the computer and run the check again."));
    }
    Some(match plan::check_mode(d, Mode::Free, VENDOR) {
        Ok(()) => {
            let new_esp = matches!(plan::choose_esp(&d.esps, largest, VENDOR), Ok(plan::EspChoice::New { .. }));
            let need = if new_esp { MIN_FREE + plan::NEW_ESP_SIZE } else { MIN_FREE };
            item(id, title, Status::Fine, format!("{what} Largest free area {}; installing next to what is there needs {}.", gb(largest), gb(need)), "")
        }
        // The refusal carries the free and the needed sizes.
        Err(why) => item(id, title, Status::Action, format!("{what} Nizho can't be installed next to what is there yet."), why),
    })
}

fn bitlocker_item(f: &Facts) -> Item {
    const T: &str = "BitLocker";
    let id = "bitlocker";
    let found: Vec<&str> = f.disks.iter().flatten().flat_map(|d| d.bitlocker.iter().map(String::as_str)).collect();
    if !found.is_empty() {
        return item(
            id,
            T,
            Status::Action,
            format!("Windows locks its disk with BitLocker ({}).", found.join(", ")),
            "Write down the BitLocker recovery key before you install or change BIOS settings. On many home laptops it is in the Microsoft account Windows uses (account.microsoft.com/devices/recoverykey). You can go on when you have the key.",
        );
    }
    let hidden = f.pci.iter().flatten().any(|p| p.remapped_nvme > 0);
    if hidden || !f.disks.iter().flatten().any(internal) {
        return item(id, T, Status::Unknown, "The internal disk could not be read, so BitLocker could not be looked for.", "If Windows is on this laptop, save its BitLocker recovery key before changing BIOS settings.");
    }
    if let Some(d) = f.disks.iter().flatten().find(|d| d.silent) {
        return item(id, T, Status::Unknown, format!("The disk {} did not answer, so BitLocker could not be looked for on it.", d.path), "If Windows is on it, have its BitLocker recovery key written down before you install.");
    }
    item(id, T, Status::Fine, "No BitLocker partition was found on the disks listed here.", "")
}

fn network_items(f: &Facts) -> Vec<Item> {
    const WAY_ROUND: &str = "Installing from the USB stick needs no network. For a connection afterwards, a USB network adapter or USB tethering from a phone may work.";
    let mut out = Vec::new();
    for p in f.pci.iter().flatten().filter(|p| p.class >> 16 == 0x02) {
        let title = match p.class >> 8 {
            0x0280 => "Wi-Fi adapter",
            0x0200 => "Wired network adapter",
            _ => "Network adapter",
        };
        let id = format!("network:{}", p.address);
        out.push(match &p.driver {
            Some(d) if p.has_netdev => item(id, title, Status::Fine, format!("{}: driver {d} loaded and an interface is present. Connecting was not tested.", p.label()), ""),
            Some(d) => item(id, title, Status::Action, format!("{}: driver {d} loaded, but no network interface appeared (missing firmware is one cause).", p.label()), WAY_ROUND),
            None => item(id, title, Status::Action, format!("{}: no driver is loaded for it.", p.label()), WAY_ROUND),
        });
    }
    for n in &f.other_net {
        out.push(item(
            format!("network:{}", n.name),
            "Network adapter",
            Status::Fine,
            format!("{} ({}): driver {} loaded and an interface is present. Connecting was not tested.", n.name, n.bus.to_uppercase(), n.driver.as_deref().unwrap_or("unknown")),
            "",
        ));
    }
    if out.is_empty() {
        out.push(item("network", "Network adapters", Status::Unknown, "No network adapter was found.", "If the laptop has one, check that it is not turned off in the BIOS settings."));
    }
    out
}

fn graphics_items(f: &Facts) -> Vec<Item> {
    let mut out: Vec<Item> = f
        .pci
        .iter()
        .flatten()
        .filter(|p| p.class >> 16 == 0x03)
        .map(|p| {
            let id = format!("graphics:{}", p.address);
            match &p.driver {
                Some(d) => {
                    let nvidia = if d == "nouveau" { " This is the open driver; Nizho does not include NVIDIA's own." } else { "" };
                    item(id, "Graphics", Status::Fine, format!("{}: driver {d} in use.{nvidia}", p.label()), "")
                }
                None => item(
                    id,
                    "Graphics",
                    Status::Action,
                    format!("{}: no driver is in use for it.", p.label()),
                    "If the BIOS settings offer a graphics mode, try the other one and run the check again. External screens wired to this card may not work.",
                ),
            }
        })
        .collect();
    if out.is_empty() {
        out.push(item("graphics", "Graphics", Status::Unknown, "No graphics card could be read.", ""));
    }
    out
}

fn power_item(f: &Facts) -> Item {
    const T: &str = "Power";
    let id = "power";
    let Some(p) = &f.power else {
        return item(id, T, Status::Unknown, "The battery and charger could not be read.", "Connect the charger before installing.");
    };
    let level = p.percent.map(|n| format!(" Battery at {n}%.")).unwrap_or_default();
    match (p.battery, p.charger) {
        (false, _) => item(id, T, Status::Fine, "No battery was found.", ""),
        (true, Some(true)) => item(id, T, Status::Fine, format!("The charger is connected.{level}"), ""),
        (true, Some(false)) => item(id, T, Status::Action, format!("Running on battery.{level}"), "Connect the charger before installing."),
        (true, None) => item(id, T, Status::Unknown, format!("Whether a charger is connected could not be read.{level}"), "Connect the charger before installing."),
    }
}

fn memory_item(f: &Facts) -> Item {
    const T: &str = "Memory";
    let id = "memory";
    match f.mem_kib {
        None => item(id, T, Status::Unknown, "The amount of memory could not be read.", ""),
        Some(k) => {
            let have = format!("{:.1} GB usable.", k as f64 / (1024.0 * 1024.0));
            if k < LOW_MEMORY_KIB {
                item(id, T, Status::Action, format!("{have} 4 GB or more is recommended."), "Add memory if the laptop allows it. Without that, expect it to be slow.")
            } else {
                item(id, T, Status::Fine, format!("{have} Nizho has no measured minimum of its own; Fedora recommends 4 GB."), "")
            }
        }
    }
}

/// The lines for a set of facts. Pure.
pub fn evaluate(f: &Facts) -> Report {
    let mut items: Vec<Item> = boot_items(f).into();
    items.push(storage_item(f));
    items.extend(f.disks.iter().flatten().filter_map(disk_item));
    items.push(bitlocker_item(f));
    items.extend(network_items(f));
    items.extend(graphics_items(f));
    items.push(power_item(f));
    items.push(memory_item(f));
    Report { items }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win_disk() -> Disk {
        let mut d: Disk = serde_json::from_str(include_str!("../tests/fixtures/disk-windows-free.json")).unwrap();
        d.in_use = false;
        d.removable = false;
        d.transport = Some("nvme".into());
        d
    }
    fn laptop() -> Facts {
        serde_json::from_str(include_str!("../tests/fixtures/check-laptop.json")).unwrap()
    }
    fn full(disks: Vec<Disk>) -> Facts {
        Facts { disks: Some(disks), ..laptop() }
    }
    fn get<'a>(r: &'a Report, id: &str) -> &'a Item {
        r.items.iter().find(|i| i.id.starts_with(id)).unwrap_or_else(|| panic!("no {id}"))
    }

    #[test]
    fn a_disk_with_unknown_sectors_is_not_called_ready() {
        let mut d = win_disk();
        (d.partitions, d.gaps, d.sector) = (Vec::new(), Vec::new(), 520);
        let r = evaluate(&full(vec![d]));
        let i = get(&r, "disk:/dev/vdb");
        assert!(i.status == Status::Action && i.action.contains("sectors of 520 bytes"), "{i:?}");
    }

    #[test]
    fn a_gpt_that_could_not_be_read_is_not_called_an_mbr() {
        let mut d = win_disk();
        d.has_windows = false;
        d.table = Some("dos".into());
        d.partitions.truncate(1);
        d.partitions[0].part.ptype = "ee".into();
        for (gone, says, does) in [(false, "Nizho cannot be installed on it", "Connect the disk directly"), (true, "only by erasing the whole disk", "use another disk")] {
            d.gpt_gone = gone;
            let r = evaluate(&full(vec![d.clone()]));
            let i = get(&r, "disk:/dev/vdb");
            assert!(i.status == Status::Action && i.detail.starts_with("The partition table could not be read.") && i.detail.contains(says) && i.action.contains(does), "{i:?}");
            assert!(!i.detail.contains("MBR") && !i.detail.contains("1 partition"), "{i:?}");
        }
    }

    #[test]
    fn a_laptop_with_room_has_nothing_to_do() {
        let mut d = win_disk();
        d.gaps[0].size = 60 * plan::GIB;
        let r = evaluate(&full(vec![d]));
        for i in &r.items {
            assert_eq!(i.status, Status::Fine, "{i:?}");
        }
        assert!(get(&r, "disk:").detail.contains("Largest free area 60.0 GB"));
        assert!(get(&r, "graphics").detail.contains("driver i915"));
    }

    #[test]
    fn no_line_ever_promises_that_the_laptop_works() {
        for f in [full(vec![win_disk()]), Facts::default()] {
            for i in evaluate(&f).items {
                let all = format!("{} {} {}", i.title, i.detail, i.action).to_lowercase();
                assert!(!all.contains("will work") && !all.contains("compatible") && !all.contains("supported"), "{all}");
                assert!(i.status != Status::Action || !i.action.is_empty(), "{i:?}");
            }
        }
    }

    #[test]
    fn nothing_readable_is_never_fine() {
        let r = evaluate(&Facts { disk_error: "lsblk failed".into(), ..Default::default() });
        for i in &r.items {
            assert_eq!(i.status, Status::Unknown, "{i:?}");
        }
    }

    #[test]
    fn little_free_space_says_what_to_do() {
        // The fixture's free area is 34.7 GiB.
        let r = evaluate(&full(vec![win_disk()]));
        let i = get(&r, "disk:");
        assert_eq!(i.status, Status::Action);
        assert!(i.action.contains("Disk Management"), "{}", i.action);
    }

    #[test]
    fn mbr_and_bitlocker_need_action() {
        let mut d = win_disk();
        d.table = Some("dos".into());
        d.bitlocker = vec!["/dev/vdb3".into()];
        let r = evaluate(&full(vec![d]));
        assert!(get(&r, "disk:").detail.starts_with("MBR partition table"));
        assert!(get(&r, "disk:").action.contains("the old way (MBR)"));
        let b = get(&r, "bitlocker");
        assert_eq!(b.status, Status::Action);
        assert!(b.detail.contains("/dev/vdb3") && b.action.contains("recovery key"));
    }

    #[test]
    fn an_unopened_efi_partition_is_not_judged() {
        let mut d = win_disk();
        d.esps.clear();
        let r = evaluate(&full(vec![d]));
        assert_eq!(get(&r, "disk:").status, Status::Unknown);
    }

    #[test]
    fn no_internal_disk_with_vmd_or_raid() {
        let mut f: Facts = serde_json::from_str(include_str!("../tests/fixtures/check-rst-hidden.json")).unwrap();
        let r = evaluate(&f);
        let s = get(&r, "storage");
        assert_eq!(s.status, Status::Action);
        assert!(s.detail.starts_with("1 NVMe disk is hidden behind Intel RST") && s.action.contains("AHCI"), "{s:?}");
        assert_eq!(get(&r, "bitlocker").status, Status::Unknown);
        // Without the remapped count: no disk at all, but a RAID controller is there.
        f.pci.as_mut().unwrap()[0].remapped_nvme = 0;
        let s = evaluate(&f);
        let s = get(&s, "storage");
        assert!(s.detail.starts_with("No internal disk is visible. A storage controller in RAID"), "{}", s.detail);
        // The stick itself is not counted as an internal disk, nor listed.
        assert!(!r.items.iter().any(|i| i.id.starts_with("disk:")));
        // A disk visible behind VMD is fine, and says how to tell if one is missing.
        let p = &mut f.pci.as_mut().unwrap()[0];
        p.driver = Some("vmd".into());
        f.disks.as_mut().unwrap().push(win_disk());
        let r = evaluate(&f);
        assert_eq!(get(&r, "storage").status, Status::Fine);
        assert!(get(&r, "storage").detail.contains("driver vmd"));
    }

    #[test]
    fn missing_drivers_battery_and_memory() {
        let f: Facts = serde_json::from_str(include_str!("../tests/fixtures/check-rst-hidden.json")).unwrap();
        let r = evaluate(&f);
        let wifi = get(&r, "network:0000:02:00.0");
        assert_eq!((wifi.status, wifi.title.as_str()), (Status::Action, "Wi-Fi adapter"));
        assert!(wifi.detail.contains("no driver is loaded") && wifi.detail.contains("14e4:43a0"));
        let wired = get(&r, "network:0000:03:00.0");
        assert!(wired.status == Status::Action && wired.detail.contains("no network interface appeared"));
        assert_eq!(get(&r, "graphics").status, Status::Action);
        assert_eq!(get(&r, "power").status, Status::Action);
        assert!(get(&r, "power").detail.contains("41%"));
        assert_eq!(get(&r, "memory").status, Status::Action);
        assert_eq!(get(&r, "boot-mode").status, Status::Action);
        assert_eq!(get(&r, "secure-boot").status, Status::Unknown);
    }

    #[test]
    fn lspci_names() {
        let m = parse_lspci("0000:00:02.0 \"VGA compatible controller\" \"Intel Corporation\" \"CometLake-U GT2 [UHD Graphics]\" -r02 \"Nokia\" \"Device 1234\"\n");
        assert_eq!(m["0000:00:02.0"], "Intel Corporation CometLake-U GT2 [UHD Graphics]");
    }

    #[test]
    fn reads_a_file_tree() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("nizho-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |p: &str, v: &[u8]| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, v).unwrap();
        };
        put("sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c", &[6, 0, 0, 0, 1]);
        let dev = "sys/bus/pci/devices/0000:00:14.3";
        put(&format!("{dev}/class"), b"0x028000\n");
        put(&format!("{dev}/vendor"), b"0x8086\n");
        put(&format!("{dev}/device"), b"0x02f0\n");
        put(&format!("{dev}/net/wlo1/mtu"), b"1500\n");
        symlink("../../../bus/pci/drivers/iwlwifi", root.join(dev).join("driver")).unwrap();
        put("sys/class/power_supply/BAT0/type", b"Battery\n");
        put("sys/class/power_supply/BAT0/capacity", b"77\n");
        put("sys/class/power_supply/AC/type", b"Mains\n");
        put("sys/class/power_supply/AC/online", b"0\n");
        put("sys/class/power_supply/hidpp/type", b"Battery\n");
        put("sys/class/power_supply/hidpp/scope", b"Device\n");
        put("proc/meminfo", b"MemTotal:        8000000 kB\nMemFree: 1 kB\n");
        let f = read_system(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!((f.uefi, f.secure_boot, f.mem_kib), (Some(true), Some(true), Some(8000000)));
        let p = &f.pci.unwrap()[0];
        assert_eq!((p.class, p.vendor, p.device, p.driver.as_deref(), p.has_netdev), (0x028000, 0x8086, 0x02f0, Some("iwlwifi"), true));
        let w = f.power.unwrap();
        assert_eq!((w.battery, w.charger, w.percent), (true, Some(false), Some(77)));
        // A tree with nothing in it reads as unknown, not as "no".
        let none = read_system(Path::new("/nonexistent-nizho-check"));
        assert!(none.uefi.is_none() && none.pci.is_none() && none.power.is_none() && none.mem_kib.is_none());
    }

    /// The charger as read from a made-up power_supply folder: (supply, type, scope, status, online).
    fn charger(name: &str, supplies: &[(&str, &str, &str, &str, &str)]) -> (bool, Option<bool>) {
        let root = std::env::temp_dir().join(format!("nizho-check-power-{}-{name}", std::process::id()));
        for (supply, kind, scope, status, online) in supplies {
            let d = root.join("sys/class/power_supply").join(supply);
            std::fs::create_dir_all(&d).unwrap();
            for (f, v) in [("type", kind), ("scope", scope), ("status", status), ("online", online)] {
                if !v.is_empty() {
                    std::fs::write(d.join(f), format!("{v}\n")).unwrap();
                }
            }
        }
        let p = read_system(&root).power.unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        (p.battery, p.charger)
    }

    #[test]
    fn the_battery_status_tells_when_the_charger_does_not() {
        let ac = ("AC", "Mains", "", "", "0");
        for status in ["Charging", "Full", "Not charging"] {
            assert_eq!(charger("status", &[ac, ("BAT0", "Battery", "", status, "")]), (true, Some(true)), "{status}");
        }
        assert_eq!(charger("status", &[ac, ("BAT0", "Battery", "", "Unknown", "")]), (true, Some(false)));
        assert_eq!(charger("status", &[("BAT0", "Battery", "", "Discharging", "")]), (true, Some(false)));
        assert_eq!(charger("status", &[("BAT0", "Battery", "", "Unknown", "")]), (true, None));
        // A mouse's battery says nothing about the computer's.
        let mouse = ("hidpp", "Battery", "Device", "Charging", "");
        assert_eq!(charger("status", &[ac, mouse]), (false, Some(false)));
        assert_eq!(charger("status", &[ac, mouse, ("BAT0", "Battery", "", "Discharging", "")]), (true, Some(false)));
    }

    #[test]
    fn of_two_batteries_the_one_in_use_tells() {
        let ac = |online| ("AC", "Mains", "", "", online);
        let bat = |name, status| (name, "Battery", "", status, "");
        for idle in ["Not charging", "Full"] {
            assert_eq!(charger("two", &[ac("0"), bat("BAT0", idle), bat("BAT1", "Discharging")]), (true, Some(false)), "{idle}");
            assert_eq!(charger("two", &[ac("0"), bat("BAT0", "Discharging"), bat("BAT1", idle)]), (true, Some(false)), "{idle}");
            assert_eq!(charger("two", &[ac("0"), bat("BAT0", idle), bat("BAT1", "Charging")]), (true, Some(true)), "{idle}");
            assert_eq!(charger("two", &[ac("1"), bat("BAT0", idle), bat("BAT1", "Discharging")]), (true, Some(true)), "{idle}");
        }
    }

    #[test]
    fn a_charger_on_either_usb_c_port_counts() {
        let bat = ("BAT0", "Battery", "", "Discharging", "");
        let port = ("ucsi1", "USB", "", "Not charging", "0");
        assert_eq!(charger("ports", &[port, ("ucsi2", "USB", "", "", "0"), bat]), (true, Some(false)));
        for online in ["1", "2"] {
            assert_eq!(charger("ports", &[port, ("ucsi2", "USB", "", "", online), bat]), (true, Some(true)), "{online}");
        }
    }
}
