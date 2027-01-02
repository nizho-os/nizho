//! The Meeting mode page: one switch that acts at once, and an honest list of what it does.
//!
//! The state is the agent's bus name `org.nizho.Meeting1` (docs/MEETING-MODE.md): the page asks
//! systemd's user manager to start or stop `nizho-meeting.service` and shows what the bus says.
//! A hold the agent could not take (no notification server, say) is shown as not available,
//! never as on. Nothing here changes system settings.

use crate::columns::Place;
use adw::prelude::*;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::process::Command;
use std::rc::Rc;

const BUS_NAME: &str = "org.nizho.Meeting1";
const OBJ_PATH: &str = "/org/nizho/Meeting1";
const UNIT: &str = "nizho-meeting.service";
const VIDEO: &str = "/usr/share/nizho/meeting-mode/how-it-works.webm";
const SURFACES: &str = "/usr/bin/nizho-crest";

/// Sidebar icon: Phosphor "headset", regular weight (MIT).
pub const ICON: &str = "nizho-headset-symbolic";

const SUBTITLE: &str = "Turns on Do Not Disturb and keeps the screen on. Backups and upkeep wait until you turn it off; update downloads wait up to 6 hours.";
const NOT_CHANGED: &str = "The firewall, Nizho's privacy settings, the camera and microphone dots, and urgent alerts work as usual.";
const NOT_AVAILABLE: &str = "Not available in this session.";

const DND_TITLE: &str = "Do Not Disturb";
const DND_TEXT: &str = "Notifications go to the history without a pop-up. Urgent ones, such as a low battery, still show.";
const SCREEN_TITLE: &str = "Screen stays on";
const SCREEN_TEXT: &str = "No dimming, automatic locking or sleep while idle. Meta+L still locks.";
/// When the screen hold works but the power hold does not, "or sleep" would not be true.
const SCREEN_NO_SLEEP_TEXT: &str = "No dimming or automatic locking while idle. Meta+L still locks.";
const UPKEEP_TITLE: &str = "Updates and upkeep wait";
const UPKEEP_TEXT: &str = "Update downloads wait 6 hours at most. Maintenance jobs that have not started wait until you turn meeting mode off. One already running finishes.";
const BACKUP_TITLE: &str = "Backup waits";
const BACKUP_TEXT: &str = "If the daily backup comes due, it runs when you turn meeting mode off.";
const DOTS_TITLE: &str = "Camera, microphone and screen dots";
const DOTS_TEXT: &str = "They appear without the slide.";
const CREST_TITLE: &str = "Crest is hidden";
const INDEX_TITLE: &str = "Indexing pauses";

const ON_FAILED: &str = "Could not turn on meeting mode. Nothing was changed.";
const OFF_FAILED: &str = "Could not turn off meeting mode. Try again, or sign out to end it.";
/// Shown only when it takes longer than that.
const TURNING_ON: &str = "Turning on\u{2026}";
const TURNING_OFF: &str = "Turning off\u{2026}";
const SLOW: std::time::Duration = std::time::Duration::from_millis(800);

/// "On since 14:05" from systemd's ActiveEnterTimestamp ("Wed 2026-12-17 14:05:03 IST").
pub fn since_label(timestamp: &str) -> Option<String> {
    let t = timestamp.split_whitespace().find(|w| {
        let b = w.as_bytes();
        b.len() >= 8 && b[2] == b':' && b[5] == b':' && [0, 1, 3, 4, 6, 7].iter().all(|&i| b[i].is_ascii_digit())
    })?;
    Some(format!("On since {}", &t[..5]))
}

/// Indexing counts as on unless Baloo's config says `Indexing-Enabled=false`.
pub fn indexing_on(kreadconfig_output: &str) -> bool {
    kreadconfig_output.trim() != "false"
}

