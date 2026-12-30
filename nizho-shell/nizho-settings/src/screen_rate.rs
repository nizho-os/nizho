//! Battery page: "60 Hz screen on battery", with Off, During video calls and Always. The choice and the
//! screen belong to `org.nizho.Priority`, which runs in the session; this only asks it and shows the
//! answer. No group when the service is missing or the built-in screen has nothing to lower.

use gtk4::{gio, glib, prelude::*};
use std::{cell::Cell, rc::Rc};

use crate::{desktop_page::radio, parts};

pub const TITLE: &str = "60 Hz screen on battery";
pub const ABOUT: &str = "At 60 Hz, movement on the built-in screen looks less smooth. The screen can go black for a moment when the rate changes. Other screens keep their rate.";
/// The word the service knows, the name, and the line under it.
pub const CHOICES: [(&str, &str, &str); 3] = [
    ("off", "Off", "The screen keeps its usual rate."),
    ("calls", "During video calls", "60 Hz from about 20 seconds into a call that starts on battery. It goes back about two minutes after the call. Nizho goes by the camera and screen sharing, so screen recording counts too. Nizho can\u{2019}t tell when some apps use the camera."),
    ("always", "Always", "Whenever the laptop is on battery, until you plug in."),
];
pub const ERROR_TITLE: &str = "Couldn\u{2019}t change this";

/// The line about now, from the service's word for it.
pub fn now_line(word: &str) -> Option<&'static str> {
    Some(match word {
        "call" => "The screen is at 60 Hz now, for a call or a screen recording.",
        "until-plug" => "The screen is at 60 Hz now, until you plug in.",
        "plugged" => "Plugged in now, so the screen keeps its usual rate.",
        "plugged-in-call" => "Plugged in now. The screen stays at 60 Hz until about two minutes after the call.",
        "started-plugged" => "This call started on the charger, so the screen keeps its usual rate.",
        "screen-off" => "The built-in screen is off now.",
        _ => return None,
    })
}

/// What to do when a choice was not taken: `still` is what is chosen.
pub fn error_line(still: &str) -> &'static str {
    match still {
        "calls" => "It is still set to During video calls. Try again.",
        "always" => "It is still set to Always. Try again.",
        _ => "It is still off. Try again.",
    }
}

async fn call(method: &str, args: Option<glib::Variant>) -> Result<glib::Variant, glib::Error> {
    let bus = gio::bus_get_future(gio::BusType::Session).await?;
    bus.call_future(
        Some("org.nizho.Priority"), "/org/nizho/Priority", "org.nizho.Priority", method,
        args.as_ref(), None, gio::DBusCallFlags::NONE, 30_000,
    ).await
}

thread_local! { static THERE: Cell<bool> = const { Cell::new(false) }; }

/// Whether the group is on the page, as far as the service has answered: the search finds it only then.
pub fn there() -> bool {
    THERE.get()
}

pub fn set_there(there: bool) {
    THERE.set(there);
}

/// Asks the service once, so that the search knows before the page was opened. `then` runs when the group is there.
pub fn learn(then: impl FnOnce() + 'static) {
    glib::spawn_future_local(async move {
        let there = call("ScreenRate", None).await.ok().and_then(|v| v.get::<(bool, String, String)>()).is_some_and(|s| s.0);
        set_there(there);
        if there { then(); }
    });
}

