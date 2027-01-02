//! Battery saver switch: follows `org.nizho.Priority` (session bus) and UPower's `OnBattery` (system bus).
//! The service holds the saver on while on battery at 20% or less, or when the switch (BatterySaver) is on;
//! `Active` says whether it is on right now, `BatterySaverNote` why it is not, or not fully. This file only
//! decides what the row shows.

use gtk4::glib::{self, prelude::*};

pub const ROW_TITLE: &str = "Battery saver";
pub const ERROR_TEXT: &str = "Couldn't change this.";
pub const TURNING_ON: &str = "Turning on…";
pub const TURNING_OFF: &str = "Turning off…";

const ON_BATTERY: &str = "Slows apps in the background and uses the power saver profile until you plug in. Turns on by itself at 20%.";
const ON_AC: &str = "Turns off when you plug in.";
const AUTOMATIC: &str = "On because the battery is at 20% or less.";
const OTHER_PROFILE: &str = "Off because another power profile was chosen.";
const SWITCHED_OFF: &str = "Off until you plug in once, then it turns on by itself at 20% again.";
const NO_PROFILE: &str = "Couldn't turn this on. The power saver profile did not start.";
const ONLY_APPS: &str = "Slows apps in the background. The power saver profile did not start.";

/// What the row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaverView {
    pub active: bool,
    pub sensitive: bool,
    pub subtitle: &'static str,
}

/// `manual` is the service's BatterySaver, `active` its Active, `note` its BatterySaverNote. The switch is On
/// only while the saver is.
pub fn view(on_battery: bool, active: bool, manual: bool, note: &str) -> SaverView {
    if !on_battery {
        // The service refuses to turn it on while plugged in, and plugging in clears it.
        return SaverView { active: false, sensitive: false, subtitle: ON_AC };
    }
    let subtitle = match (active, note) {
        (true, "no-profile") => ONLY_APPS,
        (true, _) if !manual => AUTOMATIC,
        (false, "no-profile") => NO_PROFILE,
        (false, "other-profile") => OTHER_PROFILE,
        (false, "switched-off") => SWITCHED_OFF,
        _ => ON_BATTERY,
    };
    SaverView { active, sensitive: true, subtitle }
}

/// The arguments of `Properties.Set` (the screen saver uses it too). The value goes in as it is: a tuple boxes its variants
/// by itself, and a value boxed twice is refused by the service ("incorrect type").
pub fn set_args(interface: &str, name: &str, value: glib::Variant) -> glib::Variant {
    (interface, name, value).to_variant()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_ac_is_off_and_locked() {
        for (a, m) in [(false, false), (true, true), (true, false), (false, true)] {
            for note in ["", "other-profile", "no-profile", "switched-off"] {
                let v = view(false, a, m, note);
                assert!(!v.active && !v.sensitive, "active={a} manual={m}");
                assert_eq!(v.subtitle, "Turns off when you plug in.");
            }
        }
    }

    #[test]
    fn battery_off() {
        assert_eq!(view(true, false, false, ""), SaverView { active: false, sensitive: true, subtitle: ON_BATTERY });
    }

    #[test]
    fn battery_manual_on() {
        assert_eq!(view(true, true, true, ""), SaverView { active: true, sensitive: true, subtitle: ON_BATTERY });
    }

    #[test]
    fn battery_automatic_at_20() {
        let v = view(true, true, false, "");
        assert!(v.active && v.sensitive);
        assert_eq!(v.subtitle, "On because the battery is at 20% or less.");
    }

    #[test]
    fn on_only_while_it_is_on() {
        for note in ["", "other-profile", "no-profile"] {
            assert!(!view(true, false, true, note).active);
            assert!(view(true, true, false, note).active);
        }
    }

    #[test]
    fn says_why_it_is_not_on_or_not_fully() {
        assert_eq!(view(true, false, false, "switched-off").subtitle, "Off until you plug in once, then it turns on by itself at 20% again.");
        assert_eq!(view(true, false, false, "other-profile").subtitle, "Off because another power profile was chosen.");
        assert_eq!(view(true, false, false, "no-profile").subtitle, "Couldn't turn this on. The power saver profile did not start.");
        assert_eq!(view(true, true, false, "no-profile").subtitle, "Slows apps in the background. The power saver profile did not start.");
    }

    #[test]
    fn the_value_is_boxed_once() {
        // A value boxed twice is what kept the switch from ever turning on.
        let args = set_args("org.nizho.Priority", "BatterySaver", true.to_variant());
        assert_eq!(args.type_().as_str(), "(ssv)");
        assert_eq!(args.child_value(2).as_variant().and_then(|v| v.get::<bool>()), Some(true));
    }
}
