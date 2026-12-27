//! The run animation's arithmetic: where a dot is at time t, which dots start
//! or finish a run, and which screen runs at all. Pure, no GTK, so it is tested
//! without a display.

use nizho_sensors::Kind;
use std::collections::{HashMap, HashSet};

/// Dot diameter in px. The bar draws the resting dots in
/// desktop/plasma-statuspill/contents/ui (CaptureDot.qml: 8 px dots; the Row in main.qml: spacing 5); keep
/// DOT and PITCH (= 8 + 5) in step with it, and update the QML if these change.
pub const DOT: f64 = 8.0;
pub const PITCH: f64 = 13.0;
pub const RUN_IN_MS: u32 = 320;
pub const RUN_OUT_MS: u32 = 280;

/// The same colours as `COLOURS` (dark bar) and `COLOURS_LIGHT` (light bar) in Captures.js
/// (a test below compares them).
pub const COLOURS: [(Kind, &str); 3] = [(Kind::Camera, "#3fbf7f"), (Kind::Microphone, "#f0a63a"), (Kind::Screen, "#4f8fe0")];
pub const COLOURS_LIGHT: [(Kind, &str); 3] = [(Kind::Camera, "#17714a"), (Kind::Microphone, "#8f5300"), (Kind::Screen, "#2c5fb3")];

/// Colour of a kind as 0..1 RGB, from the set for a light or a dark bar, so the run dot lands in the
/// bar in the same colour as the bar's own dot.
pub fn rgb(kind: Kind, light: bool) -> (f64, f64, f64) {
    let set = if light { &COLOURS_LIGHT } else { &COLOURS };
    let hex = set.iter().find(|(k, _)| *k == kind).map(|(_, h)| *h).unwrap_or("#ffffff");
    let c = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(255) as f64 / 255.0;
    (c(1), c(3), c(5))
}

/// Whether a kdeglobals file describes a light scheme: its window text ([Colors:Window] ForegroundNormal)
/// is dark. The same rule as lightBar() in Captures.js, which reads the bar's text colour. Unknown = dark.
pub fn light_text(kdeglobals: &str) -> bool {
    let mut in_window = false;
    for line in kdeglobals.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_window = line == "[Colors:Window]";
        } else if in_window {
            if let Some(v) = line.strip_prefix("ForegroundNormal=") {
                let c: Vec<f64> = v.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect();
                if c.len() >= 3 {
                    return 0.2126 * c[0] / 255.0 + 0.7152 * c[1] / 255.0 + 0.0722 * c[2] / 255.0 < 0.5;
                }
            }
        }
    }
    false
}

/// Whether the saved style (~/.config/nizho-style) is Dot: only the exact word "dot".
pub fn dot_style(saved: &str) -> bool {
    saved.trim() == "dot"
}

/// Width of the near-black ring round a corner dot, in px: 2 in the Dot style, none otherwise. The corner dots sit
/// straight on the wallpaper (a Focus layout has no top bar), where a plain dot can disappear into the picture.
pub const CORNER_RING: f64 = 2.0;
pub const CORNER_RING_COLOUR: (f64, f64, f64) = (10.0 / 255.0, 10.0 / 255.0, 10.0 / 255.0);
pub fn corner_ring(dot: bool) -> f64 {
    if dot { CORNER_RING } else { 0.0 }
}

fn rank(k: Kind) -> usize {
    match k {
        Kind::Camera => 0,
        Kind::Microphone => 1,
        Kind::Screen => 2,
    }
}

