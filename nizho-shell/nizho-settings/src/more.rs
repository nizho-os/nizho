//! The sections that stand after an ordinary page's own controls: what this computer is, keys and
//! commands, what a setting leaves out, and the pages that go with it. Only what was read, what the
//! programs named here do, or a page that exists; a value that cannot be read has no line.

use crate::columns::Place;
use crate::parts::{self, Fact};
use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};

fn lines(title: &str, list: &[&str]) -> gtk4::Box {
    parts::section(title, list.iter().map(|t| parts::sentence(t)).collect())
}

fn values(title: &str, list: &[(&str, String)]) -> gtk4::Box {
    parts::section(title, list.iter().map(|(k, v)| parts::long_fact(k, v)).collect())
}

fn related(list: &[(&str, &str, &str)]) -> gtk4::Box {
    parts::section("Related", list.iter().map(|(icon, name, page)| {
        let shown = match *page {
            "Privacy/permissions" => "App permissions",
            "Privacy/firewall" => "Firewall",
            "General/health" => "Health",
            page => page,
        };
        parts::link(Some(icon), name, None, if shown == *name { "" } else { shown }, page)
    }).collect())
}

// ── this computer ───────────────────────────────────────────────────────────

fn processor(cpuinfo: &str) -> Option<String> {
    let name = cpuinfo.lines().find_map(|l| l.strip_prefix("model name")?.split_once(':'))?.1;
    let name = name.replace("(R)", "").replace("(TM)", "");
    let name = name.split(" @ ").next()?.split(" w/ ").next()?;
    Some(name.split_whitespace().filter(|w| *w != "CPU").collect::<Vec<_>>().join(" ")).filter(|n| !n.is_empty())
}

/// What the system can use; the part the firmware or graphics keeps is not counted.
fn memory(meminfo: &str) -> Option<String> {
    let kib: f64 = meminfo.lines().find_map(|l| l.strip_prefix("MemTotal:"))?.split_whitespace().next()?.parse().ok()?;
    Some(format!("{:.1} GB usable", kib * 1024.0 / 1e9))
}

fn running_for(uptime: &str) -> Option<String> {
    let minutes = uptime.split_whitespace().next()?.parse::<f64>().ok()? as u64 / 60;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    let plural = if days == 1 { "" } else { "s" };
    Some(match (days, hours) {
        (0, 0) => format!("{minutes} min"),
        (0, _) => format!("{hours} h {minutes} min"),
        _ => format!("{days} day{plural} {hours} h"),
    })
}

/// The home folder's disk.
fn storage() -> Option<String> {
    let info = gio::File::for_path(glib::home_dir()).query_filesystem_info("filesystem::size,filesystem::free", gio::Cancellable::NONE).ok()?;
    storage_words(info.attribute_uint64("filesystem::free"), info.attribute_uint64("filesystem::size"))
}

fn storage_words(free: u64, size: u64) -> Option<String> {
    let (free_gb, _, size_gb) = gigabytes(free, size);
    (size > 0 && free <= size).then(|| format!("{free_gb} GB free of {size_gb} GB"))
}

/// A disk in whole gigabytes, as every page says it: (free, used, size). The size is the nearest
/// number, free space is never told higher than it is, and free and used make up the size.
pub fn gigabytes(free: u64, size: u64) -> (u64, u64, u64) {
    const GB: u64 = 1_000_000_000;
    let (free, size) = (free / GB, (size + GB / 2) / GB);
    (free, size.saturating_sub(free), size)
}

