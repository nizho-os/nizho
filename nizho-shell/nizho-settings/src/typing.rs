//! Devices: the "Tamil and Hindi typing" row. It runs `nizho-typing <choice>` and shows what that
//! tool wrote (the fcitx5 profile and KWin's InputMethod), never just what was asked for.

use adw::prelude::*;
use gtk4::{gio, glib};
use libadwaita as adw;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{cell::Cell, rc::Rc};

pub const TITLE: &str = "Tamil and Hindi typing";
pub const NAMES: [&str; 5] = ["Off", "Tamil by sound", "Tamil99", "Hindi by sound", "Hindi InScript"];
pub const ERROR_TEXT: &str = "Couldn't change this.";
pub const OTHER_TEXT: &str = "Another input method is set in System Settings. Choosing one here replaces it.";
/// What `nizho-typing` takes, and the fcitx5 method it writes, in the order of `NAMES`.
const ARGS: [&str; 5] = ["off", "ta-sound", "ta-tamil99", "hi-sound", "hi-inscript"];
const METHODS: [&str; 5] = ["", "m17n_ta_nizho", "m17n_ta_tamil99", "m17n_hi_itrans", "m17n_hi_inscript2"];
const STARTER: &str = "/usr/share/applications/fcitx5-wayland-launcher.desktop";

/// The row's caption. `now` is what this session types with, `want` what has been chosen.
pub fn caption(now: usize, want: usize) -> String {
    let lang = |i: usize| if i <= 2 { "Tamil" } else { "Hindi" };
    match (now, want) {
        (0, 0) => "Type in Tamil or Hindi as well as your usual keyboard. Starts the next time you sign in.".into(),
        (a, b) if a == b => format!("Windows key + Space switches to {} and back. Each app starts in your normal keyboard.", lang(b)),
        (a, 0) => format!("{} still works until the next time you sign in.", lang(a)),
        (0, b) => format!("Starts the next time you sign in. After that, Windows key + Space switches to {} and back.", lang(b)),
        (a, b) => format!("{} starts the next time you sign in. {} works until then.", NAMES[b], NAMES[a]),
    }
}

/// The value of `key` in `[group]` of an ini file.
fn ini<'a>(text: &'a str, group: &str, key: &str) -> Option<&'a str> {
    let mut here = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            here = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) == Some(group);
        } else if here {
            if let Some((k, v)) = line.split_once('=') {
                // KDE writes some keys as `key[$e]`.
                let k = k.trim_end();
                if k.strip_suffix("[$e]").unwrap_or(k) == key { return Some(v.trim()); }
            }
        }
    }
    None
}

fn method_index(method: &str) -> usize {
    METHODS.iter().position(|m| *m == method).unwrap_or(0)
}

/// The choice on disk. A choice waiting for the next sign-in (`typing-next`) wins, because a running
/// fcitx5 may write its old profile over ours before then.
pub fn chosen(conf: &Path) -> usize {
    let read = |p: &str| std::fs::read_to_string(conf.join(p)).unwrap_or_default();
    let next = read("nizho/typing-next");
    if let Some(i) = ARGS.iter().position(|a| *a == next.trim()) { return i; }
    if ini(&read("kwinrc"), "Wayland", "InputMethod") != Some(STARTER) { return 0; }
    ini(&read("fcitx5/profile"), "Groups/0", "DefaultIM").map(method_index).unwrap_or(0)
}

/// True when KWin is set to an input method this row did not set, and no choice made here is waiting.
pub fn other(conf: &Path) -> bool {
    let read = |p: &str| std::fs::read_to_string(conf.join(p)).unwrap_or_default();
    if ARGS.contains(&read("nizho/typing-next").trim()) { return false; }
    match ini(&read("kwinrc"), "Wayland", "InputMethod").unwrap_or("") {
        "" => false,
        STARTER => ini(&read("fcitx5/profile"), "Groups/0", "DefaultIM").map(method_index).unwrap_or(0) == 0,
        _ => true,
    }
}