/// What a hold row says. While off it describes what turning on does; while on, only a hold the
/// agent really has gets its text.
pub fn hold_text(on: bool, held: Option<bool>, text: &'static str) -> &'static str {
    if on && held != Some(true) {
        NOT_AVAILABLE
    } else {
        text
    }
}

pub fn screen_text(on: bool, screen: Option<bool>, power: Option<bool>) -> &'static str {
    if on && screen == Some(true) && power != Some(true) {
        SCREEN_NO_SLEEP_TEXT
    } else {
        hold_text(on, screen, SCREEN_TEXT)
    }
}

/// What the switch's row says. The reason why a change failed stays until the next one.
pub fn state_text(on: bool, since: Option<&str>, turning: Option<bool>, failed: Option<bool>) -> String {
    match (turning, failed) {
        (Some(true), _) => TURNING_ON.into(),
        (Some(false), _) => TURNING_OFF.into(),
        (None, Some(true)) => ON_FAILED.into(),
        (None, Some(false)) => OFF_FAILED.into(),
        (None, None) if on => since.unwrap_or("On").into(),
        (None, None) => "Off".into(),
    }
}

fn set_unit(on: bool) -> bool {
    Command::new("systemctl")
        .args(["--user", if on { "start" } else { "stop" }, UNIT])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Asked of the bus itself, after systemd has answered: the page may not have been told yet.
async fn is_on() -> Option<bool> {
    let bus = gio::bus_get_future(gio::BusType::Session).await.ok()?;
    let reply = bus.call_future(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner",
        Some(&(BUS_NAME,).to_variant()), None, gio::DBusCallFlags::NONE, 3000).await.ok()?;
    reply.child_value(0).get()
}

fn read_since() -> Option<String> {
    let out = Command::new("systemctl")
        .args(["--user", "show", "-p", "ActiveEnterTimestamp", "--value", UNIT])
        .output()
        .ok()?;
    since_label(&String::from_utf8_lossy(&out.stdout))
}

fn baloo_indexing_on() -> bool {
    Command::new("kreadconfig6")
        .args(["--file", "baloofilerc", "--group", "Basic Settings", "--key", "Indexing-Enabled"])
        .output()
        .map(|o| indexing_on(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or(false)
}

struct Ui {
    switch: adw::SwitchRow,
    dnd: adw::ActionRow,
    screen: adw::ActionRow,
    on: Cell<bool>,
    /// The page, not the person, moves the switch.
    moving: Cell<bool>,
    /// What the person wants, until it is so.
    asked: Cell<Option<bool>>,
    slow: Cell<bool>,
    failed: Cell<Option<bool>>,
    since: RefCell<Option<String>>,
    held: Cell<[Option<bool>; 3]>,
    proxy: RefCell<Option<gio::DBusProxy>>,
}

impl Ui {
    fn render(&self) {
        let on = self.on.get();
        let asked = self.asked.get();
        self.moving.set(true);
        self.switch.set_active(asked.unwrap_or(on));
        self.moving.set(false);
        let turning = asked.filter(|_| self.slow.get());
        self.switch.set_subtitle(&state_text(on, self.since.borrow().as_deref(), turning, self.failed.get()));
        let [dnd, screen, power] = self.held.get();
        self.dnd.set_subtitle(hold_text(on, dnd, DND_TEXT));
        self.screen.set_subtitle(screen_text(on, screen, power));
    }

    /// One call at a time: a click in between only changes what is wanted, and the last one counts.
    fn ask(self: &Rc<Self>, want: bool, set: Set) {
        if self.asked.replace(Some(want)).is_some() {
            self.render();
            return;
        }
        self.failed.set(None);
        let ui = self.clone();
        let slow = glib::timeout_add_local(SLOW, move || {
            ui.slow.set(true);
            ui.render();
            glib::ControlFlow::Continue
        });
        // The program stays until it is done, also when the window is closed right after the click.
        let hold = gio::Application::default().map(|app| app.hold());
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let mut want = want;
            let ok = loop {
                let set = set.clone();
                let ok = gio::spawn_blocking(move || set(want)).await.unwrap_or(false);
                match ui.asked.get() {
                    Some(now) if now != want => want = now,
                    _ => break ok,
                }
            };
            // The switch shows what is really set, not what was asked.
            if let Some(on) = is_on().await {
                ui.on.set(on);
            }
            slow.remove();
            ui.asked.set(None);
            ui.slow.set(false);
            if !ok || ui.on.get() != want {
                ui.failed.set(Some(want));
                nizho_shell_common::announce(&ui.switch, if want { ON_FAILED } else { OFF_FAILED });
            }
            ui.render();
            drop(hold);
        });
    }

    fn read_props(&self) {
        let get = |n: &str| {
            self.proxy.borrow().as_ref().and_then(|p| p.cached_property(n)).and_then(|v| v.get::<bool>())
        };
        self.held.set([get("DoNotDisturb"), get("ScreenHold"), get("PowerHold")]);
        self.render();
    }
}

/// Turns meeting mode on or off and answers when that is done.
type Set = std::sync::Arc<dyn Fn(bool) -> bool + Send + Sync>;

fn row(title: &str, text: &str) -> adw::ActionRow {
    let r = adw::ActionRow::new();
    r.set_title(title);
    r.set_subtitle(text);
    r.set_subtitle_lines(0);
    r
}

fn how_it_works_video() -> Option<gtk4::Video> {
    if !Path::new(VIDEO).is_file() {
        return None;
    }
    let video = gtk4::Video::for_filename(Some(VIDEO));
    video.set_loop(true);
    // With reduced motion the clip waits for a press of play.
    video.set_autoplay(!nizho_shell_common::motion::reduced_now());
    video.set_height_request(220);
    // A clip the media backend cannot play is hidden, not shown broken.
    if let Some(stream) = video.media_stream() {
        let v = video.clone();
        stream.connect_error_notify(move |s| {
            if s.error().is_some() {
                v.set_visible(false);
            }
        });
    }
    Some(video)
}

pub fn page() -> gtk4::Widget {
    page_with(std::sync::Arc::new(set_unit))
}

fn page_with(set: Set) -> gtk4::Widget {
    let b = crate::page_box(SUBTITLE);
    let control = adw::PreferencesGroup::new();
    // Named, so that its row stands level with those of the list beside it.
    control.set_title("Now");
    let switch = adw::SwitchRow::new();
    switch.set_title("Meeting mode");
    switch.set_subtitle("Off");
    control.add(&switch);

    b.add(&control, Place::First);
    if let Some(video) = how_it_works_video() {
        b.add(&video, Place::Second);
    }

    // The list of what it does. Rows for Crest and indexing appear only where they apply.
    let list = adw::PreferencesGroup::new();
    list.set_title("While it is on");
    let dnd = row(DND_TITLE, DND_TEXT);
    let screen = row(SCREEN_TITLE, SCREEN_TEXT);
    list.add(&dnd);
    list.add(&screen);
    list.add(&row(UPKEEP_TITLE, ""));
    list.add(&row(BACKUP_TITLE, ""));
    list.add(&row(DOTS_TITLE, DOTS_TEXT));
    if Path::new(SURFACES).exists() {
        list.add(&row(CREST_TITLE, ""));
    }
    if baloo_indexing_on() {
        list.add(&row(INDEX_TITLE, ""));
    }
    b.add(&list, Place::Second);
    for section in crate::more::meeting(&[UPKEEP_TEXT, BACKUP_TEXT], NOT_CHANGED) {
        b.add(&section, Place::First);
    }

    let ui = Rc::new(Ui {
        switch,
        dnd,
        screen,
        on: Cell::new(false),
        moving: Cell::new(false),
        asked: Cell::new(None),
        slow: Cell::new(false),
        failed: Cell::new(None),
        since: RefCell::new(None),
        held: Cell::new([None; 3]),
        proxy: RefCell::new(None),
    });
    ui.render();

    {
        let ui2 = ui.clone();
        ui.switch.connect_active_notify(move |switch| {
            if !ui2.moving.get() {
                ui2.ask(switch.is_active(), set.clone());
            }
        });
    }

    // The bus is the truth: the agent owns the name exactly while meeting mode is on.
    let (ui_a, ui_v) = (ui.clone(), ui.clone());
    let id = gio::bus_watch_name(
        gio::BusType::Session,
        BUS_NAME,
        gio::BusNameWatcherFlags::NONE,
        move |_, _, _| {
            let ui = ui_a.clone();
            glib::spawn_future_local(async move {
                ui.on.set(true);
                ui.failed.set(None);
                ui.render();
                let since = gio::spawn_blocking(read_since).await.ok().flatten();
                *ui.since.borrow_mut() = since;
                let proxy = gio::DBusProxy::for_bus_future(
                    gio::BusType::Session,
                    gio::DBusProxyFlags::DO_NOT_AUTO_START,
                    None,
                    BUS_NAME,
                    OBJ_PATH,
                    BUS_NAME,
                )
                .await
                .ok();
                if let Some(p) = &proxy {
                    let ui2 = ui.clone();
                    p.connect_local("g-properties-changed", false, move |_| {
                        ui2.read_props();
                        None
                    });
                }
                *ui.proxy.borrow_mut() = proxy;
                ui.read_props();
            });
        },
        move |_, _| {
            let ui = ui_v.clone();
            // Also said once at the start, when it is off: that is no change.
            if ui.on.replace(false) {
                ui.failed.set(None);
            }
            *ui.since.borrow_mut() = None;
            *ui.proxy.borrow_mut() = None;
            ui.held.set([None; 3]);
            ui.render();
        },
    );
    // The watch lasts as long as the Settings window does.
    let _ = id;

    b.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn since_from_systemd_timestamp() {
        assert_eq!(since_label("Wed 2026-12-17 14:05:03 IST").as_deref(), Some("On since 14:05"));
        assert_eq!(since_label("Thu 2026-12-17 09:01:59 UTC\n").as_deref(), Some("On since 09:01"));
        assert_eq!(since_label(""), None);
        assert_eq!(since_label("n/a"), None);
    }

    #[test]
    fn indexing_is_on_unless_switched_off() {
        assert!(indexing_on(""));
        assert!(indexing_on("true\n"));
        assert!(!indexing_on("false\n"));
    }

    #[test]
    fn a_hold_that_is_not_there_is_never_shown_as_on() {
        assert_eq!(hold_text(true, Some(false), DND_TEXT), NOT_AVAILABLE);
        assert_eq!(hold_text(true, None, DND_TEXT), NOT_AVAILABLE);
        assert_eq!(hold_text(true, Some(true), DND_TEXT), DND_TEXT);
        // Off: the row says what turning it on does.
        assert_eq!(hold_text(false, None, DND_TEXT), DND_TEXT);
    }

    #[test]
    fn sleep_is_not_promised_without_the_power_hold() {
        assert_eq!(screen_text(true, Some(true), Some(true)), SCREEN_TEXT);
        assert_eq!(screen_text(true, Some(true), Some(false)), SCREEN_NO_SLEEP_TEXT);
        assert_eq!(screen_text(true, Some(false), Some(true)), NOT_AVAILABLE);
        assert_eq!(screen_text(false, None, None), SCREEN_TEXT);
    }

    #[test]
    fn the_row_says_what_is_so() {
        assert_eq!(state_text(false, None, None, None), "Off");
        assert_eq!(state_text(true, None, None, None), "On");
        assert_eq!(state_text(true, Some("On since 14:05"), None, None), "On since 14:05");
        assert_eq!(state_text(false, None, Some(true), None), "Turning on\u{2026}");
        assert_eq!(state_text(false, None, None, Some(true)), "Could not turn on meeting mode. Nothing was changed.");
        assert!(state_text(true, Some("On since 14:05"), None, Some(false)).contains("sign out"), "a failure is not hidden by the state");
    }

    fn settle(ms: u64) {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
        }
    }

    fn find<T: IsA<gtk4::Widget>>(widget: &gtk4::Widget, out: &mut Vec<T>) {
        if let Some(w) = widget.downcast_ref::<T>() { out.push(w.clone()); }
        let mut child = widget.first_child();
        while let Some(c) = child {
            find(&c, out);
            child = c.next_sibling();
        }
    }

    #[test]
    #[ignore = "requires a display and a session bus of its own; run alone: GTK allows one test thread"]
    fn the_switch_acts_at_once_and_the_last_click_wins() {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        use std::sync::{Arc, Mutex};
        adw::init().expect("GTK display for the page test");
        // the stand-in for systemd and the agent: it takes and gives back the name on the bus
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap();
        assert!(address.starts_with("unix:path=/tmp/"), "not on a real session: {address}");
        let agent = gio::DBusConnection::for_address_sync(&address,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION, None, gio::Cancellable::NONE).unwrap();
        let name = move |on: bool| {
            let (method, args) = if on { ("RequestName", (BUS_NAME, 0u32).to_variant()) } else { ("ReleaseName", (BUS_NAME,).to_variant()) };
            agent.call_sync(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", "org.freedesktop.DBus", method, Some(&args), None, gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE).unwrap();
        };
        let (calls, works, takes) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(true)), Arc::new(AtomicU64::new(100)));
        let set: Set = {
            let (calls, works, takes, name) = (calls.clone(), works.clone(), takes.clone(), name.clone());
            Arc::new(move |on| {
                calls.lock().unwrap().push(on);
                std::thread::sleep(std::time::Duration::from_millis(takes.load(Ordering::SeqCst)));
                let ok = works.load(Ordering::SeqCst);
                if ok { name(on); }
                ok
            })
        };
        let page = page_with(set);
        let window = gtk4::Window::builder().default_width(960).default_height(700).child(&page).build();
        window.present();
        settle(400);
        let mut rows = Vec::<adw::SwitchRow>::new();
        find(&page, &mut rows);
        let row = rows.remove(0);
        let mut buttons = Vec::<gtk4::Button>::new();
        find(&page, &mut buttons);
        assert!(buttons.iter().all(|b| b.label().as_deref() != Some("Save changes")), "nothing to press after the switch");
        let took = || std::mem::take(&mut *calls.lock().unwrap());

        row.set_active(true);
        settle(500);
        assert_eq!(took(), [true], "one click turns it on");
        assert!(row.is_active() && row.subtitle().unwrap().starts_with("On"), "{:?}", row.subtitle());

        // three fast clicks: off, on, off. The one in between is never asked for
        for want in [false, true, false] { row.set_active(want); }
        settle(500);
        assert_eq!(took(), [false]);
        assert!(!row.is_active());
        for want in [true, false] { row.set_active(want); }
        settle(600);
        assert_eq!(took(), [true, false], "one at a time, the last click wins");
        assert!(!row.is_active() && row.subtitle().unwrap() == "Off");

        takes.store(1200, Ordering::SeqCst);
        row.set_active(true);
        settle(400);
        assert_eq!(row.subtitle().unwrap(), "Off", "nothing is said about a moment");
        settle(600);
        assert_eq!(row.subtitle().unwrap(), "Turning on\u{2026}");
        settle(600);
        assert!(row.is_active());

        // it fails: the switch goes back, and the reason stays
        works.store(false, Ordering::SeqCst);
        takes.store(50, Ordering::SeqCst);
        row.set_active(false);
        settle(1500);
        assert!(row.is_active(), "it is still on");
        assert_eq!(row.subtitle().unwrap(), OFF_FAILED);

        // turned off somewhere else (the agent stopped): seen within a second, and the old reason goes
        name(false);
        settle(500);
        assert!(!row.is_active());
        assert_eq!(row.subtitle().unwrap(), "Off");
        row.set_active(true);
        settle(1500);
        assert!(!row.is_active());
        assert_eq!(row.subtitle().unwrap(), ON_FAILED);
        window.destroy();
    }
}
