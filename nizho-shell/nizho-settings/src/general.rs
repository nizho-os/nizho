//! General: the Plasma pages the setup points to ("you can change it later in Settings").

use crate::devices::Device;

/// General's rows that open Plasma's own page, in three groups. No icons: the page's other rows have none.
pub const LANGUAGE_AND_TIME: &[Device] = &[
    Device {
        module: "kcm_regionandlang",
        title: "Language and region",
        icon: "",
        opens: "",
    },
    Device {
        module: "kcm_clock",
        title: "Date and time zone",
        icon: "",
        opens: "",
    },
];

pub const ACCOUNTS_AND_APPS: &[Device] = &[
    Device {
        module: "kcm_users",
        title: "Users and password",
        icon: "",
        opens: "",
    },
    Device {
        module: "kcm_componentchooser",
        title: "Default apps",
        icon: "",
        opens: "",
    },
    Device {
        module: "kcm_notifications",
        title: "Notifications",
        icon: "",
        opens: "",
    },
    Device {
        module: "kcm_autostart",
        title: "Startup apps",
        icon: "",
        opens: "Opens Autostart",
    },
];

pub const SCREEN_AND_POWER: &[Device] = &[
    Device {
        module: "kcm_powerdevilprofilesconfig",
        title: "Sleep and lid",
        icon: "",
        opens: "Opens Power Management",
    },
    Device {
        module: "kcm_screenlocker",
        title: "Screen locking",
        icon: "",
        opens: "",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_row_leads_to_the_page_that_takes_the_sign_in_screen_away() {
        assert!(!SCREEN_AND_POWER.iter().chain(ACCOUNTS_AND_APPS).chain(LANGUAGE_AND_TIME).any(|d| d.module == "kcm_sddm"));
    }

    #[test]
    fn every_row_opens_a_plasma_module() {
        for d in LANGUAGE_AND_TIME.iter().chain(ACCOUNTS_AND_APPS).chain(SCREEN_AND_POWER) {
            assert!(d.module.starts_with("kcm_"), "{}", d.module);
            assert!(!d.title.is_empty());
        }
    }
}
