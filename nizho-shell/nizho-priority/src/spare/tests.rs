use super::*;

const ZOOM: &str = "app-us.zoom.Zoom-812.scope";
const FLAT: &str = "app-flatpak-us.zoom.Zoom-900.scope";
const OKULAR: &str = "app-org.kde.okular-2.scope";

fn unit(name: &str, programs: &[&str]) -> Unit {
    Unit { name: name.into(), programs: programs.iter().map(|p| p.to_string()).collect() }
}

fn cap(path: Option<&str>, app_id: Option<&str>) -> Capture {
    Capture { path: path.map(String::from), app_id: app_id.map(String::from) }
}

fn set(units: &[&str]) -> Spare {
    Spare::Units(units.iter().map(|u| u.to_string()).collect())
}

#[test]
fn nothing_in_use_spares_nothing() {
    assert_eq!(spared(&[], &[unit(ZOOM, &["/opt/zoom/zoom"])]), Spare::None);
}

#[test]
fn a_program_named_by_its_path_spares_the_units_that_run_it() {
    let units = [unit(ZOOM, &["/usr/bin/bash", "/opt/zoom/zoom"]), unit(OKULAR, &["/usr/bin/okular"])];
    assert_eq!(spared(&[cap(Some("/opt/zoom/zoom"), None)], &units), set(&[ZOOM]));
}

#[test]
fn a_path_no_app_unit_runs_is_not_limited_anyway() {
    let units = [unit(OKULAR, &["/usr/bin/okular"])];
    assert_eq!(spared(&[cap(Some("/usr/bin/plasmashell"), None)], &units), Spare::None);
}

#[test]
fn a_portal_app_id_spares_the_units_named_after_it() {
    let units = [unit(FLAT, &[]), unit(ZOOM, &[]), unit(OKULAR, &[]), unit("app-us.zoom.ZoomHelper-3.scope", &[])];
    assert_eq!(spared(&[cap(None, Some("us.zoom.Zoom"))], &units), set(&[FLAT, ZOOM]));
}

#[test]
fn an_app_that_cannot_be_found_spares_everybody() {
    let units = [unit(OKULAR, &["/usr/bin/okular"])];
    assert_eq!(spared(&[cap(None, None)], &units), Spare::All);
    assert_eq!(spared(&[cap(None, Some("us.zoom.Zoom"))], &units), Spare::All);
    assert_eq!(spared(&[cap(Some("/usr/bin/okular"), None), cap(None, None)], &units), Spare::All);
}

#[test]
fn unit_names_are_matched_whole() {
    assert!(unit_is_app("app-org.kde.kdenlive@1f3a.service", "org.kde.kdenlive"));
    assert!(unit_is_app("app-org.kde.kdenlive.scope", "org.kde.kdenlive"));
    assert!(unit_is_app("app-org.gnome.My\\x2dApp-7.scope", "org.gnome.My-App"));
    assert!(!unit_is_app("app-org.kde.kdenlive2-7.scope", "org.kde.kdenlive"));
    assert!(!unit_is_app("app-org.kde.kdenlive.Extra-7.scope", "org.kde.kdenlive"));
    assert!(!unit_is_app("org.kde.kdenlive-7.scope", "org.kde.kdenlive"));
    assert!(!unit_is_app("app-anything-7.scope", ""));
}

#[test]
fn captures_are_read_from_the_indicator_text() {
    let text = r#"[{"app_id":null,"kind":"camera","name":"cheese","path":"/usr/bin/cheese","since":7,"source":"program"},
        {"app_id":"us.zoom.Zoom","kind":"screen","name":"Zoom","path":null,"since":7,"source":"portal"},
        {"app_id":null,"kind":"microphone","name":"Firefox","path":null,"since":7,"source":"app"},
        {"kind":"speaker","path":"/usr/bin/vlc"}, 7, {"kind":"camera","path":"","app_id":5}]"#;
    assert_eq!(
        captures_from(text),
        vec![cap(Some("/usr/bin/cheese"), None), cap(None, Some("us.zoom.Zoom")), cap(None, None), cap(None, None)]
    );
    for bad in ["", "[]", "{}", "not json", "null", "[[[[[["] {
        assert!(captures_from(bad).is_empty(), "{bad}");
    }
}

#[test]
fn what_a_call_spared_stays_spared_until_the_call_ends() {
    let mut k = Keeper::default();
    assert_eq!(k.update(set(&[ZOOM]), false), set(&[ZOOM]));
    assert_eq!(k.update(Spare::None, false), Spare::None);
    // The call is on: the microphone is muted for a while, then another app records too.
    assert_eq!(k.update(set(&[ZOOM]), true), set(&[ZOOM]));
    assert_eq!(k.update(Spare::None, true), set(&[ZOOM]));
    assert_eq!(k.update(set(&[OKULAR]), true), set(&[OKULAR, ZOOM]));
    assert_eq!(k.update(Spare::All, true), Spare::All);
    assert_eq!(k.update(Spare::None, true), Spare::All);
    // Over: nothing is kept.
    assert_eq!(k.update(Spare::None, false), Spare::None);
    assert_eq!(k.update(Spare::None, true), Spare::None);
}

#[test]
fn programs_of_a_unit_are_read_from_its_groups() {
    let dir = std::env::temp_dir().join(format!("nizho-spare-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let unit = dir.join("app.slice").join(ZOOM);
    let proc_ = dir.join("proc");
    std::fs::create_dir_all(unit.join("sub")).unwrap();
    std::fs::write(unit.join("cgroup.procs"), "10\n11\n").unwrap();
    std::fs::write(unit.join("sub/cgroup.procs"), "12\nx\n../../etc\n\n999\n").unwrap();
    for (pid, exe) in [("10", "/opt/zoom/zoom"), ("11", "/opt/zoom/zoom"), ("12", "/usr/bin/bash")] {
        std::fs::create_dir_all(proc_.join(pid)).unwrap();
        std::os::unix::fs::symlink(exe, proc_.join(pid).join("exe")).unwrap();
    }
    let found = programs(&unit, &proc_);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(found, ["/opt/zoom/zoom", "/usr/bin/bash"]);
    assert!(programs(&dir.join("gone"), &proc_).is_empty());
}
