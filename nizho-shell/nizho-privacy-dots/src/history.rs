//! What was captured earlier today, for the privacy page of Crest: the `History` property.
//!
//! Kept in this program's memory only. It is gone when the program ends (signing out, a restart), nothing
//! is written to a file, and nothing older than `KEEP` is held. It says no more than `Captures` said at the
//! time: who (with the same doubt about the name), which kind, from when to when, to the second. Times in
//! which nobody looked are told as such: a read that failed, and the time the computer was asleep.

use crate::state::{self, Key, Reading};
use nizho_sensors::Use;
use serde_json::json;

/// Uses that ended longer ago than this are forgotten.
pub const KEEP: u64 = 24 * 3600;
/// So many uses are held; the oldest go first.
const MOST: usize = 300;
/// The same program again within this many seconds is the same use: a call that changes its
/// microphone stream stays one bar.
const SAME: u64 = 5;

struct Span {
    key: Key,
    source: &'static str,
    from: u64,
    /// 0 while it lasts
    to: u64,
}

#[derive(Default)]
pub struct History {
    /// From here on everything is known, except in `unchecked`. 0 before the first complete read.
    since: u64,
    spans: Vec<Span>,
    /// From, to (0 while it lasts).
    unchecked: Vec<(u64, u64)>,
}

impl History {
    /// Take a reading in, as `Board::apply` does.
    pub fn apply(&mut self, reading: &Reading, now: u64) {
        match reading {
            Reading::Unknown | Reading::Partly(_) => {
                self.end(now, |_| true);
                if self.since > 0 && self.unchecked.last().is_none_or(|g| g.1 > 0) {
                    self.unchecked.push((now, 0));
                }
            }
            Reading::Known(uses) => {
                if self.since == 0 {
                    self.since = now;
                }
                if let Some(gap) = self.unchecked.last_mut().filter(|g| g.1 == 0) {
                    gap.1 = now;
                }
                self.end(now, |s| !uses.iter().any(|u| state::key(u) == s.key));
                for u in uses {
                    self.begin(u, now);
                }
            }
        }
        self.forget(now);
    }

    /// The computer was asleep between these two times: nothing was captured then and nobody looked.
    pub fn slept(&mut self, from: u64, to: u64) {
        let from = from.max(self.since);
        if self.since == 0 || to <= from {
            return;
        }
        let mut after = Vec::new();
        for s in self.spans.iter_mut().filter(|s| s.to == 0) {
            if s.from < from {
                s.to = from;
                after.push(Span { key: s.key.clone(), source: s.source, from: to, to: 0 });
            } else {
                s.from = to;
            }
        }
        self.spans.append(&mut after);
        if self.unchecked.last().is_none_or(|g| g.1 > 0) {
            self.unchecked.push((from, to));
        }
        self.forget(to);
    }

    fn begin(&mut self, u: &Use, now: u64) {
        let key = state::key(u);
        if let Some(s) = self.spans.iter_mut().rev().find(|s| s.key == key) {
            let gap_after = self.unchecked.last().is_some_and(|g| g.1 > s.to);
            if s.to == 0 || (now.saturating_sub(s.to) <= SAME && !gap_after) {
                s.to = 0;
                return;
            }
        }
        self.spans.push(Span { key, source: state::source(u), from: now, to: 0 });
    }

    fn end(&mut self, now: u64, gone: impl Fn(&Span) -> bool) {
        for s in self.spans.iter_mut().filter(|s| s.to == 0) {
            if gone(s) {
                s.to = now.max(s.from + 1);
            }
        }
    }

    fn forget(&mut self, now: u64) {
        let start = now.saturating_sub(KEEP);
        self.since = if self.since == 0 { 0 } else { self.since.max(start) };
        while self.spans.len() > MOST {
            let Some(oldest) = self.spans.iter().position(|s| s.to > 0) else { break };
            // what went is no longer told, so the time that is told starts after it
            self.since = self.since.max(self.spans.remove(oldest).to);
        }
        let since = self.since.max(start);
        self.spans.retain(|s| s.to == 0 || s.to > since);
        self.unchecked.retain(|g| g.1 == 0 || g.1 > since);
    }

