//! The Nizho hotspot: settings, the join code, the NetworkManager calls and the service that
//! keeps a hotspot only for as long as it is wanted.
//!
//! What it does not do: it does not decide who may join beyond the password, and "blocked"
//! devices are handled by `/usr/libexec/nizho-hotspot-devices`, which stops an address, not a
//! person. Nothing here should be worded as more than that.

pub mod clock;
pub mod code;
pub mod config;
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
    BadChoice,
    Settings(&'static str),
    BlockedList,
    Random,
    NoUser,
    /// What was being done, and the D-Bus error NAME (never its message).
    NetworkManager(&'static str, String),
    DidNotStart,
    Bus(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoWifi => write!(f, "No Wi-Fi adapter was found."),
            Error::CannotShare => write!(f, "This Wi-Fi adapter can't make a hotspot."),
            Error::BadChoice => write!(f, "Choose 5, 10, 30 or 60 minutes, or never."),
            Error::Settings(what) => write!(f, "The hotspot settings could not be {what}."),
            Error::BlockedList => write!(f, "The list of blocked devices could not be loaded, so the hotspot was turned off again."),
            Error::NoUser => write!(f, "Could not find out which account this is."),
            Error::Random => write!(f, "The system gave no random numbers for a new password."),
            Error::NetworkManager(doing, name) => write!(f, "The network service refused while {doing} ({name})."),
            Error::DidNotStart => write!(f, "The hotspot did not start."),
            Error::Bus(what) => write!(f, "Could not reach {what}."),
        }
    }
}

impl std::error::Error for Error {}
