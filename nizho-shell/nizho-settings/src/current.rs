//! What is set now, at the end of a row that opens one of Plasma's own pages: the language, the time zone, the
//! account, the browser, when the screen locks, the keyboard, the font. Each is read away from the window's thread when its
//! row comes on screen and again when the window comes back to the front. What cannot be read, or has no plain
//! name, leaves the row without a value.

use std::cell::RefCell;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use gtk4::prelude::*;
use gtk4::{gio, glib};

use crate::parts::{show_value, value_place};
use crate::{saver_times, typing};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    Language,
    TimeZone,
    Account,
    Browser,
    ScreenLock,
    Keyboard,
    Font,
}

impl What {
    /// The value shown beside the row that opens this Plasma page.
    pub fn of(module: &str) -> Option<What> {
        Some(match module {
            "kcm_regionandlang" => What::Language,
            "kcm_clock" => What::TimeZone,
            "kcm_users" => What::Account,
            "kcm_componentchooser" => What::Browser,
            "kcm_screenlocker" => What::ScreenLock,
            "kcm_keyboard" => What::Keyboard,
            "kcm_fonts" => What::Font,
            _ => return None,
        })
    }

    /// Reads files and asks other programs, so never on the window's thread.
    fn read(self) -> Option<String> {
        let conf = conf_dir();
        let said = match self {
            What::Language => {
                let own = std::fs::read_to_string(conf.join("plasma-localerc")).unwrap_or_default();
                language(&own, &std::env::var("LANG").unwrap_or_default())
            }
            What::TimeZone => time_zone(Path::new("/etc/localtime")),
            What::Account => {
                let uid = std::fs::metadata("/proc/self").ok()?.uid().to_string();
                account(&printed(Command::new("timeout").args(["5", "getent", "passwd", &uid]))?)
            }
            What::Browser => browser(&conf),
            What::ScreenLock => saver_times::Kde::user().locks_after().map(lock),
            What::Keyboard => {
                let own = std::fs::read_to_string(conf.join("kxkbrc")).ok()?;
                keyboard(&own, &std::fs::read_to_string("/usr/share/X11/xkb/rules/evdev.lst").ok()?)
            }
            What::Font => font(&std::fs::read_to_string(conf.join("kdeglobals")).ok()?),
        }?;
        let said = nizho_shell_common::plain_text(&said).trim().to_string();
        (!said.is_empty()).then_some(said)
    }
}

fn conf_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| glib::home_dir().join(".config"))
}

