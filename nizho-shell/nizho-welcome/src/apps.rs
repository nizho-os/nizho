//! The apps the window offers, what is picked, the words about them and the sizes of the parts.
//! Nothing here touches the screen.

use nizho_perms::reach;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    /// A few words under the name.
    pub purpose: String,
    /// The first sentence about the app.
    pub about: String,
    /// One more line under the first sentence, for the apps that need it.
    pub note: Option<String>,
    /// The picture that ships with Nizho; None when the app has none.
    pub icon: Option<PathBuf>,
}

/// Pictures with no empty margin of their own look larger, so they are drawn smaller.
pub fn icon_size(id: &str) -> i32 {
    if matches!(id, "org.keepassxc.KeePassXC" | "org.audacityteam.Audacity") { 52 } else { 56 }
}

fn first_sentence(about: &str) -> String {
    let end = about.find(". ").map_or(about.len(), |i| i + 1);
    about[..end].to_string()
}

/// The list from the first data folder that has one.
pub fn load(dirs: &[PathBuf]) -> Option<Vec<App>> {
    dirs.iter().find_map(|d| load_from(&d.join("nizho")))
}

fn load_from(dir: &Path) -> Option<Vec<App>> {
    let read = |name: &str| serde_json::from_str::<Vec<serde_json::Value>>(&std::fs::read_to_string(dir.join(name)).ok()?).ok();
    let (first, all) = (read("first-apps.json")?, read("apps.json")?);
    let apps: Vec<App> = first.iter().filter_map(|row| {
        let id = row["id"].as_str()?;
        let listed = all.iter().find(|a| a["id"].as_str() == Some(id))?;
        let icon = row["icon"].as_str().filter(|i| !i.is_empty()).map(|i| dir.join("first-apps-icons").join(i));
        Some(App {
            id: id.into(),
            name: listed["name"].as_str()?.into(),
            purpose: row["purpose"].as_str()?.into(),
            about: first_sentence(listed["about"].as_str()?),
            note: row["note"].as_str().map(str::to_string),
            icon,
        })
    }).collect();
    (!apps.is_empty()).then_some(apps)
}

/// The folders Flatpak installs into: this account's (under `data_home`) and the computer's.
pub fn flatpak_folders(data_home: &Path) -> [PathBuf; 2] {
    [data_home.join("flatpak"), PathBuf::from("/var/lib/flatpak")]
}

/// An installed app has a `current` link in one of the folders. Only looked at, nothing is run.
pub fn installed(id: &str, folders: &[PathBuf]) -> bool {
    folders.iter().any(|f| f.join("app").join(id).join("current").exists())
}

/// What is picked, in the order it was picked.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Picks(Vec<usize>);

impl Picks {
    pub fn set(&mut self, app: usize, picked: bool) {
        self.0.retain(|&a| a != app);
        if picked {
            self.0.push(app);
        }
    }
    /// The app the lower part is about: the one picked last.
    pub fn shown(&self) -> Option<usize> {
        self.0.last().copied()
    }
    pub fn all(&self) -> &[usize] {
        &self.0
    }
}

/// What is known about the size of the picks.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Size {
    /// Nothing is picked.
    #[default]
    Nothing,
    Looking,
    Known { total: u64, apps: u64 },
    /// The picks do not fit: what they need with Flatpak's own reserve, and what is free.
    Full { need: u64, free: u64 },
    /// Flathub could not be reached.
    NoAnswer,
    Unknown,
}

/// Flatpak keeps this much free and installs nothing past it.
const RESERVE: u64 = 500_000_000;

/// The `NIZHO-SIZE <total> <apps>` and `NIZHO-DISK <needed> <free>` lines of `nizho size`.
pub fn read_size(out: &str) -> Size {
    let two = |tag: &str| {
        let line = out.lines().find_map(|l| l.strip_prefix(tag));
        let mut numbers = line.unwrap_or("").split_whitespace().map(|n| n.parse::<u64>());
        match (numbers.next(), numbers.next()) {
            (Some(Ok(a)), Some(Ok(b))) => Some((a, b)),
            _ => None,
        }
    };
    let Some((total, apps)) = two("NIZHO-SIZE ") else { return Size::Unknown };
    match two("NIZHO-DISK ") {
        Some((needed, free)) if needed > 0 && needed.saturating_add(RESERVE) > free => {
            Size::Full { need: needed.saturating_add(RESERVE), free }
        }
        _ => Size::Known { total, apps },
    }
}

