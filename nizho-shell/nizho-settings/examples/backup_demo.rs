//! The Backup page over a made-up backup program, for pictures. No backup is read or made.
//! DEMO_VIEW=none|refused|oldkey|holds|key|setup|first|ready|busy|waiting|why|failed|part|away|lock|broken,
//! DEMO_SIZE=WxH, DEMO_ACT= steps with ";" between them: press:WIDGET, row:TITLE, tick:NAME.
//! cargo run -p nizho-settings --example backup_demo

#![allow(dead_code)]

#[path = "../src/backup.rs"]
mod backup;
#[path = "../src/backup_page.rs"]
mod backup_page;
#[path = "../src/columns.rs"]
mod columns;
#[path = "../src/paged.rs"]
mod paged;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/restore_browser.rs"]
mod restore_browser;
#[path = "../src/split.rs"]
mod split;
#[path = "fake/side.rs"]
mod side;

use adw::prelude::*;
use libadwaita as adw;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

fn env(name: &str, or: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| or.into())
}

/// A shell script that answers as `nizho-backup` would in this state.
fn stand_in(view: &str) -> std::path::PathBuf {
    let ready = |text: &str, more: &str| format!(r#"{{"configured": true, "connected": true, "last_ok": "2026-12-26T09:00:00", "text": "{text}"{more}}}"#);
    let problem = |kind: &str, text: &str| format!(r#", "problem": {{"kind": "{kind}", "text": "{text}", "detail": "restic stopped with an error (code 1).\nFatal: unable to save snapshot: no space left on device"}}"#);
    let not_set = r#"{"configured": false, "text": "Backups are not set up."}"#.to_string();
    let status = match view {
        "first" => r#"{"configured": true, "connected": true, "text": "No backup has finished yet."}"#.to_string(),
        "ready" | "busy" => ready("Last backup: 2 hours ago.", ""),
        "waiting" => ready("Waiting for the charger. Battery is at 20 % or less.", ""),
        "why" => ready("Last backup: 2 days ago. The latest backup failed.", &problem("full", "The backup drive is full. Delete other files from it, but keep the folder nizho-backup. Then press Back up now.")),
        "failed" => ready("Last backup: 2 days ago. The latest scheduled backup failed.", &problem("stopped", "The backup was stopped before it finished. Press Back up now to try again.")),
        "part" => ready("Last backup: just now. Some files were not saved.", r#", "unsaved": {"count": 3, "text": "3 files or folders could not be read, so they are not in this backup. The next backup tries them again.", "items": [["Documents/budget.ods", "Permission denied"], ["Music", "Permission denied"], ["e", ""]]}"#),
        "lock" => ready("Last backup: 2 days ago.", r#", "lock_left": true, "problem": {"kind": "lock_left", "text": "Another backup on this drive did not finish. The lock it left can stop new backups. If no other computer is using the drive now, remove the lock."}"#),
        "away" => r#"{"configured": true, "connected": false, "last_ok": "2026-12-23T09:00:00", "text": "Last backup: 3 days ago. The backup drive is not connected."}"#.to_string(),
        "broken" => "not json".to_string(),
        _ => not_set,
    };
    let setup = match view {
        "refused" => "printf 'Fatal: an error\\nnizho-backup: The reason is not known to Nizho. Try again. If it fails again, show the exact message to someone who can help.\\n' >&2; exit 1",
        "oldkey" => "echo 'nizho-backup: A recovery key file already exists at /home/mala/.config/nizho/backup.key but no backup is set up. It may belong to a backup you still need, so it was not touched. Move it somewhere safe, then try again.' >&2; exit 1",
        "holds" => "exit 4",
        "key" => "printf 'Recovery key:\\n  kR7w-2mQx_Vt9LbY4cHnE8sJ0pZfA3uGd6WiTq5oMhU\\n'; exit 0",
        _ => "sleep 60",
    };
    let dir = std::path::PathBuf::from(env("XDG_RUNTIME_DIR", "/nonexistent"));
    let file = dir.join("nizho-backup-preview");
    let script = format!(
        "#!/bin/sh\ncase $1 in\nstatus) cat <<'END'\n{status}\nEND\n;;\nsetup) {setup};;\nopen) echo 'nizho-backup: The recovery key of that backup is needed.' >&2; exit 5;;\nnow) sleep 60;;\n\
         snapshots) echo '[{{\"id\": \"a1\", \"time\": \"2026-12-26T14:05:00\"}}]';;\n\
         ls) echo '[{{\"name\": \"Kolam designs\", \"type\": \"dir\", \"mtime\": \"2026-12-24T10:00:00\"}}, {{\"name\": \"budget.ods\", \"type\": \"file\", \"size\": 38912, \"mtime\": \"2026-12-23T10:00:00\"}}, {{\"name\": \"report.odt\", \"type\": \"file\", \"size\": 114688, \"mtime\": \"2026-12-21T10:00:00\"}}, {{\"name\": \"songs.txt\", \"type\": \"file\", \"size\": 2048, \"mtime\": \"2026-12-09T10:00:00\"}}]';;\nesac\n"
    );
    std::fs::write(&file, script).expect("stand-in");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("stand-in");
    file
}

fn all(widget: &gtk4::Widget, out: &mut Vec<gtk4::Widget>) {
    out.push(widget.clone());
    let mut child = widget.first_child();
    while let Some(c) = child {
        all(&c, out);
        child = c.next_sibling();
    }
}

fn labelled(widget: &gtk4::Widget, words: &str) -> bool {
    let mut inside = Vec::new();
    all(widget, &mut inside);
    inside.iter().any(|w| w.downcast_ref::<gtk4::Label>().is_some_and(|l| l.text() == words))
}

fn step(what: &str) {
    let (verb, rest) = what.split_once(':').unwrap_or((what, ""));
    let mut widgets = Vec::new();
    for window in gtk4::Window::list_toplevels() {
        all(&window, &mut widgets);
    }
    let mapped = || widgets.iter().filter(|w| w.is_mapped());
    match verb {
        "press" => mapped().filter(|w| w.widget_name() == rest).find_map(|w| w.clone().downcast::<gtk4::Button>().ok()).expect("button").emit_clicked(),
        "row" => {
            let row = mapped().filter_map(|w| w.clone().downcast::<gtk4::ListBoxRow>().ok()).find(|r| labelled(r.upcast_ref(), rest)).expect("row");
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
        }
        "tick" => {
            let row = mapped().filter_map(|w| w.clone().downcast::<adw::ActionRow>().ok()).find(|r| r.title() == rest).expect("file");
            adw::prelude::ActionRowExt::activate(&row);
        }
        "wait" => {}
        _ => panic!("unknown step {what}"),
    }
}

fn build(app: &adw::Application) {
    nizho_shell_common::theme::follow_look();
    let display = gtk4::gdk::Display::default().expect("display");
    gtk4::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/icons"));
    let extra = gtk4::CssProvider::new();
    extra.load_from_data(&side::app_css());
    gtk4::style_context_add_provider_for_display(&display, &extra, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    parts::install_css();
    std::env::set_var("NIZHO_BACKUP_BIN", stand_in(&env("DEMO_VIEW", "ready")));

    let size = env("DEMO_SIZE", "1200x840");
    let (w, h) = size.split_once('x').map(|(w, h)| (w.parse().unwrap(), h.parse().unwrap())).expect("WxH");
    let window = adw::ApplicationWindow::builder().application(app).default_width(w).default_height(h).build();
    let page = backup_page::page(&window, Some("/run/media/mala/Drive".into()));
    window.set_content(Some(&side::beside("Backup", &page)));
    window.add_breakpoint(columns::wide_breakpoint(&window));
    app.add_action(&gtk4::gio::SimpleAction::new("show-page", Some(gtk4::glib::VariantTy::STRING)));
    window.present();
    let steps: Vec<String> = env("DEMO_ACT", "").split(';').filter(|s| !s.is_empty()).map(Into::into).collect();
    let target = window.clone();
    let mut at = 0;
    gtk4::glib::timeout_add_local(Duration::from_millis(600), move || {
        if at >= 1 && at <= steps.len() {
            step(&steps[at - 1]);
        }
        at += 1;
        if at <= steps.len() + 1 {
            return gtk4::glib::ControlFlow::Continue;
        }
        // A question that is open is its own window.
        let other = gtk4::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<gtk4::Window>().ok())
            .find(|w| w.is_mapped() && w != target.upcast_ref::<gtk4::Window>() && w.is_modal());
        match other {
            Some(other) => nizho_shell_common::theme::preview_shot(&other),
            None => nizho_shell_common::theme::preview_shot(&target),
        }
        gtk4::glib::ControlFlow::Break
    });
}

fn main() {
    let app = adw::Application::builder().application_id("org.nizho.settings.backuppreview").build();
    app.connect_activate(build);
    std::process::exit(app.run().value());
}
