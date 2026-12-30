//! Help and "Report a problem": both open a page of Nizho's GitHub project in the browser. The person
//! writes in the window, which shows everything that goes with it. The address then fills the fields of
//! the project's own form (.github/ISSUE_TEMPLATE/bug.yml), and nothing is opened until the button is pressed.

use nizho_update::status::{self, UpdateStatus};
use std::path::Path;
use std::process::Command;

pub const HELP_URL: &str = "https://github.com/nizho-os/nizho/tree/main/docs";
/// The form without any text. The project has blank issues off, so an address without the form's name
/// ends on a list of forms, and what it carried is lost.
pub const FORM_URL: &str = "https://github.com/nizho-os/nizho/issues/new?template=bug.yml";

pub const HELP_TITLE: &str = "Nizho\u{2019}s guides";
pub const HELP_SUBTITLE: &str = "On GitHub";
pub const REPORT_TITLE: &str = "Report a problem";
pub const REPORT_SUBTITLE: &str = "You see it before it is sent.";
pub const REPORT_INTRO: &str = "Opens a form on GitHub with this text. GitHub gets the text when the page opens; it is public once you submit it. Needs a GitHub account.";
/// The names of the form's two large fields, the same as on the page.
pub const WHAT_LABEL: &str = "What happened, and what did you expect?";
pub const STEPS_LABEL: &str = "Steps to reproduce";
pub const REPORT_INCLUDE: &str = "Include the details about this computer";
pub const READING: &str = "Reading the details\u{2026}";
pub const OPEN: &str = "Open in browser";
pub const OPEN_EMPTY: &str = "Open empty form";
pub const TOO_LONG: &str = "This text is too long to hand to the browser. Press \u{201c}Copy text\u{201d}, then open the empty form and paste it under \u{201c}What happened, and what did you expect?\u{201d}";
pub const OPEN_FAILED: &str = "The browser could not be opened. Copy the text and paste it into a new report at ";

/// What the template can say about the computer. Nothing here names the user or the computer.
#[derive(Default)]
pub struct Details {
    pub version: String,
    pub build: String,
    pub kernel: String,
    pub model: String,
}

/// One line of a system file: no control characters, at most 80 characters.
pub fn clean(text: &str) -> String {
    nizho_shell_common::plain_text(text.lines().next().unwrap_or("")).chars().take(80).collect::<String>().trim().to_string()
}

fn read(root: &Path, file: &str) -> String {
    clean(&std::fs::read_to_string(root.join(file)).unwrap_or_default())
}

/// Read the details under `root` ("/" on a real system). The serial number is never read.
pub fn details(root: &Path, build: Option<String>) -> Details {
    let vendor = read(root, "sys/class/dmi/id/sys_vendor");
    let product = read(root, "sys/class/dmi/id/product_name");
    Details {
        version: read(root, "usr/lib/nizho-release"),
        build: clean(build.as_deref().unwrap_or("")),
        kernel: read(root, "proc/sys/kernel/osrelease"),
        model: format!("{vendor} {product}").trim().to_string(),
    }
}

/// The failed services of one systemd: the names that may be shown, and how many of each kind were left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Failed {
    pub names: Vec<(String, usize)>,
    pub hidden: Vec<(&'static str, usize)>,
}

/// More than this many names help nobody; the rest is counted.
const MOST_NAMES: usize = 20;

/// The name of a failed unit when it can say nothing about the person: its file is part of the system, in
/// /usr/lib/systemd. Everything else is written by a person or made while the computer runs, from the name of a
/// stick, an app, a device, a network or an account. What stands behind the @ comes from there too.
fn shown_name(units: &Path, unit: &str) -> Option<String> {
    let name = match unit.split_once('@') {
        Some((template, instance)) => format!("{template}@.{}", instance.rsplit_once('.')?.1),
        None => unit.to_string(),
    };
    let plain = !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.@".contains(&b));
    (plain && units.join(&name).is_file()).then_some(name)
}

