//! Debug builds only: stand-ins chosen by the environment, and with NIZHO_SEND_TEST=1 one command a
//! line on stdin and what the window shows on stdout. A release build has none of it.

use crate::ui::Window;
use nizho_send::screen::Kind;
use nizho_send::view::View;
use std::rc::Rc;

#[cfg(not(debug_assertions))]
pub fn started() {}
#[cfg(not(debug_assertions))]
pub fn asking() {}
#[cfg(not(debug_assertions))]
pub fn screen(_: &Rc<Window>, _: &View, _: (Kind, u8)) {}

#[cfg(debug_assertions)]
pub use debug::{asking, overrides, screen, size, started, text};

#[cfg(debug_assertions)]
mod debug {
    use super::*;
    use crate::ui::{current, later, Setup};
    use adw::prelude::*;
    use gtk4::glib;
    use libadwaita as adw;
    use nizho_send::net::{Barred, Fake, Reach};
    use nizho_send::screen::{Action, Event, File, Model};
    use nizho_send::session;
    use nizho_send::view::Left;
    use nizho_send::way::Way;
    use std::io::{BufRead, Write};
    use std::sync::{Arc, Once};
    use std::time::Duration;

    fn var(name: &str) -> Option<std::ffi::OsString> {
        std::env::var_os(name).filter(|v| !v.is_empty())
    }

    fn number(name: &str) -> Option<u64> {
        var(name)?.to_str()?.parse().ok()
    }

    /// There is no window manager on the test server to size the window: NIZHO_SEND_WINDOW=WxH.
    pub fn size(window: &adw::ApplicationWindow) {
        if let Some((w, h)) = var("NIZHO_SEND_WINDOW").and_then(|v| {
            let (w, h) = v.to_str()?.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        }) {
            window.set_default_size(w, h);
        }
    }

    /// Before the window is made, since its size follows the text.
    pub fn text() {
        // Larger text, as the desktop's text size setting asks for it (NIZHO_SEND_DPI=192 is 200%).
        if let Some((dpi, settings)) = number("NIZHO_SEND_DPI").zip(gtk4::Settings::default()) {
            settings.set_gtk_xft_dpi(dpi as i32 * 1024);
        }
        // The desktop's font, whose size the texts follow (NIZHO_SEND_FONT="Inter 20" is 200%).
        if let Some((font, settings)) = var("NIZHO_SEND_FONT").and_then(|v| v.into_string().ok()).zip(gtk4::Settings::default()) {
            settings.set_gtk_font_name(Some(&font));
        }
    }

    pub fn overrides(mut setup: Setup) -> Setup {
        if let Some(file) = var("NIZHO_SEND_NET") {
            setup.network = Arc::new(Fake(file.into()));
        }
        if let Some(helper) = var("NIZHO_SEND_HELPER") {
            setup.helper = vec![helper];
        }
        if let Some(page) = var("NIZHO_SEND_PAGE") {
            setup.page = session::page_command(Some(page));
        }
        if let Some(quick) = var("NIZHO_SEND_QUICK") {
            setup.quick = session::quick_command(Some(quick));
        }
        if let Some(seconds) = number("NIZHO_SEND_SECONDS") {
            setup.seconds = seconds;
        }
        if let Some(ms) = number("NIZHO_SEND_HELPER_WAIT_MS") {
            setup.helper_wait = Duration::from_millis(ms);
        }
        setup
    }