/// A point on a cubic Bezier from `from` to `to` that dips below the bar: the
/// control points sit at height c so the curve's midpoint is 6 px under it.
pub fn point_at(t: f64, from: (f64, f64), to: (f64, f64), bar_bottom: f64) -> (f64, f64) {
    let c = (8.0 * (bar_bottom + 6.0) - from.1 - to.1) / 6.0;
    let (p0, p1, p2, p3) = (from, (from.0, c), (to.0, c), to);
    let u = 1.0 - t;
    let (a, b, cc, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (a * p0.0 + b * p1.0 + cc * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + cc * p2.1 + d * p3.1)
}

pub fn ease_out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

pub fn ease_in_cubic(t: f64) -> f64 {
    t.powi(3)
}

/// How far through a run of `dur_ms` we are after `elapsed_us`, 0..1.
pub fn progress(elapsed_us: i64, dur_ms: f64) -> f64 {
    if dur_ms <= 0.0 {
        return 1.0;
    }
    (elapsed_us as f64 / 1000.0 / dur_ms).clamp(0.0, 1.0)
}

/// Where the webcam is: top centre of the screen.
pub fn webcam(width: f64) -> (f64, f64) {
    (width / 2.0, DOT / 2.0)
}

/// Centre x of dot `j` of `n` when the dot row's right edge is `x_from_right` px from the right edge.
pub fn slot_x(width: f64, x_from_right: f64, j: usize, n: usize) -> f64 {
    width - x_from_right - DOT / 2.0 - (n - 1 - j) as f64 * PITCH
}

pub type Added = Vec<(Kind, usize, usize)>;
pub type Removed = Vec<(Kind, usize, usize)>;

/// Kinds that appeared (with their slot j of n in `new`) and kinds that went
/// (slot j of m in `old`). Order is camera, microphone, screen.
pub fn diff(old: &[Kind], new: &[Kind]) -> (Added, Removed) {
    let order = |v: &[Kind]| {
        let mut v = v.to_vec();
        v.sort_by_key(|k| rank(*k));
        v.dedup();
        v
    };
    let (old, new) = (order(old), order(new));
    let added = new.iter().enumerate().filter(|(_, k)| !old.contains(k)).map(|(j, k)| (*k, j, new.len())).collect();
    let removed = old.iter().enumerate().filter(|(_, k)| !new.contains(k)).map(|(j, k)| (*k, j, old.len())).collect();
    (added, removed)
}

/// NIZHO_DOTS_SLOWMO: a slow-motion factor for looking at the animation, 1..=20; anything else is 1.
pub fn parse_slowmo(v: Option<&str>) -> u32 {
    v.and_then(|s| s.trim().parse::<u32>().ok()).filter(|n| (1..=20).contains(n)).unwrap_or(1)
}

/// Which screen plays the run. `override_` is NIZHO_DOTS_RUN_SCREEN: "none" turns it off, a connector in
/// the list picks it, anything else is ignored. Without one: the built-in panel (the webcam sits above
/// it), else the only monitor, else none (every bar just fades its dots in).
pub fn run_screen(connectors: &[String], override_: Option<&str>) -> Option<String> {
    if let Some(o) = override_ {
        if o == "none" {
            return None;
        }
        if connectors.iter().any(|c| c == o) {
            return Some(o.to_string());
        }
    }
    if let Some(c) = connectors.iter().find(|c| ["eDP-", "LVDS-", "DSI-"].iter().any(|p| c.starts_with(p))) {
        return Some(c.clone());
    }
    if connectors.len() == 1 {
        return Some(connectors[0].clone());
    }
    None
}

/// While meeting mode is on there is no run: the dots appear in place, without the slide.
pub fn run_screen_for(meeting_on: bool, connectors: &[String], override_: Option<&str>) -> Option<String> {
    if meeting_on {
        None
    } else {
        run_screen(connectors, override_)
    }
}

/// After a bar lets go of its screen, wait this long before showing corner dots there (it may only be moving).
pub const GRACE_MS: u64 = 800;
/// After startup, wait this long for the bars to report in before showing any corner dots.
pub const STARTUP_MS: u64 = 3000;

/// Where a screen's dots are, while something is captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// In the top bar, which shows them itself (or nowhere yet: startup, a bar that is only moving).
    Bar,
    /// Top right: no Nizho bar here, or a full-screen window covers one that never hides.
    Corner,
    /// Top middle: this screen's Nizho bar is hidden.
    Middle,
}

/// What is known of the bars and of the time.
pub struct Desk<'a> {
    /// Screens whose bar has told where its dots are.
    pub anchored: &'a [String],
    /// How far down the bar reaches (KWin's script); 0 = hidden. A screen that is not in here is not known.
    pub bars: &'a HashMap<String, i32>,
    /// Screens a full-screen window covers (KWin's script).
    pub covered: &'a HashSet<String>,
    pub quiet_until_ms: &'a HashMap<String, u64>,
    pub startup_until_ms: u64,
}