/// What the running fcitx5 has loaded. Off when none runs; it is never started by asking.
pub fn running() -> usize {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else { return 0 };
    let reply = bus.call_sync(
        Some("org.fcitx.Fcitx5"), "/controller", "org.fcitx.Fcitx.Controller1", "InputMethodGroupInfo",
        Some(&("Default",).to_variant()), None, gio::DBusCallFlags::NO_AUTO_START, 2000, gio::Cancellable::NONE,
    );
    reply.ok()
        .and_then(|v| v.get::<(String, Vec<(String, String)>)>())
        .and_then(|(_, items)| items.iter().map(|(m, _)| method_index(m)).find(|i| *i > 0))
        .unwrap_or(0)
}

/// Runs `tool <choice>`.
pub fn choose(tool: &str, want: usize) -> Result<(), String> {
    let arg = ARGS.get(want).ok_or(ERROR_TEXT)?;
    match Command::new(tool).arg(arg).stdin(Stdio::null()).status() {
        Ok(s) if s.success() => Ok(()),
        _ => Err(ERROR_TEXT.into()),
    }
}

fn conf_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| glib::home_dir().join(".config"))
}

pub fn row() -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(TITLE);
    row.add_prefix(&gtk4::Image::from_icon_name("nizho-translate-symbolic"));
    let list = gtk4::DropDown::from_strings(&NAMES);
    list.set_valign(gtk4::Align::Center);
    list.set_size_request(142, -1); // one width for every choice, so the row does not shift
    list.set_widget_name("nizho-typing");
    list.update_property(&[gtk4::accessible::Property::Label(TITLE)]);
    row.add_suffix(&list);
    row.set_activatable_widget(Some(&list));

    let busy = Rc::new(Cell::new(false)); // the code, not the user, moves the list
    let show: Rc<dyn Fn(Option<String>)> = {
        let (row, list, busy) = (row.clone(), list.clone(), busy.clone());
        Rc::new(move |error| {
            let (row, list, busy) = (row.clone(), list.clone(), busy.clone());
            glib::spawn_future_local(async move {
                let (now, want, other) = gio::spawn_blocking(|| (running(), chosen(&conf_dir()), other(&conf_dir())))
                    .await.unwrap_or((0, 0, false));
                busy.set(true);
                list.set_selected(want as u32);
                busy.set(false);
                list.set_sensitive(true);
                let now_says = if other { OTHER_TEXT.to_string() } else { caption(now, want) };
                row.set_subtitle(&match error {
                    Some(e) => format!("{e} {now_says}"),
                    None => now_says,
                });
            });
        })
    };
    {
        let show = show.clone();
        list.connect_selected_notify(move |list| {
            if busy.get() { return; }
            let want = list.selected() as usize;
            list.set_sensitive(false);
            let show = show.clone();
            glib::spawn_future_local(async move {
                let done = gio::spawn_blocking(move || choose("nizho-typing", want)).await
                    .unwrap_or_else(|_| Err(ERROR_TEXT.into()));
                // Read back either way: after a failure the list returns to the real value.
                show(done.err());
            });
        });
    }
    {
        let show = show.clone();
        row.connect_map(move |_| show(None));
    }
    show(None);
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("nizho-typing-ui-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(p.join("fcitx5")).unwrap();
            std::fs::create_dir_all(p.join("nizho")).unwrap();
            Dir(p)
        }
        fn write(&self, f: &str, text: &str) { std::fs::write(self.0.join(f), text).unwrap(); }
    }
    impl Drop for Dir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn profile(m: &str) -> String {
        format!("[Groups/0]\nName=Default\nDefaultIM={m}\n\n[Groups/0/Items/0]\nName=keyboard-us\n")
    }

    #[test]
    fn the_five_choices_match_the_helper() {
        let tool = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../system/nizho-typing")).unwrap();
        for i in 1..5 {
            let line = tool.lines().find(|l| l.trim_start().starts_with(&format!("{})", ARGS[i]))).unwrap();
            assert!(line.contains(&format!("method={} ;;", METHODS[i])), "{line}");
        }
        assert!(tool.contains(&format!("starter={STARTER}")));
    }

    #[test]
    fn the_choice_is_read_from_what_the_helper_writes() {
        let d = Dir::new("read");
        assert_eq!(chosen(&d.0), 0, "nothing written");
        d.write("fcitx5/profile", &profile("m17n_ta_tamil99"));
        assert_eq!(chosen(&d.0), 0, "a profile alone does not start fcitx5");
        d.write("kwinrc", &format!("[Wayland]\nInputMethod={STARTER}\n"));
        assert_eq!(chosen(&d.0), 2);
        d.write("kwinrc", "[Wayland]\nInputMethod=/usr/share/applications/other.desktop\n");
        assert_eq!(chosen(&d.0), 0, "someone else's input method");
    }

    #[test]
    fn a_choice_waiting_for_sign_in_wins_over_a_rewritten_profile() {
        let d = Dir::new("next");
        d.write("kwinrc", &format!("[Wayland]\nInputMethod={STARTER}\n"));
        d.write("fcitx5/profile", &profile("m17n_ta_nizho"));
        d.write("nizho/typing-next", "hi-sound\n");
        assert_eq!(chosen(&d.0), 3);
        d.write("nizho/typing-next", "nonsense\n");
        assert_eq!(chosen(&d.0), 1);
    }

    #[test]
    fn an_input_method_set_elsewhere_is_said() {
        let d = Dir::new("other");
        assert!(!other(&d.0), "nothing written");
        d.write("kwinrc", "[Wayland]\nInputMethod=\n");
        assert!(!other(&d.0), "the on-screen keyboard turned off");
        d.write("kwinrc", "[Wayland]\nInputMethod[$e]=/usr/share/applications/org.kde.plasma.keyboard.desktop\n");
        assert!(other(&d.0));
        d.write("kwinrc", &format!("[Wayland]\nInputMethod[$e]={STARTER}\n"));
        d.write("fcitx5/profile", &profile("mozc"));
        assert!(other(&d.0), "fcitx5 with someone else's method");
        d.write("fcitx5/profile", &profile("m17n_ta_nizho"));
        assert!(!other(&d.0));
        assert_eq!(chosen(&d.0), 1);
        d.write("kwinrc", "[Wayland]\nInputMethod=/x.desktop\n");
        d.write("nizho/typing-next", "hi-sound\n");
        assert!(!other(&d.0), "a choice made here is waiting");
    }

    #[test]
    fn a_failed_or_missing_tool_is_reported() {
        assert_eq!(choose("/bin/true", 1), Ok(()));
        assert_eq!(choose("/bin/false", 1), Err(ERROR_TEXT.to_string()));
        assert_eq!(choose("/nonexistent/nizho-typing", 1), Err(ERROR_TEXT.to_string()));
        assert_eq!(choose("/bin/true", 9), Err(ERROR_TEXT.to_string()));
    }

    #[test]
    fn captions_are_the_approved_words() {
        assert_eq!(caption(0, 0), "Type in Tamil or Hindi as well as your usual keyboard. Starts the next time you sign in.");
        assert_eq!(caption(0, 1), "Starts the next time you sign in. After that, Windows key + Space switches to Tamil and back.");
        assert_eq!(caption(1, 1), "Windows key + Space switches to Tamil and back. Each app starts in your normal keyboard.");
        assert_eq!(caption(1, 0), "Tamil still works until the next time you sign in.");
        assert_eq!(caption(1, 3), "Hindi by sound starts the next time you sign in. Tamil by sound works until then.");
    }
}