    /// {"since", "uses": [{kind, name, source, path, app_id, from, to}], "unchecked": [[from, to]]}; `to` 0: it lasts.
    pub fn json(&self) -> String {
        let uses: Vec<_> = self
            .spans
            .iter()
            .map(|s| {
                let (kind, name, path, app_id) = &s.key;
                json!({"kind": state::kind_str(*kind), "name": name, "source": s.source, "path": path, "app_id": app_id, "from": s.from.max(self.since), "to": s.to})
            })
            .collect();
        json!({"since": self.since, "uses": uses, "unchecked": self.unchecked}).to_string()
    }
}

/// Notices that the computer was asleep, from two clocks: one stops during sleep and one does not.
pub struct Sleep {
    /// how far the second clock is ahead of the first
    ahead: Option<f64>,
}

impl Sleep {
    pub fn new() -> Self {
        Sleep { ahead: None }
    }
    /// `awake`: seconds the computer was running, `up`: seconds since it started, sleep included.
    /// Seconds slept since the last call, when that was more than half a minute.
    pub fn slept(&mut self, awake: f64, up: f64) -> Option<u64> {
        let ahead = up - awake;
        let more = ahead - self.ahead.unwrap_or(ahead);
        if more > 30.0 || self.ahead.is_none() {
            self.ahead = Some(ahead);
        }
        (more > 30.0).then_some(more.round() as u64)
    }
}