    fn say(line: String) {
        if var("NIZHO_SEND_TEST").is_some() {
            let mut out = std::io::stdout();
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
    }

    pub fn asking() {
        say("asking".into());
    }

    fn texts(widget: &gtk4::Widget, out: &mut Vec<String>) {
        if !widget.is_visible() {
            return;
        }
        if let Some(label) = widget.downcast_ref::<gtk4::Label>() {
            out.push(label.text().to_string());
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            texts(&c, out);
            child = c.next_sibling();
        }
    }

    fn focused(window: &adw::ApplicationWindow) -> String {
        let Some(focus) = gtk4::prelude::GtkWindowExt::focus(window) else { return String::new() };
        let mut all = Vec::new();
        texts(&focus, &mut all);
        all.first().cloned().unwrap_or_default()
    }

    pub fn screen(window: &Rc<Window>, v: &View, key: (Kind, u8)) {
        let url = match &v.left {
            Left::Code(url) => url.clone(),
            _ => String::new(),
        };
        // After the focus has settled.
        let gtk = window.gtk().clone();
        let numbers: Vec<String> = v.numbers.iter().map(|n| n.0.clone()).collect();
        let line = format!("screen {:?} phones={} url={url} numbers={}", key.0, key.1, numbers.join(","));
        let focus = focused(&gtk);
        say(format!("{line} focus={focus}"));
    }

    fn find(widget: &gtk4::Widget, label: &str) -> Option<gtk4::Button> {
        if let Some(button) = widget.downcast_ref::<gtk4::Button>() {
            let mut all = Vec::new();
            texts(widget, &mut all);
            if button.is_visible() && all.first().is_some_and(|t| t == label) {
                return Some(button.clone());
            }
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            if let Some(found) = find(&c, label) {
                return Some(found);
            }
            child = c.next_sibling();
        }
        None
    }

    fn scroller(widget: &gtk4::Widget) -> Option<gtk4::ScrolledWindow> {
        if let Some(found) = widget.downcast_ref::<gtk4::ScrolledWindow>() {
            return Some(found.clone());
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            if let Some(found) = scroller(&c) {
                return Some(found);
            }
            child = c.next_sibling();
        }
        None
    }

    fn shot(window: &adw::ApplicationWindow, path: &str) {
        let paintable = gtk4::WidgetPaintable::new(Some(window));
        let snapshot = gtk4::Snapshot::new();
        paintable.snapshot(&snapshot, window.width() as f64, window.height() as f64);
        let done = snapshot
            .to_node()
            .zip(window.native().and_then(|n| n.renderer()))
            .map(|(node, renderer)| renderer.render_texture(&node, None).save_to_png(path).is_ok());
        say(format!("shot {done:?} {}x{}", window.width(), window.height()));
    }

    fn command(window: &Rc<Window>, line: &str) {
        let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
        let gtk = window.gtk().clone();
        match what {
            "press" => match find(gtk.upcast_ref(), rest) {
                Some(button) => button.emit_clicked(),
                None => say(format!("no button {rest}")),
            },
            // What Return does.
            "enter" => {
                if let Some(focus) = gtk4::prelude::GtkWindowExt::focus(&gtk) {
                    focus.activate();
                }
            }
            "close" => gtk.close(),
            "texts" => {
                let mut all = Vec::new();
                texts(gtk.upcast_ref(), &mut all);
                say(format!("texts {}", all.join(" | ")));
            }
            "state" => {
                let m = window.model();
                say(format!("state {:?} visible={} sent={} focus={}", m.kind, gtk.is_visible(), m.sent, focused(&gtk)));
            }
            // The item Return would press, and whether its ring is drawn.
            "ring" => {
                let on = gtk4::prelude::GtkWindowExt::focus(&gtk).is_some_and(|f| f.state_flags().contains(gtk4::StateFlags::FOCUS_VISIBLE));
                say(format!("ring={on} focus={}", focused(&gtk)));
            }
            "shot" => shot(&gtk, rest),
            // The room the screen has and the height it takes: taller, and a scrollbar shows.
            "fit" => match scroller(gtk.upcast_ref()) {
                Some(s) => say(format!("fit {}x{} {}", s.width(), s.height(), s.vadjustment().upper())),
                None => say("fit none".into()),
            },
            _ => say(format!("unknown {what}")),
        }
    }

    /// A screen of the approved pictures, reached by the same events the programs would send.
    fn pose(window: &Rc<Window>, name: &str) {
        let (name, finished) = (name, "6:27 PM");
        let mut file: File = window.model().file;
        if let Some(size) = number("NIZHO_SEND_SIZE") {
            file.size = size;
        }
        if name == "too-big" {
            file.size = 734_003_200;
        }
        let home = !(name.starts_with("not-home") || name == "mark-failed");
        let reach = Reach {
            name: match name {
                "not-home-open" => "Cafe",
                "not-home-shared" | "not-home-shared-hidden" => "Nizho-4821",
                "not-home-shared-cable" => "Wired connection 1",
                "not-home-wep" | "not-home-open-or-wep" => "Old router",
                _ if home => "Home-5G",
                _ => "Campus-WiFi",
            }
            .into(),
            interface: "lo".into(),
            address: [192, 168, 1, 20].into(),
            home,
            barred: match name {
                "not-home-open" => Some(Barred::NoPassword),
                "not-home-wep" => Some(Barred::Wep),
                "not-home-open-or-wep" => Some(Barred::NoPasswordOrWep),
                "not-home-shared" | "not-home-shared-hidden" | "not-home-shared-cable" => Some(Barred::Shared),
                _ => None,
            },
            wired: name == "not-home-shared-cable",
            uuid: "test".into(),
        };
        let size = file.size;
        // The same screens of the other way have names that start with "quick-".
        if let Some(name) = name.strip_prefix("quick-") {
            let (m, now) = pose_quick(name, file, reach);
            return window.pose(m, now, finished);
        }
        let (mut m, _) = Model::new(file, (name != "offline").then_some(reach), None);
        let url = var("NIZHO_SEND_URL").and_then(|v| v.into_string().ok()).unwrap_or_else(|| "http://192.168.1.20:43817/#k7qm4xpt9wrd5hcv3tnk".into());
        let numbers = |phones| Event::Numbers { numbers: vec![12, 47, 83], phones };
        let end = |reason: &str, sent| Event::End { reason: reason.into(), sent };
        let part = size * 392 / 1000;
        let mut now = 0.0;
        // As it will be once the hotspot is shown.
        m.hotspot = name == "not-home-shared";
        if home && !matches!(name, "offline" | "unreadable" | "too-big") {
            if name == "starting" {
            } else if name == "port-failed" {
                m.apply(Event::PortFailed, 0.0);
            } else {
                m.apply(Event::Ready { url }, 0.0);
            }
        }
        match name {
            "mark-failed" => {
                let net = m.net.clone();
                m.apply(Event::Press(Action::MarkHome), 1.0);
                m.apply(Event::Marked { code: Some(1), net }, 2.0);
            }
            "died" => {
                m.apply(numbers(1), 1.0);
                m.apply(Event::Gone, 2.0);
            }
            "choose" => {
                m.apply(numbers(1), 1.0);
                now = 48.0;
            }
            "which" => {
                m.apply(numbers(2), 1.0);
                now = 80.0;
            }
            "tap" | "sending" | "broken-sending" | "sent" | "not-finished" | "changed" | "changed-nothing" | "unreadable-part" => {
                m.apply(numbers(1), 1.0);
                m.apply(Event::Press(Action::Choose(47)), 2.0);
                m.apply(Event::Approved(47), 2.0);
                now = 69.0;
                match name {
                    "sending" | "broken-sending" => {
                        // 20 seconds left at this rate.
                        let rate = (size - part) / 20;
                        m.apply(Event::Sending { sent: part.saturating_sub(rate * 2) }, 67.0);
                        m.apply(Event::Sending { sent: part }, 69.0);
                        if name == "broken-sending" {
                            m.apply(Event::Broken { sent: part }, 69.0);
                        }
                    }
                    "sent" => drop(m.apply(end("sent", size), 69.0)),
                    "not-finished" => drop(m.apply(end("not_finished", part), 69.0)),
                    "changed" => drop(m.apply(end("changed", part), 69.0)),
                    "changed-nothing" => drop(m.apply(end("changed", 0), 69.0)),
                    "unreadable-part" => drop(m.apply(end("unreadable", part), 69.0)),
                    _ => {}
                }
            }
            "wrong" => {
                m.apply(numbers(1), 1.0);
                m.apply(Event::Press(Action::Choose(12)), 2.0);
                m.apply(end("wrong_number", 0), 2.0);
            }
            "timeout" => drop(m.apply(end("timeout", 0), 600.0)),
            _ => {}
        }
        window.pose(m, now, finished);
    }

    fn pose_quick(name: &str, file: File, reach: Reach) -> (Model, f64) {
        let size = file.size;
        let (mut m, _) = Model::by(Way::QuickShare, file, Some(reach), None);
        m.choice = true;
        // A key of the usual length: the code has the usual number of squares.
        let url = format!("https://quickshare.google/qrcode#key=AAAC{}", "k7qm4xpt9wrd".repeat(4).split_at(43).0);
        let end = |m: &mut Model, reason: &str, sent| drop(m.apply(Event::End { reason: reason.into(), sent }, 69.0));
        match name {
            "starting" => return (m, 0.0),
            "port-failed" => {
                m.apply(Event::PortFailed, 0.0);
                return (m, 0.0);
            }
            _ => drop(m.apply(Event::Ready { url }, 0.0)),
        }
        match name {
            "waiting" => return (m, 0.0),
            "quiet" => return (m, 48.0),
            "timeout" => {
                end(&mut m, "timeout", 0);
                return (m, 600.0);
            }
            _ => drop(m.apply(Event::Found { name: Some("Test phone".into()) }, 1.0)),
        }
        if name == "found" {
            return (m, 1.0);
        }
        m.apply(Event::Numbers { numbers: vec![2572, 8140, 396], phones: 1 }, 1.0);
        if name == "accepted" {
            m.apply(Event::AcceptedFirst, 2.0);
        }
        if matches!(name, "tap" | "sending" | "confirming" | "sent" | "not-finished" | "wrong") {
            m.apply(Event::Press(Action::Choose(8140)), 2.0);
        }
        if matches!(name, "tap" | "sending" | "confirming" | "sent" | "not-finished") {
            m.apply(Event::Approved(8140), 2.0);
        }
        let part = size * 392 / 1000;
        if matches!(name, "sending" | "confirming") {
            let rate = (size - part) / 20;
            m.apply(Event::Sending { sent: part.saturating_sub(rate * 2) }, 67.0);
            m.apply(Event::Sending { sent: part }, 69.0);
        }
        match name {
            "confirming" => drop(m.apply(Event::Confirming, 69.0)),
            "sent" => end(&mut m, "sent", size),
            "not-finished" => end(&mut m, "not_finished", part),
            "wrong" => end(&mut m, "wrong_number", 0),
            "declined" | "unreached" => end(&mut m, name, 0),
            "no-room" => end(&mut m, "no_room", 0),
            "two" => end(&mut m, "two", 0),
            _ => {}
        }
        (m, if name == "choose" || name == "accepted" { 13.0 } else { 69.0 })
    }

    pub fn started() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            if let Some(name) = var("NIZHO_SEND_SCREEN").and_then(|v| v.into_string().ok()) {
                // After the first frame, so the preview has been made.
                glib::timeout_add_local_once(Duration::from_millis(1200), move || {
                    if let Some(window) = current() {
                        pose(&window, &name);
                    }
                });
            }
            if var("NIZHO_SEND_TEST").is_some() {
                std::thread::spawn(|| {
                    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                        later(move |w| command(w, &line));
                    }
                });
            }
        });
    }
}
