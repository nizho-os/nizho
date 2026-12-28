#[cfg(feature = "gtk")]
mod announce;
#[cfg(feature = "adw")]
pub mod app;
#[cfg(feature = "bus")]
pub mod bus;
pub mod commit_identity;
pub mod disk_unlock;
pub mod dns;
pub mod dns_pause;
#[cfg(feature = "gtk")]
pub mod focus;
#[cfg(feature = "gtk")]
pub mod gesture_art;
pub mod gestures;
pub mod left_out;
#[cfg(feature = "gtk")]
pub mod a11y;
#[cfg(feature = "adw")]
pub mod motion;
pub mod sandbox;
pub mod send_port;
#[cfg(feature = "gtk")]
pub mod side_bar;
pub mod theme;
pub mod window;

pub use disk_unlock::DiskUnlock;
#[cfg(feature = "gtk")]
pub use announce::announce;
pub use dns::DnsStatus;
pub use sandbox::{BrowserSandbox, SandboxStatus};
pub use window::{window_service, Window, WindowService};

/// A name that came from outside (a network, a device, an app) as it is shown: one line, without
/// control characters, the marks that reorder the text around them, or signs that draw nothing.
pub fn plain_text(text: &str) -> String {
    text.chars()
        // The empty Braille cell stands for a space in Braille.
        .map(|c| if c == '\u{2800}' { ' ' } else { c })
        .filter(|c| !c.is_control() && !matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{00ad}' | '\u{feff}'
            | '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffc}' | '\u{e0000}'..='\u{e007f}'))
        .collect()
}

/// The same for a whole name. None when nothing is left that can be seen.
pub fn plain_name(text: &str) -> Option<String> {
    let name = plain_text(text).trim().to_string();
    name.chars().any(|c| !c.is_whitespace() && !matches!(c, '\u{200c}' | '\u{200d}' | '\u{180e}')).then_some(name)
}

/// What "Private network address" does, in the words setup, the dashboard and Settings share.
pub const PRIVATE_ADDRESS_WORDS: &str = "On Wi-Fi, a made-up hardware address for each network name, the same one each time you return to it. On a cable, a made-up address kept for each saved cable connection, usually one for every cable network. You can choose the real one in Settings.";

/// The same for "Computer name".
pub const COMPUTER_NAME_WORDS: &str = "Nizho keeps the name you give this computer, and leaves it out when it asks a network for an address.";

/// The same for "Firewall". Said through `send_port::rejects`.
pub const FIREWALL_WORDS: &str = "Rejects connections other computers try to open to this one, except phone linking and remote login at home while they are on. A port opened with another program can stay open. At home it also lets in the messages by which printers and other devices are found.";

#[cfg(test)]
mod plain_text_tests {
    #[test]
    fn a_name_from_outside_is_one_line_of_plain_text() {
        assert_eq!(super::plain_text("a\u{61c}b"), "ab");
        assert_eq!(super::plain_text("Cafe\n\u{1b}[31m\u{202e}gpj\u{0}.net"), "Cafe[31mgpj.net");
        assert_eq!(super::plain_text("மலர் இல்லம்\u{200d}"), "மலர் இல்லம்\u{200d}");
        // Signs that draw nothing: two names that differ only by these would look the same.
        assert_eq!(super::plain_text("C\u{115f}\u{1160}af\u{3164}\u{ffa0}\u{fff9}\u{fffc}e\u{e0000}\u{e0041}\u{e007f}"), "Cafe");
        // Signs that a Mongolian or a Braille name needs.
        assert_eq!(super::plain_text("\u{182d}\u{180e}\u{1820}"), "\u{182d}\u{180e}\u{1820}");
        assert_eq!(super::plain_text("\u{2809}\u{2800}\u{2801}"), "\u{2809} \u{2801}");
        assert_eq!(super::plain_name(" மலர்\u{200d}\n"), Some("மலர்\u{200d}".into()));
        for nothing in ["", " \n", "\u{3164}", "\u{200d} \u{200c}", "\u{180e}", "\u{2800}"] {
            assert_eq!(super::plain_name(nothing), None, "{nothing:?}");
        }
    }
}
