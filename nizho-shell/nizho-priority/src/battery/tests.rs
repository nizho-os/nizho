use super::*;
use std::sync::Mutex;

fn saver(units: &[&str]) -> Saver {
    let mut s = Saver::new(false, None);
    s.set_units(units.iter().map(|u| u.to_string()).collect());
    s
}

/// All steps until nothing is left to do, as the service runs them. `taken`: the power saver profile is there.
fn steps(s: &mut Saver, taken: bool) -> Vec<Action> {
    let mut all = Vec::new();
    loop {
        let now = s.step();
        if now.is_empty() {
            return all;
        }
        if now.contains(&Action::Hold) {
            if taken { s.hold_taken() } else { s.hold_failed() }
        }
        all.extend(now);
        assert!(all.len() < 50, "it never settles: {all:?}");
    }
}

const A: &str = "app-org.mozilla.firefox-1.scope";
const B: &str = "app-org.kde.okular-2.scope";
const T: &str = "app-org.kde.konsole-3.scope";

#[test]
fn plugged_in_or_above_twenty_percent_does_nothing() {
    let mut s = saver(&[A, B]);
    s.set_power(false, 5.0);
    assert!(steps(&mut s, true).is_empty());
    s.set_power(true, 21.0);
    assert!(steps(&mut s, true).is_empty());
    assert!(!s.is_on());
}

#[test]
fn on_battery_at_twenty_turns_on_once_with_notification_hold_and_caps() {
    let mut s = saver(&[A, B]);
    s.set_front(Some(A.into()));
    s.set_power(true, 20.0);
    assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify, Action::Cap(B.into())]);
    assert!(steps(&mut s, true).is_empty());
    s.set_power(true, 15.0);
    assert!(steps(&mut s, true).is_empty());
}

#[test]
fn plugging_in_releases_and_lifts_every_cap() {
    let mut s = saver(&[A, B]);
    s.set_power(true, 10.0);
    steps(&mut s, true);
    s.set_power(false, 10.0);
    assert_eq!(steps(&mut s, true), vec![Action::Release, Action::Uncap(B.into()), Action::Uncap(A.into())]);
    assert!(!s.is_on());
}

#[test]
fn manual_on_needs_the_battery_and_is_cleared_by_the_charger() {
    let mut s = saver(&[A]);
    s.set_power(true, 90.0);
    assert!(s.set_manual(true));
    assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify, Action::Cap(A.into())]);
    s.set_power(false, 90.0);
    assert!(!s.manual());
    assert_eq!(steps(&mut s, true), vec![Action::Release, Action::Uncap(A.into())]);
    // On the charger it cannot be turned on at all.
    assert!(!s.manual_allowed());
    assert!(!s.set_manual(true));
    assert!(steps(&mut s, true).is_empty());
    // Turning it off is always fine.
    assert!(s.set_manual(false));
}

#[test]
fn a_manual_flag_left_from_before_a_restart_is_cleared_when_the_charger_is_seen() {
    let mut s = saver(&[A]);
    s.set_manual(true); // loaded from the file before the first power reading
    s.set_power(false, 80.0);
    assert!(!s.manual());
    assert!(steps(&mut s, true).is_empty());
}

#[test]
fn switched_off_on_low_battery_it_stays_off_until_the_charger_was_connected() {
    // On by itself, or by hand from before.
    for by_hand in [false, true] {
        let mut s = saver(&[A]);
        s.set_manual(by_hand);
        s.set_power(true, 20.0);
        steps(&mut s, true);
        assert!(s.set_manual(false));
        assert_eq!(steps(&mut s, true), vec![Action::Release, Action::Uncap(A.into())]);
        assert!(!s.is_on());
        assert_eq!(s.note(), Note::SwitchedOff);
        // Less battery, a gauge that wavers, a second click: still off, and nothing is said again.
        for percent in [19.0, 12.0, 13.0, 5.0] {
            s.set_power(true, percent);
            s.set_manual(false);
            s.retry_hold();
            assert!(steps(&mut s, true).is_empty(), "{percent}");
        }
        s.set_power(false, 5.0);
        assert!(steps(&mut s, true).is_empty());
        assert_eq!((s.note(), s.refused()), (Note::Nothing, None));
        s.set_power(true, 9.0);
        assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify, Action::Cap(A.into())]);
    }
}

#[test]
fn switched_off_on_low_battery_the_switch_turns_it_on_again() {
    let mut s = saver(&[A]);
    s.set_power(true, 10.0);
    steps(&mut s, true);
    s.set_manual(false);
    steps(&mut s, true);
    assert!(s.set_manual(true));
    assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify, Action::Cap(A.into())]);
    assert_eq!((s.note(), s.refused()), (Note::Nothing, None));
}