/// Whole MB below 1 GB, then one decimal; 1 MB is 1,000,000 bytes, and something is never "0 MB".
pub fn bytes_words(bytes: u64) -> String {
    let mb = (bytes + 500_000) / 1_000_000;
    if mb >= 1000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{} MB", mb.max(1))
    }
}

/// As `bytes_words`, but never less than it is (`up`) or never more: what is needed and what is
/// free must not read as if the apps fitted.
fn bound_words(bytes: u64, up: bool) -> String {
    let unit = if bytes >= 1_000_000_000 { 100_000_000 } else { 1_000_000 };
    let n = if up { bytes.div_ceil(unit) } else { bytes / unit };
    if unit == 1_000_000 { format!("{n} MB") } else { format!("{}.{} GB", n / 10, n % 10) }
}

pub const NO_PASSWORD: &str = "For your account only. No password needed.";
pub const PARTS_HERE: &str = "The parts they share with other apps are here.";
pub const TAKE_ROOM: &str = "Apps take more room once they are installed.";
pub const ALL_HERE: &str = "All twelve are on this computer.";
pub const HAVE: &str = "Installed";
pub const NO_ANSWER: [&str; 2] = ["The app store, Flathub, did not answer.",
    "Nothing was installed. Your picks are kept. Try again now or in a few minutes."];
pub const START_FAILED: &str = "Couldn't start installing. Try again.";
pub const UNREAD_LIST: &str = "The list of apps could not be read.";
pub const PICK_FIRST: &str = "Click an app to pick it. Then you see what it does and what it can reach.";
pub const LOOKING_REACH: &str = "Looking up what it can reach";
pub const FROM_FLATHUB: &str = "Apps come from Flathub, an app store for Linux";

/// The two lines at the foot.
pub fn foot_words(size: Size) -> (String, String) {
    let (first, second) = match size {
        Size::Nothing => (FROM_FLATHUB.to_string(), None),
        Size::Looking => ("Looking up the size".to_string(), None),
        Size::Unknown | Size::NoAnswer => ("Size not known".to_string(), None),
        Size::Full { need, free } => {
            (format!("{} needed, {} free", bound_words(need, true), bound_words(free, false)), Some(TAKE_ROOM.to_string()))
        }
        Size::Known { total: 0, .. } => ("Nothing to download".to_string(), None),
        Size::Known { total, apps } => {
            let shared = total.saturating_sub(apps);
            (format!("{} to download from Flathub", bytes_words(total)),
             Some(if shared > 0 {
                 format!("Includes {} of parts that other apps can use too.", bytes_words(shared))
             } else {
                 PARTS_HERE.to_string()
             }))
        }
    };
    (first, second.unwrap_or_else(|| NO_PASSWORD.to_string()))
}

/// The first line about picks that do not fit.
pub fn full_head(picked: usize) -> String {
    match picked {
        1 => "There is not enough space for this app.".into(),
        n => format!("There is not enough space for these {n} apps."),
    }
}

/// The window's own button: its words, and whether it can be pressed. `read`: what every pick can
/// reach has been read, or could not be. It closes the window when there is nothing left to pick.
pub fn main_button(size: Size, picked: usize, read: bool, all_here: bool, starting: bool) -> (String, bool) {
    if all_here {
        return ("Close".into(), true);
    }
    let words = if size == Size::NoAnswer { "Try again".into() } else { button_words(picked) };
    // Never when the picks do not fit.
    (words, picked > 0 && read && !starting && !matches!(size, Size::Full { .. }))
}

/// What to do about picks that do not fit: the words before and after the link to Files.
pub fn full_advice(picked: usize) -> [&'static str; 2] {
    match picked {
        1 => ["Make room in ", " and come back, or pick another app."],
        _ => ["Pick fewer, or make room in ", " and come back."],
    }
}