/// Seconds since the computer started, sleep included (/proc/uptime).
pub fn uptime() -> Option<f64> {
    std::fs::read_to_string("/proc/uptime").ok()?.split(' ').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nizho_sensors::{Kind, Trust};
    use serde_json::Value;

    fn u(kind: Kind, name: &str) -> Use {
        Use { kind, name: name.into(), trust: Trust::Reported, claimed: name.into(), pid: Some(7), path: Some("/usr/bin/x".into()), app_id: None }
    }
    fn known(uses: &[Use]) -> Reading {
        Reading::Known(uses.to_vec())
    }
    fn told(h: &History) -> (u64, Vec<(String, u64, u64)>, Vec<(u64, u64)>) {
        let v: Value = serde_json::from_str(&h.json()).unwrap();
        let uses = v["uses"].as_array().unwrap().iter().map(|e| (format!("{} {}", e["kind"].as_str().unwrap(), e["name"].as_str().unwrap()), e["from"].as_u64().unwrap(), e["to"].as_u64().unwrap()));
        (v["since"].as_u64().unwrap(), uses.collect(), serde_json::from_value(v["unchecked"].clone()).unwrap())
    }
    fn use_(what: &str, from: u64, to: u64) -> (String, u64, u64) {
        (what.into(), from, to)
    }

    #[test]
    fn starts_with_the_first_complete_read() {
        let mut h = History::default();
        assert_eq!(h.json(), r#"{"since":0,"unchecked":[],"uses":[]}"#);
        h.apply(&Reading::Unknown, 50);
        assert_eq!(told(&h), (0, vec![], vec![]));
        h.apply(&known(&[]), 100);
        assert_eq!(told(&h), (100, vec![], vec![]));
    }

    #[test]
    fn a_use_from_start_to_end() {
        let mut h = History::default();
        let (mic, cam) = (u(Kind::Microphone, "Firefox"), u(Kind::Camera, "Firefox"));
        h.apply(&known(&[]), 100);
        h.apply(&known(&[mic.clone()]), 200);
        h.apply(&known(&[mic.clone(), cam]), 300);
        assert_eq!(told(&h).1, [use_("microphone Firefox", 200, 0), use_("camera Firefox", 300, 0)]);
        h.apply(&known(&[mic.clone()]), 400);
        h.apply(&known(&[]), 500);
        assert_eq!(told(&h).1, [use_("microphone Firefox", 200, 500), use_("camera Firefox", 300, 400)]);
        // again: a second use, unless it comes back at once
        h.apply(&known(&[mic.clone()]), 505);
        assert_eq!(told(&h).1[0], use_("microphone Firefox", 200, 0));
        h.apply(&known(&[]), 600);
        h.apply(&known(&[mic]), 606);
        assert_eq!(told(&h).1[2], use_("microphone Firefox", 606, 0));
    }

    #[test]
    fn a_restarted_program_or_a_second_stream_is_one_use() {
        let mut h = History::default();
        let mut again = u(Kind::Microphone, "Firefox");
        h.apply(&known(&[again.clone(), again.clone()]), 100);
        again.pid = Some(8);
        h.apply(&known(&[again]), 200);
        assert_eq!(told(&h).1, [use_("microphone Firefox", 100, 0)]);
    }

    #[test]
    fn not_checked_is_told() {
        let mut h = History::default();
        let mic = u(Kind::Microphone, "Firefox");
        h.apply(&known(&[mic.clone()]), 100);
        h.apply(&Reading::Unknown, 200);
        assert_eq!(told(&h), (100, vec![use_("microphone Firefox", 100, 200)], vec![(200, 0)]));
        h.apply(&known(&[mic]), 203);
        assert_eq!(told(&h), (100, vec![use_("microphone Firefox", 100, 200), use_("microphone Firefox", 203, 0)], vec![(200, 203)]));
    }

    #[test]
    fn sleep_splits_what_was_going_on() {
        let mut h = History::default();
        h.slept(10, 20);
        assert_eq!(told(&h), (0, vec![], vec![]));
        h.apply(&known(&[u(Kind::Microphone, "Firefox")]), 100);
        h.slept(200, 900);
        assert_eq!(told(&h), (100, vec![use_("microphone Firefox", 100, 200), use_("microphone Firefox", 900, 0)], vec![(200, 900)]));
        h.slept(50, 60);
        assert_eq!(told(&h).2.len(), 1);
    }

    #[test]
    fn nothing_older_than_a_day_and_never_too_many() {
        let mut h = History::default();
        let mic = u(Kind::Microphone, "Firefox");
        h.apply(&known(&[mic.clone()]), 1000);
        h.apply(&known(&[]), 2000);
        h.apply(&known(&[]), 2000 + KEEP);
        assert_eq!(told(&h), (2000, vec![], vec![]));
        // one use that lasts longer than a day is told from where the day starts
        h.apply(&known(&[mic.clone()]), 2001 + KEEP);
        h.apply(&known(&[mic.clone(), u(Kind::Screen, "a")]), 2001 + 3 * KEEP);
        assert_eq!(told(&h).1[0], use_("microphone Firefox", 2001 + 2 * KEEP, 0));

        let mut h = History::default();
        for i in 0..400 {
            h.apply(&known(&[mic.clone()]), 1000 + 100 * i);
            h.apply(&known(&[]), 1050 + 100 * i);
        }
        let (since, uses, _) = told(&h);
        assert_eq!(uses.len(), MOST);
        assert!(since > 1000 && since <= uses[0].1, "told from {since}, first use {}", uses[0].1);
    }

    #[test]
    fn a_sleep_is_seen_and_a_slow_clock_is_not() {
        let mut s = Sleep::new();
        assert_eq!(s.slept(10.0, 500.0), None);
        assert_eq!(s.slept(70.0, 560.4), None);
        assert_eq!(s.slept(80.0, 1170.0), Some(600));
        assert_eq!(s.slept(140.0, 1230.0), None);
        assert!(uptime().is_some_and(|u| u > 0.0));
    }
}
