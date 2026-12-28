#[cfg(feature = "gtk")]
mod announce;
#[cfg(feature = "adw")]
pub mod app;
pub mod commit_identity;
pub mod disk_unlock;
pub mod dns;
pub mod dns_pause;
#[cfg(feature = "gtk")]
pub mod gesture_art;
pub mod gestures;
#[cfg(feature = "gtk")]
pub mod a11y;
#[cfg(feature = "adw")]
pub mod motion;
pub mod sandbox;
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
/// control characters or the marks that reorder the text around them.
pub fn plain_text(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{00ad}' | '\u{feff}'))
        .collect()
}

/// What "Private network address" does, in the words setup, the dashboard and Settings share.
pub const PRIVATE_ADDRESS_WORDS: &str = "On Wi-Fi, a made-up hardware address for each network name, the same one each time you return to it. On a cable, a made-up address kept for each saved cable connection, usually one for every cable network. You can choose the real one in Settings.";

/// The same for "Computer name". The second sentence goes when Nizho keeps a name set later.
pub const COMPUTER_NAME_WORDS: &str = "Keeps the name chosen in setup. If something else changes it, Nizho sets the chosen name again.";

/// The same for "Firewall".
pub const FIREWALL_WORDS: &str = "Rejects connections other computers try to open to this one, except phone linking and remote login at home while they are on. A port opened with another program can stay open.";

#[cfg(test)]
mod plain_text_tests {
    #[test]
    fn a_name_from_outside_is_one_line_of_plain_text() {
        assert_eq!(super::plain_text("a\u{61c}b"), "ab");
        assert_eq!(super::plain_text("Cafe\n\u{1b}[31m\u{202e}gpj\u{0}.net"), "Cafe[31mgpj.net");
        assert_eq!(super::plain_text("மலர் இல்லம்\u{200d}"), "மலர் இல்லம்\u{200d}");
    }
}
