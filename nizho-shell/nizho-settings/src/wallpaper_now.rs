//! The wallpaper that is on the desktop, read from Plasma's own settings file. A wallpaper can also be picked
//! in Plasma's own page, which does not write what Settings records, so the record alone can be wrong.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::SystemTime;

use gtk4::{gio, glib, prelude::*};

const DYNAMIC: &str = "com.github.zzag.dynamic";
const RIBBON_FILE: &str = "/usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif";
const EMERALD_FILE: &str = "/usr/share/wallpapers/Nizho-Ribbon/contents/images/emerald-waves.avif";
/// After the Ribbon's address: Emerald Waves, as nizho-wallpaper names it.
const EMERALD_MARK: &str = "#emerald";

#[derive(Clone, Debug, PartialEq)]
pub enum Now {
    /// The Ribbon that changes through the day.
    Ribbon,
    /// Emerald Waves, the picture of the dark look.
    Emerald,
    /// A picture's file, or the folder of a wallpaper package.
    Picture(String),
    /// A slide show, a plain colour or another kind.
    Other,
    /// Plasma's settings could not be read.
    Unknown,
}

thread_local! {
    /// What was set from this window, and when.
    static SET_HERE: RefCell<Option<(SystemTime, Now)>> = const { RefCell::new(None) };
}

/// Plasma writes its file some seconds after a change; until then, what was just set here counts.
pub fn set_here(now: Now) {
    SET_HERE.with(|s| s.replace(Some((SystemTime::now(), now))));
}

pub fn plasma_file() -> PathBuf {
    glib::user_config_dir().join("plasma-org.kde.plasma.desktop-appletsrc")
}

/// `recorded`: what Settings has on record and since when.
pub fn now(recorded: Option<(SystemTime, Now)>) -> Now {
    let file = plasma_file();
    let desktop = std::fs::read_to_string(&file).ok()
        .and_then(|text| Some((std::fs::metadata(&file).ok()?.modified().ok()?, on_desktop(&text))));
    newest([desktop, recorded, SET_HERE.with(|s| s.borrow().clone())])
}

/// Whether the picture on the desktop is one Nizho set, so that it changes with the look, and not one picked in
/// Plasma's own page: nizho-wallpaper notes beside it which one it set.
pub fn set_by_nizho() -> bool {
    std::fs::read_to_string(plasma_file()).is_ok_and(|text| noted(&text))
}

fn noted(text: &str) -> bool {
    match main_desktop(text) {
        Some((DYNAMIC, Some(image), note)) => note == Some(image),
        _ => false,
    }
}

/// The most recent of what is known. Of two at the same moment the first counts.
fn newest(known: [Option<(SystemTime, Now)>; 3]) -> Now {
    known.into_iter().flatten().reduce(|a, b| if b.0 > a.0 { b } else { a }).map_or(Now::Unknown, |k| k.1)
}

/// The wallpaper in plasma-org.kde.plasma.desktop-appletsrc.
fn on_desktop(text: &str) -> Now {
    let Some((plugin, image, _)) = main_desktop(text) else { return Now::Unknown };
    if plugin == DYNAMIC && image.is_some_and(|i| i.ends_with(EMERALD_MARK)) {
        return Now::Emerald;
    }
    let image = image.map(plain_path).unwrap_or_default();
    match plugin {
        DYNAMIC if image.is_empty() || image == RIBBON_FILE => Now::Ribbon,
        DYNAMIC if image == EMERALD_FILE => Now::Emerald,
        // No picture named: Plasma shows its theme's own.
        "" | "org.kde.image" if image.is_empty() => Now::Other,
        DYNAMIC | "org.kde.image" => Now::Picture(image),
        "" => Now::Unknown,
        _ => Now::Other,
    }
}

/// Of the main screen's desktop, else of the first: the wallpaper plugin, its picture and nizho-wallpaper's
/// note.
fn main_desktop(text: &str) -> Option<(&str, Option<&str>, Option<&str>)> {
    let mut group = "";
    let mut desktops: Vec<(&str, bool, &str)> = Vec::new();   // group, on the main screen, wallpaper plugin
    let (mut images, mut notes) = (std::collections::HashMap::new(), std::collections::HashMap::new());
    let mut is_desktop = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            group = line;
            is_desktop = false;
            // "[Containments][1]", not a widget or a wallpaper inside it.
            if group.starts_with("[Containments]") && group.matches('[').count() == 2 {
                desktops.push((group, false, ""));
            }
            is_desktop |= desktops.last().is_some_and(|d| d.0 == group);
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        match key {
            "lastScreen" if is_desktop => desktops.last_mut().unwrap().1 = value == "0",
            "wallpaperplugin" if is_desktop => desktops.last_mut().unwrap().2 = value,
            // A panel has a wallpaper plugin too.
            "plugin" if is_desktop && !matches!(value, "org.kde.plasma.folder" | "org.kde.desktopcontainment") => {
                desktops.pop();
                is_desktop = false;
            }
            "Image" => { images.insert(group, value); }
            "NizhoDefault" => { notes.insert(group, value); }
            _ => {}
        }
    }
    let (group, _, plugin) = *desktops.iter().find(|d| d.1).or(desktops.first())?;
    let settings = format!("{group}[Wallpaper][{plugin}][General]");
    Some((plugin, images.get(settings.as_str()).copied(), notes.get(settings.as_str()).copied()))
}

/// `file:///a/my%20picture/` as `/a/my picture`.
fn plain_path(value: &str) -> String {
    let path = if value.starts_with("file://") {
        gio::File::for_uri(value).path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    } else {
        value.to_string()
    };
    path.trim_end_matches('/').to_string()
}

