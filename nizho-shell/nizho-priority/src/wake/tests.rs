use super::*;
use std::cell::{Cell, RefCell};

struct Fake {
    modes: &'static str,
    fail: bool,
    asked: Cell<u32>,
    switched: RefCell<u32>,
}

fn fake(modes: &'static str) -> Fake {
    Fake { modes, fail: false, asked: Cell::new(0), switched: RefCell::new(0) }
}

impl Screens for Fake {
    fn modes(&self) -> String {
        self.asked.set(self.asked.get() + 1);
        self.modes.to_string()
    }
    fn switch_on(&self) -> Result<(), String> {
        *self.switched.borrow_mut() += 1;
        if self.fail { Err("no".into()) } else { Ok(()) }
    }
}

const OFF: &str = "dpms mode for screen eDP-1: off\n";
const TWO_OFF: &str = "dpms mode for screen eDP-1: off\ndpms mode for screen HDMI-A-1: off\n";
const ONE_ON: &str = "dpms mode for screen eDP-1: off\ndpms mode for screen HDMI-A-1: on\n";

#[test]
fn reads_what_kscreen_doctor_prints() {
    assert_eq!(parse(OFF), Seen::AllOff);
    assert_eq!(parse(TWO_OFF), Seen::AllOff);
    assert_eq!(parse(ONE_ON), Seen::AScreenIsOn);
    assert_eq!(parse("dpms mode for screen eDP-1: on\r\n"), Seen::AScreenIsOn);
    for unknown in ["", "DPMS not supported in this system", "dpms mode for screen eDP-1: standby\n", "eDP-1: off\n"] {
        assert_eq!(parse(unknown), Seen::Unknown, "{unknown:?}");
    }
}

#[test]
fn switches_on_with_the_lid_open_and_every_screen_off() {
    for modes in [OFF, TWO_OFF] {
        let s = fake(modes);
        assert_eq!(after_waking(Some(false), &s), Done::SwitchedOn);
        assert_eq!(*s.switched.borrow(), 1);
    }
}

#[test]
fn never_while_the_lid_is_closed_or_unknown() {
    for lid in [Some(true), None] {
        let s = fake(OFF);
        assert!(matches!(after_waking(lid, &s), Done::Nothing(_)));
        assert_eq!((s.asked.get(), *s.switched.borrow()), (0, 0), "the screens are not even asked about");
    }
}

#[test]
fn not_when_a_screen_is_on_or_the_state_is_unknown() {
    for modes in [ONE_ON, "", "something else\n"] {
        let s = fake(modes);
        assert!(matches!(after_waking(Some(false), &s), Done::Nothing(_)), "{modes:?}");
        assert_eq!(*s.switched.borrow(), 0);
    }
}

#[test]
fn a_failure_is_told_and_not_tried_again() {
    let s = Fake { fail: true, ..fake(OFF) };
    assert_eq!(after_waking(Some(false), &s), Done::Failed("no".into()));
    assert_eq!(*s.switched.borrow(), 1);
}

#[test]
fn only_the_awake_signal_from_logind_is_followed() {
    let rule = awake_rule().unwrap().to_string();
    for part in ["type='signal'", "sender='org.freedesktop.login1'", "member='PrepareForSleep'"] {
        assert!(rule.contains(part), "{rule}");
    }
}