/// Where the dots of `screen` belong now. A bar nobody has said anything about counts as hidden: a dot
/// shown twice is better than a dot nobody sees.
pub fn place(screen: &str, desk: &Desk, now_ms: u64) -> Place {
    if now_ms < desk.startup_until_ms {
        return Place::Bar;
    }
    let anchored = desk.anchored.iter().any(|a| a == screen);
    let shown = desk.bars.get(screen).is_some_and(|&bottom| bottom > 0);
    match (anchored, desk.covered.contains(screen)) {
        (true, _) if !shown => Place::Middle,
        (true, true) => Place::Corner,
        (true, false) => Place::Bar,
        (false, _) if desk.quiet_until_ms.get(screen).is_some_and(|&q| now_ms < q) => Place::Bar,
        (false, _) => Place::Corner,
    }
}

/// The plate at the top middle: 14 px deep, dots of 8 px, 14 px apart, 3 px from the top.
pub const PLATE_H: f64 = 14.0;
pub const PLATE_PITCH: f64 = 14.0;
pub const PLATE_DOT_Y: f64 = 3.0;
const PLATE_SHOULDER: f64 = 10.0;

/// Half the width of the plate's body for `n` dots.
fn plate_half(n: usize) -> f64 {
    dots_width(n) / 2.0 + 11.0
}

/// How wide `n` dots are together.
pub fn dots_width(n: usize) -> f64 {
    n as f64 * PLATE_PITCH - (PLATE_PITCH - DOT)
}

/// The size of the plate's window, with 1 px to spare for the snapping: a multiple of 4 px, which is whole device pixels at 100, 125, 150, 175 and 200 %.
pub fn plate_size(n: usize) -> (i32, i32) {
    let up = |v: f64| (v / 4.0).ceil() as i32 * 4;
    (up(2.0 * (plate_half(n) + PLATE_SHOULDER) + 1.0), up(PLATE_H))
}

/// One corner or straight run of the plate's outline.
pub enum Piece {
    Line(f64, f64),
    Curve([f64; 6]),
}

/// The plate's outline in px around `cx`, from the right shoulder down, along and up to the left one: the
/// form of Crest's tab (tide() in desktop/nizho-crest/qml/Contour.js) with a corner of 7. Straight runs lie
/// on whole device pixels at `scale`.
pub fn plate_outline(n: usize, cx: f64, scale: f64) -> ((f64, f64), Vec<Piece>) {
    let s = |v: f64| (v * scale).round() / scale;
    let (l, r, d) = (s(cx - plate_half(n)), s(cx + plate_half(n)), s(PLATE_H));
    let (sh, c) = (PLATE_SHOULDER, 7.0_f64.min(d / 2.0));
    // a quadratic corner as a cubic one
    let quad = |x0: f64, y0: f64, x1: f64, y1: f64, x2: f64, y2: f64| {
        let t = 2.0 / 3.0;
        Piece::Curve([x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, x2 + (x1 - x2) * t, y2 + (y1 - y2) * t, x2, y2])
    };
    let path = vec![
        Piece::Curve([r + sh * 0.45, 0.0, r, d * 0.15, r, d * 0.5]),
        Piece::Line(r, d - c),
        quad(r, d - c, r, d, r - c, d),
        Piece::Line(l + c, d),
        quad(l + c, d, l, d, l, d - c),
        Piece::Line(l, d * 0.5),
        Piece::Curve([l, d * 0.15, l - sh * 0.45, 0.0, l - sh, 0.0]),
    ];
    ((r + sh, 0.0), path)
}

