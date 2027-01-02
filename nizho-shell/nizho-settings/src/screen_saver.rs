//! Appearance page: the screen saver's switch, when it starts, and a look at it now. The switch and the
//! time belong to `org.nizho.Priority`, which runs in the session; this only asks it and shows the answer.
//! Lock and sleep times are KDE's, see `saver_times.rs`: they move only when "Change times" is pressed.

use adw::prelude::*;
use gtk4::{gio, glib};
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use crate::saver_times::{self, Failed, Kde, Times};

const NOTE: &str = "While an app keeps the screen on, uses the camera, microphone or screen, or fills the screen; in meeting mode; and during Phone Transfer. It can't notice an app that opens the camera directly.";
const SUBTITLE: &str = "While plugged in. It does not lock the screen.";
const REDUCED: &str = "Off while Reduce motion is on.";
const FAILED: &str = "Couldn't change this.";
const MINUTES: [u32; 7] = [3, 5, 10, 15, 20, 25, 30];
const PREVIEW: &str = "Press a key or move the pointer to end it.";
const BUSY: &str = "Not now: something is using the screen, camera or microphone.";
const MEETING: &str = "Not now: meeting mode is on.";
const TRANSFER: &str = "Not now: Phone Transfer is in use.";
const UNKNOWN: &str = "Couldn't check whether something is in the way.";
const NO_GRAPHICS: &str = "This computer's graphics cannot show it.";
const NOT_SHOWN: &str = "Couldn't show it.";

fn program() -> PathBuf {
    std::env::var_os("NIZHO_SAVER").map_or_else(|| "/usr/libexec/nizho-screen-saver".into(), PathBuf::from)
}

/// The line under "See it now" after a preview: its exit code and what it wrote.
fn preview_result(code: Option<i32>, said: &str) -> &'static str {
    match code {
        Some(0) => PREVIEW,
        Some(3) => NO_GRAPHICS,
        Some(4) if said.contains("no answer") => UNKNOWN,
        Some(4) if said.contains("Meeting") => MEETING,
        Some(4) if said.contains("Transfer") => TRANSFER,
        Some(4) if ["Inhibited", "Captured", "FullScreen"].iter().any(|r| said.contains(r)) => BUSY,
        _ => NOT_SHOWN,
    }
}

async fn property(name: &str, value: Option<glib::Variant>) -> Result<glib::Variant, glib::Error> {
    const SERVICE: &str = "org.nizho.Priority";
    let bus = gio::bus_get_future(gio::BusType::Session).await?;
    let (method, args) = match value {
        Some(v) => ("Set", crate::battery_saver::set_args(SERVICE, name, v)),
        None => ("Get", (SERVICE, name).to_variant()),
    };
    bus.call_future(Some(SERVICE), "/org/nizho/Priority", "org.freedesktop.DBus.Properties", method, Some(&args), None, gio::DBusCallFlags::NONE, 10_000).await
}

async fn read<T: glib::variant::FromVariant>(name: &str) -> Option<T> {
    property(name, None).await.ok()?.child_value(0).as_variant()?.get()
}

/// What happened to the times just now, shown until the page is opened again or something else is chosen.
#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Nothing,
    PutBack,
    Failed(Failed),
}

struct Ui {
    group: adw::PreferencesGroup,
    switch: adw::SwitchRow,
    start: adw::ComboRow,
    offer: adw::ActionRow,
    changed: adw::ActionRow,
    put_back: gtk4::Button,
    preview: adw::ActionRow,
    preview_button: gtk4::Button,
    /// The code, not the person, moves the switch and the choice.
    setting: Cell<bool>,
    last: Cell<Outcome>,
    /// A number of minutes in use that MINUTES does not have.
    other: Cell<u32>,
    times: RefCell<Times>,
}

fn button(label: &str) -> gtk4::Button {
    let b = gtk4::Button::with_label(label);
    b.add_css_class("pill");
    b.set_valign(gtk4::Align::Center);
    b
}

fn action(title: &str, subtitle: &str, button: &gtk4::Button) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).subtitle(subtitle).build();
    row.add_suffix(button);
    row.set_activatable_widget(Some(button));
    row
}

/// Shows the chosen time in full.
fn whole_label() -> gtk4::SignalListItemFactory {
    let factory = gtk4::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item: &gtk4::ListItem = item.downcast_ref().expect("a list item");
        item.set_child(Some(&gtk4::Label::builder().xalign(1.0).build()));
    });
    factory.connect_bind(|_, item| {
        let item: &gtk4::ListItem = item.downcast_ref().expect("a list item");
        let text = item.item().and_downcast::<gtk4::StringObject>();
        if let (Some(label), Some(text)) = (item.child().and_downcast::<gtk4::Label>(), text) {
            label.set_label(&text.string());
        }
    });
    factory
}