#[test]
fn switched_off_above_twenty_percent_it_still_turns_on_by_itself() {
    let mut s = saver(&[A]);
    s.set_power(true, 50.0);
    s.set_manual(true);
    steps(&mut s, true);
    s.set_manual(false);
    steps(&mut s, true);
    assert_eq!((s.note(), s.refused()), (Note::Nothing, None));
    s.set_power(true, 20.0);
    assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify, Action::Cap(A.into())]);
}

#[test]
fn switched_off_survives_a_restart_and_a_charge_that_nobody_saw_ends_it() {
    let path = std::env::temp_dir().join(format!("nizho-saver-off-{}", std::process::id())).join("off");
    assert_eq!(load_refused(&path), None);
    save_refused(&path, Some(12.0)).unwrap();
    let mut s = Saver::new(false, load_refused(&path));
    s.set_power(true, 12.0);
    assert!(steps(&mut s, true).is_empty());
    assert_eq!(s.note(), Note::SwitchedOff);
    // Charged while the laptop was off, and low again.
    let mut s = Saver::new(false, load_refused(&path));
    s.set_power(true, 18.0);
    assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify]);
    save_refused(&path, None).unwrap();
    save_refused(&path, None).unwrap();
    assert_eq!(load_refused(&path), None);
    for bad in ["", "on", "NaN", "-3", "88"] {
        std::fs::write(&path, bad).unwrap();
        assert_eq!(load_refused(&path), None, "{bad}");
    }
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn terminals_and_the_front_app_are_never_capped() {
    let mut s = saver(&[A, B, T, "app-org.gnome.Ptyxis-4.scope", "app-kitty-5.scope"]);
    s.set_front(Some(B.into()));
    s.set_power(true, 5.0);
    assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify, Action::Cap(A.into())]);
}

#[test]
fn terminal_matching_is_by_name_not_by_prefix_of_another_app() {
    assert!(is_terminal("app-org.kde.konsole-3298.scope"));
    assert!(is_terminal("app-org.gnome.Ptyxis@autostart.service"));
    assert!(is_terminal("app-foot-9.scope"));
    assert!(!is_terminal("app-footprint-9.scope"));
    assert!(!is_terminal("app-stellarium-1.scope"));
    assert!(!is_terminal("app-org.mozilla.firefox-1.scope"));
}

#[test]
fn front_change_while_on_lifts_the_new_front_and_caps_the_old_one() {
    let mut s = saver(&[A, B]);
    s.set_front(Some(A.into()));
    s.set_power(true, 5.0);
    steps(&mut s, true);
    s.set_front(Some(B.into()));
    assert_eq!(steps(&mut s, true), vec![Action::Uncap(B.into()), Action::Cap(A.into())]);
}

#[test]
fn new_apps_are_capped_and_gone_apps_forgotten() {
    let mut s = saver(&[A]);
    s.set_power(true, 5.0);
    steps(&mut s, true);
    s.set_units(vec![A.into(), B.into()]);
    assert_eq!(steps(&mut s, true), vec![Action::Cap(B.into())]);
    s.set_units(vec![B.into()]);
    // A is gone from the list: lifting it is harmless and keeps the books honest.
    assert_eq!(steps(&mut s, true), vec![Action::Uncap(A.into())]);
}

#[test]
fn another_profile_ends_the_automatic_saver_until_the_charger_was_in_between() {
    let mut s = saver(&[A]);
    s.set_power(true, 5.0);
    steps(&mut s, true);
    s.profile_changed();
    assert!(!s.is_on(), "it does nothing any more, so it is not on");
    assert_eq!(s.note(), Note::OtherProfile);
    assert_eq!(steps(&mut s, true), vec![Action::Uncap(A.into())]);
    // Nothing is limited again, not even apps that start later, and nothing is asked for again.
    s.set_units(vec![A.into(), B.into()]);
    s.set_power(true, 4.0);
    s.retry_hold();
    assert!(steps(&mut s, true).is_empty());
    s.set_power(false, 4.0);
    assert!(steps(&mut s, true).is_empty()); // no Release: the hold is already gone
    assert_eq!(s.note(), Note::Nothing);
    s.set_power(true, 4.0);
    assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify, Action::Cap(B.into()), Action::Cap(A.into())]);
}

