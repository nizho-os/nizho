//! The pictures of touchpad gestures: plain shapes on whole pixels, drawn in the colours of the
//! look. Each size has its own numbers, so that nothing is ever scaled by a fraction.
//! The words beside a picture carry the meaning; a screen reader passes over it.

use gtk4::prelude::*;
use gtk4::{cairo, Align};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
    Scroll,
    Tap,
    Pinch,
    Sideways,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// 72 x 48, for two gestures side by side.
    Small,
    /// 96 x 64, for one to a line.
    Line,
    /// 144 x 96, where there are only a few.
    Large,
}

/// What a shape is, which gives its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    /// The touchpad's edge.
    Pad,
    Face,
    /// A finger.
    Dot,
    /// The movement.
    Go,
    Window,
    Bar,
    Line,
}

type P = (i32, i32);

#[derive(Clone, Debug, PartialEq)]
enum Shape {
    /// x, y, width, height, corner
    Rect(i32, i32, i32, i32, i32),
    /// The same as an outline of this width, inside its edge.
    Frame(i32, (i32, i32, i32, i32, i32)),
    Dot(P, i32),
    Ring(P, i32),
    Head([P; 3]),
    /// A slanted stem: its width, from, to.
    Stem(i32, P, P),
}

struct Picture {
    width: i32,
    height: i32,
    shapes: Vec<(Role, Shape)>,
}

/// The numbers of one size.
struct Dims {
    w: i32,
    h: i32,
    corner: i32,
    dot: i32,
    /// Between the middles of two fingers, and of two tapping ones.
    pitch: i32,
    tap_pitch: i32,
    ring: i32,
    /// An arrow: length, half its base, head, stem.
    arrow: (i32, i32, i32, i32),
    /// How far the outer fingers sit back, for three and for four.
    back: (i32, i32),
    /// Arrow tip to the edge; the dots from the edge, below and above the arrow.
    edge: i32,
    near: i32,
    far: i32,
    /// Scrolling: half the distance between dots and arrow, and the arrow's length.
    scroll: (i32, i32),
    /// Sideways: the arrow's length and its gap to the dots, with two arrows and with one.
    both: (i32, i32),
    one: (i32, i32),
    low: P,
    high_two: [P; 1],
    high_three: [P; 2],
    /// The slanted arrow: start, steps, head.
    slant: (i32, i32, i32, i32),
}

const LARGE: Dims = Dims {
    w: 144, h: 96, corner: 10, dot: 8, pitch: 22, tap_pitch: 40, ring: 15, arrow: (34, 11, 13, 6), back: (6, 8), edge: 14, near: 22, far: 32,
    scroll: (30, 60), both: (28, 13), one: (34, 9), low: (42, 76), high_two: [(102, 20)], high_three: [(88, 17), (112, 35)], slant: (56, 62, 32, 10),
};
const LINE: Dims = Dims {
    w: 96, h: 64, corner: 8, dot: 5, pitch: 14, tap_pitch: 26, ring: 10, arrow: (22, 7, 8, 4), back: (4, 5), edge: 10, near: 15, far: 20,
    scroll: (20, 40), both: (18, 9), one: (22, 6), low: (28, 51), high_two: [(68, 13)], high_three: [(58, 11), (74, 23)], slant: (38, 41, 20, 6),
};
const SMALL: Dims = Dims {
    w: 72, h: 48, corner: 6, dot: 4, pitch: 11, tap_pitch: 20, ring: 8, arrow: (16, 5, 6, 2), back: (3, 4), edge: 7, near: 11, far: 16,
    scroll: (15, 30), both: (12, 7), one: (13, 4), low: (21, 38), high_two: [(51, 10)], high_three: [(44, 9), (56, 18)], slant: (28, 31, 16, 5),
};

/// An arrow from `from` for `long` px, up, down, left or right.
fn arrow(from: P, (dx, dy): P, long: i32, (half, head, stem): (i32, i32, i32), both: bool) -> Vec<Shape> {
    let (x, y) = from;
    let (ex, ey) = (x + dx * long, y + dy * long);
    let tip = |px: i32, py: i32, s: i32| Shape::Head([
        (px, py),
        (px - s * dx * head - dy * half, py - s * dy * head - dx * half),
        (px - s * dx * head + dy * half, py - s * dy * head + dx * half),
    ]);
    let (a, z) = (if both { head } else { 0 }, long - head);
    let line = if dx != 0 {
        Shape::Rect((x + dx * a).min(x + dx * z), y - stem / 2, z - a, stem, 0)
    } else {
        Shape::Rect(x - stem / 2, (y + dy * a).min(y + dy * z), stem, z - a, 0)
    };
    let mut out = vec![line, tip(ex, ey, 1)];
    if both {
        out.push(tip(x, y, -1));
    }
    out
}

