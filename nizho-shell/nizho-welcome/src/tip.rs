//! The touchpad tip: once, after the welcome window of a new account, and only where it is true.
//!
//! It ticks when KWin says that the overview is open. KWin does not say how it was opened, so the
//! words never claim that a swipe was seen.

use adw::prelude::*;
use gtk4::{accessible, gio, glib, Align, Orientation};
use libadwaita as adw;
use nizho_shell_common::gesture_art;
use nizho_shell_common::gestures::{self, Stored, Way};
use std::process::Command;
use std::time::Duration;

const TITLE: &str = "Swipe up with four fingers";
const TEXT: &str = "You see all your windows, and they move with your hand. Try it now.";
const KEYS: &str = "From the keyboard: Meta (Windows key) + W";
const DONE_TITLE: &str = "That's it";
const DONE_TEXT: &str = "All gestures are in Settings, under Devices, Touchpad.";

/// Its own, so the look of the welcome window can change without this one.
const CSS: &str = "
.tip-title { font-size: 20px; line-height: 28px; font-weight: 600; }
.tip-text { font-size: 15px; color: alpha(@window_fg_color, 0.75); }
.tip-keys { font-size: 13px; color: alpha(@window_fg_color, 0.75); }
.tip-check { color: @accent_color; }
button.tip-done { border-radius: 999px; padding: 10px 26px; font-weight: 600;
                  background-color: @window_fg_color; color: @window_bg_color; }
button.tip-quiet { border-radius: 999px; padding: 10px 26px; font-weight: 600; background: none;
                   color: @window_fg_color; box-shadow: inset 0 0 0 1px alpha(@window_fg_color, 0.2); }
button.tip-quiet:hover { background-color: alpha(@window_fg_color, 0.04); }
button.tip-quiet:focus-visible { outline: 2px solid @accent_color; outline-offset: 2px; }
";

/// The touchpad counts four fingers, and four fingers up still opens the overview.
pub fn wanted(hardware: &str, kwinrc: &str) -> bool {
    gestures::touchpads(hardware).iter().any(|t| t.fingers >= 4) && Stored::read(kwinrc).chosen(4, Way::Up).is_none()
}

pub fn kwinrc() -> String {
    std::fs::read_to_string(glib::user_config_dir().join("kwinrc")).unwrap_or_default()
}

/// Notices the overview opening: open now, and closed at an earlier look.
#[derive(Default)]
struct Watch {
    seen_closed: bool,
}

impl Watch {
    fn opened(&mut self, effects: Option<&[String]>) -> bool {
        let Some(effects) = effects else { return false };
        let open = effects.iter().any(|e| e == "overview");
        self.seen_closed |= !open;
        open && self.seen_closed
    }
}

/// The effects KWin has on the screen now; None when it does not answer.
async fn active_effects() -> Option<Vec<String>> {
    let bus = gio::bus_get_future(gio::BusType::Session).await.ok()?;
    let answer = bus
        .call_future(Some("org.kde.KWin"), "/Effects", "org.freedesktop.DBus.Properties", "Get",
            Some(&("org.kde.kwin.Effects", "activeEffects").to_variant()), None, gio::DBusCallFlags::NO_AUTO_START, 1000)
        .await.ok()?;
    answer.get::<(glib::Variant,)>()?.0.get()
}

fn label(text: &str, class: &str) -> gtk4::Label {
    let label = gtk4::Label::builder().label(text).xalign(0.0).wrap(true).build();
    label.add_css_class(class);
    label
}

fn button(text: &str, class: &str, run: impl Fn() + 'static) -> gtk4::Button {
    let button = gtk4::Button::builder().label(text).valign(Align::Center).build();
    button.add_css_class(class);
    button.connect_clicked(move |_| run());
    button
}