#[test]
fn another_profile_ends_the_manual_saver_and_the_switch_turns_it_on_again() {
    for percent in [80.0, 10.0] {
        let mut s = saver(&[A]);
        s.set_power(true, percent);
        s.set_manual(true);
        steps(&mut s, true);
        s.profile_changed();
        assert_eq!(steps(&mut s, true), vec![Action::Uncap(A.into())]);
        assert!(!s.is_on() && !s.manual());
        assert_eq!(s.note(), Note::OtherProfile);
        assert!(s.set_manual(true));
        assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify, Action::Cap(A.into())]);
        assert!(s.is_on());
        assert_eq!(s.note(), Note::Nothing);
    }
}

#[test]
fn without_the_profile_the_switch_stays_off_and_says_why() {
    let mut s = saver(&[A]);
    s.set_power(true, 80.0);
    s.set_manual(true);
    let done = steps(&mut s, false);
    assert!(!done.iter().any(|a| matches!(a, Action::Notify | Action::Cap(_))), "{done:?}");
    assert!(!s.is_on() && !s.manual());
    assert_eq!(s.note(), Note::NoProfile);
}

#[test]
fn without_the_profile_low_battery_still_limits_apps_and_asks_again() {
    let mut s = saver(&[A]);
    s.set_power(true, 20.0);
    assert_eq!(steps(&mut s, false), vec![Action::Hold, Action::Notify, Action::Cap(A.into())]);
    assert!(s.is_on());
    assert_eq!(s.note(), Note::NoProfile);
    s.retry_hold();
    assert_eq!(steps(&mut s, false), vec![Action::Hold], "once for each look, with no second message");
    s.retry_hold();
    assert_eq!(steps(&mut s, true), vec![Action::Hold]);
    assert_eq!(s.note(), Note::Nothing);
    s.retry_hold();
    assert!(steps(&mut s, true).is_empty());
}

#[test]
fn a_lost_hold_is_taken_again_and_the_limits_stay() {
    let mut s = saver(&[A]);
    s.set_power(true, 80.0);
    s.set_manual(true);
    steps(&mut s, true);
    s.hold_lost();
    assert!(s.is_on());
    assert_eq!(steps(&mut s, true), vec![Action::Hold]);
    // Turned off in the moment between: it is let go, not taken again.
    s.hold_lost();
    s.set_manual(false);
    assert_eq!(steps(&mut s, true), vec![Action::Release, Action::Uncap(A.into())]);
}

#[test]
fn nothing_is_capped_in_meeting_mode_and_caps_return_after_it() {
    let mut s = saver(&[A]);
    s.set_meeting(true);
    s.set_power(true, 5.0);
    assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify]);
    s.set_meeting(false);
    assert_eq!(steps(&mut s, true), vec![Action::Cap(A.into())]);
    s.set_meeting(true);
    assert_eq!(steps(&mut s, true), vec![Action::Uncap(A.into())]);
}

#[test]
fn an_app_in_a_call_or_recording_is_not_capped_and_is_capped_again_after_it() {
    use crate::spare::Spare;
    // The call runs in the background: okular is in front.
    let mut s = saver(&[A, B]);
    s.set_front(Some(B.into()));
    s.set_spared(Spare::Units([A.to_string()].into()));
    s.set_power(true, 10.0);
    assert_eq!(steps(&mut s, true), vec![Action::Hold, Action::Notify]);
    s.set_spared(Spare::None);
    assert_eq!(steps(&mut s, true), vec![Action::Cap(A.into())]);
    // A call starts while the saver is on: the limit is lifted at once.
    s.set_spared(Spare::Units([A.to_string()].into()));
    assert_eq!(steps(&mut s, true), vec![Action::Uncap(A.into())]);
    assert!(s.is_on());
}

#[test]
fn a_recording_app_that_cannot_be_found_lifts_every_cap() {
    use crate::spare::Spare;
    let mut s = saver(&[A, B]);
    s.set_power(true, 10.0);
    steps(&mut s, true);
    s.set_spared(Spare::All);
    assert_eq!(steps(&mut s, true), vec![Action::Uncap(B.into()), Action::Uncap(A.into())]);
    assert!(steps(&mut s, true).is_empty());
    s.set_spared(Spare::None);
    assert_eq!(steps(&mut s, true), vec![Action::Cap(B.into()), Action::Cap(A.into())]);
}

#[test]
fn shutdown_undoes_everything_even_a_manual_saver() {
    let mut s = saver(&[A, B]);
    s.set_manual(true);
    steps(&mut s, true);
    assert_eq!(s.shutdown(), vec![Action::Release, Action::Uncap(B.into()), Action::Uncap(A.into())]);
    assert!(s.shutdown().is_empty());
}