/// Up and to the right at 45 degrees, with a head at each end.
fn slant((x, y, steps, head): (i32, i32, i32, i32), stem: i32) -> Vec<Shape> {
    let (k, q) = (head - 2, head + 3 + i32::from(stem > 2) + i32::from(stem > 4));
    let (ex, ey) = (x + steps, y - steps);
    vec![
        Shape::Stem(stem, (x + k, y - k), (ex - k, ey + k)),
        Shape::Head([(ex, ey), (ex - q, ey), (ex, ey + q)]),
        Shape::Head([(x, y), (x + q, y), (x, y - q)]),
    ]
}

/// The fingers side by side, the middle ones a little higher, as fingertips rest.
fn fingers(n: i32, cx: i32, cy: i32, d: &Dims) -> Vec<Shape> {
    let back = match n { 3 => d.back.0, 4 => d.back.1, _ => 0 };
    let first = cx - d.pitch * (n - 1) / 2;
    (0..n).map(|i| Shape::Dot((first + i * d.pitch, cy + if i == 0 || i == n - 1 { back } else { 0 }), d.dot)).collect()
}

fn picture(n: u8, what: Move, size: Size) -> Picture {
    let d = match size { Size::Small => &SMALL, Size::Line => &LINE, Size::Large => &LARGE };
    let (w, h, n, middle) = (d.w, d.h, i32::from(n), d.w / 2);
    let (long, half, head, stem) = d.arrow;
    let looks = (half, head, stem);
    let mut go = Vec::new();
    let dots = match what {
        Move::Up => {
            go = arrow((middle, d.edge + long), (0, -1), long, looks, false);
            fingers(n, middle, h - d.far, d)
        }
        Move::Down => {
            go = arrow((middle, h - d.edge - long), (0, 1), long, looks, false);
            fingers(n, middle, d.near, d)
        }
        // The arrow stands beside the dots: under them it would look like a face.
        Move::Left | Move::Right | Move::Sideways => {
            let both = what == Move::Sideways;
            let (long, gap) = if both { d.both } else { d.one };
            let (y, wide) = (h / 2, d.pitch * (n - 1) + 2 * d.dot);
            let edge = (w - wide - (long + gap) * if both { 2 } else { 1 }) / 2;
            let cx = match what { Move::Left => edge + long + gap + wide / 2, Move::Right => edge + wide / 2, _ => middle };
            if what != Move::Right {
                go.extend(arrow((edge + long, y), (-1, 0), long, looks, false));
            }
            if what != Move::Left {
                go.extend(arrow((w - edge - long, y), (1, 0), long, looks, false));
            }
            let back = match n { 3 => d.back.0, 4 => d.back.1, _ => 0 };
            fingers(n, cx, y - (back + 1) / 2, d)
        }
        Move::Scroll => {
            let (away, tall) = d.scroll;
            go = arrow((middle + away, (h - tall) / 2), (0, 1), tall, looks, true);
            (0..2).map(|i| Shape::Dot((middle - away + i * d.pitch, h / 2), d.dot)).collect()
        }
        Move::Tap => {
            let first = middle - d.tap_pitch * (n - 1) / 2;
            go = (0..n).map(|i| Shape::Ring((first + i * d.tap_pitch, h / 2), d.ring)).collect();
            (0..n).map(|i| Shape::Dot((first + i * d.tap_pitch, h / 2), d.dot)).collect()
        }
        Move::Pinch => {
            go = slant(d.slant, stem);
            let high: &[P] = if n == 2 { &d.high_two } else { &d.high_three };
            std::iter::once(&d.low).chain(high).map(|p| Shape::Dot(*p, d.dot)).collect()
        }
    };
    let pad = (0, 0, w, h, d.corner);
    let mut shapes = vec![(Role::Face, Shape::Rect(0, 0, w, h, d.corner)), (Role::Pad, Shape::Frame(2, pad))];
    shapes.extend(go.into_iter().map(|s| (Role::Go, s)));
    shapes.extend(dots.into_iter().map(|s| (Role::Dot, s)));
    Picture { width: w, height: h, shapes }
}