/// Whether the pick of a tile is this picture. Plasma stores a wallpaper package as its folder.
pub fn is_pick(picture: &str, pick: &str) -> bool {
    pick == picture || pick.strip_prefix(picture).is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn desktop(plugin: &str, image: &str) -> String {
        format!("[ActionPlugins][0]\nRightButton;NoModifier=org.kde.contextmenu\n\n[Containments][1]\nactivityId=x\nlastScreen=0\nplugin=org.kde.plasma.folder\nwallpaperplugin={plugin}\n\n\
[Containments][1][Applets][4]\nplugin=org.kde.plasma.icon\n\n[Containments][1][Wallpaper][{plugin}][General]\n{image}\n\n\
[Containments][2]\nlastScreen=0\nplugin=org.kde.panel\nwallpaperplugin=org.kde.image\n")
    }

    #[test]
    fn a_picture_picked_in_plasma_is_what_is_shown() {
        let now = on_desktop(&desktop("org.kde.image", "Image=file:///usr/share/wallpapers/Nizho-Ribbon-Night/\nSlidePaths=/usr/share/wallpapers/"));
        assert_eq!(now, Now::Picture("/usr/share/wallpapers/Nizho-Ribbon-Night".into()));
        assert!(is_pick("/usr/share/wallpapers/Nizho-Ribbon-Night", "/usr/share/wallpapers/Nizho-Ribbon-Night/contents/images/3840x2160.jpg"));
        assert!(!is_pick("/usr/share/wallpapers/Nizho-Ribbon", "/usr/share/wallpapers/Nizho-Ribbon-Night/contents/images/3840x2160.jpg"));
        assert_eq!(on_desktop(&desktop("org.kde.image", "Image=file:///home/a/my%20cat.jpg")), Now::Picture("/home/a/my cat.jpg".into()));
        assert_eq!(on_desktop(&desktop("org.kde.image", "Image=/home/a/b.jpg")), Now::Picture("/home/a/b.jpg".into()));
    }

    #[test]
    fn the_ribbon_is_told_from_another_changing_picture() {
        assert_eq!(on_desktop(&desktop(DYNAMIC, &format!("Image=file://{RIBBON_FILE}\nManualLatitude=13.08"))), Now::Ribbon);
        assert_eq!(on_desktop(&desktop(DYNAMIC, "ManualLatitude=13.08")), Now::Ribbon);
        assert_eq!(on_desktop(&desktop(DYNAMIC, "Image=file:///home/a/other.avif")), Now::Picture("/home/a/other.avif".into()));
    }

    #[test]
    fn emerald_waves_is_told_from_the_ribbon() {
        assert_eq!(on_desktop(&desktop(DYNAMIC, &format!("Image=file://{RIBBON_FILE}#emerald"))), Now::Emerald);
        assert_eq!(on_desktop(&desktop(DYNAMIC, &format!("Image=file://{EMERALD_FILE}"))), Now::Emerald);
    }

    #[test]
    fn only_a_noted_picture_is_nizhos_own() {
        let (ribbon, emerald) = (format!("file://{RIBBON_FILE}"), format!("file://{RIBBON_FILE}#emerald"));
        assert!(noted(&desktop(DYNAMIC, &format!("Image={ribbon}\nNizhoDefault={ribbon}"))));
        assert!(noted(&desktop(DYNAMIC, &format!("Image={emerald}\nNizhoDefault={emerald}"))));
        // The Ribbon picked in Plasma's page in the dark look, and one without a note.
        assert!(!noted(&desktop(DYNAMIC, &format!("Image={ribbon}\nNizhoDefault={emerald}"))));
        assert!(!noted(&desktop(DYNAMIC, &format!("Image={ribbon}"))));
        assert!(!noted(&desktop("org.kde.image", "Image=file:///home/a/b.jpg")));
        assert!(!noted(""));
    }

    #[test]
    fn another_kind_and_an_unreadable_file_are_not_called_the_ribbon() {
        assert_eq!(on_desktop(&desktop("org.kde.slideshow", "SlidePaths=/home/a")), Now::Other);
        assert_eq!(on_desktop(&desktop("org.kde.color", "Color=1,2,3")), Now::Other);
        assert_eq!(on_desktop(""), Now::Unknown);
        assert_eq!(on_desktop("[Containments][2]\nplugin=org.kde.panel\nwallpaperplugin=org.kde.image\n"), Now::Unknown);
    }

    #[test]
    fn the_main_screen_counts_before_one_that_is_gone() {
        let old = "[Containments][9]\nlastScreen=1\nplugin=org.kde.plasma.folder\nwallpaperplugin=org.kde.color\n\n";
        assert_eq!(on_desktop(&format!("{old}{}", desktop(DYNAMIC, ""))), Now::Ribbon);
        assert_eq!(on_desktop(old), Now::Other);
    }

    #[test]
    fn the_most_recent_choice_counts() {
        let at = |s| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        let mine = Now::Picture("/home/a/b.jpg".into());
        // Picked in Settings a moment ago; Plasma has not written its file yet.
        assert_eq!(newest([Some((at(10), Now::Ribbon)), Some((at(20), mine.clone())), None]), mine);
        // Then picked in Plasma's page: the record is the older one.
        assert_eq!(newest([Some((at(30), Now::Ribbon)), Some((at(20), mine.clone())), None]), Now::Ribbon);
        assert_eq!(newest([None, None, Some((at(1), mine.clone()))]), mine);
        assert_eq!(newest([None, None, None]), Now::Unknown);
    }
}