struct Fake {
    calls: Mutex<Vec<String>>,
    profile: Mutex<&'static str>,
    fail_hold: bool,
    fail_release: bool,
    fail_unit: Option<&'static str>,
    others_hold: std::sync::atomic::AtomicBool,
}

impl Default for Fake {
    fn default() -> Self {
        Fake { calls: Default::default(), profile: Mutex::new("balanced"), fail_hold: false, fail_release: false, fail_unit: None, others_hold: Default::default() }
    }
}

impl Fake {
    fn said(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

impl Backend for Fake {
    async fn set_quota(&self, unit: &str, q: u64) -> Result<(), String> {
        if self.fail_unit == Some(unit) {
            return Err("gone".into());
        }
        self.calls.lock().unwrap().push(format!("quota {unit} {q}"));
        Ok(())
    }
    async fn profile(&self) -> Result<String, String> {
        Ok(self.profile.lock().unwrap().to_string())
    }
    async fn hold(&self) -> Result<u32, String> {
        if self.fail_hold {
            return Err("no ppd".into());
        }
        self.calls.lock().unwrap().push("hold".into());
        *self.profile.lock().unwrap() = POWER_SAVER;
        Ok(77)
    }
    async fn release(&self, c: u32) -> Result<(), String> {
        if self.fail_release {
            return Err("No active hold".into());
        }
        self.calls.lock().unwrap().push(format!("release {c}"));
        *self.profile.lock().unwrap() = "balanced";
        Ok(())
    }
    async fn give_back(&self, p: &str) -> Result<bool, String> {
        if *self.profile.lock().unwrap() != POWER_SAVER {
            return Ok(true);
        }
        if self.others_hold.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(false);
        }
        self.calls.lock().unwrap().push(format!("back to {p}"));
        *self.profile.lock().unwrap() = "balanced";
        Ok(true)
    }
    async fn notify(&self, s: &str, b: &str) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("notify {s} | {b}"));
        Ok(())
    }
}

async fn settle(ap: &mut Applier, f: &Fake, s: &mut Saver) {
    loop {
        let actions = s.step();
        if actions.is_empty() {
            return;
        }
        ap.apply(f, s, actions).await;
    }
}

#[tokio::test]
async fn applier_records_cap_hold_release_and_uncap_calls() {
    let f = Fake::default();
    let mut s = saver(&[A]);
    let mut ap = Applier::default();
    s.set_power(true, 5.0);
    settle(&mut ap, &f, &mut s).await;
    s.set_power(false, 5.0);
    settle(&mut ap, &f, &mut s).await;
    assert_eq!(
        f.said(),
        vec![
            "hold".to_string(),
            "notify Battery saver is on | Background apps get less processor time until you plug in.".into(),
            format!("quota {A} 500000"),
            "release 77".into(),
            format!("quota {A} {}", u64::MAX),
        ]
    );
    assert_eq!(ap.cookie(), None);
}

#[tokio::test]
async fn the_profile_in_force_says_what_a_lost_hold_means() {
    let f = Fake::default();
    let mut s = saver(&[]);
    let mut ap = Applier::default();
    s.set_power(true, 5.0);
    settle(&mut ap, &f, &mut s).await;
    assert!(!ap.released(5));
    assert_eq!(ap.look(&f).await, Hold::Kept);
    assert!(ap.released(77));
    assert!(!ap.released(77), "the same signal comes from both names of the service");
    assert_eq!(ap.look(&f).await, Hold::Gone);
    *f.profile.lock().unwrap() = "performance";
    assert_eq!(ap.look(&f).await, Hold::OtherProfile);
    ap.let_go(&f, true).await;
    assert!(!f.said().iter().any(|c| c.starts_with("release") || c.starts_with("back")), "the chosen profile stays");
}

