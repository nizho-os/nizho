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

/// Opens under Help, on a computer where something is typed to open the disk. Setup says this without the condition: nothing can have been changed there yet.
pub const STILL_ASKS: &str = "When the screen is locked and after sleep, unless you changed that in Screen locking, and for important changes such as remote login.";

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

const WALLET: &str = "KDE Wallet may ask for its password after each start.";
const REFUSED: &str = "Couldn\u{2019}t change this";
const UNREAD: &str = "Nizho could not read how this computer starts";

/// What stands under the heading: nothing, a plain line, or a problem with its sign and next step.
#[derive(Debug, PartialEq)]
enum Over {
    Nothing,
    Line(String),
    Problem(&'static str, String),
}

fn over(start: &Start, last: &Outcome) -> Over {
    match (last, start) {
        (Outcome::Cancelled, _) => Over::Line(crate::phone::UNCHANGED.into()),
        (Outcome::Failed(why), _) => Over::Problem(REFUSED, format!("{}.", why.trim_end_matches('.'))),
        (Outcome::Done, Start::Unknown) => Over::Problem(UNREAD, "Choose one below.".into()),
        (Outcome::Done, Start::Other(user)) => Over::Line(format!("{user} is signed in when this computer starts.")),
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

    /// What the other password is still asked for: only where the disk already asked for one.
    pub fn still_asks(&self) -> Option<&'static str> {
        self.disk.typed().then_some(STILL_ASKS)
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
        match over(&start, &self.last.borrow()) {
            Over::Problem(title, text) => {
                let said = parts::problem(title, Some(&text));
                said.set_margin_bottom(10);
                group.append(&said);
            }
            Over::Line(line) => {
                let said = parts::paragraph(&line, "pg-name");
                said.set_margin_bottom(4);
                group.append(&said);
            }
            Over::Nothing => {}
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
        assert_eq!(over(&Start::Me, &done), Over::Nothing);
        assert_eq!(over(&Start::Password, &Outcome::Cancelled), Over::Line(crate::phone::UNCHANGED.into()));
        for (disk, said) in [(DiskUnlock::Pin, true), (DiskUnlock::Other, false)] {
            assert_eq!(SignIn { last: Rc::new(RefCell::new(Outcome::Done)), disk }.still_asks().is_some(), said);
        }
        let Over::Problem(title, text) = over(&Start::Password, &Outcome::Failed("The helper is not available on this system.".into())) else { panic!("a sign") };
        assert_eq!((title, text.as_str()), (REFUSED, "The helper is not available on this system."));
        assert!(matches!(over(&Start::Unknown, &done), Over::Problem(UNREAD, next) if next == "Choose one below."));
        assert!(matches!(over(&Start::Other("mala".into()), &done), Over::Line(l) if l == "mala is signed in when this computer starts."));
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
