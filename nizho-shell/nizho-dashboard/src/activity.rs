//! What the privacy service wrote down: one JSON object on each line of its log.

/// Where nizhod writes it.
pub const LOG_PATH: &str = "/var/log/nizho/privacy.jsonl";

/// Every readable event, oldest first. A missing log gives none.
pub fn read_events() -> Vec<LogEvent> {
    std::fs::read_to_string(LOG_PATH).unwrap_or_default().lines().filter_map(parse_log_line).collect()
}

pub struct LogEvent {
    pub ts:  u64,
    pub cat: String,
    pub ev:  String,
    pub msg: String,
}

pub fn parse_log_line(line: &str) -> Option<LogEvent> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let text = |key: &str| value.get(key)?.as_str().map(str::to_string);
    Some(LogEvent { ts: value.get("ts")?.as_u64()?, cat: text("cat")?, ev: text("ev")?, msg: text("msg")? })
}

/// The name the rest of the app uses for a setting, so Activity, the tray and the Overview agree.
/// An unknown category is shown as logged rather than guessed at.
pub fn category_label(cat: &str) -> String {
    match cat {
        "dns"      => "Encrypted DNS".into(),
        "mac"      => "Private network address".into(),
        "hostname" => "Computer name".into(),
        "ipv6"     => "Temporary IPv6 addresses".into(),
        "sandbox"  => "Sandboxed browser".into(),
        "firewall" => "Firewall".into(),
        "system"   => "System".into(),
        other      => other.to_string(),
    }
}

/// What "This Week" counts: the events recorded in the 7 days up to now.
#[derive(Debug, PartialEq)]
pub struct Week {
    pub events: usize,
    pub drifts: usize,
    pub recovered: usize,
}

pub fn week(all: &[LogEvent], now: u64) -> Week {
    let from = now.saturating_sub(7 * 24 * 3600);
    let seen = || all.iter().filter(move |e| e.ts >= from && e.ts <= now);
    let of = |ev: &str| seen().filter(|e| e.ev == ev).count();
    Week { events: seen().count(), drifts: of("drift"), recovered: of("recovered") }
}

#[cfg(test)]
mod category_label_tests {
    use super::category_label;

    #[test]
    fn activity_uses_the_same_names_as_the_overview_and_the_tray() {
        assert_eq!(category_label("hostname"), "Computer name");
        assert_eq!(category_label("ipv6"), "Temporary IPv6 addresses");
        assert_eq!(category_label("mac"), "Private network address");
        assert_eq!(category_label("dns"), "Encrypted DNS");
        assert_eq!(category_label("sandbox"), "Sandboxed browser");
    }

    #[test]
    fn an_unknown_category_is_shown_as_logged() {
        assert_eq!(category_label("somethingnew"), "somethingnew");
    }
}

#[cfg(test)]
mod quoted_names {
    use super::*;

    #[test]
    fn a_quoted_network_name_is_shown_whole() {
        let line = r#"{"ts":5,"cat":"dns","ev":"exception","msg":"Unencrypted DNS is allowed on the connection \"Cafe One\": its setting is \"no\""}"#;
        let event = parse_log_line(line).unwrap();
        assert_eq!(event.msg, r#"Unencrypted DNS is allowed on the connection "Cafe One": its setting is "no""#);
        assert_eq!((event.ts, event.cat.as_str(), event.ev.as_str()), (5, "dns", "exception"));
        assert!(parse_log_line("{\"ts\":5}").is_none() && parse_log_line("not json").is_none());
    }
}

#[cfg(test)]
mod week_tests {
    use super::*;

    #[test]
    fn only_the_last_7_days_are_counted() {
        let now = 1_766_480_000;
        let at = |ts: u64, ev: &str| parse_log_line(&format!(r#"{{"ts":{ts},"cat":"dns","ev":"{ev}","msg":"m"}}"#)).unwrap();
        let all = [
            at(now - 7 * 86_400 - 1, "drift"),
            at(now - 7 * 86_400, "drift"),
            at(now - 60, "recovered"),
            at(now, "exception"),
            at(now + 1, "recovered"),
        ];
        assert_eq!(week(&all, now), Week { events: 3, drifts: 1, recovered: 1 });
        assert_eq!(week(&[], now), Week { events: 0, drifts: 0, recovered: 0 });
    }
}