/// The group. `motion` is the page's Reduce motion switch: the saver stays away while that is on.
pub fn group(motion: &adw::SwitchRow) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("Screen saver").visible(false).build();
    let switch = adw::SwitchRow::builder().title("Show the screen saver").subtitle(SUBTITLE).build();
    let names = MINUTES.map(|m| format!("{m} minutes"));
    let start = adw::ComboRow::builder().title("Start after").model(&gtk4::StringList::new(&names.each_ref().map(String::as_str))).build();
    // The row's own label shortens itself in a narrow window: "20 min..." is no answer.
    start.set_list_factory(start.factory().as_ref());
    start.set_factory(Some(&whole_label()));
    let (change, put_back, preview_button) = (button("Change times"), button("Put back"), button("Preview"));
    let offer = action("", "", &change);
    let changed = action("", "", &put_back);
    let preview = action("See it now", PREVIEW, &preview_button);
    group.add(&switch);
    for row in [start.upcast_ref::<gtk4::Widget>(), offer.upcast_ref(), changed.upcast_ref(), preview.upcast_ref()] {
        group.add(row);
    }
    group.add(&crate::parts::section("", vec![crate::parts::folded("screen saver", "When the screen saver stays away", &[NOTE])]));
    let ui = Rc::new(Ui {
        group: group.clone(), switch, start, offer, changed, put_back, preview, preview_button,
        setting: Cell::new(false), last: Cell::new(Outcome::Nothing), other: Cell::new(MINUTES[0]), times: RefCell::default(),
    });

    ui.switch.connect_active_notify(glib::clone!(#[weak] ui, move |row| {
        if ui.setting.get() { return; }
        let on = row.is_active();
        ui.set("ScreenSaver", on.to_variant());
    }));
    ui.start.connect_selected_notify(glib::clone!(#[weak] ui, move |row| {
        if ui.setting.get() { return; }
        if let Some(m) = MINUTES.get(row.selected() as usize) {
            ui.set("ScreenSaverMinutes", m.to_variant());
        }
    }));
    change.connect_clicked(glib::clone!(#[weak] ui, move |_| {
        let (times, choice) = (*ui.times.borrow(), ui.chosen() * 60);
        ui.move_times(move |kde| kde.make_room_as_shown(&times, saver_times::sleeps_by_default(), choice).err().map_or(Outcome::Nothing, Outcome::Failed));
    }));
    ui.put_back.connect_clicked(glib::clone!(#[weak] ui, move |_| {
        ui.move_times(|kde| if kde.put_back() { Outcome::PutBack } else { Outcome::Failed(Failed::Partly) });
    }));
    ui.preview_button.connect_clicked(glib::clone!(#[weak] ui, move |b| {
        b.set_sensitive(false);
        glib::spawn_future_local(async move {
            let said = self::preview().await;
            ui.preview.set_subtitle(said);
            ui.preview_button.set_sensitive(!ui.reduced());
        });
    }));
    // The row is ready again once the change was made.
    motion.connect_sensitive_notify(glib::clone!(#[weak] ui, move |row| if row.is_sensitive() { ui.show(None) }));
    // The group keeps `ui` for as long as it lives. A page is built before the service may be running.
    group.connect_map({
        let ui = ui.clone();
        move |_| {
            ui.last.set(Outcome::Nothing);
            ui.show(None);
        }
    });
    ui.show(None);
    group
}

async fn preview() -> &'static str {
    let started = gio::Subprocess::newv(&[program().as_os_str(), "--preview".as_ref()], gio::SubprocessFlags::STDERR_PIPE);
    let Ok(child) = started else { return NOT_SHOWN };
    let said = child.communicate_utf8_future(None).await.ok().and_then(|(_, err)| err);
    preview_result(child.has_exited().then(|| child.exit_status()), said.as_deref().unwrap_or(""))
}

impl Ui {
    fn chosen(&self) -> u32 {
        MINUTES.get(self.start.selected() as usize).copied().unwrap_or(self.other.get())
    }