pub fn button_words(picked: usize) -> String {
    match picked {
        0 => "Install".into(),
        1 => "Install 1 app".into(),
        n => format!("Install {n} apps"),
    }
}

const OUTSIDE: &str = "can run programs outside its sandbox";

/// The last line of the list, for permissions `reach` has no word for: one line, however many they are.
pub const UNNAMED: &str = "things that have no plain name here";

/// The line about what an app can reach.
#[derive(Debug, Clone, PartialEq)]
pub enum Reach {
    /// A sentence alone, when there is nothing to list.
    Sentence(&'static str),
    /// `words` stand on the line, `left` in the list that "N more" opens.
    Words { outside: bool, words: Vec<&'static str>, left: Vec<&'static str>, sometimes: Vec<&'static str> },
}

/// `None` is a permission text that could not be read.
pub fn reach_of(permissions: Option<&str>) -> Reach {
    match reach::widest(permissions) {
        Err(sentence) => Reach::Sentence(sentence),
        Ok((mut words, unnamed)) => {
            let mut left = words.split_off(words.len().min(3));
            if unnamed {
                left.push(UNNAMED);
            }
            let outside = words.contains(&OUTSIDE);
            words.retain(|&w| w != OUTSIDE);
            Reach::Words { outside, words, left, sometimes: permissions.map(reach::sometimes).unwrap_or_default() }
        }
    }
}

/// The words before the list and a word in it, with `nizho`'s mark on what is granted only under a condition.
pub fn lead_said(outside: bool, words: usize, sometimes: &[&str]) -> String {
    let lead = reach_lead(outside, words);
    if outside && sometimes.contains(&OUTSIDE) {
        return lead.replacen("sandbox", &format!("sandbox {}", reach::SOMETIMES), 1);
    }
    lead.to_string()
}

pub fn word_said(word: &str, sometimes: &[&str]) -> String {
    if sometimes.contains(&word) {
        return format!("{} {}", reach_word(word), reach::SOMETIMES);
    }
    reach_word(word).to_string()
}

/// What stands before the words; `words` is how many are shown after it.
pub fn reach_lead(outside: bool, words: usize) -> &'static str {
    match (outside, words) {
        (false, _) => "It can reach",
        (true, 0) => "It can run programs outside its sandbox",
        (true, _) => "It can run programs outside its sandbox and reach",
    }
}

pub fn reach_word(word: &str) -> &str {
    if word == "internet" { "the internet" } else { word }
}

pub fn reach_icon(word: &str) -> &'static str {
    match word {
        "all files" | "all home folders" | "home folder" | "Documents folder" | "Downloads folder" | "Pictures folder"
        | "Music folder" | "Videos folder" | "Desktop folder" | "other files" => "nizho-folder-simple-symbolic",
        "internet" => "nizho-globe-simple-symbolic",
        "sound and microphone" => "nizho-microphone-symbolic",
        UNNAMED => "nizho-dots-three-symbolic",
        "system services" | "system files" => "nizho-gear-six-symbolic",
        _ => "nizho-devices-symbolic",
    }
}

/// Every length at text scale `f`: `g` at normal text, `l` at 125 %, and on in the same steps.
pub fn len(f: f64, g: i32, l: i32) -> i32 {
    (g as f64 + (l - g) as f64 * 4.0 * (f - 1.0)).round() as i32
}

pub fn window_width(f: f64, columns: i32) -> i32 {
    2 * 40 + columns * len(f, 116, 140) - (len(f, 116, 140) - len(f, 108, 132))
}

/// Twelve divides by each of these, so no row has a hole.
pub fn columns(f: f64, screen_width: i32) -> i32 {
    [6, 4, 3].into_iter().find(|&c| window_width(f, c) <= screen_width - 16).unwrap_or(2)
}