fn printed(command: &mut Command) -> Option<String> {
    let out = command.stdin(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

const LANGUAGES: [(&str, &str); 26] = [
    ("en", "English"), ("ta", "Tamil"), ("hi", "Hindi"), ("de", "German"), ("fr", "French"), ("es", "Spanish"), ("pt", "Portuguese"),
    ("it", "Italian"), ("nl", "Dutch"), ("pl", "Polish"), ("ru", "Russian"), ("ja", "Japanese"), ("ko", "Korean"), ("zh", "Chinese"),
    ("te", "Telugu"), ("kn", "Kannada"), ("ml", "Malayalam"), ("mr", "Marathi"), ("bn", "Bengali"), ("gu", "Gujarati"), ("pa", "Punjabi"),
    ("or", "Odia"), ("as", "Assamese"), ("ur", "Urdu"), ("uk", "Ukrainian"), ("tr", "Turkish"),
];
const PLACES: [(&str, &str); 26] = [
    ("IN", "India"), ("US", "United States"), ("GB", "United Kingdom"), ("DE", "Germany"), ("AT", "Austria"), ("CH", "Switzerland"),
    ("FR", "France"), ("BE", "Belgium"), ("CA", "Canada"), ("ES", "Spain"), ("MX", "Mexico"), ("BR", "Brazil"), ("PT", "Portugal"),
    ("IT", "Italy"), ("NL", "Netherlands"), ("PL", "Poland"), ("RU", "Russia"), ("JP", "Japan"), ("KR", "South Korea"), ("CN", "China"),
    ("LK", "Sri Lanka"), ("SG", "Singapore"), ("AU", "Australia"), ("IE", "Ireland"), ("UA", "Ukraine"), ("TR", "T\u{fc}rkiye"),
];

/// "English (India)". `own` is Plasma's plasma-localerc: the desktop's language, first of a list, and the region.
/// What Plasma does not set comes from the session's LANG. A code without a name here gives nothing.
fn language(own: &str, session: &str) -> Option<String> {
    let set = |group: &str, key: &str| typing::ini(own, group, key).filter(|v| !v.is_empty());
    let region = set("Formats", "LANG").unwrap_or(session);
    let speaks = set("Translations", "LANGUAGE").and_then(|l| l.split(':').next()).unwrap_or(region);
    let split = |code: &str| {
        let code = code.split(['.', '@']).next().unwrap_or_default().to_string();
        let (language, place) = code.split_once('_').unwrap_or((&code, ""));
        (language.to_string(), place.to_string())
    };
    let name = |list: &[(&str, &str)], code: &str| list.iter().find(|n| n.0 == code).map(|n| n.1.to_string());
    let language = name(&LANGUAGES, &split(speaks).0)?;
    Some(format!("{language} ({})", name(&PLACES, &split(region).1)?))
}

/// The zone the system's clock is set to.
pub fn time_zone(link: &Path) -> Option<String> {
    let to = std::fs::read_link(link).ok()?;
    to.to_str()?.split_once("zoneinfo/").map(|(_, zone)| zone.to_string()).filter(|z| !z.is_empty())
}

/// The person's name in the account, or the account's own when none was given. Read from the system each time:
/// the name GLib keeps is the one from when Settings started.
fn account(line: &str) -> Option<String> {
    let mut fields = line.trim_end().split(':');
    let user = fields.next()?;
    let name = fields.nth(3)?.split(',').next()?.trim();
    Some(if name.is_empty() { user } else { name }.to_string())
}

/// KDE's own setting for links wins over the one all desktops share.
fn browser(conf: &Path) -> Option<String> {
    let kde = std::fs::read_to_string(conf.join("kdeglobals")).unwrap_or_default();
    let app = match typing::ini(&kde, "General", "BrowserApplication").filter(|v| !v.is_empty()) {
        // A command somebody typed has no name to show.
        Some(own) => gio::DesktopAppInfo::new(&format!("{}.desktop", own.trim_end_matches(".desktop"))).map(|a| a.upcast())?,
        None => gio::AppInfo::default_for_type("x-scheme-handler/https", false)?,
    };
    Some(format!("Browser: {}", app.display_name()))
}

fn lock(minutes: Option<f64>) -> String {
    match minutes {
        None => "Off".into(),
        Some(m) if m < 1.0 => format!("After {} s", (m * 60.0).round()),
        Some(m) => format!("After {} min", (m * 10.0).round() / 10.0),
    }
}

/// "Inter, 10 pt", from the way Qt writes a font: name, size and more, with commas.
fn font(globals: &str) -> Option<String> {
    let mut parts = typing::ini(globals, "General", "font")?.split(',').map(str::trim);
    let (name, size) = (parts.next().filter(|n| !n.is_empty())?, parts.next()?);
    size.parse::<f64>().ok().filter(|s| *s > 0.0).map(|_| format!("{name}, {size} pt"))
}

/// The layouts set in Plasma, by the names in the system's own list. A keyboard that Plasma was not told about
/// is not guessed at.
fn keyboard(own: &str, names: &str) -> Option<String> {
    let set = |key: &str| typing::ini(own, "Layout", key).unwrap_or_default();
    if set("Use") != "true" {
        return None;
    }
    let variants: Vec<&str> = set("VariantList").split(',').collect();
    let said: Option<Vec<String>> = set("LayoutList").split(',').enumerate().map(|(i, layout)| {
        layout_name(names, layout.trim(), variants.get(i).map_or("", |v| v.trim()))
    }).collect();
    said.map(|names| names.join(", "))
}

/// From evdev.lst: `  us  English (US)` under "! layout", `  eng  in: English (India, with rupee)` under "! variant".
fn layout_name(list: &str, layout: &str, variant: &str) -> Option<String> {
    let section = if variant.is_empty() { "! layout" } else { "! variant" };
    let lines = list.lines().skip_while(|l| l.trim() != section).skip(1).take_while(|l| !l.starts_with('!'));
    lines.filter_map(|l| l.trim().split_once(char::is_whitespace)).find_map(|(code, name)| {
        let name = name.trim();
        if variant.is_empty() {
            (code == layout).then_some(name)
        } else {
            name.split_once(':').filter(|(of, _)| code == variant && *of == layout).map(|(_, name)| name.trim())
        }
    }).map(str::to_string)
}

thread_local! {
    /// What was read last, so that a page drawn again does not start empty.
    static KNOWN: RefCell<HashMap<What, String>> = RefCell::default();
}

/// The value as it stands at the end of a row. It fills in by itself. `row` names the row that is spoken.
pub fn label(what: What, row: &'static str) -> gtk4::Box {
    let (place, label) = value_place();
    show_value(&label, row, KNOWN.with_borrow(|k| k.get(&what).cloned()));
    let weak = label.downgrade();
    let ask = move || {
        let label = weak.clone();
        glib::spawn_future_local(async move {
            let read = gio::spawn_blocking(move || what.read()).await.ok().flatten();
            KNOWN.with_borrow_mut(|k| match &read {
                Some(value) => k.insert(what, value.clone()),
                None => k.remove(&what),
            });
            if let Some(label) = label.upgrade() {
                show_value(&label, row, read);
            }
        });
    };
    // Again after a visit to System Settings, where the value is changed.
    let watched: RefCell<Option<(glib::WeakRef<gtk4::Window>, glib::SignalHandlerId)>> = RefCell::default();
    let watched = std::rc::Rc::new(watched);
    let kept = watched.clone();
    place.connect_map(move |place| {
        ask();
        let Some(window) = place.root().and_downcast::<gtk4::Window>() else { return };
        let ask = ask.clone();
        let id = window.connect_is_active_notify(move |window| {
            if window.is_active() {
                ask();
            }
        });
        kept.replace(Some((window.downgrade(), id)));
    });
    place.connect_unmap(move |_| {
        if let Some((window, id)) = watched.take() {
            if let Some(window) = window.upgrade() {
                window.disconnect(id);
            }
        }
    });
    place
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts;

    #[test]
    fn the_font_is_told_with_its_size_only_when_both_are_there() {
        assert_eq!(font("[General]\nfont=Inter,10,-1,5,50,0,0,0,0,0\n").as_deref(), Some("Inter, 10 pt"));
        assert_eq!(font("[General]\nfont=Noto Sans,12.5,-1,5,400\n").as_deref(), Some("Noto Sans, 12.5 pt"));
        for text in ["", "[General]\n", "[General]\nfont=Inter\n", "[General]\nfont=,10\n", "[General]\nfont=Inter,-1,14\n", "[Other]\nfont=Inter,10\n"] {
            assert_eq!(font(text), None, "{text}");
        }
    }

    #[test]
    fn the_language_is_named_and_a_code_nobody_named_shows_nothing() {
        let own = "[Formats]\nLANG=en_IN.UTF-8\n\n[Translations]\nLANGUAGE=en_US:ta\n";
        assert_eq!(language(own, "de_DE.UTF-8").as_deref(), Some("English (India)"));
        assert_eq!(language("[Translations]\nLANGUAGE=ta:en_US\n", "en_IN.UTF-8").as_deref(), Some("Tamil (India)"));
        assert_eq!(language("", "pt_BR.UTF-8").as_deref(), Some("Portuguese (Brazil)"));
        for session in ["", "C.UTF-8", "POSIX", "xx_IN.UTF-8", "en_ZZ.UTF-8", "en"] {
            assert_eq!(language("", session), None, "{session}");
        }
    }

    #[test]
    fn the_time_zone_is_the_one_the_clock_uses() {
        let dir = std::env::temp_dir().join(format!("nizho-zone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let link = dir.join("localtime");
        let _ = std::fs::remove_file(&link);
        assert_eq!(time_zone(&link), None);
        std::os::unix::fs::symlink("../usr/share/zoneinfo/Asia/Kolkata", &link).unwrap();
        assert_eq!(time_zone(&link).as_deref(), Some("Asia/Kolkata"));
        std::fs::remove_file(&link).unwrap();
        // A copy of the zone's file has no name.
        std::fs::write(&link, b"TZif2").unwrap();
        assert_eq!(time_zone(&link), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_account_shows_the_persons_name_or_the_accounts() {
        assert_eq!(account("asha:x:1000:1000:Asha,,,:/home/asha:/bin/bash\n").as_deref(), Some("Asha"));
        assert_eq!(account("asha:x:1000:1000::/home/asha:/bin/bash\n").as_deref(), Some("asha"));
        assert_eq!(account("k:x:1:1:\u{0b95}\u{0bc1}\u{0bb1}\u{0bbf}\u{0b9e}\u{0bcd}\u{0b9a}\u{0bbf}:/:/").as_deref(), Some("\u{0b95}\u{0bc1}\u{0bb1}\u{0bbf}\u{0b9e}\u{0bcd}\u{0b9a}\u{0bbf}"));
        assert_eq!(account(""), None);
    }

    #[test]
    fn the_lock_time_is_said_in_minutes() {
        assert_eq!([lock(Some(5.0)), lock(Some(1.0)), lock(Some(0.5)), lock(Some(2.5)), lock(None)], ["After 5 min", "After 1 min", "After 30 s", "After 2.5 min", "Off"]);
    }

    #[test]
    fn the_keyboard_has_the_names_of_the_systems_list_or_none() {
        let names = "! model\n  pc105 Generic\n\n! layout\n  us              English (US)\n  in              Indian\n  de              German\n\n! variant\n  eng             in: English (India, with rupee)\n  tam             in: Tamil (InScript)\n  nodeadkeys      de: German (no dead keys)\n\n! option\n  grp  Switching\n";
        let own = |layouts: &str, variants: &str| format!("[Layout]\nUse=true\nLayoutList={layouts}\nVariantList={variants}\n");
        assert_eq!(keyboard(&own("in", "eng"), names).as_deref(), Some("English (India, with rupee)"));
        assert_eq!(keyboard(&own("us,de", ",nodeadkeys"), names).as_deref(), Some("English (US), German (no dead keys)"));
        assert_eq!(keyboard(&own("us,de", ""), names).as_deref(), Some("English (US), German"));
        // One without a name would make the list wrong.
        assert_eq!(keyboard(&own("us,zz", ""), names), None);
        assert_eq!(keyboard(&own("", ""), names), None);
        assert_eq!(keyboard("[Layout]\nUse=false\nLayoutList=us\n", names), None);
        assert_eq!(keyboard("", names), None);
    }

    fn settle() {
        let context = glib::MainContext::default();
        for _ in 0..300 {
            context.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_value_comes_by_itself_and_a_long_one_leaves_the_title_whole() {
        let Some(zone) = time_zone(Path::new("/etc/localtime")) else { return };
        libadwaita::init().expect("GTK display");
        parts::install_css();
        KNOWN.with_borrow_mut(HashMap::clear);
        let row = |place: &gtk4::Box, title: &str| {
            let (line, words) = parts::words_and_end(title, "", Some(place.upcast_ref()));
            (parts::row_opens(line, 26, title, title, || {}), words)
        };
        let asked = label(What::TimeZone, "Date and time zone");
        let (long, held) = value_place();
        show_value(&held, "Users and password", Some("A name that goes on and on ".repeat(12)));
        let (first, _) = row(&asked, "Date and time zone");
        let (second, title) = row(&long, "Users and password");
        let page = parts::settings("Accounts", vec![first, second]);
        let window = gtk4::Window::builder().default_width(420).default_height(200).child(&page).build();
        window.present();
        settle();
        // An empty label is not on screen, so what asks for its value must be: it once stayed empty for ever.
        let said = asked.first_child().and_downcast::<gtk4::Label>().unwrap();
        assert_eq!((said.text().as_str(), said.is_mapped()), (zone.as_str(), true));
        let title = title.first_child().and_downcast::<gtk4::Label>().unwrap();
        assert_eq!(title.layout().line_count(), 1, "the title keeps its line");
        assert!(held.layout().is_ellipsized() && page.width() <= 420, "{}", page.width());
        window.destroy();
    }
}
