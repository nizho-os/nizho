//! Switches for Nizho's own desktop programs and KWin helper scripts, so none of them has to be
//! changed in KDE's pages. Pure state logic first (paths are passed in, so tests use temp dirs).

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const WHEEL_FILE: &str = "nizho-wheel.desktop";

/// A program Nizho starts at sign-in through an XDG autostart file.
pub struct Auto {
    /// The autostart file name, the same in /etc/xdg/autostart and ~/.config/autostart.
    pub file: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    /// The command that starts it now.
    pub start: &'static [&'static str],
    /// `pgrep -f` pattern for this program's own command line (anchored, so nothing else matches).
    pub pattern: &'static str,
    /// The whole file, for a program whose only autostart file is the user's own copy (the skel
    /// one). Turning it on again then writes this back instead of removing an override.
    pub own_file: Option<&'static str>,
}

pub const AUTOSTARTS: &[Auto] = &[
    Auto {
        file: "nizho-privacy-dots.desktop",
        title: "Camera and microphone dots",
        // Crest hides titles whenever it cannot ask these dots if the screen is shared (desktop/nizho-crest/media.cpp).
        subtitle: "Tells the top bar which program is using the camera, microphone or screen. Crest shows titles only while this is on.",
        start: &["env", "GSK_RENDERER=cairo", "/usr/bin/nizho-privacy-dots"],
        pattern: "^/usr/bin/nizho-privacy-dots( |$)",
        own_file: None,
    },
    Auto {
        file: "nizho-privacy-tray.desktop",
        title: "Privacy notices",
        subtitle: "Tells you when a privacy setting needs attention, and offers help with a network\u{2019}s sign-in page.",
        start: &["/usr/bin/nizho-privacy-tray"],
        pattern: "^/usr/bin/nizho-privacy-tray( |$)",
        own_file: Some("[Desktop Entry]\nType=Application\nName=Nizho Privacy Activity\nExec=/usr/bin/nizho-privacy-tray\nX-KDE-autostart-phase=2\nOnlyShowIn=KDE\nNoDisplay=true\n"),
    },
    Auto {
        file: WHEEL_FILE,
        title: "Format wheel",
        subtitle: "For converting and editing files. Off, it does not run or start at sign-in.",
        start: &["nizho-wheel"],
        pattern: "^(/usr/bin/)?nizho-wheel( |$)",
        own_file: None,
    },
];

/// Does the text of a .desktop file say Hidden=true (in its main section)?
pub fn is_hidden(text: &str) -> bool {
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') { in_entry = line == "[Desktop Entry]"; continue; }
        if in_entry {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "Hidden" { return v.trim().eq_ignore_ascii_case("true"); }
            }
        }
    }
    false
}

/// Is this program set to start at sign-in? The user's file wins over the system ones: hidden means
/// off, any other user file means on; with no user file, the system file means on.
pub fn auto_is_on(user_dir: &Path, system_dirs: &[PathBuf], a: &Auto) -> bool {
    if let Ok(text) = std::fs::read_to_string(user_dir.join(a.file)) {
        return !is_hidden(&text);
    }
    system_dirs.iter().any(|d| d.join(a.file).is_file())
}

/// Write the setting: off = a Hidden=true file in the user's autostart folder; on = take our override
/// away (or, with no system file behind it, write the program's own entry back).
pub fn auto_set(user_dir: &Path, system_dirs: &[PathBuf], a: &Auto, on: bool) -> io::Result<()> {
    let path = user_dir.join(a.file);
    if !on {
        std::fs::create_dir_all(user_dir)?;
        let name = a.title;
        return std::fs::write(&path, format!("[Desktop Entry]\nType=Application\nName={name}\nHidden=true\n"));
    }
    let has_system = system_dirs.iter().any(|d| d.join(a.file).is_file());
    match (has_system, a.own_file) {
        (true, _) => match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
        (false, Some(content)) => { std::fs::create_dir_all(user_dir)?; std::fs::write(&path, content) }
        (false, None) => Err(io::Error::new(io::ErrorKind::NotFound, "no autostart file for this program")),
    }
}