    /// A time that is not in the list, set outside Settings, stands at its end while it is in use.
    fn show_minutes(&self, minutes: u32) {
        let Some(names) = self.start.model().and_downcast::<gtk4::StringList>() else { return };
        let (list, at) = (MINUTES.len() as u32, MINUTES.iter().position(|m| *m == minutes));
        let old = names.n_items() - list;
        if at.is_none() { self.other.set(minutes); }
        let other = at.is_none().then(|| format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" }));
        if names.string(list).as_deref() != other.as_deref() {
            names.splice(list, old, &other.iter().map(String::as_str).collect::<Vec<_>>());
        }
        self.start.set_selected(at.map_or(list, |i| i as u32));
    }

    fn reduced(&self) -> bool {
        self.switch.subtitle().is_some_and(|s| s == REDUCED)
    }

    /// Sets one of the two properties. The earlier lock and sleep times come back first, so a longer lock
    /// is always its own press of the button.
    fn set(self: &Rc<Self>, name: &'static str, value: glib::Variant) {
        self.busy(true);
        self.last.set(Outcome::Nothing);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let back = gio::spawn_blocking(|| {
                let kde = Kde::user();
                let had = kde.changed();
                let done = kde.put_back();
                if had { saver_times::reload(); }
                done
            }).await.unwrap_or(false);
            if !back {
                ui.last.set(Outcome::Failed(Failed::Partly));
            }
            let done = property(name, Some(value)).await;
            if let Err(e) = &done { eprintln!("nizho-settings: {name} was not changed: {}", e.message()); }
            // Show what the service reports, not what was asked for.
            ui.show(done.err().map(|_| FAILED));
        });
    }

    fn move_times(self: &Rc<Self>, work: impl FnOnce(&Kde) -> Outcome + Send + 'static) {
        self.busy(true);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let last = gio::spawn_blocking(move || {
                let last = work(&Kde::user());
                saver_times::reload();
                last
            }).await.unwrap_or(Outcome::Failed(Failed::Partly));
            ui.last.set(last);
            ui.show(None);
        });
    }

    fn busy(&self, busy: bool) {
        for w in [self.switch.upcast_ref::<gtk4::Widget>(), self.start.upcast_ref(), self.offer.upcast_ref(), self.changed.upcast_ref()] {
            w.set_sensitive(!busy);
        }
    }

    /// Asks the service and KDE again and shows it all.
    fn show(self: &Rc<Self>, error: Option<&'static str>) {
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let (on, minutes) = (read::<bool>("ScreenSaver").await, read::<u32>("ScreenSaverMinutes").await);
            let known = gio::spawn_blocking(|| {
                let kde = Kde::user();
                (kde.times(saver_times::sleeps_by_default()), kde.changed(), crate::motion_reduced())
            }).await;
            // No service or no saver in this session: no group.
            let (Some(on), Some(minutes), Ok((times, changed, reduced)), true) = (on, minutes, known, program().exists()) else {
                ui.group.set_visible(false);
                return;
            };
            ui.setting.set(true);
            ui.switch.set_active(on);
            ui.show_minutes(minutes);
            ui.setting.set(false);
            ui.times.replace(times);
            ui.busy(false);

            let runs = on && !reduced;
            ui.switch.set_sensitive(!reduced);
            ui.switch.set_subtitle(error.unwrap_or(if reduced { REDUCED } else { SUBTITLE }));
            ui.start.set_sensitive(runs);
            ui.start.set_subtitle(&if runs { times.fit(minutes * 60).text() } else { String::new() });
            ui.preview_button.set_sensitive(!reduced);
            let offer = times.offer(minutes * 60).filter(|_| runs);
            if let Some((title, text)) = &offer {
                ui.offer.set_title(title);
                ui.offer.set_subtitle(text);
            }
            ui.offer.set_visible(offer.is_some());
            let (title, text) = match ui.last.get() {
                Outcome::Failed(why) => (why.text(), ""),
                _ if changed => ("Times changed for the screen saver", "Choosing another time, or turning it off, puts the earlier times back."),
                Outcome::PutBack => ("The earlier times are back.", ""),
                Outcome::Nothing => ("", ""),
            };
            ui.changed.set_title(title);
            ui.changed.set_subtitle(text);
            ui.changed.set_visible(!title.is_empty());
            ui.put_back.set_visible(changed);
            ui.group.set_visible(true);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_preview_says_afterwards() {
        assert_eq!(preview_result(Some(0), ""), PREVIEW);
        assert_eq!(preview_result(Some(3), ""), NO_GRAPHICS);
        assert_eq!(preview_result(Some(4), "nizho-screen-saver: not shown: Captured\n"), BUSY);
        assert_eq!(preview_result(Some(4), "nizho-screen-saver: not shown: Inhibited\n"), BUSY);
        assert_eq!(preview_result(Some(4), "nizho-screen-saver: not shown: FullScreen\n"), BUSY);
        assert_eq!(preview_result(Some(4), "nizho-screen-saver: not shown: Meeting\n"), MEETING);
        for reason in ["Captured", "Meeting", "Transfer", "FullScreen"] {
            assert_eq!(preview_result(Some(4), &format!("nizho-screen-saver: not shown: {reason}, no answer\n")), UNKNOWN);
        }
        // Another one is showing, or the screen is off: it says nothing, and neither is something in the way.
        assert_eq!(preview_result(Some(4), ""), NOT_SHOWN);
        assert_eq!(preview_result(Some(4), "nizho-screen-saver: not shown: Transfer\n"), TRANSFER);
        assert_eq!(preview_result(Some(1), ""), NOT_SHOWN);
        assert_eq!(preview_result(None, ""), NOT_SHOWN);
    }
}
