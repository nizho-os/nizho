//! The Nizho hotspot: settings, the join code, the NetworkManager calls and the service that
//! keeps a hotspot only for as long as it is wanted.
//!
//! What it does not do: it does not decide who may join beyond the password, and "blocked"
//! devices are handled by `/usr/libexec/nizho-hotspot-devices`, which stops an address, not a
//! person. Nothing here should be worded as more than that.

pub mod clock;
pub mod code;
pub mod config;
pub mod devices;
pub mod nm;
pub mod run;
pub mod secret;
pub mod service;

/// Why something could not be done. The texts are fixed: nothing from the settings (name,
/// password) and nothing NetworkManager wrote in an error message is ever put into them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NoWifi,
    CannotShare,
    WifiOff,
    BadChoice,
    BadName,
    BadPassword,
    BadAddress,
    Settings(&'static str),
    BlockedList,
    Random,
    NoUser,
    /// What was being done, and the D-Bus error NAME (never its message).
    NetworkManager(&'static str, String),
    DidNotStart,
    Bus(&'static str),
    NotOn,
    Devices,
    NotJoined,
    NotBlocked,
    ListFull,
    OwnNetwork,
    NotAllowed,
    BlockFailed,
    UnblockFailed,
}

impl Error {
    /// The word a program tells errors apart by: the last part of the D-Bus error's name, and what
    /// the `LastError` property says after a start that failed.
    pub fn word(&self) -> &'static str {
        match self {
            Error::NoWifi => "NoCard",
            Error::CannotShare => "CannotShare",
            Error::WifiOff => "WifiOff",
            Error::BadChoice => "BadChoice",
            Error::BadName => "BadName",
            Error::BadPassword => "BadPassword",
            Error::BadAddress => "BadAddress",
            Error::Settings(_) => "Settings",
            Error::BlockedList => "BlockedList",
            Error::NetworkManager(..) => "NetworkService",
            Error::DidNotStart => "DidNotStart",
            Error::NotOn => "NotOn",
            Error::Devices => "Devices",
            Error::NotJoined => "NotJoined",
            Error::NotBlocked => "NotBlocked",
            Error::ListFull => "ListFull",
            Error::OwnNetwork => "OwnNetwork",
            Error::NotAllowed => "NotAllowed",
            Error::BlockFailed => "BlockFailed",
            Error::UnblockFailed => "UnblockFailed",
            Error::Random | Error::NoUser | Error::Bus(_) => "Internal",
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoWifi => write!(f, "This computer has no Wi-Fi card."),
            Error::CannotShare => write!(f, "This Wi-Fi card can't make a hotspot."),
            Error::WifiOff => write!(f, "Wi-Fi is turned off. The hotspot needs it."),
            Error::BadChoice => write!(f, "Choose 5, 10, 30 or 60 minutes, or never."),
            Error::BadName => write!(f, "The name can have up to 32 letters, fewer in some scripts, and no space at either end."),
            Error::BadPassword => write!(f, "The password needs 8 to 63 characters: English letters, digits and signs."),
            Error::BadAddress => write!(f, "That is not a device address."),
            Error::Settings(what) => write!(f, "The hotspot settings could not be {what}."),
            Error::BlockedList => write!(f, "The list of blocked devices could not be loaded, so the hotspot was turned off again."),
            Error::NoUser => write!(f, "Could not find out which account this is."),
            Error::Random => write!(f, "The system gave no random numbers for a new password."),
            Error::NetworkManager(doing, name) => write!(f, "The network service did not start the hotspot ({doing}: {name})."),
            Error::DidNotStart => write!(f, "The hotspot did not start."),
            Error::Bus(what) => write!(f, "Could not reach {what}."),
            Error::NotOn => write!(f, "The hotspot is off."),
            Error::Devices => write!(f, "The devices could not be read."),
            Error::NotJoined => write!(f, "That device is not connected any more."),
            Error::NotBlocked => write!(f, "That device is not blocked any more."),
            Error::ListFull => write!(f, "64 devices are blocked, which is the most. Unblock one first."),
            Error::OwnNetwork => write!(f, "That device uses the address of this computer's own router. To keep it out, change the password."),
            Error::NotAllowed => write!(f, "Only the person signed in at the screen can do this."),
            Error::BlockFailed => write!(f, "Blocking did not finish. Try again."),
            Error::UnblockFailed => write!(f, "Unblocking did not finish. Try again."),
        }
    }
}

impl std::error::Error for Error {}
