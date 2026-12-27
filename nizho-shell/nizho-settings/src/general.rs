//! General: the Plasma pages the setup points to ("you can change it later in Settings").

use crate::devices::Device;

/// General's rows that open Plasma's own page, in three groups. No icons: the page's other rows have none.
pub const LANGUAGE_AND_TIME: &[Device] = &[
    Device {
        module: "kcm_regionandlang",
        title: "Language and region",
        subtitle: "The language of the desktop, and how dates and numbers look.",
        icon: "",
    },
    Device {
        module: "kcm_clock",
        title: "Date and time zone",
        subtitle: "The clock, the date and your time zone.",
        icon: "",
    },
];

pub const ACCOUNTS_AND_APPS: &[Device] = &[
    Device {
        module: "kcm_users",
        title: "Users and password",
        subtitle: "Change your password or picture, and add other accounts.",
        icon: "",
    },
    Device {
        module: "kcm_componentchooser",
        title: "Default apps",
        subtitle: "Which app opens web links, mail, music and other files.",
        icon: "",
    },
];

pub const SCREEN_AND_POWER: &[Device] = &[
    Device {
        module: "kcm_powerdevilprofilesconfig",
        title: "Sleep and lid",
        subtitle: "What closing the lid does, and when the screen turns off or the computer sleeps.",
        icon: "",
    },
    Device {
        module: "kcm_screenlocker",
        title: "Screen locking",
        subtitle: "When and how the screen locks.",
        icon: "",
    },
    Device {
        module: "kcm_sddm",
        title: "Sign-in screen",
        subtitle: "Where you sign in. Changes ask for an administrator\u{2019}s password.",
        icon: "",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_opens_a_plasma_module() {
        for d in LANGUAGE_AND_TIME.iter().chain(ACCOUNTS_AND_APPS).chain(SCREEN_AND_POWER) {
            assert!(d.module.starts_with("kcm_"), "{}", d.module);
            assert!(!d.title.is_empty() && d.subtitle.ends_with('.'));
        }
    }
}