/// `list` is what `systemctl list-units --state=failed --plain --no-legend` prints; `units` the folder with the system's own units.
pub fn failed(units: &Path, list: &str) -> Failed {
    fn count<T: PartialEq>(all: &mut Vec<(T, usize)>, one: T) {
        match all.iter_mut().find(|(have, _)| *have == one) {
            Some((_, n)) => *n += 1,
            None => all.push((one, 1)),
        }
    }
    let mut found = Failed::default();
    for unit in list.lines().filter_map(|line| line.split_whitespace().next()) {
        match shown_name(units, unit) {
            Some(name) => count(&mut found.names, name),
            None => {
                let kind = unit.rsplit_once('.').map_or("", |(_, kind)| kind);
                let kinds = ["service", "mount", "scope", "socket", "timer", "swap", "device", "path", "target", "slice", "automount"];
                count(&mut found.hidden, kinds.into_iter().find(|k| *k == kind).unwrap_or("other"));
            }
        }
    }
    found
}

fn failed_text(whose: &str, failed: Option<&Failed>) -> String {
    let Some(failed) = failed else { return format!("Failed services, {whose}: could not be read\n") };
    if *failed == Failed::default() {
        return format!("Failed services, {whose}: none\n");
    }
    let mut text = format!("Failed services, {whose}:\n");
    for (name, times) in failed.names.iter().take(MOST_NAMES) {
        text.push_str(&if *times > 1 { format!("- {name} ({times} times)\n") } else { format!("- {name}\n") });
    }
    if failed.names.len() > MOST_NAMES {
        text.push_str(&format!("- {} more\n", failed.names.len() - MOST_NAMES));
    }
    if !failed.hidden.is_empty() {
        let kinds: Vec<String> = failed.hidden.iter().map(|(kind, n)| format!("{n} {kind}{}", if *n == 1 { "" } else { "s" })).collect();
        text.push_str(&format!("- names left out, they can be private: {}\n", kinds.join(", ")));
    }
    text
}

/// What Nizho noted about its updates. Only fixed words, days and version numbers.
pub struct Updates {
    pub status: Option<UpdateStatus>,
    pub failed: Option<status::Failed>,
    pub left: bool,
    pub lost: Option<String>,
    pub last_run: Option<i64>,
    pub not_started: bool,
}

/// A version number and nothing else.
fn number(version: Option<&str>) -> String {
    match version {
        Some(v) if v.len() <= 40 && v.starts_with(|c: char| c.is_ascii_digit())
            && v.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+_".contains(&b)) => format!(" ({v})"),
        _ => String::new(),
    }
}

fn updates_text(u: &Updates) -> String {
    let day = u.last_run.and_then(|t| gtk4::glib::DateTime::from_unix_utc(t).ok()).and_then(|t| t.format("%Y-%m-%d").ok());
    let mut text = match day {
        Some(day) => format!("Updates:\n- the daily run last worked on {day}\n"),
        None => "Updates:\n- no daily run that worked is noted\n".to_string(),
    };
    let mut say = |line: String| text.push_str(&format!("- {line}\n"));
    if u.not_started {
        say("the last daily run could not be started".into());
    }
    if let Some(f) = &u.failed {
        let why = if f.check_failed { "one of Nizho's checks failed" } else { "no failed check is noted" };
        say(format!("an update{} did not finish starting, {why}", number(f.version.as_deref())));
    }
    if u.left {
        say("this computer went back from a newer version".into());
    }
    match &u.status {
        None => say("the state of the versions could not be read".into()),
        Some(s) => {
            if status::is_lost(s, u.lost.as_deref()) {
                say("the last update was not applied at the restart".into());
            }
            match &s.staged {
                Some(new) if new.download_only => say(format!("a version{} is downloaded, not set for the restart", number(new.version.as_deref()))),
                Some(new) => say(format!("a version{} is downloaded and waits for the restart", number(new.version.as_deref()))),
                None if s.available.is_some() => say("the last check saw another version, not downloaded".into()),
                None => {}
            }
        }
    }
    text
}

/// What has to be asked or looked up. It can take a few seconds, so never call it on the window's thread.
pub struct Found {
    pub system: Option<Failed>,
    pub own: Option<Failed>,
    pub updates: Updates,
}

