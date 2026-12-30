use super::*;
use std::time::Duration;
use tokio::time::Instant;

const CAMERA: Use = Use { begins: true, holds: true };
const MIC: Use = Use { begins: false, holds: true };
const NOTHING: Use = Use { begins: false, holds: false };

struct Run {
    call: Call,
    start: Instant,
}

impl Run {
    fn new() -> Run {
        Run { call: Call::default(), start: Instant::now() }
    }
    fn at(&self, secs: u64) -> Instant {
        self.start + Duration::from_secs(secs)
    }
    fn says(&mut self, secs: u64, now: Use, on_battery: bool) {
        self.call.tick(self.at(secs), on_battery);
        self.call.set(self.at(secs), now);
        self.call.tick(self.at(secs), on_battery);
    }
    fn on(&mut self, secs: u64, on_battery: bool) -> Option<bool> {
        self.call.tick(self.at(secs), on_battery);
        self.call.active()
    }
}

#[test]
fn twenty_seconds_of_camera_or_sharing_start_a_call() {
    let mut r = Run::new();
    r.says(0, CAMERA, true);
    assert_eq!(r.call.deadline(), Some(r.at(20)));
    assert_eq!(r.on(19, true), None);
    assert_eq!(r.on(20, true), Some(true));
}

#[test]
fn a_short_look_at_the_camera_is_no_call() {
    let mut r = Run::new();
    r.says(0, CAMERA, true);
    r.says(15, NOTHING, true);
    r.says(16, CAMERA, true);
    assert_eq!(r.on(30, true), None, "the count starts again");
    assert_eq!(r.on(36, true), Some(true));
}

#[test]
fn a_microphone_alone_starts_nothing_but_holds_a_call() {
    let mut r = Run::new();
    r.says(0, MIC, true);
    assert_eq!(r.on(600, true), None);
    r.says(600, CAMERA, true);
    r.says(630, MIC, true);
    assert_eq!(r.on(2000, true), Some(true), "camera off, still talking");
}

#[test]
fn two_free_minutes_end_it() {
    let mut r = Run::new();
    r.says(0, CAMERA, true);
    r.says(100, NOTHING, true);
    assert_eq!(r.call.deadline(), Some(r.at(220)));
    assert_eq!(r.on(219, true), Some(true));
    r.says(219, CAMERA, true);
    r.says(300, NOTHING, true);
    assert_eq!(r.on(419, true), Some(true), "it came back in time");
    assert_eq!(r.on(420, true), None);
}

#[test]
fn what_powered_it_at_the_start_is_kept_for_the_whole_call() {
    let mut r = Run::new();
    r.says(0, CAMERA, false);
    assert_eq!(r.on(20, false), Some(false));
    assert_eq!(r.on(500, true), Some(false), "unplugged: no black moment in the middle");
    let mut r = Run::new();
    r.says(0, CAMERA, true);
    assert_eq!(r.on(20, true), Some(true));
    assert_eq!(r.on(500, false), Some(true));
}

#[test]
fn a_service_started_again_in_a_call_goes_on_with_it() {
    let mut r = Run::new();
    r.call.resume();
    r.says(0, MIC, true);
    assert_eq!(r.call.active(), Some(true));
    r.says(10, NOTHING, true);
    assert_eq!(r.on(130, true), None);
}

#[test]
fn what_the_indicator_says() {
    let list = |k: &str| format!(r#"[{{"kind":"{k}","name":"x"}}]"#);
    assert_eq!(use_from("ok", &list("camera")), CAMERA);
    assert_eq!(use_from("ok", &list("screen")), CAMERA);
    assert_eq!(use_from("ok", &list("microphone")), MIC);
    for (state, captures) in [("unknown", list("camera")), ("ok", "[]".into()), ("ok", "nonsense".into()), ("", list("camera"))] {
        assert_eq!(use_from(state, &captures), NOTHING, "{state} {captures}");
    }
}