/// The EFI variable is four bytes of attributes and then 1 or 0.
fn secure_boot(variable: &[u8]) -> Option<&'static str> {
    match variable {
        [_, _, _, _, 1] => Some("On"),
        [_, _, _, _, 0] => Some("Off"),
        _ => None,
    }
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn reported(list: Vec<(&'static str, Option<String>)>) -> Vec<(&'static str, String)> {
    list.into_iter().filter_map(|(k, v)| Some((k, v?))).collect()
}

/// Processor, memory and storage, as General and Health name them.
pub fn hardware() -> Vec<(&'static str, String)> {
    reported(vec![("Processor", processor(&read("/proc/cpuinfo"))), ("Memory", memory(&read("/proc/meminfo"))), ("Storage", storage())])
}

fn started() -> Vec<(&'static str, String)> {
    let kernel = read("/proc/sys/kernel/osrelease").trim().to_string();
    let efi = std::path::Path::new("/sys/firmware/efi").exists();
    let variable = std::fs::read("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c").unwrap_or_default();
    reported(vec![
        ("Kernel", Some(kernel).filter(|k| !k.is_empty())),
        ("Started with", Some(if efi { "UEFI" } else { "BIOS" }.into())),
        ("Secure Boot", secure_boot(&variable).map(str::to_string)),
        ("Running for", running_for(&read("/proc/uptime"))),
    ])
}

// ── the pages ───────────────────────────────────────────────────────────────

/// The keys as Nizho sets them (docs/SHORTCUTS.md), only those that were pressed in a test.
const WINDOW_KEYS: [(&str, &str); 6] = [
    ("All windows and desktops", "Meta + W"),
    ("Tile on the left or right half", "Meta + \u{2190} or \u{2192}"),
    ("Change the tile layout", "Meta + T"),
    ("All desktops as a grid", "Meta + G"),
    ("Next desktop", "Meta + Ctrl + \u{2192}"),
    ("Close the window", "Alt + F4"),
];
const NIZHO_KEYS: [(&str, &str); 6] = [
    ("The whole list of keys", "Meta + /"),
    ("App launcher", "Meta"),
    ("Convert a file", "Meta + Alt + C"),
    ("Edit a file", "Meta + Alt + E"),
    ("Terminal", "Ctrl + Alt + T"),
    ("Lock the screen", "Meta + L"),
];

fn keys(title: &str, list: &[(&str, &str)]) -> gtk4::Box {
    values(title, &list.iter().map(|(k, v)| (*k, v.to_string())).collect::<Vec<_>>())
}

pub fn desktop() -> Vec<gtk4::Box> {
    vec![
        keys("Keys for windows and desktops, as Nizho sets them", &WINDOW_KEYS),
        keys("More keys", &NIZHO_KEYS),
        related(&[("palette", "Wallpaper, colours and the dock", "Appearance"), ("devices", "Screens, keyboards and mice", "Devices"), ("hand-swipe-right", "Touchpad gestures", "Devices/touchpad")]),
        lines("To change a key", &["Open System Settings, Shortcuts. The keys here are the ones a new account starts with."]),
    ]
}

/// The screens as the desktop reports them, read again each time the page is shown.
pub fn screens() -> gtk4::Box {
    let holder = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    holder.connect_map(|holder| {
        while let Some(child) = holder.first_child() {
            holder.remove(&child);
        }
        let monitors = WidgetExt::display(holder).monitors();
        let facts: Vec<Fact> = (0..monitors.n_items()).filter_map(|i| monitors.item(i).and_downcast::<gdk::Monitor>()).map(|m| {
            let name = [m.model(), m.connector()].into_iter().flatten().map(|n| n.to_string()).find(|n| !n.trim().is_empty());
            let size = m.geometry();
            // The exact scale is in GTK 4.14 and newer; the older whole number is rounded up.
            let exact = m.find_property("scale").map(|_| m.property::<f64>("scale"));
            let scale = exact.filter(|s| *s > 0.0).unwrap_or(f64::from(m.scale_factor()));
            let pixels = |v: i32| (f64::from(v) * scale).round() as i32;
            parts::long_fact(&name.unwrap_or_else(|| "Screen".into()), &screen_words(pixels(size.width()), pixels(size.height()), m.refresh_rate(), scale))
        }).collect();
        if !facts.is_empty() {
            holder.append(&parts::section("Screens connected now", facts));
        }
    });
    holder
}

fn screen_words(width: i32, height: i32, millihertz: i32, scale: f64) -> String {
    let mut said = format!("{width} \u{d7} {height}");
    if millihertz > 0 {
        said.push_str(&format!(", {} Hz", (f64::from(millihertz) / 1000.0).round()));
    }
    said.push_str(&format!(", scale {}%", (scale * 100.0).round()));
    said
}

/// The names the kernel gives to touchpads and mice.
fn pointers(proc_devices: &str) -> Vec<(&'static str, String)> {
    proc_devices.split("\n\n").filter_map(|block| {
        let field = |prefix: &str| block.lines().find_map(|l| l.strip_prefix(prefix)).map(str::trim);
        let handlers = field("H: Handlers=")?;
        let name = field("N: Name=")?.trim_matches('"').trim().to_string();
        if name.is_empty() || !handlers.split_whitespace().any(|h| h.starts_with("mouse")) {
            return None;
        }
        // A touchpad often has a second entry for the mouse it stands in for; that is not a mouse.
        let pad = !nizho_shell_common::gestures::touchpads(block).is_empty();
        let twin = name.ends_with(" Mouse") && proc_devices.contains(&name.replace(" Mouse", " Touchpad"));
        (!twin).then_some((if pad { "Touchpad" } else { "Mouse or pointer" }, name))
    }).collect()
}

/// Only those that call themselves keyboards: buttons, webcams and laptop hot keys also send keys.
fn keyboards(proc_devices: &str) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    for block in proc_devices.split("\n\n") {
        let field = |prefix: &str| block.lines().find_map(|l| l.strip_prefix(prefix)).map(str::trim);
        let name = field("N: Name=").unwrap_or_default().trim_matches('"').trim().to_string();
        let keys = field("H: Handlers=").is_some_and(|h| h.split_whitespace().any(|h| h == "kbd"));
        let name = if name.starts_with("AT Translated") { "Built in".to_string() } else { name };
        if keys && (name == "Built in" || name.to_lowercase().contains("keyboard")) && !out.iter().any(|(_, n)| *n == name) {
            out.push(("Keyboard", name));
        }
    }
    out
}

