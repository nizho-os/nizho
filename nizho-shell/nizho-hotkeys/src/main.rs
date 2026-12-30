use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use adw::prelude::*;

const APP_ID: &str = "org.nizho.hotkeys";

/// Every key here was checked against KDE's own shortcut settings (kglobalshortcutsrc) or is
/// registered by an Nizho component, so this sheet never lists a key that doesn't work. Keys
/// that could not be checked (Alt + Space for KRunner, Print for Spectacle, Meta + E) are left out
/// on purpose. Ctrl + Alt + T was pressed for real in a VM on 2026-11-01 and opened a terminal. Meta is the Windows / Super key. Change the KDE ones in
/// System Settings > Keyboard > Shortcuts. " or " stands between two keys that do the same.
const HOTKEYS: &[(&str, &[(&str, &str)])] = &[
    ("Nizho", &[
        ("Meta + C",       "Show or hide Crest, while it is on"),
        ("Meta + Alt + C", "Format wheel: drag a file onto a format to convert it"),
        ("Meta + Alt + E", "Edit wheel: drag a file onto crop, rotate and more"),
        ("Meta + Alt + T", "Phone Transfer: choose a file to send to a phone"),
        ("Meta + /",       "Show this page"),
    ]),
    ("Find things", &[
        ("Meta or Alt + F1", "Open the app launcher"),
        ("Ctrl + Alt + T", "Open a terminal"),
    ]),
    ("Windows", &[
        ("Alt + Tab",      "Switch between windows"),
        ("Alt + `",        "Switch between windows of the same app"),
        ("Meta + W",       "Overview of all windows and desktops"),
        ("Meta + D",       "Peek at the desktop"),
        ("Meta + PgUp / PgDn", "Maximise / minimise the window"),
        ("Alt + F4",       "Close the window"),
    ]),
    ("Split screen", &[
        ("Meta + ← / →", "Tile the window on the left or right half"),
        ("Meta + ↑ / ↓",    "Tile the window up or down (a corner, if it is already on one side)"),
        ("Meta + T",       "Edit the tile layout"),
    ]),
    ("Desktops", &[
        ("Ctrl + F1 – F3", "Go to desktop 1, 2 or 3"),
        ("Meta + Ctrl + ← / →", "Go to the previous or next desktop"),
        ("Meta + Ctrl + Shift + ← / →", "Move the window to the previous or next desktop"),
        ("Meta + G",       "Show all desktops as a grid"),
    ]),
    ("Clipboard", &[
        ("Meta + V",       "Clipboard history; pick an item to paste it"),
    ]),
    ("Session", &[
        ("Meta + L",       "Lock the screen"),
        ("Ctrl + Alt + Del", "Log out, restart or shut down"),
    ]),
];

/// What a key does in this version of Nizho; None when the part it opens is missing from it.
fn here<'a>(key: &str, desc: &'a str, missing: &[String]) -> Option<&'a str> {
    let out = |id: &str| missing.iter().any(|m| m == id);
    match key {
        "Meta + C" if out("crest") => None,
        "Meta + Alt + C" | "Meta + Alt + E" if out("wheel") => None,
        "Meta + V" if out("clipboard-paste") || out("paste-program") => Some("Clipboard history; pick an item to copy it again"),
        _ => Some(desc),
    }
}

/// How the page is shared out from a window width on: that width, the side margin (as on the wide
/// pages of Settings) and which sections stand in each column. Two columns never get wider than 900.
type Layout = (i32, i32, &'static [&'static [usize]]);
const NARROW: Layout = (0, 28, &[&[0, 1, 2, 3, 4, 5, 6]]);
const WIDE: [Layout; 3] = [
    (1181, 40, &[&[0, 1, 2], &[3, 4, 5, 6]]),
    (1680, 56, &[&[0, 1, 2], &[3, 4, 5, 6]]),
    (1961, 56, &[&[0, 1], &[2, 3], &[4, 5, 6]]),
];
/// The space between two columns, and the widest one column is.
const BETWEEN: i32 = 48;
const COLUMN: i32 = 900;
/// The narrowest window, at the standard text size, in which the keys stand beside what they do.
const BESIDE: i32 = 360;

const ARROWS: [(&str, &str); 4] =
    [("\u{2190}", "Left arrow"), ("\u{2192}", "Right arrow"), ("\u{2191}", "Up arrow"), ("\u{2193}", "Down arrow")];

/// What a screen reader says for a cap: the arrows by name.
fn spoken(key: &str) -> String {
    ARROWS.iter().fold(key.to_string(), |text, (sign, name)| text.replace(sign, name))
}