/// The first-start tip's touchpad. `done`: the hand has moved up and the arrow stays behind it.
fn tip_pad(done: bool) -> Picture {
    let (w, h) = (252, 168);
    let mut shapes = vec![(Role::Face, Shape::Rect(0, 0, w, h, 16)), (Role::Pad, Shape::Frame(2, (0, 0, w, h, 16)))];
    shapes.extend(arrow((126, if done { 140 } else { 80 }), (0, -1), 56, (14, 16, 6), false).into_iter().map(|s| (Role::Go, s)));
    let y = if done { 36 } else { 112 };
    shapes.extend([(72, 14), (108, 0), (144, 0), (180, 14)].map(|(x, back)| (Role::Dot, Shape::Dot((x, y + back), 12))));
    Picture { width: w, height: h, shapes }
}

/// The tip's screen: windows on top of each other, and afterwards all of them side by side.
fn tip_screen(done: bool) -> Picture {
    let (w, h) = (252, 168);
    let window = |x: i32, y: i32, high: i32, lines: i32| {
        let mut out = vec![
            (Role::Window, Shape::Rect(x, y, 100, high, 4)),
            (Role::Pad, Shape::Frame(1, (x, y, 100, high, 4))),
            (Role::Pad, Shape::Rect(x + 1, y + 10, 98, 1, 0)),
        ];
        out.extend((0..lines).map(|i| (Role::Line, Shape::Rect(x + 8, y + 18 + i * 9, 84 * [100, 72, 88, 50][i as usize % 4] / 100, 3, 0))));
        out
    };
    let mut shapes = vec![(Role::Face, Shape::Rect(0, 0, w, h, 6)), (Role::Bar, Shape::Rect(0, 0, w, 10, 5)), (Role::Bar, Shape::Rect(0, 6, w, 4, 0))];
    if done {
        shapes.extend((0..3).map(|i| (Role::Window, Shape::Rect(71 + i * 38, 18, 34, 20, 2))));
        shapes.push((Role::Go, Shape::Frame(2, (71, 18, 34, 20, 2))));
        shapes.extend((1..3).map(|i| (Role::Pad, Shape::Frame(1, (71 + i * 38, 18, 34, 20, 2)))));
        shapes.extend([(18, 50), (134, 50), (18, 108), (134, 108)].into_iter().flat_map(|(x, y)| window(x, y, 48, 3)));
    } else {
        shapes.extend([(18, 22), (130, 28), (36, 70), (92, 54)].into_iter().flat_map(|(x, y)| window(x, y, 60, 4)));
        shapes.push((Role::Bar, Shape::Rect(86, 146, 80, 12, 4)));
    }
    shapes.push((Role::Pad, Shape::Frame(2, (0, 0, w, h, 6))));
    Picture { width: w, height: h, shapes }
}

/// The colours of the look the window has now.
#[allow(deprecated)] // GTK gives no other way to read a named colour
fn colour(area: &gtk4::DrawingArea, role: Role) -> gtk4::gdk::RGBA {
    let style = area.style_context();
    let named = |name: &str| style.lookup_color(name).unwrap_or_else(|| style.color());
    let ink = named("text_hi");
    let dark = ink.red() + ink.green() + ink.blue() > 1.5;
    match role {
        Role::Pad => named("text_muted"),
        Role::Face => named("bg_raised"),
        Role::Dot => ink,
        Role::Go => named("accent"),
        Role::Window => named(if dark { "border_ui" } else { "bg_base" }),
        Role::Bar => named("border_emph"),
        Role::Line => named("text_muted"),
    }
}

fn rounded(cr: &cairo::Context, (x, y, w, h): (f64, f64, f64, f64), r: f64) {
    cr.new_sub_path();
    if r <= 0.0 {
        cr.rectangle(x, y, w, h);
        return;
    }
    for (cx, cy, from) in [(x + w - r, y + r, -FRAC_PI_2), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, FRAC_PI_2), (x + r, y + r, PI)] {
        cr.arc(cx, cy, r, from, from + FRAC_PI_2);
    }
    cr.close_path();
}

