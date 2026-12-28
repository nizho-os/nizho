//! Privacy, Activity: what nizhod wrote in its log on this computer, by day.
//! The log's own words are shown; nothing is added to them.

use crate::privacy::{Block, Line};
use gtk4::glib;
use nizho_dashboard::activity::{category_label, parse_log_line, week, LogEvent, LOG_PATH};
use nizho_dashboard::checks::clock_text;

/// The newest lines shown; the log itself can hold thousands.
const SHOWN: usize = 100;

/// Oldest first. A log that is not there yet has no events; one that cannot be
/// read is an error, not an empty day.
pub fn read(path: &str) -> Result<Vec<LogEvent>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).lines().filter_map(parse_log_line).collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn read_log() -> Result<Vec<LogEvent>, String> {
    read(LOG_PATH)
}

fn local(ts: u64) -> Option<glib::DateTime> {
    glib::DateTime::from_unix_local(i64::try_from(ts).ok()?).ok()
}

/// "Today", "Yesterday", else the date.
pub fn day_name(at: &glib::DateTime, now: &glib::DateTime) -> String {
    let same = |a: &glib::DateTime, b: &glib::DateTime| a.ymd() == b.ymd();
    if same(at, now) {
        "Today".into()
    } else if now.add_days(-1).is_ok_and(|y| same(at, &y)) {
        "Yesterday".into()
    } else {
        at.format("%e %B %Y").map(|s| s.trim().to_string()).unwrap_or_else(|_| "Earlier".into())
    }
}

/// Time of day, as the rest of the desktop writes it.
pub fn time_of(ts: u64) -> String {
    local(ts).map(|t| clock_text(&t)).unwrap_or_else(|| "??:??".into())
}

/// What the log holds from the last 7 days, counted. Nothing while there is
/// no log to count: that is said by the list under it.
pub fn this_week(events: &Result<Vec<LogEvent>, String>, now: u64) -> Option<Block> {
    let events = events.as_ref().ok().filter(|e| !e.is_empty())?;
    let week = week(events, now);
    let count = |title: &str, sub: &str, n: usize| Line::new(title, &n.to_string()).with_sub(sub);
    let lines = if week.events == 0 {
        vec![Line::new("Events recorded in the last 7 days", "None")]
    } else {
        vec![
            count("Privacy events", "Everything recorded in the last 7 days", week.events),
            count("Drift events", "A setting could not be confirmed", week.drifts),
            count("Recovery events", "A setting was confirmed again", week.recovered),
        ]
    };
    Some(Block::Section("This Week".into(), lines))
}

/// The newest events first, one section for each day.
pub fn blocks(events: &Result<Vec<LogEvent>, String>, now: u64) -> Vec<Block> {
    let events = match events {
        Ok(events) => events,
        Err(_) => return vec![Block::Text("The activity log can't be read.".into())],
    };
    let Some(now) = local(now) else { return Vec::new() };
    let mut days: Vec<(String, Vec<Line>)> = Vec::new();
    for event in events.iter().rev().take(SHOWN) {
        let Some(at) = local(event.ts) else { continue };
        let day = day_name(&at, &now);
        if days.last().map(|d| d.0.as_str()) != Some(day.as_str()) {
            days.push((day, Vec::new()));
        }
        let line = Line::new(&category_label(&event.cat), &time_of(event.ts)).with_sub(&event.msg);
        days.last_mut().expect("just pushed").1.push(line);
    }
    if days.is_empty() {
        return vec![Block::Text("No events recorded yet.".into())];
    }
    days.into_iter().map(|(day, lines)| Block::Section(day, lines)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(ts: u64, msg: &str) -> LogEvent {
        parse_log_line(&format!("{{\"ts\":{ts},\"cat\":\"dns\",\"ev\":\"drift\",\"msg\":\"{msg}\"}}")).unwrap()
    }

    #[test]
    fn events_are_grouped_by_day_newest_first() {
        let now = 1_766_480_000;
        let events = Ok(vec![event(now - 5 * 86_400, "old"), event(now - 86_400, "before"), event(now - 60, "first"), event(now, "last")]);
        let blocks = blocks(&events, now);
        let days: Vec<_> = blocks.iter().map(|b| match b {
            Block::Section(day, lines) => (day.clone(), lines.iter().map(|l| l.sub.clone().unwrap()).collect::<Vec<_>>()),
            other => panic!("{other:?}"),
        }).collect();
        assert_eq!(days[0], ("Today".to_string(), vec!["last".to_string(), "first".to_string()]));
        assert_eq!(days[1].0, "Yesterday");
        assert_eq!(days[2].1, ["old"]);
    }

    #[test]
    fn this_week_counts_only_what_the_log_holds() {
        let now = 1_766_480_000;
        let shown = |events: Vec<LogEvent>| match this_week(&Ok(events), now) {
            Some(Block::Section(title, lines)) => (title, lines.into_iter().map(|l| (l.title, l.end)).collect::<Vec<_>>()),
            other => panic!("{other:?}"),
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        let (title, lines) = shown(vec![event(now - 8 * 86_400, "old"), event(now - 60, "a"), event(now, "b")]);
        assert_eq!(title, "This Week");
        assert_eq!(lines, [pair("Privacy events", "2"), pair("Drift events", "2"), pair("Recovery events", "0")]);
        assert_eq!(shown(vec![event(now - 8 * 86_400, "old")]).1, [pair("Events recorded in the last 7 days", "None")]);
        assert_eq!(this_week(&Ok(Vec::new()), now), None);
        assert_eq!(this_week(&Err("denied".into()), now), None);
    }

    #[test]
    fn an_unreadable_log_is_not_shown_as_a_quiet_day() {
        assert_eq!(blocks(&Err("denied".into()), 0), [Block::Text("The activity log can't be read.".into())]);
        assert_eq!(blocks(&Ok(Vec::new()), 1), [Block::Text("No events recorded yet.".into())]);
        assert_eq!(read("/nonexistent/privacy.jsonl").map(|e| e.len()), Ok(0));
        assert!(read("/proc/1/mem").is_err() || read("/").is_err());
    }
}