pub fn user_autostart_dir() -> PathBuf { gtk4::glib::user_config_dir().join("autostart") }
pub fn system_autostart_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = gtk4::glib::system_config_dirs().into_iter().map(|d| d.join("autostart")).collect();
    let etc = PathBuf::from("/etc/xdg/autostart");
    if !v.contains(&etc) { v.push(etc); }
    v
}

pub fn is_on(a: &Auto) -> bool { auto_is_on(&user_autostart_dir(), &system_autostart_dirs(), a) }

pub fn uid() -> String {
    // The numeric id of this account: the owner of our own /proc entry.
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map(|m| m.uid().to_string()).unwrap_or_default()
}

fn running(a: &Auto) -> bool {
    Command::new("pgrep").args(["-u", &uid(), "-f", a.pattern]).output().map(|o| o.status.success()).unwrap_or(false)
}

/// Change the setting and the running program: off stops this account's copy (matched by its exact
/// command line, never by name alone); on starts it if it is not already running.
pub fn set(a: &Auto, on: bool) -> bool {
    if auto_set(&user_autostart_dir(), &system_autostart_dirs(), a, on).is_err() { return false; }
    if on {
        if !running(a) {
            if let Some((prog, args)) = a.start.split_first() {
                let _ = Command::new("setsid").arg("-f").arg(prog).args(args).spawn();
            }
        }
    } else {
        let _ = Command::new("pkill").args(["-u", &uid(), "-f", a.pattern]).output();
    }
    true
}

// ── Crest ───────────────────────────────────────────────────────────────────

pub const CREST_TITLE: &str = "Show Crest";
pub const CREST_SUBTITLE: &str = "The tab at the top of the screen. It shows what is playing, and opens to time, clipboard, timer, files, projects, system and privacy.";
/// Crest is a user service the image turns on for every account. Only this script turns it off
/// for one account in a way that lasts (it masks the unit), so the switch goes through it.
pub const CREST_SWITCH: &str = "/usr/libexec/nizho-crest-switch";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crest {
    On,
    Off,
    /// Not in this image, or not a Plasma session: there is nothing to switch.
    Unavailable,
}

/// What `nizho-crest-switch status` printed.
pub fn crest_from_status(stdout: &str) -> Crest {
    match stdout.trim() {
        "on" => Crest::On,
        "off" => Crest::Off,
        _ => Crest::Unavailable,
    }
}

/// The state as the switch script reports it now.
pub fn crest_state_with(switch: &Path) -> Crest {
    Command::new(switch).arg("status").output()
        .map(|o| crest_from_status(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or(Crest::Unavailable)
}

/// Turn Crest on or off for this account. True when the script said it worked.
pub fn crest_set_with(switch: &Path, on: bool) -> bool {
    Command::new(switch).arg(if on { "on" } else { "off" }).output().map(|o| o.status.success()).unwrap_or(false)
}

/// Preview and tests only: NIZHO_CREST_SWITCH names a stand-in for the script.
fn crest_switch() -> PathBuf {
    std::env::var_os("NIZHO_CREST_SWITCH").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(CREST_SWITCH))
}
pub fn crest_state() -> Crest { crest_state_with(&crest_switch()) }
pub fn crest_set(on: bool) -> bool { crest_set_with(&crest_switch(), on) }

// ── KWin scripts ────────────────────────────────────────────────────────────

pub struct Script {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
}

pub const SCRIPTS: &[Script] = &[
    Script { id: "nizho-showdesktop", title: "Show desktop that keeps the dock",
             subtitle: "Meta+D puts every window away, not the dock. A second press brings them back." },
    Script { id: "nizho-unstick", title: "Free stuck browsers",
             subtitle: "If a browser hangs because its graphics process is stuck, restarts that process and keeps the tabs." },
    Script { id: "nizho-panels", title: "Top bar on new screens",
             subtitle: "Adds the Nizho top bar to a screen when you connect it." },
];

/// `<id>Enabled` in kwinrc's [Plugins] group, or `default` when it is not set there.
pub fn plugin_enabled(kwinrc: &str, id: &str, default: bool) -> bool {
    let key = format!("{id}Enabled");
    let mut in_plugins = false;
    let mut found = None;
    for line in kwinrc.lines().map(str::trim) {
        if line.starts_with('[') { in_plugins = line == "[Plugins]"; continue; }
        if in_plugins {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key { found = Some(v.trim().eq_ignore_ascii_case("true")); }
            }
        }
    }
    found.unwrap_or(default)
}