#[tokio::test]
async fn the_earlier_profile_is_given_back_even_after_a_restart() {
    let dir = std::env::temp_dir().join(format!("nizho-before-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = dir.join("nizho/profile-before-saver");
    let f = Fake::default();
    let mut s = saver(&[]);
    let mut ap = Applier::new(p.clone());
    s.set_power(true, 5.0);
    settle(&mut ap, &f, &mut s).await;
    assert!(!p.exists(), "nothing is owed while the hold is there");
    assert!(ap.released(77));
    ap.owe();
    s.hold_lost();
    settle(&mut ap, &f, &mut s).await;
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "balanced\n");
    // The battery ran empty here. The next run is on the charger and gives it back.
    f.said();
    let mut next = Applier::new(p.clone());
    next.let_go(&f, false).await;
    assert_eq!(f.said(), vec!["back to balanced".to_string()]);
    assert!(!p.exists());
    next.let_go(&f, false).await;
    assert!(f.said().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_hold_dropped_while_the_saver_turns_off_still_gives_the_profile_back() {
    let f = Fake { fail_release: true, ..Default::default() };
    let mut s = saver(&[]);
    let mut ap = Applier::default();
    s.set_power(true, 5.0);
    settle(&mut ap, &f, &mut s).await;
    s.set_power(false, 5.0);
    settle(&mut ap, &f, &mut s).await;
    assert_eq!(f.said().last().unwrap(), "back to balanced");
    assert!(!ap.owes());
}

#[tokio::test]
async fn the_profile_waits_for_the_other_person_to_let_go() {
    let f = Fake { fail_release: true, ..Default::default() };
    f.others_hold.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut s = saver(&[]);
    let mut ap = Applier::default();
    s.set_power(true, 5.0);
    settle(&mut ap, &f, &mut s).await;
    s.set_power(false, 5.0);
    settle(&mut ap, &f, &mut s).await;
    assert!(ap.owes());
    assert!(!f.said().iter().any(|c| c.starts_with("back")));
    f.others_hold.store(false, std::sync::atomic::Ordering::Relaxed);
    ap.let_go(&f, false).await;
    assert_eq!(f.said(), vec!["back to balanced".to_string()]);
    assert!(!ap.owes());
}

#[tokio::test]
async fn power_saver_chosen_before_is_the_persons_own() {
    let f = Fake::default();
    *f.profile.lock().unwrap() = POWER_SAVER;
    let mut s = saver(&[]);
    let mut ap = Applier::default();
    s.set_power(true, 5.0);
    settle(&mut ap, &f, &mut s).await;
    assert!(s.is_on(), "on, although the profile did not change");
    assert!(ap.released(77));
    ap.owe();
    s.hold_lost();
    settle(&mut ap, &f, &mut s).await;
    s.set_power(false, 5.0);
    settle(&mut ap, &f, &mut s).await;
    assert!(!f.said().iter().any(|c| c.starts_with("back")));
}

#[tokio::test]
async fn a_failed_hold_or_cap_is_not_remembered() {
    let f = Fake { fail_hold: true, fail_unit: Some(A), ..Default::default() };
    let mut s = saver(&[A, B]);
    let mut ap = Applier::default();
    s.set_power(true, 5.0);
    let hold = s.step();
    ap.apply(&f, &mut s, hold).await;
    assert_eq!(ap.cookie(), None);
    let caps = s.step();
    ap.apply(&f, &mut s, caps).await;
    // A failed, so the next scan tries it again; B is not repeated.
    assert_eq!(s.step(), vec![Action::Cap(A.into())]);
    s.set_power(false, 5.0);
    assert_eq!(steps(&mut s, true), vec![Action::Release, Action::Uncap(B.into()), Action::Uncap(A.into())]);
}

#[test]
fn the_manual_flag_is_kept_in_a_file_and_only_when_on() {
    let dir = std::env::temp_dir().join(format!("nizho-bs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = dir.join("nizho/battery-saver");
    assert!(!load_manual(&p));
    save_manual(&p, true).unwrap();
    assert!(load_manual(&p));
    save_manual(&p, false).unwrap();
    assert!(!p.exists());
    save_manual(&p, false).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn the_start_sweep_lifts_only_the_recorded_units_and_empties_the_record() {
    let dir = std::env::temp_dir().join(format!("nizho-sweep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = dir.join("nizho-priority/capped");
    let rec: BTreeSet<String> = [A.to_string()].into();
    save_capped(&p, &rec).unwrap();
    assert_eq!(load_capped(&p), vec![A.to_string()]);
    let f = Fake::default();
    sweep(&f, &p).await;
    // B has a quota somebody else set: it is not on the list, so it is never touched.
    assert_eq!(*f.calls.lock().unwrap(), vec![format!("quota {A} {}", u64::MAX)]);
    assert!(load_capped(&p).is_empty());
    sweep(&f, &p).await;
    assert_eq!(f.calls.lock().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_capped_record_follows_what_the_saver_limits() {
    let mut s = saver(&[A, B]);
    s.set_front(Some(A.into()));
    s.set_power(true, 5.0);
    assert_eq!(s.step(), vec![Action::Hold]);
    assert!(s.capped().is_empty());
    s.hold_taken();
    s.step();
    assert_eq!(s.capped().iter().collect::<Vec<_>>(), vec![B]);
}
