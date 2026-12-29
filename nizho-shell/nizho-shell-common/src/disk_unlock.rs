//! What is typed to open the disk when the computer starts, and the words setup and Settings use for the
//! two ways to start. The word comes from `nizho-sign-in disk`, which reads the disk's header as root.

/// Written at every start by nizho-disk-unlock.service.
pub const FILE: &str = "/run/nizho/disk-unlock";

/// What the note under the two choices says on an encrypted disk.
pub const STILL_ASKS: &str = "Nizho still asks for your password when the screen is locked, after sleep, and for important changes such as remote login.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskUnlock {
    /// The TPM chip opens the disk after a PIN.
    Pin,
    Passphrase,
    /// Not encrypted, opened by the chip alone, or not known: nobody is sure to have typed a secret.
    Other,
}

/// One way to start: its title and the line under it.
pub type Choice = (&'static str, &'static str);

impl DiskUnlock {
    pub fn read() -> Self {
        Self::from_word(&std::fs::read_to_string(FILE).unwrap_or_default())
    }

    /// Anything but the two exact words is `Other`.
    pub fn from_word(word: &str) -> Self {
        match word.trim_end_matches('\n') {
            "pin" => Self::Pin,
            "passphrase" => Self::Passphrase,
            _ => Self::Other,
        }
    }

    /// Whether a secret was typed to open the disk. Then setup suggests signing in without the password.
    pub fn typed(self) -> bool {
        self != Self::Other
    }

    /// Sign in by itself.
    pub fn automatic(self) -> Choice {
        match self {
            Self::Pin => ("Only my disk PIN",
                "Type the PIN when the computer starts, and your desktop opens. Anyone who knows the PIN can open it."),
            Self::Passphrase => ("Only my disk password",
                "Type the disk password when the computer starts, and your desktop opens. Anyone who knows the disk password can open it."),
            Self::Other => ("Sign in automatically",
                "Faster start-up. Anyone who turns on this computer goes straight to your desktop."),
        }
    }

    /// Ask for the account's password.
    pub fn password(self) -> Choice {
        match self {
            Self::Pin => ("My disk PIN, then my password",
                "For a computer you share. Your desktop opens only with your password."),
            Self::Passphrase => ("My disk password, then my sign-in password",
                "For a computer you share. Your desktop opens only with your sign-in password."),
            Self::Other => ("Ask for my password",
                "Anyone who turns on this computer needs your password to reach your desktop."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DiskUnlock::{self, *};

    #[test]
    fn only_a_typed_secret_suggests_signing_in_without_the_password() {
        assert_eq!(DiskUnlock::from_word("pin\n"), Pin);
        assert_eq!(DiskUnlock::from_word("passphrase\n"), Passphrase);
        // "chip" opens the disk with nothing typed.
        for word in ["", "none\n", "chip\n", "unknown\n", "PIN\n", "pin passphrase", " pin", "pin\nx"] {
            assert_eq!(DiskUnlock::from_word(word), Other, "{word:?}");
        }
        assert!(Pin.typed() && Passphrase.typed() && !Other.typed());
    }

    #[test]
    fn the_words_are_the_approved_ones() {
        assert_eq!(Pin.automatic(), ("Only my disk PIN",
            "Type the PIN when the computer starts, and your desktop opens. Anyone who knows the PIN can open it."));
        assert_eq!(Pin.password(), ("My disk PIN, then my password",
            "For a computer you share. Your desktop opens only with your password."));
        assert_eq!(Passphrase.automatic(), ("Only my disk password",
            "Type the disk password when the computer starts, and your desktop opens. Anyone who knows the disk password can open it."));
        // Two passwords in one line: each has its name.
        assert_eq!(Passphrase.password(), ("My disk password, then my sign-in password",
            "For a computer you share. Your desktop opens only with your sign-in password."));
        assert_eq!(Other.password().0, "Ask for my password");
        assert_eq!(Other.automatic().0, "Sign in automatically");
        assert!(!format!("{:?}{:?}", Other.automatic(), Other.password()).contains("PIN"));
    }
}