/// Where the arrows go from tile `at`; they stop at the edges.
pub fn step(at: usize, apps: usize, columns: usize, dx: i32, dy: i32) -> usize {
    let (col, to) = ((at % columns) as i32 + dx, at as i32 + dx + dy * columns as i32);
    if col < 0 || col >= columns as i32 || to < 0 || to >= apps as i32 { at } else { to as usize }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped() -> Vec<App> {
        let dir = std::env::temp_dir().join(format!("nizho-first-apps-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(dir.join("nizho")).unwrap();
        for name in ["first-apps.json", "apps.json"] {
            std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps").join(name), dir.join("nizho").join(name)).unwrap();
        }
        let apps = load(std::slice::from_ref(&dir)).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        apps
    }

    #[test]
    fn the_twelve_shipped_apps_are_read_with_one_sentence_each() {
        let apps = shipped();
        assert_eq!(apps.len(), 12);
        assert_eq!((apps[0].name.as_str(), apps[0].purpose.as_str()), ("VLC", "Video and music"));
        for a in &apps {
            assert!(a.about.ends_with('.') && !a.about.contains(". "), "{}: {}", a.id, a.about);
            assert!(a.icon.as_ref().is_some_and(|i| i.to_string_lossy().contains("/nizho/first-apps-icons/")), "{}", a.id);
        }
        let noted: Vec<_> = apps.iter().filter_map(|a| a.note.as_deref().map(|n| (a.id.as_str(), n))).collect();
        assert_eq!(noted, [("com.vscodium.codium", "For Node, Python or Rust: Settings, Developer tools.")]);
        assert_eq!(first_sentence("Vector drawing. Used in place of another."), "Vector drawing.");
        assert_eq!(load(&[PathBuf::from("/nowhere")]), None);
    }

    #[test]
    fn a_list_that_cannot_be_read_is_none_and_not_a_crash() {
        let dir = std::env::temp_dir().join(format!("nizho-first-apps-bad-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("nizho")).unwrap();
        for (first, all) in [("[", "[]"), ("[]", "[]"), ("{}", "[]"), (r#"[{"id":"a","purpose":"b","icon":""}]"#, "[]")] {
            std::fs::write(dir.join("nizho/first-apps.json"), first).unwrap();
            std::fs::write(dir.join("nizho/apps.json"), all).unwrap();
            assert_eq!(load(std::slice::from_ref(&dir)), None, "{first}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_lower_part_shows_the_app_picked_last() {
        let mut picks = Picks::default();
        assert_eq!(picks.shown(), None);
        picks.set(2, true);
        picks.set(5, true);
        picks.set(0, true);
        assert_eq!((picks.shown(), picks.all()), (Some(0), &[2, 5, 0][..]));
        picks.set(0, false);
        assert_eq!(picks.shown(), Some(5));
        picks.set(2, false);
        assert_eq!(picks.shown(), Some(5));
        picks.set(5, false);
        assert_eq!(picks.shown(), None);
    }

    #[test]
    fn the_words_at_the_foot_for_every_state() {
        let both = |s| foot_words(s);
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(both(Size::Nothing), pair("Apps come from Flathub, an app store for Linux", NO_PASSWORD));
        assert_eq!(both(Size::Looking), pair("Looking up the size", NO_PASSWORD));
        assert_eq!(both(Size::Unknown), pair("Size not known", NO_PASSWORD));
        assert_eq!(both(Size::Known { total: 874_000_000, apps: 122_000_000 }),
                   pair("874 MB to download from Flathub", "Includes 752 MB of parts that other apps can use too."));
        assert_eq!(both(Size::Known { total: 19_000_000, apps: 19_000_000 }),
                   pair("19 MB to download from Flathub", "The parts they share with other apps are here."));
        assert_eq!(both(Size::NoAnswer), pair("Size not known", NO_PASSWORD));
        assert_eq!(both(Size::Full { need: 2_910_000_000, free: 2_290_000_000 }),
                   pair("3.0 GB needed, 2.2 GB free", "Apps take more room once they are installed."));
        assert_eq!(both(Size::Known { total: 0, apps: 0 }), pair("Nothing to download", NO_PASSWORD));
        assert_eq!([0, 1, 3].map(button_words), ["Install", "Install 1 app", "Install 3 apps"].map(String::from));
    }

    #[test]
    fn sizes_are_rounded_as_said() {
        for (bytes, words) in [(1, "1 MB"), (400_000, "1 MB"), (1_499_999, "1 MB"), (1_500_000, "2 MB"), (999_400_000, "999 MB"),
                               (999_600_000, "1.0 GB"), (1_000_000_000, "1.0 GB"), (2_149_000_000, "2.1 GB")] {
            assert_eq!(bytes_words(bytes), words, "{bytes}");
        }
        assert_eq!(read_size("noise\nNIZHO-SIZE 874000000 122000000\nNIZHO-DISK 1 2000000000\n"), Size::Known { total: 874_000_000, apps: 122_000_000 });
        for bad in ["", "NIZHO-SIZE 1", "NIZHO-SIZE a b", "NIZHO-DISK 1 2"] {
            assert_eq!(read_size(bad), Size::Unknown, "{bad:?}");
        }
    }

    #[test]
    fn picks_that_do_not_fit_are_said_as_not_fitting() {
        let read = |needed: u64, free: u64| read_size(&format!("NIZHO-SIZE 9 9\nNIZHO-DISK {needed} {free}\n"));
        let fits = Size::Known { total: 9, apps: 9 };
        // Flatpak keeps 500 MB free.
        assert_eq!(read(1_000_000_000, 1_500_000_000), fits);
        assert_eq!(read(1_000_000_000, 1_499_999_999), Size::Full { need: 1_500_000_000, free: 1_499_999_999 });
        assert_eq!(read(0, 100), fits, "nothing to install needs no room");
        // Rounded apart, never to the same words.
        let Size::Full { need, free } = read(1_000_000_000, 1_499_999_999) else { panic!() };
        assert_eq!((bound_words(need, true), bound_words(free, false)), ("1.5 GB".into(), "1.4 GB".into()));
        assert_eq!((bound_words(600_000_001, true), bound_words(600_999_999, false)), ("601 MB".into(), "600 MB".into()));
        assert_eq!(full_head(3), "There is not enough space for these 3 apps.");
        assert_eq!(full_head(1), "There is not enough space for this app.");
        assert_eq!(full_advice(1).join("Files"), "Make room in Files and come back, or pick another app.");
        assert_eq!(full_advice(2).join("Files"), "Pick fewer, or make room in Files and come back.");
    }

    #[test]
    fn the_button_says_what_it_does_and_is_off_when_it_cannot() {
        let known = Size::Known { total: 1, apps: 1 };
        let full = Size::Full { need: 2, free: 1 };
        let is = |words: &str, on| (words.to_string(), on);
        assert_eq!(main_button(known, 3, true, false, false), is("Install 3 apps", true));
        assert_eq!(main_button(known, 0, true, false, false), is("Install", false));
        assert_eq!(main_button(known, 3, false, false, false), is("Install 3 apps", false));
        assert_eq!(main_button(known, 3, true, false, true), is("Install 3 apps", false));
        assert_eq!(main_button(full, 3, true, false, false), is("Install 3 apps", false));
        assert_eq!(main_button(Size::NoAnswer, 3, true, false, false), is("Try again", true));
        assert_eq!(main_button(Size::Nothing, 0, true, true, false), is("Close", true));
    }

    #[test]
    fn an_installed_app_is_one_flatpak_has_a_link_for() {
        let dir = std::env::temp_dir().join(format!("nizho-welcome-have-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let [user, system] = flatpak_folders(&dir);
        assert_eq!(system, PathBuf::from("/var/lib/flatpak"));
        std::fs::create_dir_all(user.join("app/org.a.A/x86_64/stable")).unwrap();
        std::os::unix::fs::symlink("x86_64/stable", user.join("app/org.a.A/current")).unwrap();
        // What a removed or half-made app can leave is not an installed app.
        std::fs::create_dir_all(user.join("app/org.b.B")).unwrap();
        let folders = [user];
        assert!(installed("org.a.A", &folders));
        assert!(!installed("org.b.B", &folders) && !installed("org.c.C", &folders));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_an_app_can_reach_is_said_in_words_that_read_on() {
        let text = "[Context]\nshared=network;\nsockets=pulseaudio;session-bus;\nfilesystems=host;\n";
        let marked = "[Context]\nshared=network;\nsockets=if:session-bus:x;if:pulseaudio:x;\n";
        let Reach::Words { outside, words, sometimes, .. } = reach_of(Some(marked)) else { panic!() };
        assert_eq!(lead_said(outside, words.len(), &sometimes), "It can run programs outside its sandbox (only in some sessions) and reach");
        assert_eq!(words.iter().map(|w| word_said(w, &sometimes)).collect::<Vec<_>>(), ["the internet", "sound and microphone (only in some sessions)"]);

        let Reach::Words { outside, words, left, .. } = reach_of(Some(text)) else { panic!() };
        assert!(outside);
        assert_eq!(left, ["sound and microphone"], "counted and named, not only \"more\"");
        let Reach::Words { left, .. } = reach_of(Some("[Context]\nshared=network;ipc;\n")) else { panic!() };
        assert_eq!(left, [UNNAMED]);
        let Reach::Words { left, .. } = reach_of(Some("[Context]\nshared=network;\n")) else { panic!() };
        assert!(left.is_empty());
        assert_eq!(words, ["all files", "internet"]);
        assert_eq!(reach_lead(outside, words.len()), "It can run programs outside its sandbox and reach");
        assert_eq!(reach_lead(true, 0), "It can run programs outside its sandbox");
        assert_eq!(reach_lead(false, 3), "It can reach");
        assert_eq!(reach_word("internet"), "the internet");
        assert_eq!(reach_of(None), Reach::Sentence(reach::UNREAD));
        assert_eq!(reach_of(Some("[Context]\n")), Reach::Sentence(reach::NOTHING));
    }

    #[test]
    fn every_word_for_a_grant_has_its_sign() {
        for &word in reach::WIDEST.iter().filter(|&&w| w != OUTSIDE) {
            let expected = if word.contains("file") || word.contains("folder") {
                if word == "system files" { "nizho-gear-six-symbolic" } else { "nizho-folder-simple-symbolic" }
            } else {
                match word {
                    "internet" => "nizho-globe-simple-symbolic",
                    "sound and microphone" => "nizho-microphone-symbolic",
                    "system services" => "nizho-gear-six-symbolic",
                    _ => "nizho-devices-symbolic",
                }
            };
            assert_eq!(reach_icon(word), expected, "{word}");
            let icons = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nizho-settings/icons/hicolor/scalable/actions");
            assert!(icons.join(format!("{}.svg", reach_icon(word))).is_file(), "{word}");
        }
    }

    #[test]
    fn the_window_is_no_wider_than_the_screen_at_every_text_size() {
        // screen, text scale: columns, width
        for (screen, f, cols, width) in [
            (1366, 1.0, 6, 768), (1366, 1.25, 6, 912), (1366, 1.5, 6, 1056), (1366, 2.0, 6, 1344),
            (1280, 1.0, 6, 768), (1280, 1.25, 6, 912), (1280, 1.5, 6, 1056), (1280, 2.0, 4, 920),
            (1920, 1.0, 6, 768), (1920, 1.25, 6, 912), (1920, 1.5, 6, 1056), (1920, 2.0, 6, 1344),
        ] {
            let c = columns(f, screen);
            assert_eq!((c, window_width(f, c)), (cols, width), "{screen} {f}");
        }
        assert_eq!((columns(1.0, 600), columns(1.0, 440), columns(1.0, 330)), (4, 3, 2));
    }

    #[test]
    fn the_arrows_stop_at_the_edges() {
        let go = |at, dx, dy| step(at, 12, 6, dx, dy);
        assert_eq!((go(0, -1, 0), go(0, 0, -1), go(0, 1, 0), go(0, 0, 1)), (0, 0, 1, 6));
        assert_eq!((go(5, 1, 0), go(6, -1, 0), go(11, 0, 1), go(11, 0, -1)), (5, 6, 11, 5));
        assert_eq!(step(3, 12, 4, 1, 0), 3);
    }
}
