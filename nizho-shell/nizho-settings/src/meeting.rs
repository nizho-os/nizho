//! The Meeting mode page: one switch, "Save changes", and an honest list of what it does.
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

const SUBTITLE: &str = "Turns on Do Not Disturb, keeps the screen on, and makes backups and upkeep wait until you turn it off, and update downloads for up to 6 hours.";
const NOT_CHANGED: &str = "The firewall, Nizho's privacy settings, the camera and microphone dots, and urgent alerts work as usual.";
const NOT_AVAILABLE: &str = "Not available in this session.";

const DND_TITLE: &str = "Do Not Disturb";
const DND_TEXT: &str = "Notifications go to the history without a pop-up. Urgent ones, such as a low battery, still show.";
const SCREEN_TITLE: &str = "Screen stays on";
const SCREEN_TEXT: &str = "No dimming, automatic locking or sleep while idle. Meta+L still locks.";
/// When the screen hold works but the power hold does not, "or sleep" would not be true.
const SCREEN_NO_SLEEP_TEXT: &str = "No dimming or automatic locking while idle. Meta+L still locks.";
const UPKEEP_TITLE: &str = "Updates and upkeep wait";
const UPKEEP_TEXT: &str = "Update downloads and maintenance jobs that have not started wait, an update download for 6 hours at most. One already running finishes.";
const BACKUP_TITLE: &str = "Backup waits";
const BACKUP_TEXT: &str = "If the daily backup comes due, it runs when you turn meeting mode off.";
const DOTS_TITLE: &str = "Camera, microphone and screen dots";
const DOTS_TEXT: &str = "Appear without the slide.";
// Drafts, not in the plan's string list: audit before commit.
const CREST_TITLE: &str = "Crest is hidden";
const CREST_TEXT: &str = "It comes back when you turn meeting mode off.";
const INDEX_TITLE: &str = "Indexing pauses";
const INDEX_TEXT: &str = "File indexing pauses and starts again when you turn it off.";

const RESULT_ON: &str = "Meeting mode is on.";
const RESULT_OFF: &str = "Meeting mode is off. Anything that waited starts within a minute.";
const RESULT_ON_FAILED: &str = "Could not turn on meeting mode. Nothing was changed.";
const RESULT_OFF_FAILED: &str = "Could not turn off meeting mode. Try again, or sign out to end it.";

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

pub fn save_enabled(want: bool, on: bool, busy: bool) -> bool {
    !busy && want != on
}

fn result_text(want: bool, ok: bool) -> &'static str {
    match (want, ok) {
        (true, true) => RESULT_ON,
        (true, false) => RESULT_ON_FAILED,
        (false, true) => RESULT_OFF,
        (false, false) => RESULT_OFF_FAILED,
    }
}

fn set_unit(on: bool) -> bool {
    Command::new("systemctl")
        .args(["--user", if on { "start" } else { "stop" }, UNIT])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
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
    save: gtk4::Button,
    result: gtk4::Label,
    dnd: adw::ActionRow,
    screen: adw::ActionRow,
    on: Cell<bool>,
    busy: Cell<bool>,
    since: RefCell<Option<String>>,
    held: Cell<[Option<bool>; 3]>,
    proxy: RefCell<Option<gio::DBusProxy>>,
}

impl Ui {
    fn render(&self) {
        let on = self.on.get();
        self.switch.set_sensitive(!self.busy.get());
        let sub = if on { self.since.borrow().clone().unwrap_or_else(|| "On".into()) } else { "Off".into() };
        self.switch.set_subtitle(&sub);
        self.save.set_sensitive(save_enabled(self.switch.is_active(), on, self.busy.get()));
        let [dnd, screen, power] = self.held.get();
        self.dnd.set_subtitle(hold_text(on, dnd, DND_TEXT));
        self.screen.set_subtitle(screen_text(on, screen, power));
    }

