//! The two charts of the Battery page: the charge, and the power used on battery, over the
//! last 24 hours, from UPower's own history. Only what was recorded is drawn: the charge is
//! joined from record to record, the power has a gap where there is none. Each chart says
//! the same in a line of text under it, which is also what a screen reader reads.

use crate::battery::{Point, CHARGING, DISCHARGING};
use crate::parts;
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use gtk4::{accessible::Property, cairo, glib, graphene, Align, Orientation};
use std::cell::{Cell, RefCell};

/// The time both charts cover, in seconds.
pub const SPAN: i64 = 24 * 60 * 60;
/// UPower writes every few minutes while something changes; a longer silence is not filled in.
const SILENCE: i64 = 30 * 60;
/// Room for the numbers right of the plot and the hours under it.
const GUTTER: f64 = 48.0;
const FOOT: f64 = 26.0;
const HEAD: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plot {
    Charge,
    Power,
}

/// What is drawn, worked out without a widget.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    from: i64,
    to: i64,
    lines: Vec<Vec<Point>>,
    /// When it was charging.
    bands: Vec<(i64, i64)>,
    top: f64,
    step: f64,
}

/// The highest line of the scale and the distance between lines: at most four steps.
fn scale(highest: f64) -> (f64, f64) {
    let step = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0].into_iter().find(|s| highest / s <= 4.0).unwrap_or(200.0);
    ((highest / step).ceil().max(1.0) * step, step)
}

/// `points` in any order, with the reading of this moment among them when there is one.
pub fn drawing(plot: Plot, points: &[Point], now: i64) -> Drawing {
    let from = now - SPAN;
    let mut points: Vec<Point> = points.iter().copied()
        .filter(|p| p.time >= from && p.time <= now && p.state != 0 && p.value.is_finite() && p.value >= 0.0)
        .collect();
    points.sort_by_key(|p| p.time);
    let mut bands: Vec<(i64, i64)> = Vec::new();
    let mut lines: Vec<Vec<Point>> = Vec::new();
    if plot == Plot::Charge {
        for pair in points.windows(2).filter(|w| w[0].state == CHARGING && w[1].time - w[0].time <= SILENCE) {
            match bands.last_mut() {
                Some(last) if last.1 == pair[0].time => last.1 = pair[1].time,
                _ => bands.push((pair[0].time, pair[1].time)),
            }
        }
        if !points.is_empty() {
            lines.push(points);
        }
        return Drawing { from, to: now, lines, bands, top: 100.0, step: 25.0 };
    }
    let mut open: Option<Point> = None;
    for p in points {
        // Nothing drawn from the battery is not a reading of what the computer used.
        let shown = (p.state == DISCHARGING && p.value > 0.0).then_some(p);
        if let Some(p) = shown {
            match lines.last_mut() {
                Some(line) if open.is_some_and(|o| p.time - o.time <= SILENCE) => line.push(p),
                _ => lines.push(vec![p]),
            }
        }
        open = shown;
    }
    let highest = lines.iter().flatten().map(|p| p.value).fold(0.0, f64::max);
    let (top, step) = scale(highest);
    Drawing { from, to: now, lines, bands, top, step }
}

fn clock(time: i64) -> String {
    glib::DateTime::from_unix_local(time).and_then(|t| t.format("%-I:%M %p")).map(|t| t.to_string()).unwrap_or_default()
}

fn worded(plot: Plot, value: f64) -> String {
    if plot == Plot::Charge { format!("{}%", value.round() as i64) } else { format!("{value:.1} W") }
}

impl Drawing {
    pub fn is_empty(&self) -> bool {
        self.lines.iter().map(Vec::len).sum::<usize>() < 2
    }

    /// The chart in words.
    pub fn words(&self, plot: Plot) -> String {
        let all: Vec<&Point> = self.lines.iter().flatten().collect();
        let Some(first) = all.first() else { return "Nothing was recorded.".into() };
        if self.is_empty() {
            return format!("{} now. Not enough was recorded for a chart yet.", worded(plot, first.value));
        }
        let low = all.iter().map(|p| p.value).fold(f64::INFINITY, f64::min);
        let high = all.iter().map(|p| p.value).fold(0.0, f64::max);
        let (low, high) = (worded(plot, low), worded(plot, high));
        let mut said = if low == high { format!("{low} throughout.") } else { format!("Between {low} and {high}.") };
        if plot == Plot::Power {
            said.push_str(" No line where it was plugged in or nothing was recorded.");
            return said;
        }
        let charged: Vec<String> = self.bands.iter().rev().take(2).rev().map(|b| format!("from {} to {}", clock(b.0), clock(b.1))).collect();
        match charged.len() {
            0 => {}
            n if n < self.bands.len() => said.push_str(&format!(" Charging {} times, last {}.", self.bands.len(), charged[n - 1])),
            _ => said.push_str(&format!(" Charging {}.", charged.join(" and "))),
        }
        if first.time - self.from > 2 * 60 * 60 {
            said.push_str(&format!(" Nothing was recorded before {}.", clock(first.time)));
        }
        said
    }