/// One camera can have several entries; the first of each (index 0) is the picture.
fn cameras() -> Vec<(&'static str, String)> {
    let Ok(dir) = std::fs::read_dir("/sys/class/video4linux") else { return Vec::new() };
    let mut names: Vec<String> = dir.flatten().map(|e| e.path())
        .filter(|p| std::fs::read_to_string(p.join("index")).is_ok_and(|i| i.trim() == "0"))
        .filter_map(|p| std::fs::read_to_string(p.join("name")).ok())
        // "Name: Name" is how many drivers write it.
        .map(|n| n.split(": ").next().unwrap_or_default().trim().to_string())
        .filter(|n| !n.is_empty()).collect();
    names.sort();
    names.dedup();
    names.into_iter().map(|n| ("Camera", n)).collect()
}

pub fn devices() -> Vec<gtk4::Box> {
    let mut out = vec![screens()];
    let input = read("/proc/bus/input/devices");
    let found = pointers(&input);
    if !found.is_empty() {
        out.push(values("Touchpads and mice found", &found));
    }
    let rest: Vec<_> = keyboards(&input).into_iter().chain(cameras()).collect();
    if !rest.is_empty() {
        out.push(values("Keyboards and cameras found", &rest));
    }
    out.push(related(&[("bluetooth", "Headphones, mice and keyboards without a cable", "Bluetooth"), ("speaker-high", "Speakers and microphones", "Sound"),
                       ("battery-high", "Screen rate on battery", "Battery"), ("squares-four", "Keys for windows and desktops", "Desktop")]));
    out
}

pub fn appearance() -> Vec<gtk4::Box> {
    vec![related(&[("squares-four", "Desktop programs and keys", "Desktop"), ("monitor", "Screen size and scale", "Devices")])]
}

/// What `nizho-backup` leaves out (its EXCLUDES and --one-file-system) and when it waits.
pub fn backup() -> Vec<gtk4::Box> {
    vec![
        lines("What is saved", &[
            "The files in your home folder, with the settings of your apps.",
            "Every backup shows all files as they were then. Only what changed takes new space.",
        ]),
        lines("What is left out", &[
            "Caches, thumbnails and the trash.",
            "Folders named node_modules, which developer tools can download again.",
            "Other drives that are opened inside your home folder.",
            "The recovery key itself. Keep a copy of it somewhere else.",
        ]),
        lines("When a backup waits", &[
            "The daily backup is skipped while the backup drive is not connected.",
            "On battery at 20% or less, it waits for the charger.",
            "While meeting mode is on, it waits until you turn that off.",
        ]),
        related(&[("arrows-clockwise", "Versions of the system", "Updates"), ("headset", "Meeting mode", "Meeting mode"), ("battery-high", "Charging and saving", "Battery")]),
    ]
}

