//! The addresses of Settings' pages: what `--page`, NIZHO_SETTINGS_PAGE, the names of the programs
//! that became pages, and an already open window understand.

/// The part of a page an address names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Top,
    Privacy(&'static str),
    Health,
    Share,
    Touchpad,
    Dock,
}

const PRIVACY: [&str; 9] = ["overview", "dns", "mac", "hostname", "ipv6", "sandbox", "firewall", "activity", "permissions"];

/// The sidebar page an address belongs to, and the part of it to show.
pub fn resolve(address: &str) -> (&str, Part) {
    match address.split_once('/') {
        // The Internet page became the Wi-Fi page; phone linking is on Devices.
        None if address == "Internet" => ("Wi-Fi", Part::Top),
        Some(("Devices", "phone")) => ("Devices", Part::Top),
        Some(("Devices", "touchpad")) => ("Devices", Part::Touchpad),
        Some(("Appearance", "dock")) => ("Appearance", Part::Dock),
        Some(("Internet" | "Wi-Fi", "share")) => ("Wi-Fi", Part::Share),
        Some(("Privacy", rest)) => {
            let rest = if rest == "apps" { "permissions" } else { rest };
            ("Privacy", PRIVACY.iter().find(|k| **k == rest).map_or(Part::Top, |k| Part::Privacy(k)))
        }
        Some(("General", "health")) => ("General", Part::Health),
        // The same health page, opened from the Overview: its back arrow returns there.
        Some(("Overview", "health")) => ("Overview", Part::Health),
        Some((page, _)) => (page, Part::Top),
        None => (address, Part::Top),
    }
}

/// The address a program stands for when it is started by the name of an app that is now a page.
/// The image links those names to Settings.
pub fn of_old_name(program: &str) -> Option<&'static str> {
    match std::path::Path::new(program).file_name()?.to_str()? {
        "nizho-sound" => Some("Sound"),
        "nizho-perms" => Some("Privacy/apps"),
        "nizho-dashboard" => Some("Overview"),
        "nizho-wifi" => Some("Wi-Fi"),
        "nizho-bluetooth" => Some("Bluetooth"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_name_a_page_and_a_part_of_it() {
        assert_eq!(resolve("Sound"), ("Sound", Part::Top));
        assert_eq!(resolve("Wi-Fi"), ("Wi-Fi", Part::Top));
        assert_eq!(resolve("Internet"), ("Wi-Fi", Part::Top));
        assert_eq!(resolve("Devices/phone"), ("Devices", Part::Top));
        assert_eq!(resolve("Internet/share"), ("Wi-Fi", Part::Share));
        assert_eq!(resolve("Wi-Fi/share"), ("Wi-Fi", Part::Share));
        assert_eq!(resolve("Privacy/apps"), ("Privacy", Part::Privacy("permissions")));
        assert_eq!(resolve("Privacy/dns"), ("Privacy", Part::Privacy("dns")));
        assert_eq!(resolve("Privacy/nothing"), ("Privacy", Part::Top));
        assert_eq!(resolve("General/health"), ("General", Part::Health));
        assert_eq!(resolve("Devices/touchpad"), ("Devices", Part::Touchpad));
        assert_eq!(resolve("Appearance/dock"), ("Appearance", Part::Dock)); // the menu of the Classic dock
        assert_eq!(resolve("Appearance"), ("Appearance", Part::Top));
        assert_eq!(resolve("Overview/health"), ("Overview", Part::Health));
        assert_eq!(resolve("Overview"), ("Overview", Part::Top));
        assert_eq!(resolve("Devices"), ("Devices", Part::Top));
    }

    #[test]
    fn the_old_programs_open_their_page() {
        assert_eq!(of_old_name("/usr/bin/nizho-sound"), Some("Sound"));
        assert_eq!(of_old_name("nizho-perms"), Some("Privacy/apps"));
        assert_eq!(of_old_name("/usr/bin/nizho-wifi"), Some("Wi-Fi"));
        assert_eq!(of_old_name("nizho-bluetooth"), Some("Bluetooth"));
        assert_eq!(of_old_name("/usr/bin/nizho-dashboard"), Some("Overview"));
        assert_eq!(of_old_name("/usr/bin/nizho-settings-gtk"), None);
        assert_eq!(of_old_name(""), None);
    }
}
