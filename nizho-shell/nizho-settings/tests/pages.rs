//! The new pages before they are part of the window: their unit tests run from
//! here, and one display test walks them by keyboard.

#![allow(dead_code)]

#[path = "../src/activity.rs"]
mod activity;
#[path = "../src/address.rs"]
#[allow(dead_code)]
mod address;
#[path = "../src/columns.rs"]
mod columns;
#[path = "../src/health.rs"]
mod health;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/permissions.rs"]
mod permissions;
#[path = "../src/privacy.rs"]
mod privacy;
#[path = "../src/share.rs"]
mod share;
#[path = "../src/sound.rs"]
mod sound;
#[path = "../src/split.rs"]
mod split;
#[path = "../src/devices.rs"]
mod devices;
#[path = "../src/touchpad.rs"]
mod touchpad;
#[path = "../examples/fake/mod.rs"]
mod fake;

use gtk4::prelude::*;
use libadwaita as adw;
use std::sync::Arc;

fn settle() {
    let context = gtk4::glib::MainContext::default();
    for _ in 0..300 {
        context.iteration(false);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The keys of the highlighted rows, in any of a page's lists.
fn highlighted(widget: &gtk4::Widget, out: &mut Vec<String>) {
    if widget.downcast_ref::<gtk4::ListBoxRow>().is_some_and(|r| r.is_selected()) {
        out.push(widget.widget_name().to_string());
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        highlighted(&c, out);
        child = c.next_sibling();
    }
}

fn only_highlight(page: &impl IsA<gtk4::Widget>) -> Vec<String> {
    let mut out = Vec::new();
    highlighted(page.upcast_ref(), &mut out);
    out
}

/// Every stop Tab makes, as (type, accessible words, shown words).
fn walk(window: &gtk4::Window) -> Vec<(String, String)> {
    gtk4::prelude::GtkWindowExt::set_focus(window, None::<&gtk4::Widget>);
    let mut seen: Vec<gtk4::Widget> = Vec::new();
    let mut stops = Vec::new();
    for _ in 0..80 {
        window.child_focus(gtk4::DirectionType::TabForward);
        let Some(at) = gtk4::prelude::GtkWindowExt::focus(window) else { continue };
        if seen.contains(&at) {
            break;
        }
        stops.push((at.type_().name().to_string(), words(&at)));
        seen.push(at);
    }
    stops
}

/// What the control was named by: GTK has no getter for the accessible name, so
/// its tooltip, its labels, or the line it stands in are read.
fn words(widget: &gtk4::Widget) -> String {
    fn labels(widget: &gtk4::Widget, out: &mut Vec<String>) {
        if let Some(label) = widget.downcast_ref::<gtk4::Label>() {
            out.push(label.text().to_string());
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            labels(&c, out);
            child = c.next_sibling();
        }
    }
    let mut out = Vec::new();
    labels(widget, &mut out);
    if out.is_empty() {
        if let Some(tip) = widget.tooltip_text() {
            out.push(tip.to_string());
        } else if let Some(line) = widget.parent() {
            labels(&line, &mut out);
        }
    }
    out.join(" | ")
}

fn position(stops: &[(String, String)], kind: &str, text: &str) -> usize {
    stops.iter().position(|s| s.0 == kind && s.1.contains(text)).unwrap_or_else(|| panic!("no {kind} '{text}' in {stops:#?}"))
}

/// Every word the widgets hold, including what only a screen reader hears.
fn all_words(widget: &gtk4::Widget, out: &mut String) {
    if let Some(label) = widget.downcast_ref::<gtk4::Label>() {
        out.push_str(&label.text());
    }
    out.push_str(widget.tooltip_text().as_deref().unwrap_or(""));
    let mut child = widget.first_child();
    while let Some(c) = child {
        all_words(&c, out);
        child = c.next_sibling();
    }
}

fn find<T: IsA<gtk4::Widget>>(widget: &gtk4::Widget, tooltip: &str) -> Option<T> {
    if widget.tooltip_text().as_deref() == Some(tooltip) {
        return widget.clone().downcast::<T>().ok();
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Some(found) = find(&c, tooltip) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

#[test]
#[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
fn the_password_shows_only_when_asked_and_goes_with_the_page() {
    adw::init().expect("GTK display for the page test");
    let share = share::Share::new(Arc::new(fake::Share));
    let window = gtk4::Window::builder().default_width(600).default_height(600).child(share.widget()).build();
    window.present();
    settle();
    assert!(!share.holds_a_password(), "nothing is read before the person asks");
    share.open(fake::Share::network("wpa"));
    settle();
    assert!(share.holds_a_password());
    let words = |share: &share::Share| {
        let mut out = String::new();
        all_words(share.widget().upcast_ref(), &mut out);
        out
    };
    assert!(!words(&share).contains("blue7lotus2pond"), "{}", words(&share));
    let eye: gtk4::Button = find(share.widget().upcast_ref(), "Show the password").expect("eye");
    eye.emit_clicked();
    assert!(words(&share).contains("blue7lotus2pond"));
    eye.emit_clicked();
    assert!(!words(&share).contains("blue7lotus2pond"));
    // Taken off and put straight back (the columns folding): still there.
    window.set_child(None::<&gtk4::Widget>);
    window.set_child(Some(share.widget()));
    settle();
    assert!(share.holds_a_password() && share.widget().first_child().is_some());
    window.set_child(None::<&gtk4::Widget>);
    settle();
    assert!(!share.holds_a_password() && share.widget().first_child().is_none());
    // An answer that arrives after closing is thrown away.
    share.open(fake::Share::network("wpa"));
    share.close();
    settle();
    assert!(!share.holds_a_password() && share.widget().first_child().is_none());
    window.destroy();
}

#[test]
#[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
fn the_pages_are_walked_by_keyboard_in_reading_order() {
    adw::init().expect("GTK display for the page test");
    parts::install_css();
    let open = |page: &gtk4::Widget| {
        let window = gtk4::Window::builder().default_width(876).default_height(620).child(page).build();
        // The lines that open another page work only where the application answers.
        let app = gtk4::gio::SimpleActionGroup::new();
        app.add_action(&gtk4::gio::SimpleAction::new("show-page", Some(gtk4::glib::VariantTy::STRING)));
        window.insert_action_group("app", Some(&app));
        window.present();
        settle();
        window
    };

    let sound = sound::Sound::new(Arc::new(fake::Sound::new("devices")));
    let window = open(sound.widget().upcast_ref());
    let stops = walk(&window);
    let order = [position(&stops, "GtkListBoxRow", "Mullai Buds"), position(&stops, "GtkScale", "Volume"),
                 position(&stops, "GtkSwitch", "Mute"), position(&stops, "GtkButton", "Play a sound"),
                 position(&stops, "GtkScale", "Firefox"), position(&stops, "GtkButton", "Play sound here"),
                 position(&stops, "GtkListBoxRow", "Before a call"), position(&stops, "GtkButton", "Use this microphone")];
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?} {stops:#?}");
    assert!(stops.iter().all(|s| !s.1.is_empty()), "{stops:#?}");
    // Walking past a row by keyboard does not mark it as the open one.
    assert_eq!(only_highlight(sound.widget()), ["out:buds"]);
    window.destroy();

    let none = sound::Sound::new(Arc::new(fake::Sound::new("none")));
    let window = open(none.widget().upcast_ref());
    let stops = walk(&window);
    assert!(position(&stops, "GtkButton", "Open Bluetooth") < position(&stops, "GtkButton", "Look again"));
    window.destroy();

    let page = privacy::Privacy::new(Arc::new(fake::Privacy::new("attention")));
    let window = open(page.widget().upcast_ref());
    let stops = walk(&window);
    assert_eq!(only_highlight(page.widget()), ["overview"]);
    // A list is one stop for Tab, on its first row; the arrow keys go through the rest.
    assert!(position(&stops, "GtkListBoxRow", "All settings") < position(&stops, "GtkListBoxRow", "Encrypted DNS"));
    assert!(position(&stops, "GtkListBoxRow", "Activity") < position(&stops, "GtkButton", "Re-apply settings"));
    page.go("dns");
    settle();
    let stops = walk(&window);
    assert!(position(&stops, "GtkButton", "Re-apply settings") < position(&stops, "GtkButton", "Show activity"), "{stops:#?}");
    page.go("permissions");
    settle();
    let stops = walk(&window);
    assert!(position(&stops, "GtkButton", "Lipi Notes") < position(&stops, "GtkButton", "Kural Player"), "{stops:#?}");
    page.show_app("in.example.lipi");
    settle();
    let stops = walk(&window);
    assert!(position(&stops, "GtkButton", "All apps") < position(&stops, "GtkSwitch", "Network"), "{stops:#?}");
    assert!(position(&stops, "GtkSwitch", "Network") < position(&stops, "GtkButton", "Reset to defaults"), "{stops:#?}");
    page.go("dns");
    settle();
    let stops = walk(&window);
    // The age of the check moves on without the focus being thrown off a button.
    let button = stops.iter().position(|s| s.0 == "GtkButton" && s.1.contains("Show activity")).unwrap();
    gtk4::prelude::GtkWindowExt::set_focus(&window, None::<&gtk4::Widget>);
    for _ in 0..=button {
        window.child_focus(gtk4::DirectionType::TabForward);
    }
    let before = gtk4::prelude::GtkWindowExt::focus(&window);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    settle();
    assert_eq!(gtk4::prelude::GtkWindowExt::focus(&window), before);
    window.destroy();
}
