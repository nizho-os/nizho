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

/// The words on screen, without the tooltips.
fn shown_words(widget: &gtk4::Widget, out: &mut String) {
    if !widget.is_visible() || !widget.is_child_visible() {
        return;
    }
    if let Some(label) = widget.downcast_ref::<gtk4::Label>() {
        out.push_str(&label.text());
        out.push('\n');
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        shown_words(&c, out);
        child = c.next_sibling();
    }
}

#[test]
#[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
fn the_sound_page_says_the_drawn_sentences_in_each_state() {
    adw::init().expect("GTK display for the page test");
    parts::install_css();
    let says = |view: &str, rows: &[&str], wanted: &[&str], not: &[&str]| {
        let page = sound::Sound::new(Arc::new(fake::Sound::new(view)));
        let window = gtk4::Window::builder().default_width(960).default_height(700).child(page.widget()).build();
        window.present();
        settle();
        for row in rows {
            page.split().open(row);
            settle();
        }
        let mut words = String::new();
        shown_words(page.widget().upcast_ref(), &mut words);
        for line in wanted {
            assert!(words.lines().any(|l| l == *line), "{view}: no '{line}' in\n{words}");
        }
        for line in not {
            assert!(!words.lines().any(|l| l == *line), "{view}: '{line}' in\n{words}");
        }
        window.destroy();
    };
    says("speaker", &[], &["Sound plays here.", "Show 3 not connected", "Default microphone: built-in microphone", "About the built-in speakers",
                           "Apps recording", "None seen", "If others can’t hear you", "Ways to connect", "Before a call"],
         &["Screen 1", "Use", "Other speakers"]);
    says("speaker", &["act:toggle", "out:alsa.hdmi1"],
         &["Hide 3 not connected", "Screen 1", "Not connected.", "Play sound here", "Connect a screen with speakers to hear sound here.", "About Screen 1"], &["Use"]);
    says("gone", &[], &["In use, not connected", "Sound is sent here, but nothing is connected.", "Nothing is plugged in here",
                        "Connect the screen again, or press Use beside Built-in speakers in the list.", "Show 2 not connected", "Use"], &[]);
    says("buds", &[], &["Mullai Buds", "Volume 40%", "Use"], &["Not the device sound normally plays on."]);
    says("buds", &["out:bluez_output.buds"], &["Not the device sound normally plays on.", "Play sound here", "About Mullai Buds"], &["Use"]);
    says("mic", &["in:alsa.mic"], &["Microphone", "Not connected, muted", "Use this microphone", "Sound plays on: built-in speakers", "About the microphone"], &[]);
    says("muted", &[], &["Sound plays here, muted", "Sound plays here. Muted.", "Apps playing here", "Sangam Chat", "Unmute"], &[]);
    says("silent", &[], &["Not reported"], &[]);
    says("quiet", &[], &["None found", "No microphone found", "Connect a microphone or a headset. It appears here when the computer sees it."],
         &["Default microphone: built-in microphone"]);
    says("none", &[], &["None found", "No sound device found", "Look again", "Open Bluetooth", "Sound cards found", "Before a call"], &[]);
    says("unreadable", &[], &["No devices to show", "Can’t read the sound devices", "The sound service didn’t answer. Nothing is shown until it does.", "Look again"], &[]);
}