/// The pictures, the words and the buttons, before or after.
fn fill(window: &adw::ApplicationWindow, done: bool) {
    let (title, text) = if done { (DONE_TITLE, DONE_TEXT) } else { (TITLE, TEXT) };
    let col = gtk4::Box::builder().orientation(Orientation::Vertical).margin_top(6).margin_start(40).margin_end(40).build();
    // On the line of the window buttons, as in the window before it; 6 px of the 40 are the bar's own.
    let head = gtk4::Box::builder().orientation(Orientation::Horizontal).spacing(8).margin_start(34).height_request(56).build();
    let name = label(title, "tip-title");
    // The bar gives a text that may wrap only its smallest width.
    name.set_wrap(false);
    head.append(&name);
    if done {
        let check = gtk4::Image::builder().icon_name("nizho-check-symbolic").pixel_size(20).accessible_role(gtk4::AccessibleRole::Presentation).build();
        check.add_css_class("tip-check");
        head.append(&check);
    }
    let bar = adw::HeaderBar::builder().show_title(false).build();
    bar.pack_start(&head);
    let text = label(text, "tip-text");
    if done {
        // Read out when it comes, for those who do not see the tick.
        text.set_accessible_role(gtk4::AccessibleRole::Alert);
    }
    col.append(&text);
    let pictures = gtk4::Box::builder().orientation(Orientation::Horizontal).margin_top(28).build();
    let [pad, screen] = gesture_art::tip(done);
    pad.set_hexpand(true);
    pictures.append(&pad);
    pictures.append(&screen);
    col.append(&pictures);

    let foot = gtk4::Box::builder().orientation(Orientation::Horizontal).spacing(12)
        .margin_top(28).margin_bottom(28).margin_start(40).margin_end(40).build();
    let close = { let window = window.downgrade(); move || if let Some(w) = window.upgrade() { w.close() } };
    let end = if done {
        let shut = close.clone();
        foot.append(&button("See all gestures", "tip-quiet", move || {
            let _ = crate::start(Command::new("nizho-settings-gtk").args(["--page", "Devices/touchpad"]));
            shut();
        }));
        button("Done", "tip-done", close)
    } else {
        let keys = label(KEYS, "tip-keys");
        keys.set_hexpand(true);
        foot.append(&keys);
        button("Skip", "tip-quiet", close)
    };
    end.set_hexpand(done);
    end.set_halign(Align::End);
    foot.append(&end);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&bar);
    view.set_content(Some(&col));
    view.add_bottom_bar(&foot);
    window.set_content(Some(&view));
    end.grab_focus();
    window.set_title(Some(title));
    window.update_property(&[accessible::Property::Description(if done { DONE_TEXT } else { TEXT })]);
}