/// KPlugin.EnabledByDefault from a script's metadata.json; false when it says nothing.
pub fn enabled_by_default(metadata: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(metadata).ok()
        .and_then(|v| v["KPlugin"]["EnabledByDefault"].as_bool())
        .unwrap_or(false)
}

/// The script's metadata text if it is installed in one of the script folders.
pub fn installed_metadata(dirs: &[PathBuf], id: &str) -> Option<String> {
    dirs.iter().find_map(|d| std::fs::read_to_string(d.join(id).join("metadata.json")).ok())
}

pub fn script_dirs() -> Vec<PathBuf> {
    let mut v = vec![gtk4::glib::user_data_dir().join("kwin/scripts")];
    v.extend(gtk4::glib::system_data_dirs().into_iter().map(|d| d.join("kwin/scripts")));
    v
}

/// The scripts that are installed on this system, with whether each is on right now.
pub fn scripts_now() -> Vec<(&'static Script, bool)> {
    let kwinrc = std::fs::read_to_string(gtk4::glib::user_config_dir().join("kwinrc")).unwrap_or_default();
    let dirs = script_dirs();
    SCRIPTS.iter().filter_map(|s| {
        let meta = installed_metadata(&dirs, s.id)?;
        Some((s, plugin_enabled(&kwinrc, s.id, enabled_by_default(&meta))))
    }).collect()
}

pub fn script_state(s: &Script) -> bool {
    scripts_now().into_iter().find(|(x, _)| x.id == s.id).map(|(_, on)| on).unwrap_or(false)
}

