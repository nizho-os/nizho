//! Battery page: "60 Hz screen on battery". The switch and the screen belong to `org.nizho.Priority`,
//! which runs in the session; this only asks it and shows the answer. No row when the service is
//! missing or the built-in screen has nothing to lower.

use adw::prelude::*;
use gtk4::{gio, glib};
use libadwaita as adw;
use std::{cell::Cell, rc::Rc};

pub const GROUP_TITLE: &str = "Screen";
pub const TITLE: &str = "60 Hz screen on battery";
pub const SUBTITLE: &str = "Scrolling looks less smooth until you plug in. The screen can go black for a moment when the rate changes.";
pub const ERROR_TEXT: &str = "Couldn't change this.";

async fn call(method: &str, args: Option<glib::Variant>) -> Result<glib::Variant, glib::Error> {
    let bus = gio::bus_get_future(gio::BusType::Session).await?;
    bus.call_future(
        Some("org.nizho.Priority"), "/org/nizho/Priority", "org.nizho.Priority", method,
        args.as_ref(), None, gio::DBusCallFlags::NONE, 30_000,
    ).await
}

/// Adds the group to the page and keeps it current each time the page is shown.
pub fn add(page: &crate::columns::Columns) {
    let group = adw::PreferencesGroup::new();
    group.set_title(GROUP_TITLE);
    group.set_visible(false);
    let row = adw::SwitchRow::new();
    row.set_title(TITLE);
    row.set_subtitle(SUBTITLE);
    row.set_widget_name("nizho-screen-rate");
    group.add(&row);
    page.add(&group, crate::columns::Place::First);

    let busy = Rc::new(Cell::new(false)); // the code, not the user, moves the switch
    let show: Rc<dyn Fn(Option<&'static str>)> = {
        let (group, row, busy) = (group.clone(), row.clone(), busy.clone());
        Rc::new(move |error| {
            let (group, row, busy) = (group.clone(), row.clone(), busy.clone());
            glib::spawn_future_local(async move {
                let state = call("ScreenRate", None).await.ok().and_then(|v| v.get::<(bool, bool)>());
                let (available, on) = state.unwrap_or((false, false));
                busy.set(true);
                row.set_active(on);
                busy.set(false);
                row.set_sensitive(true);
                row.set_subtitle(error.unwrap_or(SUBTITLE));
                group.set_visible(available);
            });
        })
    };
    {
        let show = show.clone();
        row.connect_active_notify(move |row| {
            if busy.get() { return; }
            let want = row.is_active();
            row.set_sensitive(false);
            let show = show.clone();
            glib::spawn_future_local(async move {
                let done = call("SetScreenRate", Some((want,).to_variant())).await;
                // Show what the service reports, not what was asked for.
                show(done.err().map(|_| ERROR_TEXT));
            });
        });
    }
    page.connect_map(move |_| show(None));
}