pub fn show(app: &adw::Application) -> adw::ApplicationWindow {
    let provider = gtk4::CssProvider::new();
    provider.load_from_data(&nizho_shell_common::theme::sizes_follow_font(CSS));
    gtk4::style_context_add_provider_for_display(&gtk4::gdk::Display::default().expect("display"), &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);

    let window = adw::ApplicationWindow::builder().application(app).default_width(620).resizable(false).build();
    fill(&window, false);
    let escape = gtk4::EventControllerKey::new();
    let shut = window.downgrade();
    escape.connect_key_pressed(move |_, key, _, _| match shut.upgrade() {
        Some(window) if key == gtk4::gdk::Key::Escape => {
            window.close();
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    window.add_controller(escape);
    window.present();

    // KWin sends no signal for this property, so it is asked while the tip is open and not after.
    let weak = window.downgrade();
    glib::spawn_future_local(async move {
        let mut watch = Watch::default();
        while weak.upgrade().is_some_and(|w| w.is_visible()) {
            if watch.opened(active_effects().await.as_deref()) {
                if let Some(window) = weak.upgrade().filter(|w| w.is_visible()) {
                    fill(&window, true);
                }
                return;
            }
            glib::timeout_future(Duration::from_millis(400)).await;
        }
    });
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(key: &str) -> String {
        format!("N: Name=\"Touchpad\"\nB: PROP=5\nB: KEY={key} 10000 0 0 0 0\nB: ABS=260800000000003\n")
    }

    #[test]
    fn the_tip_is_only_for_four_fingers_that_still_open_the_overview() {
        assert!(wanted(&pad("e520"), ""));
        assert!(!wanted(&pad("6420"), ""), "three fingers");
        assert!(!wanted("", ""), "no touchpad");
        assert!(!wanted(&pad("e520"), "[NizhoGestures]\nFourUp=VolumeUp\n"));
        assert!(!wanted(&pad("e520"), "[NizhoGestures]\nFourUp=Nothing\n"));
        // Other swipes changed: four up is still what the tip says.
        assert!(wanted(&pad("e520"), "[NizhoGestures]\nFourDown=Nothing\nEnabled=false\n"));
    }

    #[test]
    fn it_ticks_when_the_overview_opens_and_not_for_one_that_was_open() {
        let on = ["slide".to_string(), "overview".into()];
        let off = ["slide".to_string()];
        let mut watch = Watch::default();
        assert!(!watch.opened(Some(&on)), "open before the tip came");
        assert!(!watch.opened(None), "no answer says nothing");
        assert!(!watch.opened(Some(&off)));
        assert!(watch.opened(Some(&on)));
    }

    #[test]
    fn the_words_do_not_claim_a_swipe_was_seen() {
        for text in [DONE_TITLE, DONE_TEXT] {
            assert!(!text.to_lowercase().contains("swip"));
        }
    }

    fn labels(widget: &gtk4::Widget, out: &mut String) {
        if let Some(label) = widget.downcast_ref::<gtk4::Label>() {
            out.push_str(&label.text());
            out.push('|');
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            labels(&c, out);
            child = c.next_sibling();
        }
    }

    fn press(widget: &gtk4::Widget, name: &str) {
        if let Some(b) = widget.downcast_ref::<gtk4::Button>().filter(|b| b.label().as_deref() == Some(name)) { return b.emit_clicked(); }
        let children: Vec<gtk4::Widget> = std::iter::successors(widget.first_child(), |c| c.next_sibling()).collect();
        for c in children { press(&c, name); }
    }

    /// With a KWin on the bus the tip ticks when TIP_OPEN is run (it opens the overview).
    #[test]
    #[ignore = "requires a display; run alone: GTK allows one test thread"]
    fn the_tip_shows_both_states_and_closes() {
        let app = adw::Application::builder().application_id("org.nizho.tiptest").flags(gio::ApplicationFlags::NON_UNIQUE).build();
        let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let out = said.clone();
        app.connect_activate(move |app| {
            nizho_shell_common::theme::follow_look();
            let window = show(app);
            let (app, out) = (app.clone(), out.clone());
            glib::spawn_future_local(async move {
                let look = |out: &std::cell::RefCell<Vec<String>>| {
                    let mut words = String::new();
                    labels(window.upcast_ref(), &mut words);
                    out.borrow_mut().push(words);
                };
                glib::timeout_future(Duration::from_millis(1500)).await;
                look(&out);
                match std::env::var("TIP_OPEN") {
                    Ok(open) => { Command::new("sh").args(["-c", &open]).status().unwrap(); }
                    Err(_) => fill(&window, true),
                }
                glib::timeout_future(Duration::from_millis(1500)).await;
                look(&out);
                if std::env::var("NIZHO_SHOT").is_ok() {
                    nizho_shell_common::theme::preview_shot(&window);
                    return;
                }
                // The button opens the page and closes the tip: a stand-in writes down what it was started with.
                let dir = std::env::temp_dir().join(format!("nizho-tip-{}", std::process::id()));
                std::fs::create_dir_all(&dir).unwrap();
                let program = dir.join("nizho-settings-gtk");
                std::fs::write(&program, "#!/bin/sh\necho \"$*\" > \"$0.said\"\n").unwrap();
                std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
                std::env::set_var("PATH", format!("{}:/usr/bin", dir.display()));
                press(window.upcast_ref(), "See all gestures");
                glib::timeout_future(Duration::from_millis(400)).await;
                assert_eq!(std::fs::read_to_string(dir.join("nizho-settings-gtk.said")).unwrap_or_default().trim(), "--page Devices/touchpad");
                let _ = std::fs::remove_dir_all(&dir);
                assert!(app.windows().is_empty());
                app.quit();
            });
        });
        app.run_with_args::<&str>(&[]);
        let said = said.borrow();
        assert!(said[0].contains(TITLE) && said[0].contains("Skip") && said[0].contains(KEYS), "{said:?}");
        assert!(said[1].contains(DONE_TITLE) && said[1].contains("See all gestures") && !said[1].contains("Skip"), "{said:?}");
    }
}