fn paint(area: &gtk4::DrawingArea, cr: &cairo::Context, picture: &Picture) -> Result<(), cairo::Error> {
    for (role, shape) in &picture.shapes {
        let c = colour(area, *role);
        cr.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), c.alpha().into());
        let f = |v: i32| f64::from(v);
        match shape {
            Shape::Rect(x, y, w, h, r) => {
                rounded(cr, (f(*x), f(*y), f(*w), f(*h)), f(*r));
                cr.fill()?;
            }
            Shape::Frame(t, (x, y, w, h, r)) => {
                let t = f(*t);
                cr.set_line_width(t);
                rounded(cr, (f(*x) + t / 2.0, f(*y) + t / 2.0, f(*w) - t, f(*h) - t), (f(*r) - t / 2.0).max(0.0));
                cr.stroke()?;
            }
            Shape::Dot((x, y), r) => {
                cr.new_sub_path();
                cr.arc(f(*x), f(*y), f(*r), 0.0, TAU);
                cr.fill()?;
            }
            Shape::Ring((x, y), r) => {
                cr.set_line_width(2.0);
                cr.new_sub_path();
                cr.arc(f(*x), f(*y), f(*r) - 1.0, 0.0, TAU);
                cr.stroke()?;
            }
            Shape::Head(points) => {
                cr.move_to(f(points[0].0), f(points[0].1));
                points[1..].iter().for_each(|p| cr.line_to(f(p.0), f(p.1)));
                cr.close_path();
                cr.fill()?;
            }
            Shape::Stem(t, from, to) => {
                cr.set_line_width(f(*t));
                cr.move_to(f(from.0), f(from.1));
                cr.line_to(f(to.0), f(to.1));
                cr.stroke()?;
            }
        }
    }
    Ok(())
}

fn area(picture: Picture) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::builder()
        .content_width(picture.width)
        .content_height(picture.height)
        .halign(Align::Start)
        .valign(Align::Center)
        .accessible_role(gtk4::AccessibleRole::Presentation)
        .build();
    area.set_draw_func(move |area, cr, _, _| {
        if let Err(e) = paint(area, cr, &picture) {
            eprintln!("gesture picture: {e}");
        }
    });
    area
}

/// A gesture with `fingers` fingers.
pub fn gesture(fingers: u8, what: Move, size: Size) -> gtk4::DrawingArea {
    area(picture(fingers, what, size))
}

/// The tip's two pictures, 252 x 168 each: the touchpad and the screen.
pub fn tip(done: bool) -> [gtk4::DrawingArea; 2] {
    [area(tip_pad(done)), area(tip_screen(done))]
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [(u8, Move); 14] = [
        (2, Move::Scroll), (2, Move::Tap), (2, Move::Pinch), (2, Move::Sideways),
        (3, Move::Up), (3, Move::Down), (3, Move::Left), (3, Move::Right), (3, Move::Tap), (3, Move::Pinch),
        (4, Move::Up), (4, Move::Down), (4, Move::Left), (4, Move::Right),
    ];

    #[test]
    fn every_picture_shows_its_fingers_inside_the_pad_and_none_touching() {
        for (n, what) in ALL {
            for size in [Size::Small, Size::Line, Size::Large] {
                let p = picture(n, what, size);
                let dots: Vec<(P, i32)> = p.shapes.iter().filter_map(|(_, s)| match s { Shape::Dot(at, r) => Some((*at, *r)), _ => None }).collect();
                assert_eq!(dots.len(), usize::from(n), "{n} {what:?} {size:?}");
                for (i, ((x, y), r)) in dots.iter().enumerate() {
                    assert!(x - r >= 4 && x + r <= p.width - 4 && y - r >= 4 && y + r <= p.height - 4, "{n} {what:?} {size:?}: dot at {x},{y}");
                    for ((ox, oy), _) in &dots[i + 1..] {
                        assert!((x - ox).pow(2) + (y - oy).pow(2) > (2 * r).pow(2), "{n} {what:?} {size:?}: dots touch");
                    }
                }
                // And the arrows stay inside the pad's edge too.
                for (role, shape) in &p.shapes {
                    if let (Role::Go, Shape::Head(points)) = (role, shape) {
                        assert!(points.iter().all(|(x, y)| (2..=p.width - 2).contains(x) && (2..=p.height - 2).contains(y)), "{n} {what:?} {size:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn an_arrow_points_the_way_its_gesture_goes() {
        let tip = |what| picture(3, what, Size::Line).shapes.iter().find_map(|(_, s)| match s { Shape::Head(p) => Some(*p), _ => None }).unwrap();
        let up = tip(Move::Up);
        assert!(up[0].1 < up[1].1 && up[0].1 < up[2].1);
        let down = tip(Move::Down);
        assert!(down[0].1 > down[1].1);
        assert!(tip(Move::Left)[0].0 < tip(Move::Left)[1].0);
        assert!(tip(Move::Right)[0].0 > tip(Move::Right)[1].0);
    }
}
