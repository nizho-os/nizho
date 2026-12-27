//! General, "How Nizho starts": what this computer asks for when it is turned on. The same two choices as in
//! setup. The root helper `nizho-sign-in` changes it through pkexec; it always asks for an administrator's
//! password. Reading the present choice needs none.

use std::cell::Cell;
use std::process::{Command, Stdio};
use std::rc::Rc;

use adw::prelude::*;
use gtk4::glib;
use libadwaita as adw;
use nizho_shell_common::DiskUnlock;

use crate::phone::{outcome_of, Outcome};

const HELPER: &str = "/usr/libexec/nizho-sign-in";

/// Setup says this without the condition: nothing can have been changed there yet.
const STILL_ASKS: &str = "Nizho still asks for your password when the screen is locked and after sleep, unless you changed that in Screen locking, and for important changes such as remote login.";

/// Who is signed in when the computer starts.
#[derive(Clone, Debug, PartialEq)]
enum Start {
    /// Nobody: the password is asked.
    Password,
    Me,
    Other(String),
    /// The login screen's settings could not be read.
    Unknown,
}

/// From what `nizho-sign-in status` printed (None when it failed).
fn start_from(printed: Option<&str>, me: &str) -> Start {
    match printed.map(str::trim) {
        None => Start::Unknown,
        Some("") => Start::Password,
        Some(user) if user == me => Start::Me,
        Some(user) => Start::Other(user.to_string()),
    }
}

/// The text under the group's title.
fn about(start: &Start, disk: DiskUnlock) -> String {
    let mut lines = Vec::new();
    match start {
        Start::Other(user) => lines.push(format!("Now the account {user} is signed in when this computer starts.")),
        Start::Unknown => lines.push("Nizho could not read how this computer starts.".into()),
        _ => {}
    }
    if disk.typed() {
        lines.push(STILL_ASKS.into());
    }
    if *start == Start::Me {
        lines.push("Apps that keep passwords in KDE Wallet may ask for the wallet's password once after each start.".into());
    }
    lines.push("Changing this asks for an administrator's password.".into());
    lines.join(" ")
}

/// NIZHO_SIGN_IN_HELPER is a stand-in for tests and pictures; it runs directly, without pkexec.
fn command(word: &str, as_root: bool) -> Command {
    let stand_in = std::env::var("NIZHO_SIGN_IN_HELPER").ok().filter(|s| !s.is_empty());
    let mut c = match stand_in {
        Some(script) => Command::new(script),
        None if as_root => {
            let mut c = Command::new("pkexec");
            c.arg(HELPER);
            c
        }
        None => Command::new(HELPER),
    };
    c.arg(word).stdin(Stdio::null());
    c
}

fn read_start() -> Start {
    let out = command("status", false).output().ok().filter(|o| o.status.success());
    let printed = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    start_from(printed.as_deref(), &glib::user_name().to_string_lossy())
}

fn set_automatic(on: bool) -> Outcome {
    match command(if on { "auto" } else { "ask" }, true).output() {
        Err(_) => Outcome::Failed("The helper is not available on this system.".into()),
        Ok(out) => outcome_of(out.status.code(), &String::from_utf8_lossy(&out.stderr)),
    }
}

pub fn group() -> adw::PreferencesGroup {
    let disk = DiskUnlock::read();
    let group = adw::PreferencesGroup::new();
    group.set_title("How Nizho starts");
    let row = |(title, text): (&str, &str)| {
        let check = gtk4::CheckButton::new();
        check.set_valign(gtk4::Align::Center);
        let row = adw::ActionRow::builder().title(title).subtitle(text).activatable_widget(&check).build();
        row.add_prefix(&check);
        group.add(&row);
        check
    };
    // The one setup suggests comes first, as there.
    let (auto, ask) = if disk.typed() {
        let auto = row(disk.automatic());
        (auto, row(disk.password()))
    } else {
        let ask = row(disk.password());
        (row(disk.automatic()), ask)
    };
    ask.set_group(Some(&auto));

    // Set while the rows are changed from here, so that is not taken for the user's choice.
    let busy = Rc::new(Cell::new(false));
    let show = {
        let (group, auto, ask, busy) = (group.clone(), auto.clone(), ask.clone(), busy.clone());
        move |start: Start, problem: Option<String>| {
            busy.set(true);
            auto.set_active(start == Start::Me);
            ask.set_active(start == Start::Password);
            let text = about(&start, disk);
            let text = problem.map(|p| format!("{p} {text}")).unwrap_or(text);
            // The description is markup; the account's name and the helper's message are not.
            group.set_description(Some(glib::markup_escape_text(&text).as_str()));
            busy.set(false);
        }
    };
    show(read_start(), None);
    {
        // Plasma's login screen page can change it too: read it again whenever this page is opened.
        let show = show.clone();
        auto.connect_map(move |_| show(read_start(), None));
    }
    for (check, on) in [(&auto, true), (&ask, false)] {
        let (show, busy, group) = (show.clone(), busy.clone(), group.clone());
        check.connect_toggled(move |check| {
            if busy.get() || !check.is_active() { return; }
            group.set_sensitive(false);
            let (show, group) = (show.clone(), group.clone());
            glib::spawn_future_local(async move {
                let done = gtk4::gio::spawn_blocking(move || (set_automatic(on), read_start())).await;
                group.set_sensitive(true);
                let (outcome, start) = done.unwrap_or((Outcome::Failed("The helper did not finish.".into()), Start::Unknown));
                show(start, match outcome {
                    Outcome::Done => None,
                    Outcome::Cancelled => Some("The password prompt was cancelled, so nothing changed.".into()),
                    Outcome::Failed(e) => Some(format!("Couldn't change this: {e}.")),
                });
            });
        });
    }
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_present_choice_is_read_and_never_guessed() {
        assert_eq!(start_from(Some("\n"), "ram"), Start::Password);
        assert_eq!(start_from(Some("ram\n"), "ram"), Start::Me);
        assert_eq!(start_from(Some("rama\n"), "ram"), Start::Other("rama".into()));
        assert_eq!(start_from(None, "ram"), Start::Unknown);
    }

    #[test]
    fn the_text_says_what_is_true_for_each_state() {
        let me = about(&Start::Me, DiskUnlock::Pin);
        assert!(me.starts_with(STILL_ASKS) && me.contains("KDE Wallet") && me.ends_with("administrator's password."));
        assert!(!about(&Start::Password, DiskUnlock::Pin).contains("Wallet"));
        assert!(!about(&Start::Me, DiskUnlock::Other).contains(STILL_ASKS));
        assert!(about(&Start::Other("mala".into()), DiskUnlock::Pin).starts_with("Now the account mala is signed in"));
        assert!(about(&Start::Unknown, DiskUnlock::Pin).starts_with("Nizho could not read"));
    }

    #[test]
    fn a_change_goes_through_pkexec_and_the_one_helper_and_reading_does_not() {
        for word in ["auto", "ask"] {
            let c = command(word, true);
            assert_eq!(c.get_program(), "pkexec");
            assert_eq!(c.get_args().collect::<Vec<_>>(), [HELPER, word]);
        }
        assert_eq!(command("status", false).get_program(), HELPER);
    }
}
