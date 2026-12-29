//! General, "How Nizho starts": what this computer asks for when it is turned on. The same two choices as in
//! setup. The root helper `nizho-sign-in` changes it through pkexec; it always asks for an administrator's
//! password. Reading the present choice needs none.

use std::cell::RefCell;
use std::process::{Command, Stdio};
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use nizho_shell_common::DiskUnlock;

use crate::parts;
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

const ASKS: &str = "Changing this asks for an administrator\u{2019}s password.";
const WALLET: &str = "Apps that keep passwords in KDE Wallet may ask for the wallet\u{2019}s password once after each start.";
const REFUSED: &str = "Couldn\u{2019}t change this";
const UNREAD: &str = "Nizho could not read how this computer starts";

/// The sentences under the heading.
fn note(disk: DiskUnlock) -> String {
    if disk.typed() { format!("{STILL_ASKS} {ASKS}") } else { ASKS.into() }
}

/// What stands over the note: nothing, a plain line, or a problem with its sign and next step.
#[derive(Debug, PartialEq)]
enum Over {
    Nothing,
    Line(String),
    Problem(&'static str, String),
}

fn over(start: &Start, last: &Outcome, disk: DiskUnlock) -> Over {
    match (last, start) {
        (Outcome::Cancelled, _) => Over::Line(crate::phone::UNCHANGED.into()),
        (Outcome::Failed(why), _) => Over::Problem(REFUSED, format!("{}. {}", why.trim_end_matches('.'), note(disk))),
        (Outcome::Done, Start::Unknown) => Over::Problem(UNREAD, format!("Choose one below to set it. {}", note(disk))),
        (Outcome::Done, Start::Other(user)) => Over::Line(format!("Now the account {user} is signed in when this computer starts.")),
        (Outcome::Done, _) => Over::Nothing,
    }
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

/// The group "When this computer starts". The result of the last change is kept here, so that it
/// stays when the page is drawn again, until Settings is opened anew.
#[derive(Clone)]
pub struct SignIn {
    last: Rc<RefCell<Outcome>>,
    disk: DiskUnlock,
}

impl SignIn {
    pub fn new() -> SignIn {
        SignIn { last: Rc::new(RefCell::new(Outcome::Done)), disk: DiskUnlock::read() }
    }

    /// The group, with the choice read now.
    pub fn view(&self) -> gtk4::Box {
        let holder = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        self.fill(&holder, read_start(), None);
        holder
    }

    fn fill(&self, holder: &gtk4::Box, start: Start, focus: Option<bool>) {
        while let Some(child) = holder.first_child() {
            holder.remove(&child);
        }
        let disk = self.disk;
        let ask = gtk4::CheckButton::new();
        let auto = gtk4::CheckButton::new();
        ask.set_group(Some(&auto));
        auto.set_active(start == Start::Me);
        ask.set_active(start == Start::Password);
        let row = |check: &gtk4::CheckButton, on: bool, (title, sub): (&str, String)| {
            let (line, words) = parts::words_and_end(title, &sub, None);
            line.set_spacing(12);
            check.set_valign(gtk4::Align::Center);
            check.add_css_class("pg");
            check.set_widget_name(&format!("{}start:{on}", parts::KEEP));
            check.update_property(&[gtk4::accessible::Property::Label(title)]);
            check.update_property(&[gtk4::accessible::Property::Description(&sub)]);
            line.prepend(check);
            words.set_hexpand(true);
            parts::custom(line, 38)
        };
        let asked = row(&ask, false, (disk.password().0, disk.password().1.to_string()));
        let automatic = row(&auto, true, (disk.automatic().0, format!("{} {WALLET}", disk.automatic().1)));
        // The one setup suggests comes first, as there.
        let rows = if disk.typed() { vec![automatic, asked] } else { vec![asked, automatic] };

        let group = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        group.append(&parts::group_title("When this computer starts"));
        match over(&start, &self.last.borrow(), disk) {
            Over::Problem(title, text) => {
                let said = parts::problem(title, Some(&text));
                said.set_margin_bottom(10);
                group.append(&said);
            }
            other => {
                if let Over::Line(line) = other {
                    group.append(&parts::paragraph(&line, "pg-name"));
                }
                let note = parts::paragraph(&note(disk), "pg-sub");
                note.set_margin_bottom(4);
                group.append(&note);
            }
        }
        group.append(&parts::settings("", rows));
        holder.append(&group);

        for (check, on) in [(&auto, true), (&ask, false)] {
            if focus == Some(on) {
                check.grab_focus();
            }
            let (this, holder) = (self.clone(), holder.downgrade());
            check.connect_toggled(move |check| {
                if !check.is_active() { return; }
                let Some(holder) = holder.upgrade() else { return };
                holder.set_sensitive(false);
                let this = this.clone();
                glib::spawn_future_local(async move {
                    let done = gtk4::gio::spawn_blocking(move || (set_automatic(on), read_start())).await;
                    holder.set_sensitive(true);
                    let (outcome, start) = done.unwrap_or((Outcome::Failed("The helper did not finish.".into()), Start::Unknown));
                    *this.last.borrow_mut() = outcome;
                    this.fill(&holder, start, Some(on));
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_present_choice_is_read_and_never_guessed() {
        assert_eq!(start_from(Some("\n"), "kim"), Start::Password);
        assert_eq!(start_from(Some("kim\n"), "kim"), Start::Me);
        assert_eq!(start_from(Some("kima\n"), "kim"), Start::Other("kima".into()));
        assert_eq!(start_from(None, "kim"), Start::Unknown);
    }

    #[test]
    fn the_text_says_what_is_true_for_each_state() {
        let done = Outcome::Done;
        assert_eq!(over(&Start::Me, &done, DiskUnlock::Pin), Over::Nothing);
        assert_eq!(over(&Start::Password, &Outcome::Cancelled, DiskUnlock::Pin), Over::Line(crate::phone::UNCHANGED.into()));
        assert!(note(DiskUnlock::Pin).starts_with(STILL_ASKS) && note(DiskUnlock::Pin).ends_with("password."));
        assert_eq!(note(DiskUnlock::Other), ASKS);
        let Over::Problem(title, text) = over(&Start::Password, &Outcome::Failed("The helper is not available on this system.".into()), DiskUnlock::Other) else { panic!("a sign") };
        assert_eq!((title, text.as_str()), (REFUSED, "The helper is not available on this system. Changing this asks for an administrator\u{2019}s password."));
        assert!(matches!(over(&Start::Unknown, &done, DiskUnlock::Pin), Over::Problem(UNREAD, next) if next.starts_with("Choose one below")));
        assert!(matches!(over(&Start::Other("mala".into()), &done, DiskUnlock::Pin), Over::Line(l) if l.starts_with("Now the account mala")));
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