/// What a cap shows. The font draws arrows smaller than letters: a quarter larger, in a line as high as before.
fn drawn(key: &str) -> String {
    ARROWS.iter().fold(glib::markup_escape_text(key).to_string(), |text, (sign, _)| {
        text.replace(sign, &format!("<span size=\"125%\" line_height=\"0.8\">{sign}</span>"))
    })
}

/// The keys of one row: a cap for each way to do it.
fn keys(text: &str) -> gtk4::Box {
    let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    line.set_valign(gtk4::Align::Center);
    for (i, key) in text.split(" or ").enumerate() {
        if i > 0 {
            let or = gtk4::Label::new(Some("or"));
            or.add_css_class("dim-label");
            line.append(&or);
        }
        let cap = gtk4::Label::new(None);
        cap.set_markup(&drawn(key));
        cap.add_css_class("kbd");
        cap.update_property(&[gtk4::accessible::Property::Label(&spoken(key))]);
        line.append(&cap);
    }
    line
}

/// A row for large text: the keys stand under what they do, and long ones wrap.
fn stacked(key: &str, desc: &str) -> adw::PreferencesRow {
    let lines = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    lines.set_margin_top(12);
    lines.set_margin_bottom(12);
    lines.set_margin_start(12);
    lines.set_margin_end(12);
    let what = gtk4::Label::builder().label(desc).xalign(0.0).wrap(true).wrap_mode(gtk4::pango::WrapMode::WordChar).build();
    let line = keys(key);
    let mut part = line.first_child();
    while let Some(widget) = part {
        part = widget.next_sibling();
        if let Some(cap) = widget.downcast_ref::<gtk4::Label>().filter(|l| l.has_css_class("kbd")) {
            cap.set_wrap(true);
            cap.set_xalign(0.0);
        }
    }
    lines.append(&what);
    lines.append(&line);
    let row = adw::PreferencesRow::new();
    row.set_use_markup(false);
    row.set_title(desc);
    row.set_activatable(false);
    row.set_child(Some(&lines));
    row
}

fn main() {
    let app = adw::Application::builder().application_id(APP_ID).build();
    nizho_shell_common::app::activate_once(&app, build_ui);
    std::process::exit(app.run().value());
}

