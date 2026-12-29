//! Night light on the Appearance page: what the switch writes, and the line under it.
//!
//! KDE's schedule starts with finding your location. The first time the switch is turned on it sets fixed hours that
//! need none. What a person has set stays as it is: own hours, a place, or all day. Plasma leaves its own defaults out
//! of the file, so a switch that was used before counts as set too. The desktop widgets follow the same rule
//! (desktop/plasma-widgets-common/NightLightData.qml).

use super::{kread, run_ok};

const FIXED: &str = "From 8 pm to 6 am the screen turns warmer. Uses no location.";

#[derive(Default)]
struct Now {
    source: String,
    automatic: String,
    sunset: String,
    sunrise: String,
    mode: String,
    active: String,
}

impl Now {
    fn read() -> Self {
        Self {
            source: kread("knighttimerc", "General", "Source"),
            automatic: kread("knighttimerc", "Location", "Automatic"),
            sunset: kread("knighttimerc", "Times", "SunsetStart"),
            sunrise: kread("knighttimerc", "Times", "SunriseStart"),
            mode: kread("kwinrc", "NightColor", "Mode"),
            active: kread("kwinrc", "NightColor", "Active"),
        }
    }

    /// Nobody has set Night light up yet.
    fn untouched(&self) -> bool {
        self.source.is_empty() && self.automatic.is_empty() && self.active.is_empty()
    }

    /// File, group, key and value of everything the switch writes.
    fn writes(&self, on: bool) -> Vec<[&'static str; 4]> {
        if !on {
            return vec![["kwinrc", "NightColor", "Active", "false"]];
        }
        let mut out = Vec::new();
        if self.untouched() {
            out.push(["knighttimerc", "General", "Source", "Times"]);
            out.push(["knighttimerc", "Times", "SunsetStart", "20:00:00"]);
            out.push(["knighttimerc", "Times", "SunriseStart", "06:00:00"]);
        }
        if self.mode.is_empty() {
            out.push(["kwinrc", "NightColor", "Mode", "DarkLight"]);
        }
        out.push(["kwinrc", "NightColor", "Active", "true"]);
        out
    }

    fn subtitle(&self) -> &'static str {
        if self.mode == "Constant" {
            "The screen is warmer all day, as set in System Settings."
        } else if self.untouched() || self.source == "Times" && self.sunset.starts_with("20:00") && self.sunrise.starts_with("06:00") {
            FIXED
        } else if self.source == "Times" {
            "The screen turns warmer at the hours set in System Settings. Uses no location."
        } else {
            "The screen turns warmer at sunset, as set in System Settings."
        }
    }
}

pub fn on() -> bool {
    kread("kwinrc", "NightColor", "Active") == "true"
}

/// The line under the switch: it names the hours only when they are the ones in use.
pub fn subtitle() -> &'static str {
    Now::read().subtitle()
}

pub fn set(on: bool) -> bool {
    // --notify tells KWin and the schedule service; without it they keep the old values.
    let ok = Now::read().writes(on).iter().all(|[file, group, key, value]| {
        run_ok("kwriteconfig6", &["--notify", "--file", file, "--group", group, "--key", key, value])
    });
    ok && run_ok("dbus-send", &["--session", "--type=method_call", "--dest=org.kde.KWin", "/KWin", "org.kde.KWin.reconfigure"])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now(source: &str, automatic: &str, hours: (&str, &str), mode: &str, active: &str) -> Now {
        let s = |t: &str| t.to_string();
        Now { source: s(source), automatic: s(automatic), sunset: s(hours.0), sunrise: s(hours.1), mode: s(mode), active: s(active) }
    }
    const NONE: (&str, &str) = ("", "");

    #[test]
    fn the_first_time_sets_hours_that_need_no_location() {
        assert_eq!(Now::default().writes(true), vec![
            ["knighttimerc", "General", "Source", "Times"],
            ["knighttimerc", "Times", "SunsetStart", "20:00:00"],
            ["knighttimerc", "Times", "SunriseStart", "06:00:00"],
            ["kwinrc", "NightColor", "Mode", "DarkLight"],
            ["kwinrc", "NightColor", "Active", "true"],
        ]);
        assert_eq!(Now::default().subtitle(), FIXED);
    }

    #[test]
    fn no_line_says_anything_about_the_eyes() {
        // Warmer colours are all that is known; nothing shows that they ease the eyes.
        for line in [Now::default(), now("", "", NONE, "Constant", ""), now("Times", "", ("22:30:00", "07:15:00"), "", "true"),
                     now("Location", "", NONE, "", "true")].map(|n| n.subtitle()) {
            assert!(line.contains("warmer") && !line.contains("eyes"), "{line}");
        }
    }

    #[test]
    fn what_a_person_set_stays() {
        let on = vec![["kwinrc", "NightColor", "Active", "true"]];
        for own in [now("Times", "", ("22:30:00", "07:15:00"), "DarkLight", "false"), // own hours
                    now("Times", "", NONE, "Constant", ""),                           // all day
                    now("Location", "", NONE, "DarkLight", "false"),                  // the sunset here
                    now("", "false", NONE, "DarkLight", ""),                          // a place typed in
                    now("", "", NONE, "DarkLight", "false")] {                        // Plasma's own way, turned off by us
            assert_eq!(own.writes(true), on);
            assert_eq!(own.writes(false), vec![["kwinrc", "NightColor", "Active", "false"]]);
        }
    }

    #[test]
    fn the_line_names_the_hours_only_when_they_are_in_use() {
        assert_eq!(now("Times", "", ("20:00:00", "06:00:00"), "DarkLight", "true").subtitle(), FIXED);
        let own = now("Times", "", ("22:30:00", "07:15:00"), "DarkLight", "true").subtitle();
        assert!(own.contains("hours set in System Settings") && own.contains("no location"), "{own}");
        for place in [now("Location", "", NONE, "", "true"), now("", "false", NONE, "", ""), now("", "", NONE, "", "true")] {
            assert!(place.subtitle().contains("at sunset") && !place.subtitle().contains("location"));
        }
        assert!(now("Times", "", ("20:00:00", "06:00:00"), "Constant", "true").subtitle().contains("all day"));
    }
}
