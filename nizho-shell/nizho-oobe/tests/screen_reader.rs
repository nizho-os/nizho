//! Setup on a hidden screen, on a session bus of its own with and without the accessibility service.

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

/// Goes through the last pages and says whether setup ended by itself, and what was announced.
fn walk(name: &str, service: &str, listen: &str) -> (bool, String) {
    let dir = std::env::temp_dir().join(format!("nizho-oobe-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("services")).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    if !service.is_empty() {
        std::fs::write(dir.join("services/org.a11y.Bus.service"), service).unwrap();
    }
    std::fs::write(dir.join("bus.conf"), format!(
        r#"<busconfig><type>session</type><listen>unix:tmpdir={0}</listen><servicedir>{0}/services</servicedir>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>"#,
        dir.display())).unwrap();
    // Pages 9 to 11 are the privacy page, the wheel and the wait. The privacy page tells its result after about 10 s,
    // because there is no privacy service to ask.
    let done = Command::new("dbus-run-session")
        .arg(format!("--config-file={}/bus.conf", dir.display()))
        .args(["--", "xvfb-run", "-a", "sh", "-c", &format!("{listen} \"$0\"; end=$?; sleep 1; kill $! 2>/dev/null; exit $end"), env!("CARGO_BIN_EXE_nizho-oobe")])
        .env_clear()
        .envs([("PATH", "/usr/bin"), ("LANG", "C.UTF-8"), ("GDK_BACKEND", "x11"), ("GSK_RENDERER", "cairo"), ("NIZHO_OOBE_PREVIEW", "phone"),
               ("NIZHO_OOBE_STEP_AT", "500:9,13000:10,13500:11"), ("NIZHO_OOBE_SHOT_MS", "14500")])
        .env("HOME", &dir)
        .env("XDG_RUNTIME_DIR", &dir)
        .env("OUT", dir.join("said"))
        .env("NIZHO_OOBE_SHOT", dir.join("end.png"))
        .status()
        .expect("dbus-run-session");
    let said = std::fs::read_to_string(dir.join("said")).unwrap_or_default();
    let ended = done.success() && dir.join("end.png").exists();
    let _ = std::fs::remove_dir_all(&dir);
    (ended, said)
}

#[test]
#[ignore = "starts setup on a hidden screen; needs dbus-run-session and xvfb-run"]
fn setup_does_not_need_the_accessibility_service() {
    assert!(walk("without", "", "true &").0, "setup ended early");
}

#[test]
#[ignore = "starts setup on a hidden screen; needs dbus-run-session, xvfb-run, gdbus, dbus-monitor and at-spi2-core"]
fn a_screen_reader_is_told_how_the_privacy_settings_stand() {
    let service = ["/usr/lib/at-spi-bus-launcher", "/usr/libexec/at-spi-bus-launcher"].into_iter().find(|p| std::path::Path::new(p).exists()).expect("at-spi2-core");
    let (ended, said) = walk("with", &format!("[D-BUS Service]\nName=org.a11y.Bus\nExec={service}\n"),
        "a=$(gdbus call --session -d org.a11y.Bus -o /org/a11y/bus -m org.a11y.Bus.GetAddress | cut -d\"'\" -f2); dbus-monitor --address \"$a\" \"member='Announcement'\" > \"$OUT\" &");
    assert!(ended, "setup ended early");
    assert!(said.contains("Your privacy settings.") && said.contains("Couldn't read the privacy status."), "{said}");
}