    fn read_props(&self) {
        let get = |n: &str| {
            self.proxy.borrow().as_ref().and_then(|p| p.cached_property(n)).and_then(|v| v.get::<bool>())
        };
        self.held.set([get("DoNotDisturb"), get("ScreenHold"), get("PowerHold")]);
        self.render();
    }
}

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
    let b = crate::page_box(SUBTITLE);
    let control = adw::PreferencesGroup::new();
    // Named, so that its row stands level with those of the list beside it.
    control.set_title("Now");
    let switch = adw::SwitchRow::new();
    switch.set_title("Meeting mode");
    switch.set_subtitle("Off");
    control.add(&switch);

    let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    let save = gtk4::Button::with_label("Save changes");
    save.add_css_class("suggested-action");
    save.set_sensitive(false);
    save.set_halign(gtk4::Align::Start);
    let result = gtk4::Label::new(None);
    result.set_wrap(true);
    result.set_xalign(0.0);
    result.set_hexpand(true);
    actions.append(&save);
    actions.append(&result);
    // The switch and its button stay together, first on the page.
    let first = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    first.append(&control);
    first.append(&actions);
    b.add(&first, Place::First);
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
    list.add(&row(UPKEEP_TITLE, UPKEEP_TEXT));
    list.add(&row(BACKUP_TITLE, BACKUP_TEXT));
    list.add(&row(DOTS_TITLE, DOTS_TEXT));
    if Path::new(SURFACES).exists() {
        list.add(&row(CREST_TITLE, CREST_TEXT));
    }
    if baloo_indexing_on() {
        list.add(&row(INDEX_TITLE, INDEX_TEXT));
    }
    let as_usual = row(NOT_CHANGED, "");
    as_usual.set_title_lines(0);
    list.add(&as_usual);
    b.add(&list, Place::Second);
    for section in crate::more::meeting() {
        b.add(&section, Place::First);
    }

    let ui = Rc::new(Ui {
        switch,
        save,
        result,
        dnd,
        screen,
        on: Cell::new(false),
        busy: Cell::new(false),
        since: RefCell::new(None),
        held: Cell::new([None; 3]),
        proxy: RefCell::new(None),
    });
    ui.render();

    {
        let ui2 = ui.clone();
        ui.switch.connect_active_notify(move |_| ui2.render());
    }
    {
        let ui2 = ui.clone();
        ui.save.connect_clicked(move |_| {
            let want = ui2.switch.is_active();
            ui2.busy.set(true);
            ui2.result.set_text("");
            ui2.render();
            let ui3 = ui2.clone();
            glib::spawn_future_local(async move {
                let ok = gio::spawn_blocking(move || set_unit(want)).await.unwrap_or(false);
                ui3.busy.set(false);
                ui3.result.remove_css_class("status-ok");
                ui3.result.remove_css_class("status-warn");
                ui3.result.add_css_class(if ok { "status-ok" } else { "status-warn" });
                ui3.result.set_text(result_text(want, ok));
                if !ok {
                    // The switch shows what is really set, not what was asked.
                    ui3.switch.set_active(ui3.on.get());
                }
                ui3.render();
            });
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
                ui.switch.set_active(true);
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
            ui.on.set(false);
            *ui.since.borrow_mut() = None;
            *ui.proxy.borrow_mut() = None;
            ui.held.set([None; 3]);
            ui.switch.set_active(false);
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
    fn save_only_when_different_and_idle() {
        assert!(save_enabled(true, false, false));
        assert!(save_enabled(false, true, false));
        assert!(!save_enabled(true, true, false));
        assert!(!save_enabled(true, false, true));
    }

    #[test]
    fn results() {
        assert_eq!(result_text(true, true), "Meeting mode is on.");
        assert_eq!(result_text(true, false), "Could not turn on meeting mode. Nothing was changed.");
        assert!(result_text(false, true).starts_with("Meeting mode is off."));
        assert!(result_text(false, false).contains("sign out"));
    }
}
