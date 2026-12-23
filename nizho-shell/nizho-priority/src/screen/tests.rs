use super::*;
use std::cell::{Cell, RefCell};

/// A fake kscreen: a laptop panel with 60 and 165 Hz at two sizes, and an external screen.
struct Fake {
    current: RefCell<String>,
    modes: RefCell<Vec<(&'static str, u64, u64, f64)>>,
    enabled: Cell<bool>,
    fail_set: Cell<bool>,
    fail_query: Cell<bool>,
    sets: RefCell<Vec<String>>,
}

impl Fake {
    fn new() -> Fake {
        Fake {
            current: RefCell::new("2".into()),
            modes: RefCell::new(vec![
                ("1", 2560, 1600, 60.002), ("2", 2560, 1600, 165.004), ("3", 2560, 1600, 120.0),
                ("4", 1920, 1200, 165.0), ("5", 1920, 1200, 59.95),
            ]),
            enabled: Cell::new(true),
            fail_set: Cell::new(false),
            fail_query: Cell::new(false),
            sets: Default::default(),
        }
    }
    /// The person picks a mode in System Settings.
    fn pick(&self, id: &str) {
        *self.current.borrow_mut() = id.into();
    }
    fn now(&self) -> String {
        self.current.borrow().clone()
    }
    fn count(&self) -> usize {
        self.sets.borrow().len()
    }
}

impl Screen for Fake {
    fn query(&self) -> Result<String, String> {
        if self.fail_query.get() {
            return Err("no kscreen".into());
        }
        let modes: Vec<serde_json::Value> = self.modes.borrow().iter()
            .map(|(id, w, h, r)| serde_json::json!({"id": id, "size": {"width": w, "height": h}, "refreshRate": r}))
            .collect();
        Ok(serde_json::json!({"outputs": [
            {"name": "HDMI-A-1", "enabled": true, "connected": true, "currentModeId": "9",
             "modes": [{"id": "9", "size": {"width": 3840, "height": 2160}, "refreshRate": 144.0},
                       {"id": "8", "size": {"width": 3840, "height": 2160}, "refreshRate": 60.0}]},
            {"name": "eDP-1", "enabled": self.enabled.get(), "connected": true, "currentModeId": self.now(), "modes": modes},
        ]}).to_string())
    }
    fn set(&self, output: &str, mode: &str) -> Result<(), String> {
        self.sets.borrow_mut().push(format!("{output} {mode}"));
        if self.fail_set.get() {
            return Err("refused".into());
        }
        assert_eq!(output, "eDP-1", "an external screen is never touched");
        self.pick(mode);
        Ok(())
    }
}

struct Dir(Store);
impl Dir {
    fn new(tag: &str, on: bool) -> Dir {
        let p = std::env::temp_dir().join(format!("nizho-screen-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        let s = Store { switch: p.join("c/screen-60hz"), state: p.join("s/screen-60hz"), boot: "boot1".into(), builtin: None };
        if on {
            s.set_enabled(true).unwrap();
        }
        Dir(s)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.state.parent().unwrap().parent().unwrap());
    }
}

const BATTERY: Option<bool> = Some(true);
const PLUGGED: Option<bool> = Some(false);

#[test]
fn off_by_default_never_asks_or_changes() {
    let (d, f) = (Dir::new("default", false), Fake::new());
    f.fail_query.set(true);
    d.0.apply(&f, BATTERY).unwrap();
    assert_eq!(f.count(), 0);
}

#[test]
fn battery_lowers_once_and_plugging_in_gives_the_rate_back() {
    let (d, f) = (Dir::new("cycle", true), Fake::new());
    d.0.apply(&f, BATTERY).unwrap();
    assert_eq!(f.now(), "1");
    d.0.apply(&f, BATTERY).unwrap();
    assert_eq!(f.count(), 1, "no repeated change");
    d.0.apply(&f, PLUGGED).unwrap();
    assert_eq!(f.now(), "2", "165 again, not 120");
    d.0.apply(&f, PLUGGED).unwrap();
    assert_eq!((f.count(), d.0.record()), (2, None));
}

#[test]
fn the_record_survives_a_restart_of_the_service_and_a_reboot() {
    let (d, f) = (Dir::new("restart", true), Fake::new());
    d.0.apply(&f, BATTERY).unwrap();
    let mut later = d.0.clone();
    later.boot = "boot2".into();
    later.apply(&f, BATTERY).unwrap();
    assert_eq!(f.count(), 1);
    later.apply(&f, PLUGGED).unwrap();
    assert_eq!(f.now(), "2");
}

#[test]
fn a_rate_the_person_picks_on_battery_is_left_alone() {
    let (d, f) = (Dir::new("picked", true), Fake::new());
    d.0.apply(&f, BATTERY).unwrap();
    f.pick("3");
    d.0.apply(&f, BATTERY).unwrap(); // wake, restart, lid
    d.0.apply(&f, BATTERY).unwrap();
    assert_eq!((f.now().as_str(), f.count()), ("3", 1));
    d.0.apply(&f, PLUGGED).unwrap();
    assert_eq!((f.now().as_str(), f.count()), ("3", 1), "and nothing is restored over it");
    d.0.apply(&f, BATTERY).unwrap();
    assert_eq!(f.now(), "1", "the next time on battery it applies again");
}

#[test]
fn a_rate_picked_and_then_plugged_in_is_not_overwritten() {
    let (d, f) = (Dir::new("picked-ac", true), Fake::new());
    d.0.apply(&f, BATTERY).unwrap();
    f.pick("3");
    d.0.apply(&f, PLUGGED).unwrap();
    assert_eq!((f.now().as_str(), f.count()), ("3", 1));
}

#[test]
fn already_at_sixty_by_choice_is_never_raised() {
    let (d, f) = (Dir::new("own60", true), Fake::new());
    f.pick("1");
    d.0.apply(&f, BATTERY).unwrap();
    d.0.apply(&f, PLUGGED).unwrap();
    assert_eq!(f.count(), 0);
}

#[test]
fn kept_does_not_outlive_the_boot() {
    let (d, f) = (Dir::new("kept-boot", true), Fake::new());
    f.pick("1");
    d.0.apply(&f, BATTERY).unwrap();
    f.pick("2");
    let mut later = d.0.clone();
    later.boot = "boot2".into();
    later.apply(&f, BATTERY).unwrap();
    assert_eq!(f.now(), "1");
}

#[test]
fn switching_off_on_battery_returns_the_rate_at_once() {
    let (d, f) = (Dir::new("off", true), Fake::new());
    d.0.apply(&f, BATTERY).unwrap();
    d.0.set_enabled(false).unwrap();
    d.0.apply(&f, BATTERY).unwrap();
    assert_eq!((f.now().as_str(), d.0.record()), ("2", None));
    // Also when UPower cannot say what powers the laptop.
    d.0.set_enabled(true).unwrap();
    d.0.apply(&f, BATTERY).unwrap();
    d.0.set_enabled(false).unwrap();
    d.0.apply(&f, None).unwrap();
    assert_eq!(f.now(), "2");
}

#[test]
fn unknown_power_changes_nothing() {
    let (d, f) = (Dir::new("unknown", true), Fake::new());
    d.0.apply(&f, None).unwrap();
    assert_eq!(f.count(), 0);
}

#[test]
fn a_mode_that_is_gone_is_not_restored() {
    let (d, f) = (Dir::new("gone", true), Fake::new());
    d.0.apply(&f, BATTERY).unwrap();
    f.modes.borrow_mut().retain(|m| m.0 != "2");
    d.0.apply(&f, PLUGGED).unwrap();
    assert_eq!((f.now().as_str(), f.count(), d.0.record()), ("1", 1, None));
}

#[test]
fn a_new_resolution_gets_its_own_mode_at_the_old_rate() {
    let (d, f) = (Dir::new("res", true), Fake::new());
    d.0.apply(&f, BATTERY).unwrap();
    f.pick("5");
    d.0.apply(&f, PLUGGED).unwrap();
    assert_eq!(f.now(), "4", "165 at the resolution now in use");
}

#[test]
fn a_closed_lid_keeps_the_record_until_the_screen_is_back() {
    let (d, f) = (Dir::new("lid", true), Fake::new());
    d.0.apply(&f, BATTERY).unwrap();
    f.enabled.set(false);
    d.0.apply(&f, PLUGGED).unwrap();
    assert_eq!(f.count(), 1);
    f.enabled.set(true);
    d.0.apply(&f, PLUGGED).unwrap();
    assert_eq!(f.now(), "2");
}

#[test]
fn a_refused_change_is_tried_again_and_never_read_as_a_choice() {
    let (d, f) = (Dir::new("refused", true), Fake::new());
    f.fail_set.set(true);
    assert!(d.0.apply(&f, BATTERY).is_err());
    f.fail_set.set(false);
    d.0.apply(&f, BATTERY).unwrap();
    assert_eq!(f.now(), "1");
    f.fail_set.set(true);
    assert!(d.0.apply(&f, PLUGGED).is_err());
    f.fail_set.set(false);
    d.0.apply(&f, PLUGGED).unwrap();
    assert_eq!(f.now(), "2");
}

#[test]
fn a_failed_query_changes_nothing() {
    let (d, f) = (Dir::new("query", true), Fake::new());
    f.fail_query.set(true);
    assert!(d.0.apply(&f, BATTERY).is_err());
    assert_eq!((f.count(), d.0.record()), (0, None));
}

#[test]
fn no_change_when_the_old_rate_cannot_be_written() {
    let (mut d, f) = (Dir::new("readonly", true), Fake::new());
    d.0.state = PathBuf::from("/proc/nizho/screen-60hz");
    assert!(d.0.apply(&f, BATTERY).is_err());
    assert_eq!(f.count(), 0);
}

#[test]
fn a_damaged_record_is_ignored() {
    for bad in ["", "lowered", "lowered b eDP-1 x 1600 165 done", "lowered b eDP-1 2560 1600 NaN done", "kept other"] {
        assert_eq!(Record::parse(bad, "boot1"), None, "{bad}");
    }
    let r = Record::Lowered { boot: "b".into(), output: "eDP-1".into(), width: 2560, height: 1600, before: 165.004, done: true };
    assert_eq!(Record::parse(&r.line(), "boot1"), Some(r));
}

#[test]
fn a_row_only_when_there_is_something_to_lower() {
    let f = Fake::new();
    let panel = parse_panel(&f.query().unwrap(), None).unwrap();
    assert!(panel.can_lower());
    for keep in [["2", "3"].as_slice(), &["1"], &["2", "5"]] {
        let mut p = panel.clone();
        p.modes.retain(|m| keep.contains(&m.id.as_str()));
        assert!(!p.can_lower(), "{keep:?}: no 60 Hz at this size, or nothing faster");
    }
    assert_eq!(parse_panel(r#"{"outputs":[{"name":"HDMI-A-1","enabled":true,"connected":true}]}"#, None), None);
    assert_eq!(parse_panel("nonsense", None), None);
}