pub fn meeting() -> Vec<gtk4::Box> {
    vec![
        lines("When it ends", &[
            "When you turn it off here, sign out or restart.",
            "It is never on by itself, also not after you sign in.",
            "What waited starts within a minute.",
        ]),
        related(&[("microphone", "Microphone and speakers", "Sound"), ("shield-check", "Camera and microphone access", "Privacy/permissions"), ("battery-high", "Battery saver and screen rate", "Battery")]),
    ]
}

pub fn updates() -> Vec<gtk4::Box> {
    vec![
        lines("How an update goes", &[
            "It downloads in the background. Nothing changes until you restart, and you choose when.",
            "Nizho's update rule asks for the project's signature on each new version.",
            "After the restart, start-up checks run. If the new version fails them three times, the previous one comes back.",
            "While meeting mode is on, downloads that have not started wait.",
        ]),
        related(&[("hard-drives", "Copies of your own files", "Backup"), ("gear-six", "Processor, memory and temperature", "General/health"), ("code", "Image status and logs", "Advanced")]),
    ]
}

pub fn advanced() -> Vec<gtk4::Box> {
    let command = |what: &'static str, text: &str| (what, text.to_string());
    vec![
        values("This computer", &started()),
        values("Commands for a terminal", &[
            command("Look for an update", "sudo bootc upgrade --check"),
            command("Go back to the previous version, then restart", "sudo bootc rollback"),
            command("Errors since the last start", "journalctl -b -p err"),
            command("Which services failed", "systemctl --failed"),
        ]),
        values("Where things are kept", &[
            command("Privacy activity", "/var/log/nizho/privacy.jsonl"),
            command("Keys for remote login", "~/.ssh/authorized_keys"),
            command("Backup settings", "~/.config/nizho/backup.json"),
        ]),
        related(&[("shield-check", "Firewall and home networks", "Privacy/firewall"), ("code", "Languages and version control", "Developer tools"), ("arrows-clockwise", "Versions of the system", "Updates")]),
    ]
}

pub fn developer() -> Vec<gtk4::Box> {
    let command = |what: &'static str, text: &str| (what, text.to_string());
    vec![
        values("The same from a terminal", &[
            command("What is set up", "nizho-dev list"),
            command("Add a package to the container", "nizho-dev add NAME"),
            command("Update the container", "nizho-dev update"),
            command("Start a local database", "nizho-dev database start NAME"),
        ]),
        related(&[("sliders-horizontal", "Remote login, logs and image status", "Advanced"), ("app-window", "What each app can reach", "Privacy/permissions")]),
    ]
}

