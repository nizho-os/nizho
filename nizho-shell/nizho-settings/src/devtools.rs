//! Developer tools rows: the developer container, its languages and VS Code.
//!
//! The state comes from `nizho-dev status --json`; a button runs a `nizho-dev` command in a terminal, so the
//! person sees what it does. Nothing here installs anything by itself.

use gtk4::glib;
use libadwaita as adw;
use adw::prelude::*;
use std::process::Command;

/// The keys are `nizho-dev lang KEY`; the titles match the labels in system/nizho-dev.
const LANGUAGES: [(&str, &str); 7] = [
    ("c-cpp", "C and C++"),
    ("python", "Python tools"),
    ("node", "Node.js"),
    ("java", "Java"),
    ("rust", "Rust"),
    ("go", "Go"),
    ("dotnet", ".NET"),
];

#[derive(Debug, PartialEq)]
struct Status {
    present: bool,
    languages: Vec<String>,
    vscode: bool,
}

fn parse(json: &str) -> Option<Status> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let present = match v.get("container")?.as_str()? {
        "present" => true,
        "missing" => false,
        _ => return None,
    };
    Some(Status {
        present,
        languages: v.get("languages")?.as_array()?.iter().filter_map(|l| l.as_str().map(String::from)).collect(),
        vscode: v.get("vscode")?.as_bool()?,
    })
}

/// What a row shows: its subtitle, and the button's label and command, if it has a button.
type Look = (&'static str, Option<(&'static str, String)>);

/// `key` is "container", "vscode" or a language key.
fn look(status: Option<&Status>, key: &str) -> Look {
    let Some(s) = status else { return ("Could not check", None) };
    match key {
        "container" if s.present => ("Set up", Some(("Update", "update".into()))),
        "container" => ("Not set up", Some(("Set up", "setup".into()))),
        "vscode" if s.vscode => ("Installed. Open it from the app menu.", None),
        "vscode" => (
            "Not installed. Microsoft's build sends usage data unless you turn it off in its settings.",
            Some(("Install", "vscode".into())),
        ),
        _ if s.languages.iter().any(|l| l == key) => ("Installed", None),
        _ => ("Not installed", Some(("Install", format!("lang {key}")))),
    }
}

fn read_status() -> Option<Status> {
    let out = Command::new("timeout").args(["60", "nizho-dev", "status", "--json"]).output().ok()?;
    out.status.success().then(|| parse(&String::from_utf8_lossy(&out.stdout))).flatten()
}

struct Row {
    key: &'static str,
    row: adw::ActionRow,
    button: gtk4::Button,
    command: std::cell::RefCell<String>,
}

fn refresh(rows: std::rc::Rc<Vec<Row>>) {
    glib::spawn_future_local(async move {
        let status = gtk4::gio::spawn_blocking(read_status).await.ok().flatten();
        for r in rows.iter() {
            let (subtitle, action) = look(status.as_ref(), r.key);
            r.row.set_subtitle(subtitle);
            r.button.set_visible(action.is_some());
            r.button.set_sensitive(true);
            if let Some((label, command)) = action {
                r.button.set_label(label);
                r.button.update_property(&[gtk4::accessible::Property::Label(&format!("{label} {}", r.row.title()))]);
                *r.command.borrow_mut() = command;
            }
        }
    });
}

pub fn group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title("Developer container");
    group.set_description(Some(
        "Compilers, languages and VS Code go into one Fedora container in your account. It shares your home folder and network and is not a sandbox. The buttons open a terminal that shows what happens.",
    ));
    let entries = [("container", "Container")].into_iter().chain(LANGUAGES).chain([("vscode", "VS Code")]);
    let rows: std::rc::Rc<Vec<Row>> = std::rc::Rc::new(
        entries
            .map(|(key, title)| {
                let row = adw::ActionRow::new();
                row.set_title(title);
                row.set_subtitle("Checking\u{2026}");
                let button = gtk4::Button::new();
                button.set_valign(gtk4::Align::Center);
                button.set_visible(false);
                row.add_suffix(&button);
                group.add(&row);
                Row { key, row, button, command: Default::default() }
            })
            .collect(),
    );
    for index in 0..rows.len() {
        let all = rows.clone();
        rows[index].button.connect_clicked(move |button| {
            button.set_sensitive(false);
            let command = format!("nizho-dev {}; read -p 'Press Enter...'", all[index].command.borrow());
            let all = all.clone();
            glib::spawn_future_local(async move {
                // --nofork: this returns when the terminal closes, and the rows are read again.
                let _ = gtk4::gio::spawn_blocking(move || {
                    Command::new("konsole").args(["--nofork", "-e", "sh", "-c", &command]).status()
                })
                .await;
                refresh(all);
            });
        });
    }
    group.connect_map(move |_| refresh(rows.clone()));
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_status_nizho_dev_prints() {
        let json = r#"{"container":"present","languages":["python"],"vscode":true,"containers":false,"commands":{},"system":{}}"#;
        assert_eq!(parse(json), Some(Status { present: true, languages: vec!["python".into()], vscode: true }));
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(r#"{"container":"odd","languages":[],"vscode":false}"#), None);
    }

    #[test]
    fn rows_show_the_state_and_the_command_that_changes_it() {
        let s = Status { present: true, languages: vec!["go".into()], vscode: false };
        assert_eq!(look(Some(&s), "container"), ("Set up", Some(("Update", "update".into()))));
        assert_eq!(look(Some(&s), "go"), ("Installed", None));
        assert_eq!(look(Some(&s), "rust"), ("Not installed", Some(("Install", "lang rust".into()))));
        assert_eq!(look(Some(&s), "vscode").1, Some(("Install", "vscode".into())));
        let none = Status { present: false, languages: vec![], vscode: false };
        assert_eq!(look(Some(&none), "container").1, Some(("Set up", "setup".into())));
        assert_eq!(look(None, "go"), ("Could not check", None));
    }

    #[test]
    fn the_language_keys_are_the_ones_nizho_dev_knows() {
        let script = include_str!("../../../system/nizho-dev");
        for (key, label) in LANGUAGES {
            assert!(script.contains(&format!("\"{key}\": {{\"label\": \"{label}\"")), "{key}");
        }
    }
}