#[test]
#[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
fn the_sound_page_asks_for_no_impossible_size() {
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = count.clone();
    gtk4::glib::log_set_writer_func(move |_, fields| {
        if fields.iter().any(|f| f.value_str().is_some_and(|v| v.contains("measure"))) {
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        gtk4::glib::LogWriterOutput::Handled
    });
    adw::init().expect("GTK display for the page test");
    parts::install_css();
    for width in [940, 1180, 1680] {
        let page = sound::Sound::new(Arc::new(fake::Sound::new("speaker")));
        page.widget().set_size_request(width, 900);
        let window = gtk4::Window::builder().child(page.widget()).build();
        window.present();
        settle();
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 0, "GTK warned at {width}");
        window.destroy();
    }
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
    // The list, the open device from the top, the other direction, the links.
    let order = [position(&stops, "GtkListBoxRow", "Mullai Buds"), position(&stops, "GtkScale", "Volume | 64%"),
                 position(&stops, "GtkSwitch", "Mute"), position(&stops, "GtkButton", "Play a sound"),
                 position(&stops, "GtkScale", "Firefox"), position(&stops, "GtkScale", "Volume | 80%"),
                 position(&stops, "GtkListBoxRow", "Before a call")];
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?} {stops:#?}");
    assert!(stops.iter().all(|s| !s.1.is_empty()), "{stops:#?}");
    // Walking past a row by keyboard does not mark it as the open one.
    assert_eq!(only_highlight(sound.widget()), ["out:buds"]);
    // "Use" in the list: the arrows reach its row, Tab goes on to its button.
    let row: gtk4::Widget = find(sound.widget().upcast_ref(), "Laptop speakers").expect("row");
    assert!(row.grab_focus());
    window.child_focus(gtk4::DirectionType::TabForward);
    let at = gtk4::prelude::GtkWindowExt::focus(&window).expect("focus");
    assert_eq!((at.type_().name(), words(&at).as_str()), ("GtkButton", "Use"));
    window.destroy();

    let none = sound::Sound::new(Arc::new(fake::Sound::new("none")));
    let window = open(none.widget().upcast_ref());
    let stops = walk(&window);
    assert!(position(&stops, "GtkButton", "Look again") < position(&stops, "GtkButton", "Open Bluetooth"));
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

#[test]
#[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
fn a_page_title_stands_on_one_line_with_what_is_under_it() {
    adw::init().expect("GTK display for the page test");
    parts::install_css();
    nizho_shell_common::theme::follow_look();
    for width in [900, 1400] {
        let row = gtk4::Label::builder().label("Under").xalign(0.0).build();
        let page = split::whole_page("Over", None, &[row.clone().upcast()]);
        // Asked for by the page itself: the test screen is narrower than the wide page.
        page.set_size_request(width, 500);
        let window = gtk4::Window::builder().default_width(width).default_height(500).child(&page).build();
        window.present();
        settle();
        let title: gtk4::Label = titled(page.upcast_ref(), "Over").expect("title");
        let x = |w: &gtk4::Label| w.compute_bounds(&page).expect("bounds").x();
        assert_eq!(x(&title), x(&row), "at {width}");
        window.destroy();
    }
}

fn titled(widget: &gtk4::Widget, words: &str) -> Option<gtk4::Label> {
    if let Some(label) = widget.downcast_ref::<gtk4::Label>().filter(|l| l.text() == words) {
        return Some(label.clone());
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Some(found) = titled(&c, words) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

#[test]
#[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
fn a_wrapped_sentence_does_not_leave_one_word_on_its_own() {
    adw::init().expect("GTK display for the page test");
    parts::install_css();
    for text in ["The list marks the device that sound plays on.", "Headphones or speakers in the sound socket."] {
        let layout = parts::paragraph(text, "pg-help").layout().copy();
        for width in 130..420 {
            layout.set_width(width * gtk4::pango::SCALE);
            if layout.line_count() < 2 {
                continue;
            }
            let last = layout.line_readonly(layout.line_count() - 1).expect("last line");
            let from = last.start_index() as usize;
            assert!(text[from..].trim().contains(' '), "{:?} alone at {width}", &text[from..]);
        }
    }
}

#[test]
#[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
fn the_name_of_a_button_is_not_broken_over_two_lines() {
    adw::init().expect("GTK display for the page test");
    parts::install_css();
    for (text, name) in [
        ("Check that the device is connected, then press Play a sound again.", "Play a sound"),
        ("Wait until it stands under Nearby, or press Search again.", "Search again"),
        ("The backup drive is full. Delete other files from it, but keep the folder nizho-backup. Then press Back up now.", "Back up now"),
        ("One a day for the last 7 days, one a week for 4 weeks, one a month for 6 months", "4 weeks"),
    ] {
        let layout = parts::paragraph(text, "pg-lo").layout().copy();
        let at = text.find(name).expect("the name");
        for width in 130..900 {
            layout.set_width(width * gtk4::pango::SCALE);
            for line in 1..layout.line_count() {
                let from = layout.line_readonly(line).expect("line").start_index() as usize;
                assert!(from <= at || from >= at + name.len(), "{name:?} is broken at {width}");
            }
        }
    }
}

#[test]
#[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
fn a_line_that_opens_in_place_shows_its_text_only_while_it_is_open() {
    adw::init().expect("GTK display for the page test");
    parts::install_css();
    gtk4::Settings::default().expect("settings").set_gtk_enable_animations(false);
    let long = "Ein sehr langer Text, \u{0b95}\u{0bc1}\u{0bb1}\u{0bbf}\u{0baa}\u{0bcd}\u{0baa}\u{0bc1}, that needs several lines in a narrow window and is all there when it is open.";
    let draw = || {
        let lines = vec![parts::folded("test", "How it is checked", &[long]), parts::folded("test", "What gets recorded", &["Among other things:", "One", "Two"]),
                         parts::folded("other", "How it is checked", &["Another page."])];
        let page = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        page.append(&parts::section("How it works", lines));
        page
    };
    let shown = |page: &gtk4::Box| {
        let mut words = String::new();
        shown_words(page.upcast_ref(), &mut words);
        words.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    let row = |page: &gtk4::Box, name: &str| -> gtk4::ListBoxRow {
        parts::focus_named(page.upcast_ref(), name);
        gtk4::prelude::GtkWindowExt::focus(&page.root().and_downcast::<gtk4::Window>().expect("window")).and_downcast().expect("the line has the focus")
    };
    let page = draw();
    let window = gtk4::Window::builder().default_width(260).default_height(500).child(&page).build();
    window.present();
    settle();
    let titles = ["How it works", "How it is checked", "What gets recorded", "How it is checked"];
    assert_eq!(shown(&page), titles, "all closed at first");
    // Tab stops at the list once; the arrows go through it. Enter and Space both choose the line.
    let first = row(&page, "k:fold:test/How it is checked");
    let closed = first.height();
    assert!(first.is_activatable() && first.activate());
    settle();
    assert!(shown(&page).iter().any(|l| l == long), "{:?}", shown(&page));
    assert!(!shown(&page).iter().any(|l| l == "Another page."), "a line of the same name on another page stays closed");
    assert!(first.height() > closed + 60, "nothing is cut: {closed} {}", first.height());
    // The page draws itself again: open lines stay open, and the focus finds its line.
    let name = parts::focused_name(&page).expect("a line keeps its name");
    let again = draw();
    window.set_child(Some(&again));
    settle();
    assert!(shown(&again).iter().any(|l| l == long));
    let first = row(&again, &name);
    assert!(first.activate());
    settle();
    assert_eq!(shown(&again), titles, "closed again");
    window.destroy();
}