/// Beside and under Health's own readings.
/// What stands after the readings: a word about them under them, the computer beside them.
pub fn health() -> Vec<(gtk4::Widget, Place)> {
    let mut facts = hardware();
    facts.extend(started());
    vec![
        (lines("About these readings", &[
            "The health service only reads. It changes nothing on this computer.",
            "Predicted instability is an estimate, not a certainty.",
            "Temperature is the highest of the sensors that answered.",
        ]).upcast(), Place::First),
        (values("This computer", &facts).upcast(), Place::Second),
        (related(&[("battery-high", "Charge, power used and battery age", "Battery"), ("arrows-clockwise", "Versions of the system", "Updates"), ("sliders-horizontal", "Logs", "Advanced")]).upcast(), Place::Second),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_keyboards_are_listed_and_each_once() {
        let list = "N: Name=\"AT Translated Set 2 keyboard\"\nH: Handlers=sysrq kbd event3 leds\n\nN: Name=\"Power Button\"\nH: Handlers=kbd event0\n\n\
                    N: Name=\"Desk Keyboard\"\nH: Handlers=sysrq kbd event7\n\nN: Name=\"Desk Keyboard\"\nH: Handlers=kbd event8\n";
        assert_eq!(keyboards(list), [("Keyboard", "Built in".to_string()), ("Keyboard", "Desk Keyboard".to_string())]);
        assert!(keyboards("").is_empty());
    }

    #[test]
    fn the_computer_is_named_as_it_reports_itself() {
        assert_eq!(processor("processor\t: 0\nmodel name\t: AMD Ryzen 7 7840U w/ Radeon 780M Graphics\n").as_deref(), Some("AMD Ryzen 7 7840U"));
        assert_eq!(processor("model name\t: Intel(R) Core(TM) i5-10210U CPU @ 1.60GHz\n").as_deref(), Some("Intel Core i5-10210U"));
        assert_eq!(processor("processor\t: 0\n"), None);
        assert_eq!(memory("MemTotal:       15673212 kB\n").as_deref(), Some("16.0 GB usable"));
        assert_eq!(memory(""), None);
        assert_eq!(storage_words(312_400_000_000, 510_000_000_000).as_deref(), Some("312 GB free of 510 GB"));
        assert_eq!(storage_words(0, 0), None);
        assert_eq!(storage_words(20_400_000_000, 33_750_000_000).as_deref(), Some("20 GB free of 34 GB"));
        assert_eq!(storage_words(9_900_000_000, 33_750_000_000).as_deref(), Some("9 GB free of 34 GB"));
    }

    #[test]
    fn time_since_the_start_is_short() {
        for (text, want) in [("59.0 1", "0 min"), ("8052.11 60211.00", "2 h 14 min"), ("90000 1", "1 day 1 h"), ("200000 1", "2 days 7 h")] {
            assert_eq!(running_for(text).as_deref(), Some(want));
        }
        assert_eq!(running_for(""), None);
    }

    #[test]
    fn secure_boot_is_told_only_when_the_firmware_says_it() {
        assert_eq!([&[6, 0, 0, 0, 1][..], &[6, 0, 0, 0, 0], &[], &[1]].map(secure_boot), [Some("On"), Some("Off"), None, None]);
    }

    #[test]
    fn a_screen_is_told_in_its_own_pixels() {
        assert_eq!(screen_words(2880, 1800, 119_998, 1.5), "2880 \u{d7} 1800, 120 Hz, scale 150%");
        assert_eq!(screen_words(1920, 1080, 0, 1.0), "1920 \u{d7} 1080, scale 100%");
    }

    #[test]
    fn touchpads_and_mice_are_found_by_name_and_a_touchpads_twin_is_not_a_mouse() {
        let text = "N: Name=\"AT Keyboard\"\nH: Handlers=sysrq kbd event3\n\nN: Name=\"ELAN1201:00 Mouse\"\nH: Handlers=mouse0 event5\n\n\
                    N: Name=\"ELAN1201:00 Touchpad\"\nH: Handlers=event6 mouse1\n\nN: Name=\"USB Mouse\"\nH: Handlers=mouse2 event9\n";
        assert_eq!(pointers(text).into_iter().map(|p| p.1).collect::<Vec<_>>(), ["ELAN1201:00 Touchpad", "USB Mouse"]);
    }

    #[test]
    fn the_keys_named_here_are_in_the_shortcuts_page() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/SHORTCUTS.md")).unwrap();
        for (what, keys) in WINDOW_KEYS.iter().chain(&NIZHO_KEYS) {
            let keys = keys.replace(" or ", " / ");
            assert!(text.lines().any(|l| l.starts_with(&format!("| {keys} |")) && l.contains("| Pressed")), "{what}: {keys}");
        }
    }

    #[test]
    fn what_a_backup_leaves_out_is_what_the_program_leaves_out() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../backup/nizho-backup")).unwrap();
        let line = text.lines().find(|l| l.starts_with("EXCLUDES")).unwrap();
        for part in [".cache", "Trash", "node_modules", ".thumbnails", "backup.key"] {
            assert!(line.contains(part), "{part}");
        }
        assert!(text.contains("--one-file-system") && text.contains("LOW_PERCENT = 20"));
    }
}