/// Face, edge (20 % ink in the face) and whether the dots take the light set, from the desktop's colours in
/// kdeglobals. Over a full-screen picture nobody chose the colours, so the plate is always dark there.
pub fn plate_colours(kdeglobals: &str, over_full_screen: bool) -> ([f64; 3], [f64; 3], bool) {
    let window = |key: &str| {
        let mut inside = false;
        for line in kdeglobals.lines().map(str::trim) {
            if line.starts_with('[') {
                inside = line == "[Colors:Window]";
            } else if inside {
                if let Some(v) = line.strip_prefix(key).and_then(|v| v.strip_prefix('=')) {
                    let c: Vec<f64> = v.split(',').filter_map(|c| c.trim().parse::<u8>().ok()).map(|c| f64::from(c) / 255.0).collect();
                    return <[f64; 3]>::try_from(c.get(..3)?).ok();
                }
            }
        }
        None
    };
    let dark = ([23.0, 25.0, 29.0].map(|c| c / 255.0), [241.0 / 255.0; 3]);
    let (face, ink) = match (window("BackgroundNormal"), window("ForegroundNormal")) {
        (Some(face), Some(ink)) if !over_full_screen => (face, ink),
        _ => dark,
    };
    let edge = [0, 1, 2].map(|i| face[i] + (ink[i] - face[i]) * 0.2);
    let light = !over_full_screen && light_text(kdeglobals);
    (face, edge, light)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_corner_ring_is_two_px_in_the_dot_style_only() {
        assert!(dot_style("dot\n"));
        assert!(!dot_style("nizho\n"));
        assert!(!dot_style(""));
        assert!(!dot_style("Dot"));
        assert_eq!(corner_ring(true), 2.0);
        assert_eq!(corner_ring(false), 0.0);
        assert_eq!(CORNER_RING_COLOUR, (10.0 / 255.0, 10.0 / 255.0, 10.0 / 255.0));
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_path_starts_and_ends_where_asked() {
        let (f, t) = ((600.0, 4.0), (1200.0, 18.0));
        let (x0, y0) = point_at(0.0, f, t, 36.0);
        let (x1, y1) = point_at(1.0, f, t, 36.0);
        assert!((x0 - f.0).abs() < 1e-9 && (y0 - f.1).abs() < 1e-9);
        assert!((x1 - t.0).abs() < 1e-9 && (y1 - t.1).abs() < 1e-9);
    }

    #[test]
    fn the_path_dips_six_px_under_the_bar() {
        for (bar, cy) in [(36.0, 18.0), (48.0, 24.0)] {
            let from = (600.0, DOT / 2.0);
            let to = (1200.0, cy);
            let mut max_y = f64::MIN;
            for i in 0..=1000 {
                max_y = max_y.max(point_at(i as f64 / 1000.0, from, to, bar).1);
            }
            assert!((max_y - (bar + 6.0)).abs() <= 0.5, "bar {bar}: lowest point {max_y}");
        }
    }

    #[test]
    fn x_only_moves_toward_the_slot() {
        let (f, t) = ((600.0, 4.0), (1200.0, 18.0));
        let mut last = f64::MIN;
        for i in 0..=1000 {
            let x = point_at(i as f64 / 1000.0, f, t, 36.0).0;
            assert!(x >= last);
            last = x;
        }
    }

    #[test]
    fn easings_are_0_to_1_and_rise() {
        for e in [ease_out_cubic, ease_in_cubic] {
            assert_eq!(e(0.0), 0.0);
            assert_eq!(e(1.0), 1.0);
            let mut last = 0.0;
            for i in 0..=100 {
                let v = e(i as f64 / 100.0);
                assert!(v >= last);
                last = v;
            }
        }
    }

    #[test]
    fn progress_is_clamped() {
        assert_eq!(progress(-5, 320.0), 0.0);
        assert_eq!(progress(160_000, 320.0), 0.5);
        assert_eq!(progress(10_000_000, 320.0), 1.0);
    }

    #[test]
    fn slots_sit_right_aligned_on_the_anchor() {
        assert_eq!(webcam(1000.0), (500.0, 4.0));
        assert_eq!(slot_x(1000.0, 100.0, 0, 1), 896.0);
        assert_eq!(slot_x(1000.0, 100.0, 0, 2), 883.0);
        assert_eq!(slot_x(1000.0, 100.0, 1, 2), 896.0);
        assert_eq!(slot_x(1000.0, 100.0, 0, 3), 870.0);
        assert_eq!(slot_x(1000.0, 100.0, 2, 3), 896.0);
    }

    #[test]
    fn diff_names_what_arrived_and_what_left() {
        let (a, r) = diff(&[Kind::Microphone], &[Kind::Microphone, Kind::Camera]);
        assert_eq!(a, vec![(Kind::Camera, 0, 2)]);
        assert!(r.is_empty());
        let (a, r) = diff(&[Kind::Camera, Kind::Microphone], &[Kind::Microphone]);
        assert!(a.is_empty());
        assert_eq!(r, vec![(Kind::Camera, 0, 2)]);
        let (a, r) = diff(&[], &[Kind::Screen]);
        assert_eq!(a, vec![(Kind::Screen, 0, 1)]);
        assert!(r.is_empty());
    }

    #[test]
    fn slowmo_accepts_only_1_to_20() {
        assert_eq!(parse_slowmo(None), 1);
        assert_eq!(parse_slowmo(Some("10")), 10);
        assert_eq!(parse_slowmo(Some("0")), 1);
        assert_eq!(parse_slowmo(Some("abc")), 1);
        assert_eq!(parse_slowmo(Some("100")), 1);
    }

    #[test]
    fn the_built_in_panel_runs() {
        assert_eq!(run_screen(&names(&["HDMI-A-1", "eDP-1"]), None), Some("eDP-1".into()));
        assert_eq!(run_screen(&names(&["HDMI-A-1", "LVDS-1"]), None), Some("LVDS-1".into()));
        assert_eq!(run_screen(&names(&["HDMI-A-1", "DSI-1"]), None), Some("DSI-1".into()));
    }

    #[test]
    fn without_a_built_in_panel_only_a_single_monitor_runs() {
        assert_eq!(run_screen(&names(&["Virtual-1"]), None), Some("Virtual-1".into()));
        assert_eq!(run_screen(&names(&["Virtual-1", "Virtual-2"]), None), None);
        assert_eq!(run_screen(&[], None), None);
    }

    #[test]
    fn the_override_wins_when_valid() {
        let l = names(&["eDP-1", "HDMI-A-1"]);
        assert_eq!(run_screen(&l, Some("HDMI-A-1")), Some("HDMI-A-1".into()));
        assert_eq!(run_screen(&l, Some("DP-9")), Some("eDP-1".into()));
        assert_eq!(run_screen(&l, Some("none")), None);
    }

    #[test]
    fn meeting_mode_turns_the_run_off() {
        let l = names(&["eDP-1", "HDMI-A-1"]);
        assert_eq!(run_screen_for(false, &l, None), Some("eDP-1".into()));
        assert_eq!(run_screen_for(true, &l, None), None);
        assert_eq!(run_screen_for(true, &l, Some("HDMI-A-1")), None);
    }

    #[test]
    fn colours_match_the_bar() {
        let js = include_str!("../../../desktop/plasma-statuspill/contents/ui/Captures.js");
        for (set, var) in [(&COLOURS, "var COLOURS ="), (&COLOURS_LIGHT, "var COLOURS_LIGHT =")] {
            for (kind, hex) in set.iter() {
                let name = match kind {
                    Kind::Camera => "camera",
                    Kind::Microphone => "microphone",
                    Kind::Screen => "screen",
                };
                assert!(js.lines().any(|l| l.starts_with(var) && l.contains(&format!("{name}: \"{hex}\""))), "{var} {name} {hex}");
            }
        }
    }

    #[test]
    fn light_scheme_from_window_text() {
        let light = "[General]\nColorScheme=NizhoLight\n\n[Colors:Window]\nBackgroundNormal=239,240,240\nForegroundNormal=35,38,39\n";
        let dark = "[Colors:View]\nForegroundNormal=20,20,20\n[Colors:Window]\nForegroundNormal=232,234,233\n";
        assert!(light_text(light));
        assert!(!light_text(dark));   // only [Colors:Window] counts, not [Colors:View]
        assert!(!light_text(""));
        assert!(!light_text("[Colors:Window]\nForegroundNormal=oops\n"));
        assert_eq!(rgb(Kind::Camera, true), (0x17 as f64 / 255.0, 0x71 as f64 / 255.0, 0x4a as f64 / 255.0));
    }

    /// anchored, bars, covered, quiet, startup, now
    type World<'a> = (&'a [&'a str], &'a [(&'a str, i32)], &'a [&'a str], &'a [(&'a str, u64)], u64, u64);

    fn at(screen: &str, w: World) -> Place {
        let (anchored, bars) = (names(w.0), w.1.iter().map(|(k, v)| (k.to_string(), *v)).collect());
        let covered = w.2.iter().map(|s| s.to_string()).collect();
        let quiet = w.3.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        place(screen, &Desk { anchored: &anchored, bars: &bars, covered: &covered, quiet_until_ms: &quiet, startup_until_ms: w.4 }, w.5)
    }

    #[test]
    fn corner_dots_only_where_no_bar_reports() {
        let w: World = (&["eDP-1"], &[("eDP-1", 36), ("HDMI-A-1", 0)], &[], &[], 0, 10_000);
        assert_eq!(at("eDP-1", w), Place::Bar);
        assert_eq!(at("HDMI-A-1", w), Place::Corner); // no Nizho bar there at all
    }

    #[test]
    fn a_full_screen_window_over_a_bar_that_stays_brings_the_corner_dots() {
        let w: World = (&["eDP-1", "HDMI-A-1"], &[("eDP-1", 36), ("HDMI-A-1", 36)], &["eDP-1"], &[], 0, 10_000);
        assert_eq!(at("eDP-1", w), Place::Corner);
        assert_eq!(at("HDMI-A-1", w), Place::Bar);
    }

    #[test]
    fn a_hidden_bar_brings_the_dots_to_the_middle() {
        let w: World = (&["eDP-1", "HDMI-A-1"], &[("eDP-1", 0), ("HDMI-A-1", 40)], &[], &[], 0, 10_000);
        assert_eq!(at("eDP-1", w), Place::Middle);
        assert_eq!(at("HDMI-A-1", w), Place::Bar);
        // also below a full-screen window, and without the wait of a bar that lets go of its screen
        let w: World = (&["eDP-1"], &[("eDP-1", 0)], &["eDP-1"], &[("eDP-1", 99_999)], 0, 10_000);
        assert_eq!(at("eDP-1", w), Place::Middle);
        // a bar nobody has said anything about counts as hidden
        assert_eq!(at("eDP-1", (&["eDP-1"], &[], &[], &[], 0, 10_000)), Place::Middle);
    }

    #[test]
    fn corner_dots_wait_out_the_grace_and_startup() {
        let quiet: World = (&[], &[], &[], &[("eDP-1", 5_000)], 0, 4_999);
        assert_eq!(at("eDP-1", quiet), Place::Bar);
        assert_eq!(at("eDP-1", (&[], &[], &[], &[("eDP-1", 5_000)], 0, 5_000)), Place::Corner);
        assert_eq!(at("eDP-1", (&[], &[], &[], &[], 3_000, 2_999)), Place::Bar);
        assert_eq!(at("eDP-1", (&[], &[], &[], &[], 3_000, 3_000)), Place::Corner);
    }

    #[test]
    fn the_plate_fits_its_window_and_the_pixels() {
        for (n, wide) in [(1, 30.0), (2, 44.0), (3, 58.0)] {
            let (w, h) = plate_size(n);
            assert!(w % 4 == 0 && h % 4 == 0, "{n}: {w} x {h}");
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let (from, path) = plate_outline(n, f64::from(w) / 2.0, scale);
                let mut pts = vec![from];
                for p in &path {
                    match p {
                        Piece::Line(x, y) => pts.push((*x, *y)),
                        Piece::Curve(c) => pts.extend([(c[0], c[1]), (c[2], c[3]), (c[4], c[5])]),
                    }
                }
                assert!(pts.iter().all(|&(x, y)| x >= 0.0 && x <= f64::from(w) && y >= 0.0 && y <= f64::from(h)), "{n} at {scale}: {pts:?}");
                let whole = |v: f64| ((v * scale).round() - v * scale).abs() < 1e-6;
                let Piece::Line(right, _) = path[1] else { panic!() };
                let Piece::Line(left, bottom) = path[3] else { panic!() };
                assert!(whole(right) && whole(bottom) && whole(left - 7.0_f64.min(bottom / 2.0)));
                assert!((right - (left - 7.0_f64.min(bottom / 2.0)) - wide).abs() <= 1.0, "{n} at {scale}");
            }
        }
        assert_eq!((dots_width(1), dots_width(3)), (8.0, 36.0));
    }

    #[test]
    fn the_plate_takes_the_desktops_colours_and_is_dark_on_a_picture() {
        let light = "[Colors:View]\nBackgroundNormal=1,2,3\n[Colors:Window]\nBackgroundNormal=246,247,249\nForegroundNormal=17,17,17\n";
        let (face, edge, light_dots) = plate_colours(light, false);
        assert_eq!(face, [246.0 / 255.0, 247.0 / 255.0, 249.0 / 255.0]);
        assert!(light_dots && edge[0] < face[0]);
        let (face, _, light_dots) = plate_colours(light, true);
        assert!(face[0] < 0.1 && !light_dots);
        let (face, _, light_dots) = plate_colours("", false); // nothing to read: dark, as light_text says
        assert!(face[0] < 0.1 && !light_dots);
    }
}