/// Adds the group to the page and keeps it current while the page is shown.
pub fn add(page: &crate::columns::Columns) {
    let mut rows = Vec::new();
    let mut checks: Vec<gtk4::CheckButton> = Vec::new();
    for (_, name, sub) in CHOICES {
        let (row, check, _) = radio(name, sub, 0, 38);
        check.set_group(checks.first());
        rows.push(row);
        checks.push(check);
    }
    let group = parts::section(TITLE, rows);
    group.set_widget_name("nizho-screen-rate");
    group.set_visible(false);
    // Under the title: what is so now, what went wrong, and what the choice is about.
    let now = parts::paragraph("", "pg-bold");
    now.set_visible(false);
    let failed = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    let about = parts::paragraph(ABOUT, "pg-sub");
    let head = group.first_child();
    group.insert_child_after(&about, head.as_ref());
    group.insert_child_after(&failed, head.as_ref());
    group.insert_child_after(&now, head.as_ref());
    page.add(&group, crate::columns::Place::First);

    let busy = Rc::new(Cell::new(false)); // the code, not the user, moves the buttons
    let show: Rc<dyn Fn(bool)> = {
        let (group, checks, busy) = (group.clone(), checks.clone(), busy.clone());
        Rc::new(move |refused| {
            let (group, checks, busy) = (group.clone(), checks.clone(), busy.clone());
            let (now, failed) = (now.clone(), failed.clone());
            glib::spawn_future_local(async move {
                let state = call("ScreenRate", None).await.ok().and_then(|v| v.get::<(bool, String, String)>());
                let (available, choice, word) = state.unwrap_or((false, "off".into(), String::new()));
                busy.set(true);
                for ((id, _, _), check) in CHOICES.iter().zip(&checks) {
                    check.set_active(*id == choice);
                    check.set_sensitive(true);
                }
                busy.set(false);
                let line = now_line(&word);
                now.set_label(line.unwrap_or_default());
                now.set_visible(line.is_some());
                // An error stays until the next choice; a change from elsewhere does not take it away.
                if refused {
                    failed.append(&parts::problem(ERROR_TITLE, Some(error_line(&choice))));
                }
                group.set_visible(available);
                set_there(available);
            });
        })
    };
    for ((id, _, _), check) in CHOICES.iter().zip(&checks) {
        let (show, checks_all, busy, failed) = (show.clone(), checks.clone(), busy.clone(), group.clone());
        check.connect_toggled(move |check| {
            if busy.get() || !check.is_active() { return; }
            clear_problem(&failed);
            checks_all.iter().for_each(|c| c.set_sensitive(false));
            let show = show.clone();
            glib::spawn_future_local(async move {
                let done = call("SetScreenRate", Some((*id,).to_variant())).await;
                // Show what the service reports, not what was asked for.
                show(done.is_err());
            });
        });
    }
    // While the window is open: a call that begins, a plug, a lid. The page is made once, so this stays.
    {
        let (show, group) = (show.clone(), group.clone());
        glib::spawn_future_local(async move {
            let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else { return };
            let _watching = bus.signal_subscribe(
                Some("org.nizho.Priority"), Some("org.nizho.Priority"), Some("ScreenRateChanged"),
                Some("/org/nizho/Priority"), None, gio::DBusSignalFlags::NONE,
                move |_, _, _, _, _, _| if group.is_mapped() { show(false) },
            );
        });
    }
    page.connect_map(move |_| {
        clear_problem(&group);
        show(false)
    });
}

/// The box under the title that holds an error is the third child of the group.
fn clear_problem(group: &gtk4::Box) {
    let failed = group.first_child().and_then(|head| head.next_sibling()).and_then(|now| now.next_sibling());
    if let Some(failed) = failed.and_downcast::<gtk4::Box>() {
        while let Some(child) = failed.first_child() {
            failed.remove(&child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_of_the_service_has_its_line() {
        // the words `now_word` in nizho-priority/src/screen.rs can answer
        let service = include_str!("../../nizho-priority/src/screen.rs");
        let body = service.split("pub fn now_word").nth(1).unwrap().split("\n}").next().unwrap();
        let words: Vec<&str> = body.split('"').skip(1).step_by(2).filter(|w| !w.is_empty()).collect();
        assert_eq!(words.len(), 6, "{words:?}");
        assert!(words.iter().all(|w| now_line(w).is_some()), "{words:?}");
        assert_eq!(now_line(""), None);
    }

    #[test]
    fn an_error_names_what_is_still_chosen() {
        for (id, name, _) in CHOICES {
            assert!(error_line(id).to_lowercase().contains(&name.to_lowercase()), "{id}");
        }
    }

    #[test]
    fn the_choices_are_the_services_and_no_saving_is_promised() {
        let service = include_str!("../../nizho-priority/src/screen.rs");
        for (id, _, _) in CHOICES {
            assert!(service.contains(&format!("=> \"{id}\"")), "{id}");
        }
        let all = CHOICES.iter().map(|c| format!("{} {}", c.1, c.2)).collect::<String>() + ABOUT + TITLE;
        for word in ["save", "saving", "longer", "lasts"] {
            assert!(!all.to_lowercase().contains(word), "{word}");
        }
    }
}