/// The names of the failed units, or None when systemd does not answer in three seconds.
fn ask(systemctl: &str, own: bool) -> Option<String> {
    let out = Command::new("timeout").args(["-k", "1", "3", systemctl, if own { "--user" } else { "--system" },
        "list-units", "--state=failed", "--plain", "--no-legend", "--full", "--no-pager"])
        .env("LC_ALL", "C").env("SYSTEMD_COLORS", "0").stdin(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn look() -> Found {
    look_with("systemctl", Path::new("/usr/lib/systemd"))
}

fn look_with(systemctl: &str, units: &Path) -> Found {
    let (system, own) = std::thread::scope(|threads| {
        let own = threads.spawn(|| ask(systemctl, true));
        (ask(systemctl, false), own.join().ok().flatten())
    });
    Found {
        system: system.map(|list| failed(&units.join("system"), &list)),
        own: own.map(|list| failed(&units.join("user"), &list)),
        updates: Updates {
            status: status::read_published().ok(),
            failed: status::read_failed(),
            left: status::read_left().is_some(),
            lost: status::read_lost(),
            last_run: status::read_looked().last_run,
            not_started: Path::new(status::UPDATE_NOT_STARTED).exists(),
        },
    }
}

/// One report: what the person wrote, and the details unless they were unticked.
#[derive(Clone, Default)]
pub struct Report {
    pub what: String,
    pub steps: String,
    /// The fields "hardware", "version" and "logs" of the form.
    pub details: Option<[String; 3]>,
}

/// `found` is None when looking took too long.
pub fn details_fields(d: &Details, found: Option<&Found>) -> [String; 3] {
    let or_unknown = |v: &str| if v.is_empty() { "unknown".to_string() } else { v.to_string() };
    let mut logs = format!("Linux kernel: {}\n", or_unknown(&d.kernel));
    logs.push_str(&failed_text("system", found.and_then(|f| f.system.as_ref())));
    logs.push_str(&failed_text("own session", found.and_then(|f| f.own.as_ref())));
    logs.push_str(&found.map_or("Updates: could not be read\n".into(), |f| updates_text(&f.updates)));
    [or_unknown(&d.model), format!("{}, build {}", or_unknown(&d.version), or_unknown(&d.build)), logs]
}

/// The details as the window shows them and "Copy text" copies them.
pub fn details_text([hardware, version, logs]: &[String; 3]) -> String {
    format!("Computer or VM: {hardware}\nNizho version: {version}\n{}", logs.trim_end())
}

impl Report {
    /// The whole report as one text, for "Copy text".
    pub fn text(&self) -> String {
        let mut text = format!("{WHAT_LABEL}\n{}\n\n{STEPS_LABEL}\n{}\n", self.what.trim(), self.steps.trim());
        if let Some(details) = &self.details {
            text.push_str(&format!("\n{}\n", details_text(details)));
        }
        text
    }

    /// The ids of the form's fields and what goes into each.
    fn fields(&self) -> Vec<(&'static str, &str)> {
        let mut all = vec![("what", self.what.trim()), ("steps", self.steps.trim())];
        if let Some([hardware, version, logs]) = &self.details {
            all.extend([("hardware", hardware.as_str()), ("version", version.as_str()), ("logs", logs.trim_end())]);
        }
        all.retain(|(_, text)| !text.is_empty());
        all
    }

    /// The address of the filled form, or None when it is too long to arrive whole. Nothing is ever cut.
    pub fn url(&self) -> Option<String> {
        let mut url = FORM_URL.to_string();
        for (id, text) in self.fields() {
            url.push_str(&format!("&{id}={}", encode(text)));
        }
        (SIGN_IN.len() + encode(&url).len() <= LONGEST).then_some(url)
    }
}

/// Somebody who is not signed in is sent to this address first, with the whole address of the form in it,
/// encoded once more. That is the longer of the two, so it sets the limit.
const SIGN_IN: &str = "https://github.com/login?return_to=";

/// GitHub's documentation gives no number, only the error "414 URI Too Long". Measured on 29 December 2026: the
/// sign-in page took 6,600 characters and refused 7,600; from about 8,000 on GitHub left the text out without a word.
const LONGEST: usize = 6000;

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            // As in GitHub's own examples. A third of the length of %20 once it is encoded again.
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    struct Root(PathBuf);
    impl Root {
        fn new(tag: &str) -> Root {
            let root = std::env::temp_dir().join(format!("nizho-help-{tag}-{}", std::process::id()));
            std::fs::create_dir_all(&root).unwrap();
            Root(root)
        }
        fn put(&self, file: &str, text: &str) {
            let p = self.0.join(file);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        /// A stand-in for systemctl.
        fn program(&self, text: &str) -> String {
            use std::os::unix::fs::PermissionsExt;
            self.put("systemctl", text);
            let p = self.0.join("systemctl");
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p.to_str().unwrap().to_string()
        }
    }
    impl Drop for Root {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn no_updates() -> Updates {
        Updates { status: None, failed: None, left: false, lost: None, last_run: None, not_started: false }
    }

    fn written(what: &str) -> Report {
        Report { what: what.into(), ..Report::default() }
    }

    /// What a web server makes of the address: the fields by name.
    fn arrives(url: &str) -> Vec<(String, String)> {
        let decode = |text: &str| {
            let (mut out, mut rest) = (Vec::new(), text.bytes());
            while let Some(b) = rest.next() {
                out.push(match b {
                    b'+' => b' ',
                    b'%' => {
                        let hex = [rest.next().unwrap(), rest.next().unwrap()];
                        u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap()
                    }
                    b => b,
                });
            }
            String::from_utf8(out).unwrap()
        };
        url.split_once('?').unwrap().1.split('&').map(|pair| {
            let (id, text) = pair.split_once('=').unwrap();
            (id.to_string(), decode(text))
        }).collect()
    }

    /// The fields of the real form: id, type and label.
    fn form() -> Vec<(String, String, String)> {
        let file = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/ISSUE_TEMPLATE/bug.yml")).expect("the form");
        file.split("\n  - type: ").skip(1).filter_map(|field| {
            let after = |key: &str| field.lines().find_map(|l| l.trim().strip_prefix(key)).map(|v| v.trim().to_string());
            Some((after("id:")?, field.lines().next()?.trim().to_string(), after("label:")?))
        }).collect()
    }

    fn full() -> Report {
        let d = Details { version: "1.0".into(), build: "44.2".into(), kernel: "7.3.1".into(), model: "Example Book 14".into() };
        Report { what: "No sound & no picture".into(), steps: "1. Open a film\n2. Wait".into(), details: Some(details_fields(&d, None)) }
    }

    #[test]
    fn every_field_the_address_fills_is_in_the_form() {
        let form = form();
        let url = full().url().unwrap();
        assert!(url.starts_with("https://github.com/nizho-os/nizho/issues/new?template=bug.yml&"), "{url}");
        let sent = arrives(&url);
        assert_eq!(sent.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["template", "what", "steps", "hardware", "version", "logs"]);
        for (id, text) in &sent[1..] {
            let (_, kind, _) = form.iter().find(|(have, ..)| have == id).unwrap_or_else(|| panic!("bug.yml has no field {id}"));
            assert!(kind == "textarea" || (kind == "input" && !text.contains('\n')), "{id} is {kind}");
        }
        let label = |id: &str| form.iter().find(|(have, ..)| have == id).unwrap().2.clone();
        assert_eq!((label("what").as_str(), label("steps").as_str()), (WHAT_LABEL, STEPS_LABEL));
        assert!(TOO_LONG.contains(WHAT_LABEL));
    }

    #[test]
    fn the_text_arrives_as_it_was_written() {
        let odd = "50 % + 1 & 2 = #3? \"quoted\"\nதமிழ் é 🙂";
        let sent = arrives(&written(odd).url().unwrap());
        assert_eq!(sent[1], ("what".to_string(), odd.to_string()));
        assert_eq!(sent.len(), 2, "empty fields are not sent: {sent:?}");
        assert_eq!(arrives(&Report::default().url().unwrap()).len(), 1);
    }

    #[test]
    fn what_is_shown_is_what_is_sent() {
        let report = full();
        let (shown, sent) = (report.text(), arrives(&report.url().unwrap()));
        for (id, text) in &sent[1..] {
            assert!(shown.contains(text.as_str()), "{id}: {text}");
        }
        assert!(details_text(report.details.as_ref().unwrap()).contains(&sent[5].1));
    }

    #[test]
    fn a_text_that_is_too_long_is_refused_and_never_cut() {
        let longest = (1..9000).take_while(|n| written(&"a".repeat(*n)).url().is_some()).last().unwrap();
        assert!((5000..6000).contains(&longest), "{longest}");
        assert_eq!(arrives(&written(&"a".repeat(longest)).url().unwrap())[1].1.len(), longest);
        // The longer way over the sign-in page counts: each of these becomes 15 characters there.
        assert!(written(&"த".repeat(450)).url().is_none());
        let long = "x\n".repeat(5000);
        assert!(written(&long).url().is_none());
        assert!(written(&long).text().contains(long.trim()));
    }

    #[test]
    fn the_details_come_from_four_files_and_no_more() {
        let root = Root::new("files");
        root.put("usr/lib/nizho-release", "1.0\n");
        root.put("proc/sys/kernel/osrelease", "7.3.1\n");
        root.put("sys/class/dmi/id/sys_vendor", "Example\n");
        root.put("sys/class/dmi/id/product_name", "Book 14\n");
        root.put("sys/class/dmi/id/product_serial", "SECRET123\n");
        root.put("etc/hostname", "my-pc\n");
        let text = details_text(&details_fields(&details(&root.0, Some("44.2".into())), None));
        for want in ["Computer or VM: Example Book 14", "Nizho version: 1.0, build 44.2", "Linux kernel: 7.3.1"] {
            assert!(text.contains(want), "{want}");
        }
        assert!(!text.contains("SECRET123") && !text.contains("my-pc"));
    }

    #[test]
    fn what_is_missing_is_said() {
        let text = details_text(&details_fields(&details(Path::new("/nonexistent-nizho-help"), None), None));
        assert_eq!(text.matches("unknown").count(), 4, "{text}");
        assert_eq!(text.matches("could not be read").count(), 3, "{text}");
    }

    #[test]
    fn details_can_be_left_out() {
        let report = Report { details: None, ..full() };
        assert!(!report.text().contains("Computer or VM") && !report.url().unwrap().contains("logs="));
    }

    #[test]
    fn odd_text_is_cut_to_one_short_line() {
        assert_eq!(clean("a\u{7}b\nsecond"), "ab");
        assert_eq!(clean(&"x".repeat(500)).len(), 80);
    }

    #[test]
    fn a_name_is_shown_only_when_the_system_brought_it() {
        let root = Root::new("units");
        for unit in ["nizhod.service", "getty@.service", "user@.service", "systemd-fsck@.service", "wg-quick@.service", "tmp.mount"] {
            root.put(unit, "");
        }
        std::fs::create_dir_all(root.0.join("anna.service.d")).unwrap();
        let list = [
            "nizhod.service                 loaded failed failed The privacy service of Anna",
            "tmp.mount loaded failed failed /tmp",
            "user@1000.service loaded failed failed User Manager for UID 1000",
            r"systemd-fsck@dev-disk-by\x2duuid-1234\x2dABCD.service loaded failed failed File System Check",
            "wg-quick@anna-home.service loaded failed failed VPN",
            "getty@tty1.service loaded failed failed x",
            "getty@tty2.service loaded failed failed x",
            r"run-media-anna-Anna\x27s\x20Photos.mount loaded failed failed /run/media/anna/Anna's Photos",
            r"dev-disk-by\x2did-nvme\x2dSERIAL99.swap loaded failed failed x",
            r"app-flatpak-org.example.Diary-4711.scope loaded failed failed x",
            r"app-org.example.Diary@4711.service loaded failed failed x",
            "backup-of-anna.service loaded failed failed x",
            "anna.service.d loaded failed failed x",
            "../user/anna.service loaded failed failed x",
            "@.service loaded failed failed x",
            "anna@ loaded failed failed x",
            "அன்னா.service loaded failed failed x",
            "",
        ].join("\n");
        let found = failed(&root.0, &list);
        let text = failed_text("system", Some(&found));
        assert_eq!(text, "Failed services, system:\n- nizhod.service\n- tmp.mount\n- user@.service\n- systemd-fsck@.service\n\
            - wg-quick@.service\n- getty@.service (2 times)\n\
            - names left out, they can be private: 1 mount, 1 swap, 1 scope, 5 services, 2 others\n");
        for private in ["anna", "Anna", "1000", "1234", "SERIAL99", "Diary", "4711", "tty1", "x20"] {
            assert!(!text.contains(private), "{private}: {text}");
        }
    }

    #[test]
    fn very_many_failed_services_stay_short_and_are_counted() {
        let root = Root::new("many");
        let mut list = String::new();
        for n in 0..300 {
            root.put(&format!("part-{n}.service"), "");
            list.push_str(&format!("part-{n}.service loaded failed failed x\nmine-{n}.service loaded failed failed x\n"));
        }
        let text = failed_text("system", Some(&failed(&root.0, &list)));
        assert_eq!(text.lines().count(), 1 + MOST_NAMES + 2);
        assert!(text.contains("- 280 more\n") && text.contains("300 services\n"), "{text}");
    }

    #[test]
    fn a_systemctl_that_hangs_or_is_missing_is_given_up() {
        let root = Root::new("hang");
        // Not even the polite signal helps, and a child holds the output open.
        let hangs = root.program("#!/bin/sh\ntrap '' TERM\necho nizhod.service\nsleep 60\n");
        let start = Instant::now();
        let found = look_with(&hangs, &root.0);
        assert!(start.elapsed() < Duration::from_secs(8), "{:?}", start.elapsed());
        assert_eq!((found.system, found.own), (None, None));
        let found = look_with("/nonexistent/systemctl", &root.0);
        assert_eq!((found.system, found.own), (None, None));
        let fails = root.program("#!/bin/sh\necho nizhod.service\nexit 1\n");
        assert_eq!(look_with(&fails, &root.0).system, None);
    }

    #[test]
    fn both_systemds_are_asked_and_each_has_its_own_units() {
        let root = Root::new("two");
        root.put("system/a.service", "");
        root.put("user/b.service", "");
        let both = root.program("#!/bin/sh\ncase $1 in --system) echo a.service x;; --user) echo b.service x; echo a.service x;; esac\n");
        let found = look_with(&both, &root.0);
        assert_eq!(found.system.unwrap().names, [("a.service".to_string(), 1)]);
        assert_eq!(found.own, Some(Failed { names: vec![("b.service".into(), 1)], hidden: vec![("service", 1)] }));
    }

    #[test]
    fn updates_in_plain_words() {
        assert_eq!(updates_text(&no_updates()), "Updates:\n- no daily run that worked is noted\n- the state of the versions could not be read\n");
        let json = |staged: &str| format!(r#"{{"apiVersion":"org.containers.bootc/v1","kind":"BootcHost","spec":{{}},"status":{{"booted":
            {{"image":{{"image":{{"image":"registry.example/anna/private"}},"version":"44.2","imageDigest":"sha256:run"}},"incompatible":false,"pinned":false}},
            "staged":{staged},"rollback":null,"rollbackQueued":false}}}}"#);
        let status = |staged: &str| Some(status::parse_status(&json(staged)).expect("status"));
        let quiet = Updates { status: status("null"), last_run: Some(1_798_502_400), ..no_updates() };
        assert_eq!(updates_text(&quiet), "Updates:\n- the daily run last worked on 2026-12-29\n");
        let waits = status(r#"{"image":{"image":{"image":"registry.example/anna/private"},"version":"44.3","imageDigest":"sha256:new"},"incompatible":false,"pinned":false}"#);
        let failed = |version: &str| Some(status::Failed { digest: "sha256:bad".into(), built: None, version: Some(version.into()), check_failed: true });
        let text = updates_text(&Updates { status: waits, failed: failed("44.1"), left: true, not_started: true, ..no_updates() });
        for want in ["could not be started", "an update (44.1) did not finish starting, one of Nizho's checks failed", "went back", "a version (44.3) is downloaded and waits"] {
            assert!(text.contains(want), "{want}: {text}");
        }
        assert!(!text.contains("anna") && !text.contains("sha256"));
        let lost = Updates { status: status("null"), lost: Some("sha256:run".into()), ..no_updates() };
        assert!(updates_text(&lost).contains("was not applied at the restart"));
        // A version that is not a number could be anything.
        assert!(!updates_text(&Updates { failed: failed("anna's build"), ..no_updates() }).contains("anna"));
    }
}