/// Write kwinrc and tell KWin to reread it.
pub fn set_script(s: &Script, on: bool) -> bool {
    let key = format!("{}Enabled", s.id);
    let ok = Command::new("kwriteconfig6")
        .args(["--notify", "--file", "kwinrc", "--group", "Plugins", "--key", &key, if on { "true" } else { "false" }])
        .output().map(|o| o.status.success()).unwrap_or(false);
    ok && Command::new("dbus-send")
        .args(["--session", "--type=method_call", "--dest=org.kde.KWin", "/KWin", "org.kde.KWin.reconfigure"])
        .output().map(|o| o.status.success()).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nizho-desk-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn hidden_is_read_from_the_main_section_only() {
        assert!(is_hidden("[Desktop Entry]\nType=Application\nHidden=true\n"));
        assert!(is_hidden("[Desktop Entry]\nHidden = True\n"));
        assert!(!is_hidden("[Desktop Entry]\nHidden=false\n"));
        assert!(!is_hidden("[Desktop Entry]\nName=x\n"));
        assert!(!is_hidden("[Desktop Entry]\nName=x\n[Desktop Action a]\nHidden=true\n"));
    }

    #[test]
    fn a_system_file_alone_means_on_and_nothing_means_off() {
        let (user, sys) = (tmp("a-user"), tmp("a-sys"));
        let a = &AUTOSTARTS[0];
        assert!(!auto_is_on(&user, std::slice::from_ref(&sys), a), "no file anywhere");
        std::fs::write(sys.join(a.file), "[Desktop Entry]\nExec=x\n").unwrap();
        assert!(auto_is_on(&user, &[sys], a));
    }

    #[test]
    fn off_writes_a_hidden_override_and_on_removes_it() {
        let (user, sys) = (tmp("b-user"), tmp("b-sys"));
        let a = &AUTOSTARTS[0];
        std::fs::write(sys.join(a.file), "[Desktop Entry]\nExec=x\n").unwrap();
        auto_set(&user, std::slice::from_ref(&sys), a, false).unwrap();
        assert!(is_hidden(&std::fs::read_to_string(user.join(a.file)).unwrap()));
        assert!(!auto_is_on(&user, std::slice::from_ref(&sys), a));
        auto_set(&user, std::slice::from_ref(&sys), a, true).unwrap();
        assert!(!user.join(a.file).exists(), "our override is gone");
        assert!(auto_is_on(&user, std::slice::from_ref(&sys), a));
        auto_set(&user, &[sys], a, true).unwrap(); // already on: no error
    }

    #[test]
    fn a_program_with_only_its_own_user_file_gets_that_file_back_when_turned_on() {
        let (user, sys) = (tmp("c-user"), tmp("c-sys"));
        let a = &AUTOSTARTS[1];
        std::fs::write(user.join(a.file), a.own_file.unwrap()).unwrap();
        assert!(auto_is_on(&user, std::slice::from_ref(&sys), a));
        auto_set(&user, std::slice::from_ref(&sys), a, false).unwrap();
        assert!(!auto_is_on(&user, std::slice::from_ref(&sys), a));
        auto_set(&user, std::slice::from_ref(&sys), a, true).unwrap();
        assert!(auto_is_on(&user, &[sys], a), "written back, not deleted");
        assert!(std::fs::read_to_string(user.join(a.file)).unwrap().contains("Exec=/usr/bin/nizho-privacy-tray"));
    }

    #[test]
    fn turning_on_a_program_with_no_file_anywhere_is_an_error_not_a_lie() {
        let (user, sys) = (tmp("d-user"), tmp("d-sys"));
        assert!(auto_set(&user, &[sys], &AUTOSTARTS[0], true).is_err());
    }

    #[test]
    fn every_shipped_autostart_name_is_in_the_image_build() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert!(root.join("system/autostart/nizho-privacy-dots.desktop").is_file());
        assert!(root.join("convert/nizho-wheel-autostart.desktop").is_file());
        let c = std::fs::read_to_string(root.join("Containerfile")).unwrap();
        for a in AUTOSTARTS { assert!(c.contains(a.file), "{}", a.file); }
    }

    /// Crest names nothing without the dots; the switch that turns them off has to say so, and
    /// Crest has to keep that rule.
    #[test]
    fn the_dots_switch_says_what_crest_does_without_them() {
        assert!(AUTOSTARTS[0].file == "nizho-privacy-dots.desktop" && AUTOSTARTS[0].subtitle.ends_with("Crest shows titles only while this is on."));
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let media = std::fs::read_to_string(root.join("desktop/nizho-crest/media.cpp")).unwrap();
        assert!(media.contains(r#"if (!there) return QStringLiteral("off");"#), "Crest hides titles when the dots are not there");
    }

    #[test]
    fn crest_state_is_what_the_switch_script_says() {
        assert_eq!(crest_from_status("on\n"), Crest::On);
        assert_eq!(crest_from_status("off\n"), Crest::Off);
        for other in ["unavailable\n", "", "On", "enabled", "on off"] { assert_eq!(crest_from_status(other), Crest::Unavailable, "{other:?}"); }
        assert_eq!(crest_state_with(Path::new("/nonexistent/nizho-crest-switch")), Crest::Unavailable);
        assert!(!crest_set_with(Path::new("/nonexistent/nizho-crest-switch"), false), "a switch that is not there is not reported as done");
    }

    /// A stand-in for the script that keeps its state in a file and can be told to fail.
    #[test]
    fn crest_is_switched_through_the_script_and_shown_as_it_then_is() {
        let d = tmp("crest");
        let script = d.join("nizho-crest-switch");
        let text = format!("#!/bin/sh\nd={}\ncase \"$1\" in\n status) cat \"$d/state\" ;;\n on|off) [ -e \"$d/fail\" ] && exit 1; echo \"$1\" > \"$d/state\"; echo \"$1\" >> \"$d/calls\" ;;\n *) exit 2 ;;\nesac\n", d.display());
        // Another program writes it. Were it written here, a program that another test starts at
        // that moment could still hold it open for writing, and Linux does not start such a file.
        assert!(Command::new("sh").args(["-c", r#"printf %s "$2" > "$1" && chmod 755 "$1""#, "sh"]).arg(&script).arg(&text).status().unwrap().success());
        std::fs::write(d.join("state"), "on\n").unwrap();
        assert_eq!(crest_state_with(&script), Crest::On);
        assert!(crest_set_with(&script, false));
        assert_eq!(crest_state_with(&script), Crest::Off);
        assert!(crest_set_with(&script, true));
        assert_eq!(crest_state_with(&script), Crest::On);
        assert_eq!(std::fs::read_to_string(d.join("calls")).unwrap(), "off\non\n");
        // the script fails: said so, and the state read afterwards is the real one
        std::fs::write(d.join("fail"), "").unwrap();
        assert!(!crest_set_with(&script, false));
        assert_eq!(crest_state_with(&script), Crest::On);
        std::fs::write(d.join("state"), "unavailable\n").unwrap();
        assert_eq!(crest_state_with(&script), Crest::Unavailable);
    }

    #[test]
    fn the_crest_switch_is_the_script_the_image_ships() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let c = std::fs::read_to_string(root.join("Containerfile")).unwrap();
        assert!(c.contains(&format!("COPY system/nizho-crest-switch {CREST_SWITCH}")));
        let script = std::fs::read_to_string(root.join("system/nizho-crest-switch")).unwrap();
        for word in ["echo on", "echo off", "echo unavailable", " off) ", " on) ", " status)"] { assert!(script.contains(word), "{word}"); }
        assert_eq!(CREST_SUBTITLE, "The tab at the top of the screen. It shows what is playing, and opens to time, clipboard, timer, files, projects, system and privacy.");
        let features = std::fs::read_to_string(root.join("docs/FEATURES.md")).unwrap();
        assert!(features.contains("- **Crest.**") && features.contains("Settings › Desktop"), "FEATURES says where Crest is turned off");
        assert!(features.contains("the title can stay visible for a\n  moment"), "FEATURES says a title can stay for a moment when a share begins");
    }

    #[test]
    fn kwinrc_overrides_the_default_either_way() {
        let rc = "[Plugins]\nnizho-unstickEnabled=false\nnizho-panelsEnabled=true\n[Other]\nnizho-showdesktopEnabled=false\n";
        assert!(!plugin_enabled(rc, "nizho-unstick", true));
        assert!(plugin_enabled(rc, "nizho-panels", false));
        assert!(plugin_enabled(rc, "nizho-showdesktop", true), "a key in another group does not count");
        assert!(plugin_enabled("", "nizho-unstick", true));
        assert!(!plugin_enabled("", "nizho-unstick", false));
    }

    #[test]
    fn enabled_by_default_comes_from_the_metadata() {
        assert!(enabled_by_default(r#"{"KPlugin":{"Id":"x","EnabledByDefault":true}}"#));
        assert!(!enabled_by_default(r#"{"KPlugin":{"EnabledByDefault":false}}"#));
        assert!(!enabled_by_default(r#"{"KPlugin":{}}"#));
        assert!(!enabled_by_default("not json"));
    }

    #[test]
    fn only_installed_scripts_are_found() {
        let d = tmp("e");
        std::fs::create_dir_all(d.join("nizho-panels")).unwrap();
        std::fs::write(d.join("nizho-panels/metadata.json"), r#"{"KPlugin":{"EnabledByDefault":true}}"#).unwrap();
        assert!(installed_metadata(&[d.clone()], "nizho-panels").is_some());
        assert!(installed_metadata(&[d], "nizho-unstick").is_none());
    }

    #[test]
    fn script_ids_match_the_shipped_metadata() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (id, rel) in [("nizho-showdesktop", "desktop/kwin-scripts/nizho-showdesktop/metadata.json"),
                          ("nizho-panels", "desktop/panels/kwin/metadata.json")] {
            let m = std::fs::read_to_string(root.join(rel)).unwrap();
            let v: serde_json::Value = serde_json::from_str(&m).unwrap();
            assert_eq!(v["KPlugin"]["Id"], id);
        }
        assert_eq!(SCRIPTS.len(), 3);
    }
}