fn build_ui(app: &adw::Application) {
    // Follow the desktop look (Light/Dark) instead of forcing dark.
    nizho_shell_common::theme::follow_look();

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Keyboard Shortcuts")
        .default_width(560)
        .default_height(640)
        .width_request(360)
        .height_request(240)
        .build();

    let provider = gtk4::CssProvider::new();
    provider.load_from_data(&nizho_shell_common::theme::sizes_follow_font(".kbd { font-family: 'JetBrains Mono', monospace; font-size: 12px; color: @text_lo; \
        padding: 2px 8px; border: 1px solid @border_ui; border-radius: 6px; }"));
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("display"),
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let hb = adw::HeaderBar::new();
    hb.set_show_title(false);

    let content = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
    content.set_margin_top(20);
    content.set_margin_bottom(28);
    let title = gtk4::Label::new(Some("Keyboard shortcuts"));
    title.add_css_class("nizho-title");
    title.set_xalign(0.0);
    title.set_wrap(true);
    let sub = gtk4::Label::new(Some("Meta is the Windows key. The Nizho shortcuts and KDE\u{2019}s window and desktop shortcuts are listed here; change them in System Settings > Keyboard > Shortcuts."));
    sub.add_css_class("nizho-sub");
    sub.set_xalign(0.0);
    sub.set_wrap(true);
    content.append(&title);
    content.append(&sub);

    let columns = gtk4::Box::new(gtk4::Orientation::Horizontal, BETWEEN);
    columns.set_homogeneous(true);
    content.append(&columns);
    let mut groups = Vec::new();
    // Large text needs a wider window for the same layout.
    let scale = nizho_shell_common::theme::text_scale();
    let scaled = move |px: i32| (f64::from(px) * scale).round() as i32;
    let mut beside = Vec::new();
    let mut under = Vec::new();

    let missing: Vec<String> = nizho_shell_common::left_out::list().into_iter().map(|part| part.id).collect();
    for (section, binds) in HOTKEYS {
        let group = adw::PreferencesGroup::new();
        group.set_title(section);
        for (key, desc) in *binds {
            let Some(desc) = here(key, desc, &missing) else { continue };
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            row.set_title(desc);
            row.add_suffix(&keys(key));
            group.add(&row);
            if scale > 1.0 {
                let other = stacked(key, desc);
                group.add(&other);
                row.set_visible(false);
                under.push(other);
                beside.push(row);
            }
        }
        groups.push(group);
    }

    let clamp = adw::Clamp::builder().child(&content).build();
    let lay_out = {
        let (content, clamp) = (content.clone(), clamp.clone());
        std::rc::Rc::new(move |(_, margin, sides): Layout| {
            while let Some(child) = columns.first_child() {
                let side: gtk4::Box = child.downcast().expect("the columns are boxes, made below");
                while let Some(group) = side.first_child() { side.remove(&group); }
                columns.remove(&side);
            }
            for side in sides {
                let column = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
                for i in *side { column.append(&groups[*i]); }
                columns.append(&column);
            }
            content.set_margin_start(margin);
            content.set_margin_end(margin);
            let n = sides.len() as i32;
            let most = scaled(if n == 1 { 640 } else { n * COLUMN + (n - 1) * BETWEEN + 2 * margin });
            clamp.set_maximum_size(most);
            clamp.set_tightening_threshold(most);
        })
    };
    lay_out(NARROW);
    let place = std::rc::Rc::new(move |side: bool| {
        beside.iter().for_each(|row| row.set_visible(side));
        under.iter().for_each(|row| row.set_visible(!side));
    });
    // Only one breakpoint counts at a time, the last that fits, so each says where the keys stand.
    if scale > 1.0 {
        let wide = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MinWidth, scaled(BESIDE).into(), adw::LengthUnit::Px));
        let (on, off) = (place.clone(), place.clone());
        wide.connect_apply(move |_| on(true));
        wide.connect_unapply(move |_| off(false));
        window.add_breakpoint(wide);
    }
    for layout in WIDE {
        let wide = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MinWidth, scaled(layout.0).into(), adw::LengthUnit::Px));
        let (on, off, side, down) = (lay_out.clone(), lay_out.clone(), place.clone(), place.clone());
        wide.connect_apply(move |_| { on(layout); side(true); });
        wide.connect_unapply(move |_| { off(NARROW); down(false); });
        window.add_breakpoint(wide);
    }

    let scroll = gtk4::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&clamp)
        .build();

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&hb);
    toolbar.set_content(Some(&scroll));
    window.set_content(Some(&toolbar));

    // Esc closes
    let ctl = gtk4::EventControllerKey::new();
    let w = window.clone();
    ctl.connect_key_pressed(move |_, key, _, _| {
        if key == gtk4::gdk::Key::Escape { w.close(); glib::Propagation::Stop }
        else { glib::Propagation::Proceed }
    });
    window.add_controller(ctl);

    window.present();
    nizho_shell_common::theme::preview_shot(&window);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_section_stands_once_in_each_layout_and_in_order() {
        for (from, _, sides) in WIDE.into_iter().chain([NARROW]) {
            let all: Vec<usize> = sides.iter().flat_map(|s| s.iter().copied()).collect();
            assert_eq!(all, (0..HOTKEYS.len()).collect::<Vec<_>>(), "from {from}");
        }
    }

    #[test]
    fn keys_of_a_missing_part_are_not_listed() {
        let shown = |missing: &[&str]| -> Vec<(&str, &str)> {
            let missing: Vec<String> = missing.iter().map(|m| m.to_string()).collect();
            HOTKEYS.iter().flat_map(|(_, binds)| binds.iter()).filter_map(|(key, desc)| here(key, desc, &missing).map(|d| (*key, d))).collect()
        };
        let all = shown(&[]);
        assert_eq!(all.len(), HOTKEYS.iter().map(|(_, binds)| binds.len()).sum::<usize>());
        assert_eq!(shown(&["dock"]), all);
        assert_eq!(shown(&["crest"]), all.iter().filter(|(k, _)| *k != "Meta + C").copied().collect::<Vec<_>>());
        assert_eq!(shown(&["wheel"]), all.iter().filter(|(_, d)| !d.contains("wheel")).copied().collect::<Vec<_>>());
        for part in ["clipboard-paste", "paste-program"] {
            assert!(shown(&[part]).contains(&("Meta + V", "Clipboard history; pick an item to copy it again")));
        }
    }

    #[test]
    fn two_columns_are_never_wider_than_900() {
        let (last, margin, sides) = (WIDE[2].0 - 1, WIDE[1].1, WIDE[1].2.len() as i32);
        assert_eq!((last - 2 * margin - (sides - 1) * BETWEEN) / sides, COLUMN);
    }

    #[test]
    fn arrows_are_said_by_name() {
        assert_eq!(spoken("Meta + \u{2190} / \u{2192}"), "Meta + Left arrow / Right arrow");
        assert_eq!(spoken("Meta + \u{2191} / \u{2193}"), "Meta + Up arrow / Down arrow");
        assert_eq!(spoken("Alt + F4"), "Alt + F4");
    }
}
