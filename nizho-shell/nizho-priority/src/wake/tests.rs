use super::*;
use std::cell::{Cell, RefCell};
use std::time::Duration;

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

#[derive(Clone, Default)]
struct FakeClock(std::rc::Rc<Cell<u64>>);

impl FakeClock {
    fn ms(&self) -> u64 {
        self.0.get()
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        Duration::from_millis(self.ms())
    }
    fn sleep(&self, how_long: Duration) {
        self.0.set(self.ms() + how_long.as_millis() as u64);
    }
}

/// Screens over time: `dark(ms, switched)` says whether all are off then, `switched` being when it was first switched on.
struct Timed {
    clock: FakeClock,
    dark: fn(u64, Option<u64>) -> bool,
    switched: RefCell<Vec<u64>>,
}

impl Screens for Timed {
    fn modes(&self) -> String {
        let dark = (self.dark)(self.clock.ms(), self.switched.borrow().first().copied());
        if dark { OFF.to_string() } else { "dpms mode for screen eDP-1: on\n".to_string() }
    }
    fn switch_on(&self) -> Result<(), String> {
        self.switched.borrow_mut().push(self.clock.ms());
        Ok(())
    }
}

/// What happened, when it ended, and when it switched.
fn timed(dark: fn(u64, Option<u64>) -> bool) -> (Done, u64, Vec<u64>) {
    let clock = FakeClock::default();
    let screens = Timed { clock: clock.clone(), dark, switched: RefCell::default() };
    let done = watch(|| Some(false), &screens, &clock);
    let switched = screens.switched.borrow().clone();
    (done, clock.ms(), switched)
}

#[test]
fn dark_screens_are_switched_on_at_once_and_it_stops_when_the_picture_is_there() {
    assert_eq!(timed(|_, switched| switched.is_none()), (Done::SwitchedOn, 500, vec![0]));
}

#[test]
fn a_card_that_is_not_back_yet_is_asked_again_every_half_second() {
    assert_eq!(timed(|ms, _| ms < 1200), (Done::SwitchedOn, 1500, vec![0, 500, 1000]));
}

#[test]
fn it_gives_up_no_later_than_before() {
    let (done, ended, switched) = timed(|_, _| true);
    assert_eq!((done, ended, switched.len()), (Done::SwitchedOn, 3000, 7));
}

/// The screens can still be called on at the first look and go off a moment later.
#[test]
fn a_screen_that_goes_off_after_the_first_look_is_still_switched_on() {
    assert_eq!(timed(|ms, switched| ms >= 700 && switched.is_none()), (Done::SwitchedOn, 1500, vec![1000]));
    assert_eq!(timed(|_, _| false), (Done::Nothing("a screen is on"), 3000, vec![]));
}

#[test]
fn a_lid_that_is_told_open_late_still_counts() {
    let clock = FakeClock::default();
    let screens = Timed { clock: clock.clone(), dark: |_, switched| switched.is_none(), switched: RefCell::default() };
    let lid = clock.clone();
    assert_eq!(watch(move || Some(lid.ms() < 500), &screens, &clock), Done::SwitchedOn);
    assert_eq!(screens.switched.borrow().clone(), [500]);
}
