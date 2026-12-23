//! The words for the health service's numbers and verdict.

pub fn fmt_pct(v: f64) -> String {
    if !v.is_finite() || !(0.0..=100.0).contains(&v) { "—".into() } else { format!("{v:.0}%") }
}

pub fn fmt_temp(v: f64) -> String {
    if !v.is_finite() || v < 0.0 { "—".into() } else { format!("{v:.0}°C") }
}

/// The line under the verdict. The health service's diagnosis can carry a prediction ("Memory use
/// approaching 90%...") even while the checks are Normal, which read as a contradiction. When the verdict is
/// Normal and an estimate exists, say so plainly and leave the estimate to its own row.
pub fn verdict_subtitle(health: &str, summary: &str, has_prediction: bool) -> String {
    if health == "OK" && has_prediction {
        "No monitored check needs attention right now. A trend estimate is listed below.".to_string()
    } else {
        summary.to_string()
    }
}

/// The prediction row. The percentage is the estimator's rough likelihood, not a memory figure, so it says so.
pub fn prediction_text(summary: &str) -> String {
    // No likelihood figure: the predictor is not calibrated against field data yet, so a percentage would claim
    // more than we can show. The words "estimated" and "possible" carry the honest meaning.
    format!("Estimated: possible {summary}.")
}

/// "Normal" describes the monitored checks right now. When a trend estimate is also listed, say "now" so the green
/// badge is not read as a promise about the next ten minutes.
pub fn verdict_badge_text(badge: &str, has_prediction: bool) -> String {
    if badge == "Normal" && has_prediction { "Normal now".to_string() } else { badge.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normal_verdict_does_not_repeat_the_prediction_as_fact() {
        let said = "Memory use approaching 90% \u{2014} likely within ~5 min";
        // Normal + an estimate: the verdict line says nothing is wrong now; the estimate has its own row.
        let line = verdict_subtitle("OK", said, true);
        assert!(!line.contains("approaching"), "{line}");
        assert!(line.contains("estimate"), "{line}");
        // No estimate, or not Normal: the service's own text is shown unchanged.
        assert_eq!(verdict_subtitle("OK", "System healthy", false), "System healthy");
        assert_eq!(verdict_subtitle("WARN", said, true), said);
    }

    #[test]
    fn the_prediction_row_shows_no_likelihood_figure() {
        let t = prediction_text("Memory use approaching 90%");
        assert_eq!(t, "Estimated: possible Memory use approaching 90%.");
        assert!(!t.contains("likelihood"));
    }

    #[test]
    fn unknown_health_numbers_are_not_formatted_as_measurements() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0] {
            assert_eq!(fmt_pct(value), "—");
            assert_eq!(fmt_temp(value), "—");
        }
        assert_eq!(fmt_pct(101.0), "—");
        assert_eq!(fmt_pct(42.0), "42%");
        assert_eq!(fmt_temp(55.0), "55°C");
    }
}

#[cfg(test)]
mod verdict_badge_tests {
    use super::verdict_badge_text;

    #[test]
    fn normal_says_now_only_when_an_estimate_is_listed() {
        assert_eq!(verdict_badge_text("Normal", true), "Normal now");
        assert_eq!(verdict_badge_text("Normal", false), "Normal");
    }

    #[test]
    fn other_verdicts_are_never_reworded() {
        assert_eq!(verdict_badge_text("Warning", true), "Warning");
        assert_eq!(verdict_badge_text("Critical", true), "Critical");
    }
}