    fn nearest(&self, time: i64) -> Option<Point> {
        self.lines.iter().flatten().min_by_key(|p| (p.time - time).abs()).copied().filter(|p| self.lines.len() == 1 || (p.time - time).abs() <= SILENCE)
    }

    /// The whole hours to mark: every third, or every sixth where there is less room.
    fn hours(&self, every: i32) -> Vec<(i64, String)> {
        let Ok(start) = glib::DateTime::from_unix_local(self.from) else { return Vec::new() };
        let first = self.from + 3600 - i64::from(start.minute()) * 60 - i64::from(start.second());
        (0..25).map(|n| first + n * 3600)
            .take_while(|t| *t <= self.to)
            .filter_map(|t| {
                let at = glib::DateTime::from_unix_local(t).ok()?;
                (at.hour() % every == 0).then(|| at.format("%-I %p").ok().map(|s| (t, s.to_string())))?
            })
            .collect()
    }
}

mod imp {
    use super::*;

    /// The surface: lines through cairo, words through the widget's own font.
    #[derive(Default)]
    pub struct Area {
        pub plot: Cell<Option<Plot>>,
        pub height: Cell<i32>,
        pub drawing: RefCell<Drawing>,
        pub pointer: Cell<Option<f64>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Area {
        const NAME: &'static str = "NizhoChart";
        type Type = super::Area;
        type ParentType = gtk4::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("chart");
            class.set_accessible_role(gtk4::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for Area {}

    impl WidgetImpl for Area {
        fn measure(&self, orientation: Orientation, _: i32) -> (i32, i32, i32, i32) {
            let size = if orientation == Orientation::Vertical { self.height.get() } else { 200 };
            (size, size, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk4::Snapshot) {
            let area = self.obj();
            let (w, h) = (area.width(), area.height());
            let Some(plot) = self.plot.get() else { return };
            let cr = snapshot.append_cairo(&graphene::Rect::new(0.0, 0.0, w as f32, h as f32));
            let mut words = Vec::new();
            let _ = draw(&area, &cr, (f64::from(w), f64::from(h)), plot, &self.drawing.borrow(), self.pointer.get(), &mut words);
            drop(cr);
            for (layout, x, y) in words {
                snapshot.save();
                snapshot.translate(&graphene::Point::new(x.round() as f32, y.round() as f32));
                snapshot.append_layout(&layout, &area.color());
                snapshot.restore();
            }
        }
    }
}

glib::wrapper! {
    pub struct Area(ObjectSubclass<imp::Area>)
        @extends gtk4::Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

pub struct Chart {
    root: gtk4::Box,
    area: Area,
    caption: gtk4::Label,
    plot: Plot,
}

fn key(class: &str, words: &str) -> gtk4::Box {
    let line = gtk4::Box::new(Orientation::Horizontal, 7);
    let mark = gtk4::Box::new(Orientation::Horizontal, 0);
    mark.add_css_class(class);
    mark.set_valign(Align::Center);
    line.append(&mark);
    line.append(&parts::label(words, "t-small"));
    line
}

impl Chart {
    pub fn new(plot: Plot, title: &str, height: i32) -> Chart {
        let root = gtk4::Box::new(Orientation::Vertical, 8);
        let top = gtk4::Box::new(Orientation::Horizontal, 20);
        let heading = parts::heading(title, "t-head");
        heading.set_hexpand(true);
        top.append(&heading);
        let legend = gtk4::Box::new(Orientation::Horizontal, 20);
        if plot == Plot::Charge {
            legend.append(&key("key-line", "Charge"));
            legend.append(&key("key-band", "Charging"));
        }
        top.append(&legend);
        let pointed = parts::label("", "t-small");
        pointed.set_visible(false);
        top.append(&pointed);
        root.append(&top);

        let area: Area = glib::Object::new();
        area.imp().plot.set(Some(plot));
        area.imp().height.set(height);
        area.set_hexpand(true);
        area.update_property(&[Property::Label(title)]);
        area.add_css_class("t-small");
        root.append(&area);
        let caption = parts::paragraph("", "t-small");
        root.append(&caption);

        let point = {
            let (legend, pointed) = (legend.clone(), pointed.clone());
            move |area: &Area, x: Option<f64>| {
                let d = area.imp().drawing.borrow();
                let found = x.and_then(|x| d.nearest(time_at(&d, x, f64::from(area.width()))));
                area.imp().pointer.set(found.and(x));
                if let Some(p) = found {
                    let state = if plot == Plot::Charge && p.state == CHARGING { ", charging" } else { "" };
                    pointed.set_text(&format!("{}, {}{state}", clock(p.time), worded(plot, p.value)));
                }
                pointed.set_visible(found.is_some());
                legend.set_visible(found.is_none());
                area.queue_draw();
            }
        };
        let motion = gtk4::EventControllerMotion::new();
        let moved = point.clone();
        motion.connect_motion(glib::clone!(#[weak] area, move |_, x, _| moved(&area, Some(x))));
        motion.connect_leave(glib::clone!(#[weak] area, move |_| point(&area, None)));
        area.add_controller(motion);
        // Light and Dark have their own colours.
        libadwaita::StyleManager::default().connect_dark_notify(glib::clone!(#[weak] area, move |_| area.queue_draw()));
        Chart { root, area, caption, plot }
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn set(&self, drawing: Drawing) {
        let words = drawing.words(self.plot);
        self.area.set_visible(!drawing.is_empty());
        self.area.update_property(&[Property::Description(&words)]);
        self.caption.set_text(&words);
        self.area.imp().drawing.replace(drawing);
        self.area.queue_draw();
    }
}

fn time_at(d: &Drawing, x: f64, width: f64) -> i64 {
    let share = (x / (width - GUTTER).max(1.0)).clamp(0.0, 1.0);
    d.from + (share * (d.to - d.from) as f64) as i64
}

#[allow(deprecated)] // GTK gives no other way to read a named colour
fn colour(area: &Area, name: &str) -> gtk4::gdk::RGBA {
    area.style_context().lookup_color(name).unwrap_or_else(|| area.color())
}

fn draw(area: &Area, cr: &cairo::Context, (w, h): (f64, f64), plot: Plot, d: &Drawing, pointer: Option<f64>,
        words: &mut Vec<(gtk4::pango::Layout, f64, f64)>) -> Result<(), cairo::Error> {
    let (right, bottom) = ((w - GUTTER).floor(), (h - FOOT).floor());
    if right < 1.0 || bottom <= HEAD || d.to <= d.from || d.top <= 0.0 {
        return Ok(());
    }
    let x = |time: i64| (time - d.from) as f64 / (d.to - d.from) as f64 * right;
    let y = |value: f64| bottom - (value / d.top).min(1.0) * (bottom - HEAD);
    let set = |name: &str, alpha: f32| {
        let c = colour(area, name);
        cr.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), (c.alpha() * alpha).into());
    };
    let mut write = |text: &str, place: &dyn Fn(f64, f64) -> Option<(f64, f64)>| {
        let layout = area.create_pango_layout(Some(text));
        let (tw, th) = layout.pixel_size();
        if let Some((tx, ty)) = place(tw.into(), th.into()) {
            words.push((layout, tx, ty));
        }
    };

    set("accent_color", 0.14);
    for (a, b) in &d.bands {
        cr.rectangle(x(*a), HEAD, (x(*b) - x(*a)).max(2.0), bottom - HEAD);
    }
    cr.fill()?;

    cr.set_line_width(1.0);
    let mut value = 0.0;
    while value <= d.top + 0.001 {
        let line = y(value).round() + 0.5;
        set(if value == 0.0 { "border_emph" } else { "border_ui" }, 1.0);
        cr.move_to(0.0, line);
        cr.line_to(right, line);
        cr.stroke()?;
        let number = if plot == Plot::Charge { format!("{value:.0}%") } else { format!("{value:.0} W") };
        write(&number, &|tw, th| Some((w - tw, line - th / 2.0)));
        value += d.step;
    }
    for (time, hour) in d.hours(if right >= 560.0 { 3 } else { 6 }) {
        let at = x(time).round() + 0.5;
        set("border_emph", 1.0);
        cr.move_to(at, bottom);
        cr.line_to(at, bottom + 5.0);
        cr.stroke()?;
        write(&hour, &|tw, th| (at - tw / 2.0 >= 0.0 && at + tw / 2.0 <= w).then_some((at - tw / 2.0, h - th)));
    }

    set("accent_color", 1.0);
    cr.set_line_width(2.0);
    cr.set_line_join(cairo::LineJoin::Round);
    cr.set_line_cap(cairo::LineCap::Round);
    for line in &d.lines {
        for (i, p) in line.iter().enumerate() {
            if i == 0 { cr.move_to(x(p.time), y(p.value)) } else { cr.line_to(x(p.time), y(p.value)) }
        }
        // One reading alone is a dot: a line without length and with round ends.
        if let [p] = line[..] {
            cr.line_to(x(p.time), y(p.value));
        }
        cr.stroke()?;
    }
    let ring = |p: &Point| -> Result<(), cairo::Error> {
        set("bg_base", 1.0);
        cr.arc(x(p.time), y(p.value), 6.0, 0.0, std::f64::consts::TAU);
        cr.fill()?;
        set("accent_color", 1.0);
        cr.arc(x(p.time), y(p.value), 4.0, 0.0, std::f64::consts::TAU);
        cr.fill()
    };
    // Now.
    if let Some(p) = d.lines.last().and_then(|l| l.last()).filter(|p| p.time == d.to) {
        ring(p)?;
    }
    if let Some(p) = pointer.and_then(|at| d.nearest(time_at(d, at, w))) {
        set("text_lo", 0.6);
        cr.set_line_width(1.0);
        let at = x(p.time).round() + 0.5;
        cr.move_to(at, HEAD);
        cr.line_to(at, bottom);
        cr.stroke()?;
        ring(&p)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;
    fn p(ago: i64, value: f64, state: u32) -> Point {
        Point { time: NOW - ago * 60, value, state }
    }

    #[test]
    fn the_charge_is_one_line_with_the_charging_time_behind_it() {
        // Newest first, as UPower gives it, with one record of an unknown state.
        let d = drawing(Plot::Charge, &[p(0, 70.0, 2), p(100, 80.0, 4), p(110, 75.0, 1), p(120, 60.0, 1), p(300, 58.0, 2), p(301, 0.0, 0), p(3000, 5.0, 2)], NOW);
        assert_eq!(d.lines.len(), 1);
        assert_eq!(d.lines[0].iter().map(|p| p.value).collect::<Vec<_>>(), [58.0, 60.0, 75.0, 80.0, 70.0]);
        assert_eq!(d.bands, [(NOW - 7200, NOW - 6000)]);
        assert_eq!((d.top, d.step), (100.0, 25.0));
        let words = d.words(Plot::Charge);
        assert!(words.starts_with("Between 58% and 80%. Charging from ") && words.contains("Nothing was recorded before"), "{words}");
    }

    #[test]
    fn a_long_silence_is_not_called_charging() {
        assert!(drawing(Plot::Charge, &[p(300, 50.0, 1), p(0, 80.0, 4)], NOW).bands.is_empty());
    }

    #[test]
    fn power_has_gaps_where_it_was_plugged_in_or_nothing_was_recorded() {
        let d = drawing(Plot::Power, &[p(200, 6.0, 2), p(195, 7.0, 2), p(190, 0.0, 1), p(185, 9.0, 2), p(180, 12.0, 2), p(20, 8.0, 2), p(0, 8.6, 2)], NOW);
        assert_eq!(d.lines.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
        assert_eq!((d.top, d.step), (15.0, 5.0));
        assert!(d.words(Plot::Power).starts_with("Between 6.0 W and 12.0 W."));
        assert_eq!(d.nearest(NOW - 100 * 60), None, "the pointer in a gap reads nothing");
        assert_eq!(d.nearest(NOW - 5 * 60).unwrap().value, 8.6);
    }

    #[test]
    fn too_little_to_draw_is_said_in_words() {
        assert!(drawing(Plot::Power, &[], NOW).is_empty());
        assert_eq!(drawing(Plot::Power, &[], NOW).words(Plot::Power), "Nothing was recorded.");
        assert_eq!(drawing(Plot::Power, &[p(0, 8.0, 2)], NOW).words(Plot::Power), "8.0 W now. Not enough was recorded for a chart yet.");
        assert!(drawing(Plot::Charge, &[p(5, f64::NAN, 2), p(0, 40.0, 2)], NOW).is_empty());
    }

    #[test]
    fn the_scale_ends_on_a_round_number_with_few_lines() {
        for (highest, want) in [(0.0, (1.0, 1.0)), (3.2, (4.0, 1.0)), (12.0, (15.0, 5.0)), (20.0, (20.0, 5.0)), (61.0, (80.0, 20.0)), (240.0, (300.0, 100.0))] {
            assert_eq!(scale(highest), want, "{highest}");
        }
    }

    #[test]
    fn the_hours_are_whole_and_inside_the_day() {
        let d = drawing(Plot::Charge, &[p(5, 50.0, 2), p(0, 49.0, 2)], NOW);
        assert!((7..=9).contains(&d.hours(3).len()), "{:?}", d.hours(3));
        assert!(d.hours(6).iter().all(|(t, _)| *t > d.from && *t <= d.to));
    }
}
