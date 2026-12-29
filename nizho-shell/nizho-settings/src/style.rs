//! Settings > Appearance > Style: Nizho (the Ribbon, an accent colour) or Dot (black and white, a dot-matrix clock
//! and one mark colour). Both work with Light and Dark. `nizho-apply-look` does the switching and keeps the choices;
//! this shows them and asks for changes.

use crate::{current_look, dock};
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::process::Command;
use std::rc::Rc;

const ABOUT: &str = "Changes the colours, icons and clock of the desktop and apps, and the default wallpaper. The first time you choose Dot it also puts its own widgets on the desktop; Nizho takes them away again. Your files, apps and other widgets stay.";
const FAILED: &str = "Couldn't switch the style completely. Try again, or sign out and back in.";
const CLOCK: &str = "Shows the time in the Nizho Dot typeface.";
const MARK: &str = "For small marks and the timer. Errors stay red, and the camera and microphone keep their own colours.";

const CSS: &str = "
.style-mark { min-width: 6px; min-height: 6px; border-radius: 3px; }
.mark-orange { background: #F05A24; }
.mark-green { background: #4DB491; }
.style-choice .style-mark { min-width: 8px; min-height: 8px; border-radius: 4px; }
";

fn picture(kind: &str, dark: bool) -> &'static [u8] {
    match (kind, dark) {
        ("dot", false) => include_bytes!("../pictures/style-dot-light.png"),
        ("dot", true) => include_bytes!("../pictures/style-dot-dark.png"),
        (_, false) => include_bytes!("../pictures/style-nizho-light.png"),
        (_, true) => include_bytes!("../pictures/style-nizho-dark.png"),
    }
}

/// The style in use: "dot" or "nizho". nizho-apply-look keeps it in ~/.config/nizho-style.
pub fn current() -> &'static str {
    let p = glib::user_config_dir().join("nizho-style");
    if std::fs::read_to_string(p).map(|s| s.trim() == "dot").unwrap_or(false) { "dot" } else { "nizho" }
}

/// Whether the Dot style shows the top bar clock in the dot font (~/.config/nizho/dot-clock; on unless "off").
fn clock_on() -> bool {
    std::fs::read_to_string(kept("dot-clock")).map(|s| s.trim() != "off").unwrap_or(true)
}

/// The Dot style's mark colour: "orange" (signal orange, the default) or "green" (Nizho green). nizho-apply-look
/// reads the same file and writes the colour as the accent; anything else means orange.
fn mark_from(text: &str) -> &'static str {
    if text.trim() == "green" { "green" } else { "orange" }
}

fn mark() -> &'static str {
    mark_from(&std::fs::read_to_string(kept("dot-accent")).unwrap_or_default())
}

fn kept(name: &str) -> std::path::PathBuf {
    glib::user_config_dir().join("nizho").join(name)
}

fn apply(args: &[&str]) -> bool {
    Command::new("timeout").args(["60", "/usr/libexec/nizho-apply-look"]).args(args).status().map(|s| s.success()).unwrap_or(false)
}

/// Keep a choice of the Dot style and apply it.
fn keep(name: &'static str, value: &'static str, look: &'static str) -> bool {
    let file = kept(name);
    file.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok())
        && std::fs::write(&file, format!("{value}\n")).is_ok()
        && apply(&[look])
}

fn mark_dot() -> gtk4::Box {
    let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    dot.add_css_class("style-mark");
    dot.set_valign(gtk4::Align::Center);
    dot
}

fn paint_mark(dot: &gtk4::Box, value: &str) {
    dot.set_css_classes(&["style-mark", if value == "green" { "mark-green" } else { "mark-orange" }]);
}

