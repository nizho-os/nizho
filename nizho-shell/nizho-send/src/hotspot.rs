//! This computer's own hotspot. Its menu and its page in Settings are not shown yet, so this window does not
//! send anybody there either.

/// Switched together with the menu's switch and the Settings page's.
pub const OFFERED: bool = false;

#[cfg(test)]
mod tests {
    use super::OFFERED;

    /// The same switch, by the names it has in the menu and in Settings.
    #[test]
    fn it_is_shown_here_when_it_is_shown_elsewhere() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut found = 0;
        for (file, name) in [
            ("desktop/plasma-quicksettings/contents/ui/pages/HotspotSlot.qml", "readonly property bool available: "),
            ("desktop/plasma-quicksettings/contents/ui/main.qml", "readonly property bool hotspotOffered: "),
            ("nizho-shell/nizho-settings/src/hotspot.rs", "pub const ENABLED: bool = "),
        ] {
            let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
            for line in text.lines().filter_map(|l| l.trim().strip_prefix(name)) {
                assert_eq!(line.trim_end_matches(';'), OFFERED.to_string(), "{file}");
                found += 1;
            }
        }
        assert!(found > 0, "the menu's switch was not found: its name changed");
    }
}