/// The Style group. `busy` is told when a switch starts and ends; `done` gets the style now in use and whether the
/// switch went through.
pub fn group(busy: impl Fn(bool) + 'static, done: impl Fn(&'static str, bool) + 'static) -> adw::PreferencesGroup {
    if let Some(display) = gtk4::gdk::Display::default() {
        let css = gtk4::CssProvider::new();
        css.load_from_data(CSS);
        gtk4::style_context_add_provider_for_display(&display, &css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    let group = adw::PreferencesGroup::new();
    group.set_title("Style");
    group.set_description(Some(ABOUT));

    let caption_mark = mark_dot();
    let picture_mark = mark_dot();
    picture_mark.set_halign(gtk4::Align::End);
    picture_mark.set_valign(gtk4::Align::Start);
    picture_mark.set_margin_top(17);
    picture_mark.set_margin_end(13);
    for d in [&caption_mark, &picture_mark] { paint_mark(d, mark()); }
    let nizho = dock::card("Nizho", |dark| picture("nizho", dark), None);
    let dot = dock::card("Dot", |dark| picture("dot", dark), Some((&picture_mark, &caption_mark)));
    dot.set_group(Some(&nizho));
    if current() == "dot" { dot.set_active(true) } else { nizho.set_active(true) }
    group.add(&dock::card_row("Style", &[&nizho, &dot]));

    let clock = adw::SwitchRow::new();
    clock.set_title("Dot clock in the top bar");
    clock.set_subtitle(CLOCK);
    clock.set_active(clock_on());
    group.add(&clock);
    clock.connect_active_notify(|row| {
        let want = row.is_active();
        if want == clock_on() { return; }
        let row = row.clone();
        row.set_sensitive(false);
        glib::spawn_future_local(async move {
            let look = current_look();
            let ok = gtk4::gio::spawn_blocking(move || keep("dot-clock", if want { "on" } else { "off" }, look)).await.unwrap_or(false);
            row.set_active(clock_on());
            row.set_sensitive(true);
            row.set_subtitle(if ok { CLOCK } else { "Couldn't change the clock. Try again, or sign out and back in." });
        });
    });

    let marks = adw::ActionRow::new();
    marks.set_title("Mark colour");
    marks.set_subtitle(MARK);
    let choice = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    choice.add_css_class("linked");
    choice.add_css_class("style-choice");
    choice.set_valign(gtk4::Align::Center);
    let button = |value: &str, text: &str| -> gtk4::ToggleButton {
        let inner = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let swatch = mark_dot();
        paint_mark(&swatch, value);
        inner.append(&swatch);
        inner.append(&gtk4::Label::new(Some(text)));
        let b = gtk4::ToggleButton::new();
        b.set_child(Some(&inner));
        b.update_property(&[gtk4::accessible::Property::Label(&format!("{text} mark colour"))]);
        choice.append(&b);
        b
    };
    let orange = button("orange", "Signal orange");
    let green = button("green", "Nizho green");
    green.set_group(Some(&orange));
    if mark() == "green" { green.set_active(true) } else { orange.set_active(true) }
    marks.add_suffix(&choice);
    group.add(&marks);
    for (b, value) in [(&orange, "orange"), (&green, "green")] {
        let (o, g, row, dots) = (orange.clone(), green.clone(), marks.clone(), [caption_mark.clone(), picture_mark.clone()]);
        b.connect_toggled(move |b| {
            if !b.is_active() || mark() == value { return; }
            let (o, g, row, dots) = (o.clone(), g.clone(), row.clone(), dots.clone());
            row.set_sensitive(false);
            glib::spawn_future_local(async move {
                let look = current_look();
                let ok = gtk4::gio::spawn_blocking(move || keep("dot-accent", value, look)).await.unwrap_or(false);
                row.set_sensitive(true);
                // Show the colour that is now in use, not the one that was asked for.
                if mark() == "green" { g.set_active(true) } else { o.set_active(true) }
                for d in &dots { paint_mark(d, mark()); }
                row.set_subtitle(if ok { MARK } else { "Couldn't change the mark colour. Try again, or sign out and back in." });
            });
        });
    }

    // Both belong to the Dot style only.
    let show = {
        let (clock, marks) = (clock.clone(), marks.clone());
        move |style: &str| {
            clock.set_visible(style == "dot");
            marks.set_visible(style == "dot");
        }
    };
    show(current());

    let (busy, done, show) = (Rc::new(busy), Rc::new(done), Rc::new(show));
    for (b, style) in [(&nizho, "nizho"), (&dot, "dot")] {
        let (n, d, group) = (nizho.clone(), dot.clone(), group.downgrade());
        let (busy, done, show) = (busy.clone(), done.clone(), show.clone());
        b.connect_toggled(move |b| {
            if !b.is_active() || current() == style { return; }
            let (n, d, group) = (n.clone(), d.clone(), group.clone());
            let (busy, done, show) = (busy.clone(), done.clone(), show.clone());
            n.set_sensitive(false);
            d.set_sensitive(false);
            busy(true);
            glib::spawn_future_local(async move {
                let look = current_look();
                let ok = gtk4::gio::spawn_blocking(move || apply(&["--style", style, look])).await.unwrap_or(false);
                n.set_sensitive(true);
                d.set_sensitive(true);
                busy(false);
                // Everything here shows the style that is now in use, not the one that was asked for: a failed
                // switch may have got part way.
                let now = current();
                if now == "dot" { d.set_active(true) } else { n.set_active(true) }
                show(now);
                if let Some(group) = group.upgrade() {
                    group.set_description(Some(if ok { ABOUT } else { FAILED }));
                }
                done(now, ok);
            });
        });
    }
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_green_only_for_the_word_green() {
        for (text, want) in [("green\n", "green"), (" green ", "green"), ("orange\n", "orange"), ("", "orange"), ("Green", "orange"), ("purple", "orange")] {
            assert_eq!(mark_from(text), want, "{text:?}");
        }
    }

    #[test]
    fn the_pictures_are_twice_the_card() {
        for kind in ["nizho", "dot"] {
            for dark in [false, true] {
                let p = picture(kind, dark);
                let size = |at: usize| u32::from_be_bytes(p[at..at + 4].try_into().unwrap()) as i32;
                assert_eq!((size(16), size(20)), (dock::PICTURE.0 * 2, dock::PICTURE.1 * 2));
            }
        }
    }
}
