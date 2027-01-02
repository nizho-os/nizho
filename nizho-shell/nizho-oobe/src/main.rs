// nizho-oobe — Nizho first-run setup.
// Runs unprivileged inside a `cage` kiosk compositor at first boot (see the
// Containerfile). Creates the account through a tight sudo helper, then
// reboots into the desktop. Writes the same /var/lib/nizho-firstboot-done
// flag the TUI fallback uses, so only one runs.
//
// Shape: "hello world" decoding from noise, a light/dark choice, then only what is
// needed to start (name, password, how to sign in), a live privacy check read
// from nizhod, and finally "hello <name>". No online account, no ads, no
// second setup.
//
// NIZHO_OOBE_PREVIEW=<page> opens it windowed at a page for design review
// (hello, look, accent, name, password, computer, zone, language, signin, phone, privacy, wheel, working, bye) and never
// creates an account or reboots. Setup opens in the dark look so the first
// screens are not a full-brightness white panel in a dim room (reported on real
// hardware); NIZHO_OOBE_THEME=light previews the light look.
// NIZHO_OOBE_ACCENT=blue (preview only) starts the preview with the Blue accent chosen.
// NIZHO_OOBE_SHOT=<file.png> (preview only) renders the window to a PNG and
// quits.

use nizho_shell_common::{a11y, announce, motion, BrowserSandbox, DiskUnlock, DnsStatus, SandboxStatus};
use gtk4::cairo;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use adw::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

mod ridge;
mod tutorial;

const APP_ID: &str = "org.nizho.oobe";

const PHONE_TEXT: &str = "KDE Connect lets your phone and this computer share files, notifications and the clipboard \
over your home network. If you say yes, phones can connect only on networks you mark as home. \
On other networks the ports stay closed, but other devices there can still see that this computer runs KDE Connect. \
You mark your home network, or change this, in Settings, Wi-Fi.";

/// The words of Settings, and where to change it: here is no switch for it.
const PRIVATE_ADDRESS: &str = "On Wi-Fi, a made-up hardware address for each network name, the same each time you return. On a cable, one for each saved connection, usually shared by every cable network. You can choose the real one in Settings.";

/// The six lines of the privacy page: name and what the setting does, in the order of its rows.
const PRIVACY_LINES: [(&str, &str); 6] = [
    ("Encrypted DNS", "Nizho starts with encrypted system DNS lookups. A server you set for a network in place of its automatic one is used even when it isn't encrypted."),
    ("Private network address", PRIVATE_ADDRESS),
    ("Computer name", nizho_shell_common::COMPUTER_NAME_WORDS),
    ("Temporary IPv6 addresses", "Uses temporary IPv6 addresses that change over time."),
    ("Sandboxed browser", "Opens Firefox in a sandbox. Of your files it sees only Downloads, its own folder, and files you have picked in the file dialog."),
    ("Firewall", nizho_shell_common::FIREWALL_WORDS),
];

fn main() {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    std::process::exit(app.run().value());
}

// ── account creation ──────────────────────────────────────────────────────────

// Privileged account creation is delegated to /usr/libexec/nizho-oobe-apply
// via a tight NOPASSWD sudo rule (see Containerfile). nizho-oobe itself runs
// UNPRIVILEGED inside the nizhosetup login session, so it must not touch /etc or
// run useradd directly. The password is passed on stdin, never in argv.
// `dev` is the optional version control from Advanced options: the tools
// ("vara", "git" or "vara,git") plus the name and email for commits. `zone` is the time
// zone the user picked, a tz database name such as Europe/Berlin. `accent` is "green" or "blue".
/// The arguments for `sudo -n nizho-oobe-apply`, in the order the helper reads them. The phone
/// link answer is "yes" or "no". Everything is passed, so a missing answer cannot mean yes.
fn apply_args(user: &str, autologin: bool, dark: bool, host: &str,
              dev: Option<(String, String, String)>, zone: &str, accent: &str, locale: &str, keyboard: &str,
              phone: bool, typing: &str) -> Vec<String> {
    let mut args = vec![
        "-n".to_string(),
        "/usr/libexec/nizho-oobe-apply".to_string(),
        user.to_string(),
        if autologin { "1" } else { "0" }.to_string(),
        if dark { "dark" } else { "light" }.to_string(),
        host.to_string(),
    ];
    // The helper reads the version control as three arguments, then the time zone, so with
    // no version control they are passed empty.
    match dev {
        Some((tools, name, email)) => args.extend([tools, name, email]),
        None => args.extend([String::new(), String::new(), String::new()]),
    }
    args.push(zone.to_string());
    args.push(accent.to_string());
    args.push(locale.to_string());
    args.push(keyboard.to_string());
    args.push(if phone { "yes" } else { "no" }.to_string());
    args.push(typing.to_string());
    args
}

fn create_account(user: &str, pass: &str, autologin: bool, dark: bool, host: &str,
                  dev: Option<(String, String, String)>, zone: &str, accent: &str, locale: &str, keyboard: &str,
                  phone: bool, typing: &str) -> Result<Vec<String>, String> {
    let mut sudo = std::process::Command::new("sudo");
    sudo.args(apply_args(user, autologin, dark, host, dev, zone, accent, locale, keyboard, phone, typing));
    run_helper(&mut sudo, pass)
}

/// Runs the helper. Ok: what it could not set, in its own words. Err: why there is no account.
fn run_helper(helper: &mut std::process::Command, pass: &str) -> Result<Vec<String>, String> {
    use std::io::Write;
    // A file, not a pipe: a program that the helper leaves running would keep a pipe open, and setup would wait for it.
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into);
    let words = dir.join(format!("nizho-setup-words-{}", std::process::id()));
    let mut child = helper
        .stdin(std::process::Stdio::piped())
        .stderr(std::fs::File::create(&words).map_err(|e| format!("{}: {e}", words.display()))?)
        .spawn()
        .map_err(|e| format!("sudo nizho-oobe-apply: {e}"))?;
    // A helper that refuses ends without reading this. What it said counts then, not the closed pipe.
    let written = child.stdin.take().ok_or("apply: no stdin")?.write_all(format!("{pass}\n").as_bytes());
    let status = child.wait().map_err(|e| format!("apply wait: {e}"))?;
    let said = String::from_utf8_lossy(&std::fs::read(&words).unwrap_or_default()).into_owned();
    let _ = std::fs::remove_file(&words);
    eprint!("{said}");
    let (warnings, reasons): (Vec<&str>, Vec<&str>) =
        said.lines().filter_map(|l| l.strip_prefix("nizho-oobe-apply: ")).partition(|l| l.starts_with("warning: "));
    if !status.success() {
        let (keep, reasons): (Vec<&str>, Vec<&str>) = reasons.into_iter().partition(|l| *l == KEEP_NAME);
        let why = reasons.last().map_or_else(|| format!("account setup failed ({status})"), |r| r.to_string());
        return Err(if keep.is_empty() { why } else { format!("{why}; {KEEP_NAME}") });
    }
    written.map_err(|e| format!("apply write: {e}"))?;
    Ok(warnings.iter().map(|w| w.trim_start_matches("warning: ").to_string()).collect())
}

fn valid_username(u: &str) -> bool {
    let mut c = u.chars();
    match c.next() {
        Some(f) if f.is_ascii_lowercase() => {}
        _ => return false,
    }
    u.len() <= 31
        && u.chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

/// Does the system use this name itself, for an account or a group of its own? `passwd` is the name's line in the list
/// of accounts, `group` whether a group has it, `me` the account setup runs in. The account of a person is not the
/// system's: it can be one that setup began earlier, and only the helper knows.
fn name_of_the_system(user: &str, passwd: Option<&str>, group: bool, me: &str) -> bool {
    match passwd.map(|line| line.split(':').nth(2).and_then(|uid| uid.parse::<u32>().ok())) {
        Some(uid) => user == me || !uid.is_some_and(|uid| (1000..60000).contains(&uid)),
        None => group,
    }
}

/// The same, asked of this computer. When it cannot be asked the answer is no: the helper looks again.
fn system_has(user: &str) -> bool {
    let get = |list: &str| std::process::Command::new("getent").args([list, user]).stderr(std::process::Stdio::null()).output()
        .ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    name_of_the_system(user, get("passwd").as_deref(), get("group").is_some(), &glib::user_name().to_string_lossy())
}

/// The helper's last line when it stopped after it began the account.
const KEEP_NAME: &str = "keep the same username to continue";

/// Why there is no account: what the person reads, and whether another name (true) or another try (false) can help.
fn no_account_words(why: &str) -> (String, bool) {
    if ["choose another username", "choose a new username", "use that username", "invalid username"].iter().any(|w| why.contains(w)) {
        let mut letters = why.chars();
        return (letters.next().map_or(String::new(), |c| c.to_uppercase().to_string()) + letters.as_str() + ".", true);
    }
    let (why, keep) = match why.strip_suffix(KEEP_NAME) {
        Some(why) => (why.trim_end_matches("; "), "Keep the same name and choose"),
        None => (why, "Choose"),
    };
    (format!("Your account could not be made. {keep} Finish setup again. If it fails again, photograph this: {why}"), false)
}

/// A computer name: letters, numbers and hyphens, starting with a letter, up to 30 characters.
/// The same rule nizho-oobe-apply enforces.
fn valid_hostname(h: &str) -> bool {
    let b = h.as_bytes();
    !b.is_empty()
        && b.len() <= 30
        && b[0].is_ascii_lowercase()
        && b[b.len() - 1] != b'-'
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// A time zone name as the tz database spells it: one to three parts of letters, digits, `_`,
/// `+` and `-`, joined by `/` (Europe/Berlin, America/Argentina/Buenos_Aires, Etc/GMT+5).
/// The same rule nizho-oobe-apply enforces, which also checks the zone file exists.
fn valid_zone(z: &str) -> bool {
    let parts: Vec<&str> = z.split('/').collect();
    (1..=3).contains(&parts.len())
        && parts.iter().all(|p| {
            !p.is_empty() && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'+' || c == b'-')
        })
}

/// The zone names in the tz database's own table (the third column of zone1970.tab), plus UTC,
/// sorted. Falls back to UTC alone if the table cannot be read.
fn parse_zone_table(table: &str) -> Vec<String> {
    let mut zones: Vec<String> = table
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split('\t').nth(2))
        .map(|z| z.trim().to_string())
        .filter(|z| valid_zone(z))
        .collect();
    zones.push("UTC".to_string());
    zones.sort();
    zones.dedup();
    zones
}

/// The first widget of type `T` inside `w`, depth first. For reaching parts GTK builds itself.
fn descendant<T: IsA<gtk4::Widget>>(w: &gtk4::Widget) -> Option<T> {
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Ok(t) = c.clone().downcast::<T>() { return Some(t); }
        if let Some(t) = descendant::<T>(&c) { return Some(t); }
        child = c.next_sibling();
    }
    None
}

fn load_zones() -> Vec<String> {
    let table = std::fs::read_to_string("/usr/share/zoneinfo/zone1970.tab").unwrap_or_default();
    parse_zone_table(&table)
}

/// What the clock reads in a zone right now, for the line under the list. Asks `date`, so
/// the answer comes from the same tz database the system will use. Nothing leaves the machine.
fn local_time_in(zone: &str) -> Option<String> {
    if !valid_zone(zone) { return None; }
    let out = std::process::Command::new("date")
        .env("TZ", zone)
        .arg("+%a %-d %b, %H:%M")
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

// ── live privacy state (read-only, from nizhod over the system bus) ────────────

/// One control's state as nizhod reports it: Some(true) on, Some(false) off,
/// None while nizhod is still starting or didn't answer.
type Reading = Option<bool>;

struct Privacy {
    dns: Reading,
    mac: Reading,
    hostname: Reading,
    ipv6: Reading,
    sandbox: Reading,
    firewall: Reading,
}

fn fresh_privacy_check(last: u64, now: u64) -> bool {
    last != 0 && now.checked_sub(last).is_some_and(|age| age < 90)
}

async fn read_privacy() -> Option<Privacy> {
    let bus = gio::bus_get_future(gio::BusType::System).await.ok()?;
    let reply = bus
        .call_future(
            Some("org.nizho.nizhod"),
            "/org/nizho/nizhod",
            "org.freedesktop.DBus.Properties",
            "GetAll",
            Some(&("org.nizho.nizhod",).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            3000,
        )
        .await
        .ok()?;
    let dict = glib::VariantDict::new(Some(&reply.child_value(0)));
    let last = dict.lookup::<u64>("LastCheck").ok().flatten()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    if !fresh_privacy_check(last, now) { return None; }
    let s = |k: &str| dict.lookup::<String>(k).ok().flatten();
    let b = |k: &str| dict.lookup::<bool>(k).ok().flatten();
    // Same health rules nizhod itself uses (nizhod/src/state.rs).
    let dns = s("DnsStatus").map(DnsStatus::from).and_then(|d| match d {
        DnsStatus::Unknown(_) => None,
        d => Some(d.is_encrypted()),
    });
    let sandbox = match (s("SandboxStatus").map(SandboxStatus::from), s("BrowserSandbox").map(BrowserSandbox::from)) {
        (Some(SandboxStatus::Unknown(_)), _) | (_, Some(BrowserSandbox::Unknown(_))) | (None, _) | (_, None) => None,
        (Some(st), Some(br)) => Some(st.is_active() && br.is_isolated()),
    };
    Some(Privacy { dns, mac: b("MacRandomization"), hostname: b("HostnamePrivacy"), ipv6: b("Ipv6Privacy"), sandbox, firewall: b("Firewall") })
}

// ── look ──────────────────────────────────────────────────────────────────────

// Editorial and quiet: flat canvas, serif headings, one solid action colour.
// No cards, gradients, glows or blurred shapes. Every colour used is set here
// (both looks), so nothing from the host theme can leak through.
/// The languages the setup offers, as (name in that language, locale, keyboard layout to suggest).
/// Tamil and Hindi keep the US layout, for passwords and commands, and get their letters from TYPING.
const LANGUAGES: &[(&str, &str, &str)] = &[
    ("English (United States)", "en_US.UTF-8", "us"),
    ("English (United Kingdom)", "en_GB.UTF-8", "gb"),
    ("English (India)", "en_IN.UTF-8", "us"),
    ("தமிழ் (Tamil)", "ta_IN.UTF-8", "us"),
    ("हिन्दी (Hindi)", "hi_IN.UTF-8", "us"),
    ("Deutsch (German)", "de_DE.UTF-8", "de"),
    ("Français (French)", "fr_FR.UTF-8", "fr"),
    ("Español (Spanish)", "es_ES.UTF-8", "es"),
    ("Português (Brasil)", "pt_BR.UTF-8", "br"),
    ("Italiano (Italian)", "it_IT.UTF-8", "it"),
    ("Nederlands (Dutch)", "nl_NL.UTF-8", "nl"),
    ("Polski (Polish)", "pl_PL.UTF-8", "pl"),
    ("Русский (Russian)", "ru_RU.UTF-8", "ru"),
    ("日本語 (Japanese)", "ja_JP.UTF-8", "jp"),
    ("한국어 (Korean)", "ko_KR.UTF-8", "kr"),
    ("简体中文 (Chinese)", "zh_CN.UTF-8", "cn"),
];

/// The line under the lists of the language page.
const LANGUAGE_NOTE: &str = "You type with this keyboard from the next page on; for that the screen can go dark for a moment. The language applies from your first sign-in. How much of the desktop is translated depends on it. You can change both later in Settings.";
/// For a layout that is not in the image's compared list, also when that list is empty.
fn other_keyboard_note(first: &str) -> String {
    format!("Your name and password are typed with {first}, not with this keyboard. The sign-in, the lock screen and the desktop have both: press Alt and Shift together to switch. You can change this later in Settings.")
}

/// What the language page says about the chosen keyboard: whether the name and password are typed with it. `first` is
/// the name of the one this window types with (`now`).
fn keyboard_note(compared: &str, chosen: &str, now: &str, first: &str) -> String {
    if chosen == now || keymap_of(compared, chosen).is_some() { LANGUAGE_NOTE.into() } else { other_keyboard_note(first) }
}

/// Typing next to the normal keyboard, as (what the list shows, the helper's name for it, what to know).
const TYPING: &[(&str, &str, &str)] = &[
    ("Nothing else", "", ""),
    ("Tamil, by sound", "ta-sound", "Type vanakkam for வணக்கம். Capitals pick the other letter: N is ண, L is ள, R is ற."),
    ("Tamil, Tamil99 keyboard", "ta-tamil99", "Each key types the Tamil letter it has on a Tamil99 keyboard."),
    ("Hindi, by sound", "hi-sound", "Type namaste for नमस्ते. Write a final a too: bhaarata for भारत."),
    ("Hindi, InScript keyboard", "hi-inscript", "Each key types the Hindi letter it has on an InScript keyboard."),
];

/// The place in TYPING to suggest for a language.
fn typing_for(locale: &str) -> u32 {
    let code = match locale { "ta_IN.UTF-8" => "ta-sound", "hi_IN.UTF-8" => "hi-sound", _ => "" };
    TYPING.iter().position(|t| t.1 == code).unwrap_or(0) as u32
}

/// The line under the typing list. It says how to switch only when there is something to switch to.
fn typing_note(at: u32) -> String {
    match TYPING.get(at as usize) {
        Some((_, code, about)) if !code.is_empty() =>
            format!("{about} Windows key + Space switches to it and back. Each app starts in your normal keyboard."),
        _ => String::new(),
    }
}

/// A locale as the helper accepts it: `ta_IN.UTF-8`.
fn valid_locale(l: &str) -> bool {
    let Some((lc, rest)) = l.split_once('_') else { return false };
    let Some((cc, enc)) = rest.split_once('.') else { return false };
    (2..=3).contains(&lc.len()) && lc.bytes().all(|b| b.is_ascii_lowercase())
        && cc.len() == 2 && cc.bytes().all(|b| b.is_ascii_uppercase()) && enc == "UTF-8"
}

/// A keyboard layout code as the helper accepts it: two to eight lower-case letters.
fn valid_layout(k: &str) -> bool {
    let (layout, variant) = split_code(k);
    (2..=8).contains(&layout.len())
        && layout.bytes().all(|b| b.is_ascii_lowercase())
        && variant.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && (!k.contains('(') || !variant.is_empty())
}

/// "de" is ("de", ""), "us(dvorak)" is ("us", "dvorak"): the way XKB writes a layout with its variant.
fn split_code(code: &str) -> (&str, &str) {
    code.strip_suffix(')').and_then(|c| c.split_once('(')).unwrap_or((code, ""))
}

/// The layouts in the system's own list (the `! layout` section of evdev.lst), as (code, name), sorted by name.
fn parse_layouts(lst: &str) -> Vec<(String, String)> {
    let mut on = false;
    let mut out = Vec::new();
    for line in lst.lines() {
        if let Some(h) = line.strip_prefix("! ") { on = h.trim() == "layout"; continue; }
        if !on { continue; }
        let t = line.trim();
        if let Some((code, name)) = t.split_once(char::is_whitespace) {
            if valid_layout(code) { out.push((code.to_string(), name.trim().to_string())); }
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

/// The keyboard from the installer, when the list has it. The list has no variants, so one is put into it.
fn installed_layout(set: &str, compared: &str, layouts: &mut Vec<(String, String)>) -> Option<String> {
    if !split_code(set).1.is_empty() {
        layouts.insert(0, (set.into(), compared_row(compared, set)?[3].into()));
    }
    layouts.iter().any(|(c, _)| c == set).then(|| set.to_string())
}

/// What the sign-in and the desktop get. A keyboard this window did not type with comes second, behind the one the
/// name and password were typed with: one without Latin letters, or one the window could not start again with.
fn keyboards_to_set(chosen: &str, first: &str) -> String {
    if chosen == first { chosen.into() } else { format!("{first},{chosen}") }
}

fn compared_row<'a>(list: &'a str, code: &str) -> Option<Vec<&'a str>> {
    list.lines().map(|l| l.split('\t').collect::<Vec<_>>()).find(|r| r.len() == 6 && (r[1], r[2]) == split_code(code))
}

/// The console keymap of a layout the setup can type with, from the image's compared list (system/nizho-keyboards).
/// None for a layout without Latin letters: the username and most passwords can't be typed with it.
fn keymap_of(list: &str, layout: &str) -> Option<String> {
    compared_row(list, layout).map(|r| r[0].to_string())
}

/// The choices so far, for the setup that starts again with another keyboard (system/nizho-setup-profile). The first
/// line is the keymap. The password is not among them.
fn keep_choices(keymap: &str, choices: &[(&str, String)]) -> String {
    let mut out = format!("{keymap}\n");
    for (k, v) in choices {
        out.push_str(&format!("{k}={}\n", v.replace('\n', " ")));
    }
    out
}

fn kept_choices(text: &str) -> std::collections::HashMap<String, String> {
    text.lines().skip(1).filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// The keyboard this window types with.
fn typing_with() -> String {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let layout = set("XKB_DEFAULT_LAYOUT").unwrap_or_else(|| "us".into());
    match set("XKB_DEFAULT_VARIANT") { Some(v) => format!("{layout}({v})"), None => layout }
}

fn load_layouts() -> Vec<(String, String)> {
    let mut l = parse_layouts(&std::fs::read_to_string("/usr/share/X11/xkb/rules/evdev.lst").unwrap_or_default());
    if l.is_empty() { l.push(("us".to_string(), "English (US)".to_string())); }
    l
}

fn css(dark: bool) -> String {
    let (bg, fg, muted, faint, line, hover, pfg, phover, off) = if dark {
        ("#101114", "#f1f1f1", "#a6a6a6", "#8c8c8c", "#3b3e45", "#1c1e22", "#101114", "#d6d6d6", "#3b3e45")
    } else {
        // A soft paper white instead of #ffffff: pure white at full brightness was
        // painful on real hardware. Text keeps at least 4.5:1 contrast.
        ("#f3f2ee", "#111111", "#5c5c5c", "#6b6b6b", "#d0cfca", "#e8e7e3", "#f3f2ee", "#2b2b2b", "#d6d5d0")
    };
    // The line under an input or dropdown is a control, so it needs 3:1 against the page (WCAG 1.4.11);
    // `line` is the quiet divider colour and is only used where nothing is being clicked or typed.
    let fieldline = if dark { "#6b6f78" } else { "#7a7a74" };
    format!(
        "
window, stack, .oobe-root, .oobe-page {{ background-color: {bg}; color: {fg}; }}
* {{ font-family: 'Inter', 'Noto Sans', sans-serif; }}

.oobe-type {{ font-family: 'JetBrains Mono', 'Noto Sans Mono', monospace; font-size: 64px; font-weight: 400; color: {fg}; }}
.oobe-fade {{ opacity: 0; transition: opacity 700ms ease-out; }}
.oobe-fade.in {{ opacity: 1; }}
.oobe-hint {{ font-size: 15px; color: {faint}; }}
.oobe-mono {{ font-family: 'JetBrains Mono', 'Noto Sans Mono', monospace; font-size: 12px; color: {faint}; }}

.oobe-brand {{ font-size: 14px; font-weight: 600; color: {fg}; }}
.oobe-step {{ font-size: 13px; color: {fg}; }}

.oobe-title {{ font-family: 'Noto Serif', serif; font-size: 44px; font-weight: 500; color: {fg}; }}
.oobe-sub {{ font-size: 17px; color: {muted}; }}
.oobe-note {{ font-size: 14px; color: {faint}; }}
.oobe-tstep {{ font-size: 16px; color: {faint}; }}
.oobe-tstep.now {{ color: {fg}; font-weight: 600; }}
.oobe-tstep.done {{ color: {muted}; }}
.oobe-err {{ font-size: 14px; color: {err}; }}

entry.oobe-field, passwordentry.oobe-field {{
  background: none; background-color: transparent; color: {fg};
  border: none; border-bottom: 1.5px solid {fieldline}; border-radius: 0;
  box-shadow: none; outline: none; font-size: 24px; min-height: 54px; padding: 0 2px;
}}
entry.oobe-field:focus-within, passwordentry.oobe-field:focus-within {{
  border-bottom: 1.5px solid {fg}; box-shadow: none; outline: none;
}}
entry.oobe-field text, passwordentry.oobe-field text {{ background: none; color: {fg}; caret-color: {fg}; }}
entry.oobe-field text placeholder, passwordentry.oobe-field text placeholder {{ color: {faint}; opacity: 1; }}
passwordentry.oobe-field image {{ color: {faint}; }}
dropdown.oobe-field > button {{
  background: none; background-color: transparent; color: {fg};
  border: none; border-bottom: 1.5px solid {fieldline}; border-radius: 0;
  box-shadow: none; outline: none; min-height: 54px; padding: 0 2px;
}}
dropdown.oobe-field > button:hover, dropdown.oobe-field > button:focus-visible, dropdown.oobe-field > button:checked {{
  background: none; background-color: transparent; border-bottom: 1.5px solid {fg}; box-shadow: none; outline: none;
}}
dropdown.oobe-field > button label {{ font-size: 24px; font-weight: 400; color: {fg}; }}
dropdown.oobe-field > button image {{ color: {faint}; }}

button.oobe-primary {{
  background: none; background-color: {fg}; color: {pfg};
  border: none; border-radius: 999px; box-shadow: none;
  min-height: 50px; padding: 0 30px; font-size: 16px; font-weight: 600;
}}
button.oobe-primary:hover {{ background-color: {phover}; }}
button.oobe-primary:disabled {{ background-color: {off}; color: {pfg}; }}
button.oobe-back {{
  background: none; background-color: transparent; color: {fg};
  border: none; box-shadow: none; min-height: 50px; padding: 0 16px; font-size: 16px; border-radius: 999px;
}}
button.oobe-back:hover {{ background-color: {hover}; }}
button.oobe-primary:focus-visible, button.oobe-back:focus-visible, checkbutton.oobe-tool:focus-visible {{ outline: 2px solid {faint}; outline-offset: 2px; }}

button.oobe-tile {{
  background: none; background-color: transparent; border-radius: 16px; padding: 10px;
  border: 1.5px solid {line}; box-shadow: none; color: {fg};
}}
button.oobe-tile:hover {{ background-color: {hover}; }}
button.oobe-tile:checked {{ background-color: transparent; border: 2px solid {fg}; }}
button.oobe-tile:focus-visible {{ outline: 2px solid {faint}; outline-offset: 2px; }}
.oobe-tile-name {{ font-size: 16px; font-weight: 600; color: {fg}; }}

checkbutton.oobe-choice {{ padding: 14px 0; color: {fg}; }}
checkbutton.oobe-choice radio {{
  background: none; background-color: {bg}; border: 1.5px solid {faint};
  min-width: 18px; min-height: 18px; box-shadow: none; color: {pfg};
}}
checkbutton.oobe-choice radio:checked {{ background-color: {fg}; border-color: {fg}; }}
/* Keyboard focus: no coloured pill round the row; a quiet ring on the dot, like the tiles. */
checkbutton.oobe-choice:focus-visible, checkbutton.oobe-choice:focus {{ outline: none; box-shadow: none; }}
checkbutton.oobe-choice:focus-visible radio {{ outline: 2px solid {faint}; outline-offset: 3px; }}
.oobe-choice-title {{ font-size: 18px; font-weight: 600; color: {fg}; }}
expander.oobe-adv title {{ font-size: 15px; color: {muted}; min-height: 32px; padding: 4px 0; }}
expander.oobe-adv arrow {{ color: {muted}; }}
checkbutton.oobe-tool {{ padding: 8px 0; color: {fg}; }}
checkbutton.oobe-tool check {{
  background: none; background-color: {bg}; border: 1.5px solid {faint}; border-radius: 4px;
  min-width: 18px; min-height: 18px; box-shadow: none; color: {pfg};
}}
checkbutton.oobe-tool check:checked {{ background-color: {fg}; border-color: {fg}; }}
entry.oobe-field.small {{ font-size: 18px; min-height: 44px; }}
.oobe-choice-sub {{ font-size: 15px; color: {muted}; }}

scrollbar.oobe-bar, scrollbar.oobe-bar trough {{ background: none; border: none; box-shadow: none; padding: 0; margin: 0; }}
scrollbar.oobe-bar slider {{ min-width: 6px; min-height: 40px; margin: 0; border: none; border-radius: 3px; background-color: {fieldline}; }}
scrollbar.oobe-bar slider:hover, scrollbar.oobe-bar slider:active {{ background-color: {fg}; }}
separator.oobe-more {{ min-height: 1px; background: none; background-color: {line}; }}

.oobe-dot {{ min-width: 9px; min-height: 9px; border-radius: 5px; background-color: {line}; }}
.oobe-dot.ok {{ background-color: #12a06e; }}
.oobe-dot.warn {{ background-color: #d97706; }}
.oobe-row-title {{ font-size: 17px; font-weight: 600; color: {fg}; }}
.oobe-row-sub {{ font-size: 15px; color: {muted}; }}
.oobe-row-state {{ font-size: 14px; font-weight: 600; color: {ok}; }}
.oobe-row-state.off {{ color: {faint}; }}
.oobe-row-state.warn {{ color: {warn}; }}
.oobe-row-act {{ font-size: 14px; color: {warn}; }}
button.oobe-back:disabled {{ color: {faint}; opacity: 0.5; }}
",
        err = if dark { "#ff8a80" } else { "#b42318" },
        ok = if dark { "#3ddc97" } else { "#007c3d" },
        warn = if dark { "#fbbf5c" } else { "#b45309" },
    )
}

fn label(text: &str, class: &str) -> gtk4::Label {
    let l = gtk4::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l.set_halign(gtk4::Align::Start);
    l.set_wrap(true);
    l
}

/// The blank space under the text of a page.
const BLANK_BELOW: i32 = 24;

/// A setup page: title, subtitle, then `body`, in a centred column at most
/// 640px wide. It scrolls when the screen is short or text is enlarged, so
/// nothing ever ends up out of reach, and then a scroll bar stays in view
/// and a line marks where the text goes on below.
fn page(title: &gtk4::Label, sub: &gtk4::Label, body: &impl IsA<gtk4::Widget>) -> gtk4::Overlay {
    // A named group: a screen reader says the page's title, and the text in it, when the focus comes into it.
    let col = gtk4::Box::builder().orientation(gtk4::Orientation::Vertical).accessible_role(gtk4::AccessibleRole::Group).build();
    col.add_css_class("oobe-page");
    sub.set_margin_top(14);
    body.as_ref().set_margin_top(40);
    a11y::name(&col, &title.text());
    col.append(title);
    col.append(sub);
    col.append(body);
    let clamp = adw::Clamp::builder()
        .maximum_size(640)
        .tightening_threshold(520)
        .child(&col)
        // Anchored to the top, not centred: a short page used to sit lower than a tall one, so the
        // heading jumped from step to step. Now every heading starts at the same height.
        .valign(gtk4::Align::Start)
        .margin_start(24)
        .margin_end(24)
        .margin_top(80)
        .margin_bottom(BLANK_BELOW)
        .build();
    let scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::External)
        .child(&clamp)
        .build();
    // Over the page and not beside it, so the text stays where it is on the other pages.
    let at = scroll.vadjustment();
    let bar = gtk4::Scrollbar::builder().orientation(gtk4::Orientation::Vertical).adjustment(&at).halign(gtk4::Align::End).margin_top(12).margin_bottom(12).margin_end(44).build();
    bar.add_css_class("oobe-bar");
    let more = gtk4::Separator::builder().valign(gtk4::Align::End).margin_start(44).margin_end(44).can_target(false).build();
    more.add_css_class("oobe-more");
    let whole = gtk4::Overlay::builder().child(&scroll).build();
    whole.add_overlay(&more);
    whole.add_overlay(&bar);
    let show = move |at: &gtk4::Adjustment| {
        // Only the blank space under the text is no reason to scroll.
        let hidden = at.upper() - at.page_size() - f64::from(BLANK_BELOW);
        bar.set_visible(hidden > 0.0);
        more.set_visible(hidden - at.value() > 0.0);
    };
    show(&at);
    at.connect_changed(show.clone());
    at.connect_value_changed(show);
    whole
}

/// Reveals `text` in `l` as if decrypting it: every letter starts as
/// scrambled characters in faint Nizho green, then locks into place left to
/// right. Monospace keeps the width steady while the glyphs churn.
fn decode_out(l: &gtk4::Label, text: &str, done: impl Fn() + 'static) {
    const NOISE: &[char] = &[
        'a', 'e', 'k', 'r', 'x', 'z', 'q', 'v', '0', '1', '3', '7', '8', '#', '%', '*', '+', '=', '/', '<', '>', '&',
    ];
    const TICK: u64 = 45; // ms between glyph changes
    const LEAD: u64 = 380; // scramble alone before the first letter locks
    const STEP: u64 = 95; // gap between letters locking
    // A screen reader would otherwise read the random glyphs while they scramble.
    l.update_property(&[gtk4::accessible::Property::Label(text)]);
    // With animations off, show the finished text at once.
    if !motion::animations_enabled() {
        l.set_text(text);
        done();
        return;
    }
    let chars: Vec<char> = text.chars().collect();
    let started = std::time::Instant::now();
    let l = l.clone();
    glib::timeout_add_local(Duration::from_millis(TICK), move || {
        let t = started.elapsed().as_millis() as u64;
        let mut markup = String::new();
        let mut locked = 0;
        for (i, &c) in chars.iter().enumerate() {
            if c == ' ' || t >= LEAD + i as u64 * STEP {
                markup.push_str(&glib::markup_escape_text(&c.to_string()));
                locked += 1;
            } else {
                let n = NOISE[glib::random_int_range(0, NOISE.len() as i32) as usize];
                markup.push_str(&format!(
                    "<span foreground=\"#4db491\" fgalpha=\"60%\">{}</span>",
                    glib::markup_escape_text(&n.to_string())
                ));
            }
        }
        l.set_markup(&markup);
        if locked == chars.len() {
            done();
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}

/// The large monospace line the opening and closing messages decode into.
fn typed_line() -> (gtk4::Box, gtk4::Label) {
    let l = gtk4::Label::new(None);
    l.add_css_class("oobe-type");
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    row.set_halign(gtk4::Align::Center);
    row.append(&l);
    (row, l)
}

fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

/// Small desktop mock-up for the light/dark tiles.
fn draw_mock(cr: &cairo::Context, w: f64, h: f64, dark: bool) {
    let rgb = |cr: &cairo::Context, c: u32| {
        cr.set_source_rgb(((c >> 16) & 255) as f64 / 255.0, ((c >> 8) & 255) as f64 / 255.0, (c & 255) as f64 / 255.0)
    };
    let (desk, bar, win, head, text, dock) = if dark {
        (0x16181d, 0x0d0e11, 0x23262d, 0x2c3038, 0x5a606b, 0x2c3038)
    } else {
        (0xe9edf2, 0xf9fafb, 0xffffff, 0xf1f3f6, 0xcdd3db, 0xffffff)
    };
    rounded(cr, 0.0, 0.0, w, h, 10.0);
    rgb(cr, desk);
    let _ = cr.fill();
    cr.rectangle(0.0, 0.0, w, 14.0);
    rgb(cr, bar);
    let _ = cr.fill();
    let (wx, wy, ww, wh) = (w * 0.14, 30.0, w * 0.72, h - 72.0);
    rounded(cr, wx, wy, ww, wh, 6.0);
    rgb(cr, win);
    let _ = cr.fill();
    cr.rectangle(wx, wy + 6.0, ww, 12.0);
    rounded(cr, wx, wy, ww, 18.0, 6.0);
    rgb(cr, head);
    let _ = cr.fill();
    for (i, f) in [0.62, 0.48, 0.55].iter().enumerate() {
        rounded(cr, wx + 14.0, wy + 32.0 + i as f64 * 14.0, ww * f, 6.0, 3.0);
        rgb(cr, text);
        let _ = cr.fill();
    }
    rounded(cr, wx + 14.0, wy + wh - 26.0, 46.0, 14.0, 7.0);
    cr.set_source_rgb(0.302, 0.706, 0.569);
    let _ = cr.fill();
    rounded(cr, w * 0.32, h - 26.0, w * 0.36, 16.0, 8.0);
    rgb(cr, dock);
    let _ = cr.fill();
}

// ── UI ────────────────────────────────────────────────────────────────────────

fn build_ui(app: &adw::Application) {
    let preview = std::env::var("NIZHO_OOBE_PREVIEW").ok();
    motion::follow();   // honour Reduce motion (kdeglobals), live
    // Open dark: the first screens ("hello world", the look choice) come before
    // anyone can pick a look, so they must not glare. Choosing Light is one tap.
    let dark = Rc::new(Cell::new(std::env::var("NIZHO_OOBE_THEME").as_deref() != Ok("light")));

    let provider = gtk4::CssProvider::new();
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("display"),
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_USER,
    );
    let set_look: Rc<dyn Fn(bool)> = {
        let (provider, dark) = (provider.clone(), dark.clone());
        Rc::new(move |d: bool| {
            dark.set(d);
            adw::StyleManager::default().set_color_scheme(if d {
                adw::ColorScheme::ForceDark
            } else {
                adw::ColorScheme::ForceLight
            });
            provider.load_from_data(&css(d));
        })
    };
    set_look(dark.get());

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Nizho Setup")
        .default_width(1280)
        .default_height(800)
        .build();
    if let Some((w, h)) = std::env::var("NIZHO_OOBE_SIZE").ok().and_then(|v| {
        let (w, h) = v.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    }) {
        window.set_default_size(w, h);
    }
    if preview.is_none() {
        window.fullscreen();
    }

    let root = gtk4::Stack::new();
    root.add_css_class("oobe-root");
    root.set_transition_type(gtk4::StackTransitionType::Crossfade);
    root.set_transition_duration(600);

    // ── opening: "hello world" typed out ──────────────────────────────────
    let (hello_row, hello_lbl) = typed_line();
    let hint = gtk4::Label::new(Some("Press any key or click to begin"));
    hint.add_css_class("oobe-hint");
    hint.add_css_class("oobe-fade");
    let hello_box = gtk4::Box::new(gtk4::Orientation::Vertical, 40);
    hello_box.set_valign(gtk4::Align::Center);
    hello_box.set_halign(gtk4::Align::Center);
    hello_box.append(&hello_row);
    hello_box.append(&hint);
    hello_box.set_vexpand(true);
    let stack_note = gtk4::Label::new(Some("rust · gtk4 · bootc"));
    stack_note.add_css_class("oobe-mono");
    stack_note.set_margin_bottom(32);
    let hello_page = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    hello_page.append(&hello_box);
    hello_page.append(&stack_note);
    root.add_named(&hello_page, Some("hello"));

    // ── closing: "hello <name>" ───────────────────────────────────────────
    let (bye_row, bye_lbl) = typed_line();
    let bye_sub = gtk4::Label::new(Some("Restarting. If you chose a disk PIN or disk password, type it once more."));
    bye_sub.add_css_class("oobe-hint");
    bye_sub.add_css_class("oobe-fade");
    bye_sub.set_wrap(true);
    bye_sub.set_max_width_chars(60);
    bye_sub.set_justify(gtk4::Justification::Center);
    let bye_box = gtk4::Box::new(gtk4::Orientation::Vertical, 40);
    bye_box.set_valign(gtk4::Align::Center);
    bye_box.set_halign(gtk4::Align::Center);
    bye_box.append(&bye_row);
    bye_box.append(&bye_sub);
    root.add_named(&bye_box, Some("bye"));

    // ── setup frame: brand + progress / pages / actions ───────────────────
    let frame = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    frame.add_css_class("oobe-page");

    let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    top.set_margin_top(36);
    top.set_margin_start(44);
    top.set_margin_end(44);
    // The Nizho logo, green or blue to follow the accent (logo.png and logo-blue.png are the same
    // artwork as the start button). If the pictures cannot be decoded, the old drawn outline
    // triangle stands in for them.
    let load_logo = |bytes: &'static [u8]| gtk4::gdk::Texture::from_bytes(&glib::Bytes::from_static(bytes)).ok();
    let green_logo = load_logo(include_bytes!("logo.png"));
    let blue_logo = load_logo(include_bytes!("logo-blue.png"));
    let mark_img: Option<gtk4::Image> = green_logo.as_ref().map(|tex| {
        let img = gtk4::Image::from_paintable(Some(tex));
        img.set_pixel_size(26);
        img.set_valign(gtk4::Align::Center);
        img
    });
    let mark: gtk4::Widget = match &mark_img {
        Some(img) => img.clone().upcast(),
        None => {
            let area = gtk4::DrawingArea::new();
            area.set_size_request(18, 18);
            area.set_valign(gtk4::Align::Center);
            area.set_draw_func(|_, cr, w, h| {
                let (w, h) = (w as f64, h as f64);
                cr.set_source_rgb(0.302, 0.706, 0.569);
                cr.set_line_width(1.8);
                cr.set_line_join(cairo::LineJoin::Round);
                cr.move_to(w / 2.0, 1.5);
                cr.line_to(w - 1.5, h - 2.5);
                cr.line_to(1.5, h - 2.5);
                cr.close_path();
                let _ = cr.stroke();
            });
            area.upcast()
        }
    };
    let brand = gtk4::Label::new(Some("Nizho Setup"));
    brand.add_css_class("oobe-brand");
    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let ridge = ridge::Ridge::new(dark.clone());
    top.append(&mark);
    top.append(&brand);
    let step_lbl = gtk4::Label::new(None);
    step_lbl.add_css_class("oobe-step");
    top.append(&spacer);
    top.append(&step_lbl);

    let pages = gtk4::Stack::new();
    // Pages change through nizho-shell-common's motion.rs (fade out, then build in), not a slide.
    pages.set_transition_type(gtk4::StackTransitionType::None);
    pages.set_vexpand(true);

    // look
    let tile = |name: &str, d: bool| -> gtk4::ToggleButton {
        let area = gtk4::DrawingArea::new();
        area.set_size_request(280, 170);
        area.set_draw_func(move |_, cr, w, h| draw_mock(cr, w as f64, h as f64, d));
        let n = label(name, "oobe-tile-name");
        n.set_margin_top(12);
        n.set_margin_start(4);
        n.set_margin_bottom(4);
        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        col.append(&area);
        col.append(&n);
        let b = gtk4::ToggleButton::new();
        b.add_css_class("oobe-tile");
        a11y::name(&b, name);
        b.set_child(Some(&col));
        b
    };
    let light_tile = tile("Light", false);
    let dark_tile = tile("Dark", true);
    dark_tile.set_group(Some(&light_tile));
    if dark.get() { dark_tile.set_active(true) } else { light_tile.set_active(true) }
    for (t, d) in [(&light_tile, false), (&dark_tile, true)] {
        let (set_look, ridge_area) = (set_look.clone(), ridge.area.clone());
        t.connect_toggled(move |b| if b.is_active() { set_look(d); ridge_area.queue_draw(); });
    }
    let look_body = gtk4::Box::new(gtk4::Orientation::Horizontal, 20);
    // Keyboard: the arrow keys pick a look, like a radio group, so arrow + Enter
    // chooses what is highlighted. Selection follows the arrow keys only, not
    // focus: when the page first appears GTK puts focus on the first tile
    // (Light), and selecting on focus flipped the whole setup to Light, which
    // undid opening in Dark.
    {
        let keys = gtk4::EventControllerKey::new();
        let (l, d) = (light_tile.clone(), dark_tile.clone());
        keys.connect_key_pressed(move |_, key, _, _| {
            use gtk4::gdk::Key;
            let tile = match key {
                Key::Left | Key::Up => &l,
                Key::Right | Key::Down => &d,
                _ => return glib::Propagation::Proceed,
            };
            tile.grab_focus();
            tile.set_active(true);
            glib::Propagation::Stop
        });
        look_body.add_controller(keys);
    }
    {
        let bp = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 720sp").expect("breakpoint"));
        bp.add_setter(&look_body, "orientation", Some(&gtk4::Orientation::Vertical.to_value()));
        window.add_breakpoint(bp);
    }
    look_body.append(&light_tile);
    look_body.append(&dark_tile);
    pages.add_named(
        &page(&label("Choose your look", "oobe-title"),
              &label("Your desktop starts in this style. You can switch anytime in Settings.", "oobe-sub"), &look_body),
        Some("look"),
    );

    // name
    let name_entry = gtk4::Entry::new();
    name_entry.add_css_class("oobe-field");
    a11y::name(&name_entry, "Username");
    name_entry.set_placeholder_text(Some("username"));
    let name_body = gtk4::Box::new(gtk4::Orientation::Vertical, 14);
    name_body.append(&name_entry);
    name_body.append(&label("Lowercase letters and numbers, like alex or kim.", "oobe-note"));
    pages.add_named(
        &page(&label("Choose a username", "oobe-title"),
              &label("It is the name you sign in with.", "oobe-sub"), &name_body),
        Some("name"),
    );

    // password
    let pass_entry = gtk4::PasswordEntry::new();
    pass_entry.add_css_class("oobe-field");
    a11y::name(&pass_entry, "Password");
    pass_entry.set_placeholder_text(Some("Password"));
    pass_entry.set_show_peek_icon(true);
    let conf_entry = gtk4::PasswordEntry::new();
    conf_entry.add_css_class("oobe-field");
    a11y::name(&conf_entry, "Confirm password");
    conf_entry.set_placeholder_text(Some("Confirm password"));
    conf_entry.set_show_peek_icon(true);
    let pass_body = gtk4::Box::new(gtk4::Orientation::Vertical, 18);
    pass_body.append(&pass_entry);
    pass_body.append(&conf_entry);
    pass_body.append(&label("At least 8 characters.", "oobe-note"));
    pages.add_named(
        &page(&label("Choose a password", "oobe-title"),
              &label("You'll use it to sign in and to approve system changes. This is not your disk password or disk PIN.", "oobe-sub"), &pass_body),
        Some("password"),
    );

    // computer name: keep the shared default or choose one. The line under it shows how the
    // terminal prompt will read.
    let host_keep = gtk4::CheckButton::new();
    host_keep.add_css_class("oobe-choice");
    {
        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        col.set_margin_start(10);
        col.append(&label("Use \u{201c}nizho\u{201d}", "oobe-choice-title"));
        col.append(&label("Every Nizho computer has this name, so yours doesn't carry your name onto a network.", "oobe-choice-sub"));
        host_keep.set_child(Some(&col));
    }
    let host_own = gtk4::CheckButton::new();
    host_own.add_css_class("oobe-choice");
    {
        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        col.set_margin_start(10);
        col.append(&label("Choose my own", "oobe-choice-title"));
        col.append(&label("Other devices on a network you join can see this name.", "oobe-choice-sub"));
        host_own.set_child(Some(&col));
    }
    host_own.set_group(Some(&host_keep));
    host_keep.set_active(true);
    let host_entry = gtk4::Entry::new();
    host_entry.add_css_class("oobe-field");
    a11y::name(&host_entry, "Computer name");
    host_entry.set_placeholder_text(Some("computer name"));
    host_entry.set_sensitive(false);
    let host_prompt = label("", "oobe-note");
    host_prompt.set_halign(gtk4::Align::Start);
    let host_name = {
        let (own, entry) = (host_own.clone(), host_entry.clone());
        Rc::new(move || if own.is_active() { entry.text().trim().to_string() } else { "nizho".to_string() })
    };
    let host_refresh = {
        let (host_prompt, host_name, name_entry, host_entry, host_own) =
            (host_prompt.clone(), host_name.clone(), name_entry.clone(), host_entry.clone(), host_own.clone());
        Rc::new(move || {
            host_entry.set_sensitive(host_own.is_active());
            let user = name_entry.text();
            let user = if user.is_empty() { "username" } else { user.as_str() };
            let host = host_name();
            host_prompt.set_text(&format!("In a terminal this reads  {user}@{}", if host.is_empty() { "computer" } else { &host }));
        })
    };
    for c in [&host_keep, &host_own] {
        let r = host_refresh.clone();
        c.connect_toggled(move |_| r());
        c.connect_has_focus_notify(|b| if b.has_focus() { b.set_active(true) });
    }
    {
        let r = host_refresh.clone();
        host_entry.connect_changed(move |_| r());
        let r = host_refresh.clone();
        name_entry.connect_changed(move |_| r());
    }
    host_refresh();
    let host_body = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    host_body.append(&host_keep);
    host_body.append(&host_own);
    host_body.append(&host_entry);
    host_body.append(&host_prompt);
    host_body.append(&label("Lowercase letters, numbers and hyphens.", "oobe-note"));
    pages.add_named(
        &page(&label("Name this computer", "oobe-title"),
              &label("It is the name this computer goes by on a network.", "oobe-sub"), &host_body),
        Some("computer"),
    );

    // accent: green (the Nizho default) or blue. It colours selections, buttons and the logo on
    // the desktop and can be changed later in Settings; the boot splash stays green either way,
    // because it is drawn before anyone has signed in. The logo in this header follows the choice.
    let swatch = |rgb: (f64, f64, f64)| {
        let area = gtk4::DrawingArea::new();
        area.set_size_request(26, 26);
        area.set_valign(gtk4::Align::Center);
        area.set_draw_func(move |_, cr, w, h| {
            cr.set_source_rgb(rgb.0, rgb.1, rgb.2);
            cr.arc(w as f64 / 2.0, h as f64 / 2.0, (w.min(h) as f64) / 2.0 - 1.0, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        });
        area
    };
    let accent_choice = |title: &str, sub: &str, rgb: (f64, f64, f64)| -> gtk4::CheckButton {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        row.set_margin_start(10);
        row.append(&swatch(rgb));
        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        col.append(&label(title, "oobe-choice-title"));
        col.append(&label(sub, "oobe-choice-sub"));
        row.append(&col);
        let b = gtk4::CheckButton::new();
        b.add_css_class("oobe-choice");
        b.set_child(Some(&row));
        b
    };
    let accent_green = accent_choice("Green", "The Nizho green.", (0.302, 0.706, 0.569));
    let accent_blue = accent_choice("Blue", "The blue of the Nizho logo.", (0.31, 0.525, 1.0));
    accent_blue.set_group(Some(&accent_green));
    accent_green.set_active(true);
    for c in [&accent_green, &accent_blue] {
        c.connect_has_focus_notify(|b| if b.has_focus() { b.set_active(true) });
    }
    let accent_name: Rc<dyn Fn() -> &'static str> = {
        let blue = accent_blue.clone();
        Rc::new(move || if blue.is_active() { "blue" } else { "green" })
    };
    if let Some(img) = mark_img.clone() {
        let (green, blue) = (green_logo.clone(), blue_logo.clone());
        accent_blue.connect_toggled(move |b| {
            if let Some(tex) = if b.is_active() { blue.as_ref() } else { green.as_ref() } {
                img.set_paintable(Some(tex));
            }
        });
    }
    // Design review only: NIZHO_OOBE_ACCENT=blue starts the preview on Blue.
    if preview.is_some() && std::env::var("NIZHO_OOBE_ACCENT").as_deref() == Ok("blue") {
        accent_blue.set_active(true);
    }
    let accent_body = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    accent_body.append(&accent_green);
    accent_body.append(&accent_blue);
    pages.add_named(
        &page(&label("Choose your accent", "oobe-title"),
              &label("The colour of selections, buttons and the logo. You can change it any time in Settings.", "oobe-sub"), &accent_body),
        Some("accent"),
    );

    // time zone: the user's own choice from the tz database's list. Nothing is looked up, so no
    // third party learns where this computer is. UTC is the neutral start, and the line under the
    // list shows what the clock would read, so a wrong pick is easy to see.
    let zones = Rc::new(load_zones());
    let zone_labels: Vec<&str> = zones.iter().map(|z| z.as_str()).collect();
    let zone_drop = gtk4::DropDown::from_strings(&zone_labels);
    zone_drop.set_enable_search(true);
    // Match anywhere in the name, so "Berlin" finds Europe/Berlin (the default only matches the start).
    zone_drop.set_search_match_mode(gtk4::StringFilterMatchMode::Substring);
    zone_drop.set_expression(Some(gtk4::PropertyExpression::new(
        gtk4::StringObject::static_type(), None::<gtk4::Expression>, "string")));
    zone_drop.add_css_class("oobe-field");
    a11y::name_drop_down(&zone_drop, "Time zone");
    if let Some(i) = zones.iter().position(|z| z == "UTC") { zone_drop.set_selected(i as u32); }
    let zone_name: Rc<dyn Fn() -> String> = {
        let (drop, zones) = (zone_drop.clone(), zones.clone());
        Rc::new(move || zones.get(drop.selected() as usize).cloned().unwrap_or_else(|| "UTC".to_string()))
    };
    let zone_clock = label("", "oobe-note");
    zone_clock.set_halign(gtk4::Align::Start);
    let zone_refresh = {
        let (zone_clock, zone_name) = (zone_clock.clone(), zone_name.clone());
        Rc::new(move || {
            zone_clock.set_text(&match local_time_in(&zone_name()) {
                Some(t) => format!("The clock there reads  {t}"),
                None => String::new(),
            });
        })
    };
    {
        let r = zone_refresh.clone();
        zone_drop.connect_selected_notify(move |_| r());
    }
    // Enter in the search box picks the first match, as in any search list (GTK's dropdown ignores it).
    // The list matches anywhere in the name, ignoring case, so the first match is found the same way.
    if let (Some(search), Some(pop)) = (descendant::<gtk4::SearchEntry>(zone_drop.upcast_ref()),
                                        descendant::<gtk4::Popover>(zone_drop.upcast_ref())) {
        let (drop, zones) = (zone_drop.clone(), zones.clone());
        search.connect_activate(move |e| {
            let q = e.text().to_lowercase();
            if let Some(i) = zones.iter().position(|z| z.to_lowercase().contains(q.trim())) {
                drop.set_selected(i as u32);
                pop.popdown();
            }
        });
    }
    zone_refresh();
    let zone_body = gtk4::Box::new(gtk4::Orientation::Vertical, 14);
    zone_body.append(&zone_drop);
    zone_body.append(&zone_clock);
    zone_body.append(&label("Type to search, for example Berlin or Kolkata. You can change it later in Settings.", "oobe-note"));
    pages.add_named(
        &page(&label("Choose your time zone", "oobe-title"),
              &label("Your clock and the times on your files follow it. Nothing is looked up: you choose.", "oobe-sub"), &zone_body),
        Some("zone"),
    );

    // language and keyboard: both the user's own choice from lists on this computer. Nothing is looked up.
    // Picking a language suggests a keyboard layout; the keyboard can still be changed on its own.
    let lang_labels: Vec<&str> = LANGUAGES.iter().map(|l| l.0).collect();
    let lang_drop = gtk4::DropDown::from_strings(&lang_labels);
    lang_drop.add_css_class("oobe-field");
    a11y::name_drop_down(&lang_drop, "Language");
    let compared = Rc::new(std::fs::read_to_string(std::env::var("NIZHO_KEYBOARDS").unwrap_or_else(|_| "/usr/share/nizho/keyboards.tsv".into())).unwrap_or_default());
    // The keyboard chosen in the installer: this window types with it (system/nizho-keyboard-env.sh), so the password
    // is typed with it too. A language then does not suggest another one.
    let mut layouts = load_layouts();
    let chosen = std::env::var("XKB_DEFAULT_LAYOUT").ok().and_then(|_| installed_layout(&typing_with(), &compared, &mut layouts));
    let layouts = Rc::new(layouts);
    let layout_labels: Vec<String> = layouts.iter().map(|(c, n)| format!("{n} ({c})")).collect();
    let layout_refs: Vec<&str> = layout_labels.iter().map(|s| s.as_str()).collect();
    let kb_drop = gtk4::DropDown::from_strings(&layout_refs);
    kb_drop.set_enable_search(true);
    kb_drop.set_search_match_mode(gtk4::StringFilterMatchMode::Substring);
    kb_drop.set_expression(Some(gtk4::PropertyExpression::new(
        gtk4::StringObject::static_type(), None::<gtk4::Expression>, "string")));
    kb_drop.add_css_class("oobe-field");
    a11y::name_drop_down(&kb_drop, "Keyboard layout");
    let pick_layout: Rc<dyn Fn(&str)> = {
        let (kb_drop, layouts) = (kb_drop.clone(), layouts.clone());
        Rc::new(move |code: &str| if let Some(i) = layouts.iter().position(|(c, _)| c == code) { kb_drop.set_selected(i as u32); })
    };
    pick_layout(chosen.as_deref().unwrap_or("us"));
    // An image can come without Tamil and Hindi typing: then it is not offered and not suggested.
    let typing_there = !nizho_shell_common::left_out::is_out("typing");
    let typing_labels: Vec<&str> = TYPING.iter().map(|t| t.0).collect();
    let typing_drop = gtk4::DropDown::from_strings(&typing_labels);
    typing_drop.add_css_class("oobe-field");
    a11y::name_drop_down(&typing_drop, "Also type in");
    {
        let pick = pick_layout.clone();
        let typing_drop = typing_drop.clone();
        lang_drop.connect_selected_notify(move |d| if let Some(l) = LANGUAGES.get(d.selected() as usize) {
            if chosen.is_none() { pick(l.2); }
            if typing_there { typing_drop.set_selected(typing_for(l.1)); }
        });
    }
    // One note at a time, so the page fits a 768 pixel high screen.
    let lang_note = label(LANGUAGE_NOTE, "oobe-note");
    {
        let first = layouts.iter().find(|(c, _)| *c == typing_with()).map(|(_, n)| n.clone()).unwrap_or_else(typing_with);
        let (note, layouts, compared) = (lang_note.clone(), layouts.clone(), compared.clone());
        let say = move |d: &gtk4::DropDown| if let Some((code, _)) = layouts.get(d.selected() as usize) {
            note.set_text(&keyboard_note(&compared, code, &typing_with(), &first));
        };
        say(&kb_drop);
        kb_drop.connect_selected_notify(say);
    }
    let typing_hint = label("", "oobe-note");
    typing_hint.set_visible(false);
    {
        let (hint, note) = (typing_hint.clone(), lang_note.clone());
        typing_drop.connect_selected_notify(move |d| {
            let text = typing_note(d.selected());
            hint.set_visible(!text.is_empty());
            note.set_visible(text.is_empty());
            hint.set_text(&text);
        });
    }
    let typing_value: Rc<dyn Fn() -> &'static str> = {
        let d = typing_drop.clone();
        Rc::new(move || TYPING.get(d.selected() as usize).map(|t| t.1).unwrap_or(""))
    };
    let language_value: Rc<dyn Fn() -> String> = {
        let d = lang_drop.clone();
        Rc::new(move || LANGUAGES.get(d.selected() as usize).map(|l| l.1).unwrap_or("en_US.UTF-8").to_string())
    };
    let keyboard_value: Rc<dyn Fn() -> String> = {
        let (d, layouts) = (kb_drop.clone(), layouts.clone());
        Rc::new(move || layouts.get(d.selected() as usize).map(|l| l.0.clone()).unwrap_or_else(|| "us".to_string()))
    };
    // A password typed with one keyboard may not be the same keys on another.
    let retype = Rc::new(Cell::new(false));
    {
        let (pass, conf, retype) = (pass_entry.clone(), conf_entry.clone(), retype.clone());
        kb_drop.connect_selected_notify(move |_| {
            if !pass.text().is_empty() || !conf.text().is_empty() {
                pass.set_text("");
                conf.set_text("");
                retype.set(true);
            }
        });
    }
    let lang_body = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    let row_label = |text: &str| { let l = label(text, "oobe-row-title"); l.set_margin_top(10); l };
    lang_body.append(&label("Language", "oobe-row-title"));
    lang_body.append(&lang_drop);
    lang_body.append(&row_label("Keyboard layout"));
    lang_body.append(&kb_drop);
    if typing_there {
        lang_body.append(&row_label("Also type in"));
        lang_body.append(&typing_drop);
    }
    lang_body.append(&typing_hint);
    lang_body.append(&lang_note);
    pages.add_named(
        &page(&label("Language and keyboard", "oobe-title"),
              &label("Choose what you read and what you type. Nothing is looked up: you choose.", "oobe-sub"), &lang_body),
        Some("language"),
    );

    // sign-in choice
    let choice = |title: &str, sub: &str| -> gtk4::CheckButton {
        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        col.set_margin_start(10);
        col.append(&label(title, "oobe-choice-title"));
        col.append(&label(sub, "oobe-choice-sub"));
        let b = gtk4::CheckButton::new();
        b.add_css_class("oobe-choice");
        b.set_child(Some(&col));
        b
    };
    let disk = DiskUnlock::read();
    let ask = choice(disk.password().0, disk.password().1);
    let auto = choice(disk.automatic().0, disk.automatic().1);
    auto.set_group(Some(&ask));
    // Whoever opened an encrypted disk already typed a secret; otherwise the password is the only question.
    let (first, second) = if disk.typed() { (&auto, &ask) } else { (&ask, &auto) };
    first.set_active(true);
    for c in [&ask, &auto] {
        c.connect_has_focus_notify(|b| if b.has_focus() { b.set_active(true) });
    }
    let sign_body = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    sign_body.append(first);
    sign_body.append(second);
    if disk.typed() {
        let note = label(nizho_shell_common::disk_unlock::STILL_ASKS, "oobe-note");
        note.set_margin_top(10);
        sign_body.append(&note);
    }

    // Advanced options: version control, for people who write code. Folded
    // away by default; nothing is set up unless a tool is ticked.
    let tool = |title: &str, sub: &str| -> gtk4::CheckButton {
        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        col.set_margin_start(10);
        col.append(&label(title, "oobe-choice-title"));
        col.append(&label(sub, "oobe-choice-sub"));
        let b = gtk4::CheckButton::new();
        b.add_css_class("oobe-tool");
        b.set_child(Some(&col));
        b
    };
    let vara_cb = tool("VARA", "Version control with built-in undo and integrity checks.");
    let git_cb = tool("Git", "The most widely used version control system.");
    let commit_name = gtk4::Entry::new();
    commit_name.add_css_class("oobe-field");
    a11y::name(&commit_name, "Name for your commits");
    commit_name.add_css_class("small");
    commit_name.set_placeholder_text(Some("Name for your commits"));
    let commit_email = gtk4::Entry::new();
    commit_email.add_css_class("oobe-field");
    a11y::name(&commit_email, "Email for your commits");
    commit_email.add_css_class("small");
    commit_email.set_placeholder_text(Some("Email for your commits"));
    for e in [&commit_name, &commit_email] {
        e.set_sensitive(false);
    }
    for cb in [&vara_cb, &git_cb] {
        let (v, g, n, m) = (vara_cb.clone(), git_cb.clone(), commit_name.clone(), commit_email.clone());
        cb.connect_toggled(move |_| {
            let on = v.is_active() || g.is_active();
            n.set_sensitive(on);
            m.set_sensitive(on);
        });
    }
    let adv_body = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    adv_body.set_margin_top(10);
    adv_body.append(&label("Version control, for writing code. Optional.", "oobe-note"));
    adv_body.append(&vara_cb);
    adv_body.append(&git_cb);
    adv_body.append(&commit_name);
    adv_body.append(&commit_email);
    adv_body.append(&label("Saved only on this computer, in VARA's and Git's own settings.", "oobe-note"));
    let adv = gtk4::Expander::new(Some("Advanced options"));
    adv.add_css_class("oobe-adv");
    adv.set_margin_top(22);
    adv.set_child(Some(&adv_body));
    sign_body.append(&adv);
    pages.add_named(
        &page(&label("How should Nizho start?", "oobe-title"),
              &label("You can change this later in Settings.", "oobe-sub"), &sign_body),
        Some("signin"),
    );

    // phone link: off unless the user says yes. Nothing is opened or started here; the answer is
    // passed to the setup helper at the end.
    let phone_choice = |title: &str, sub: &str| -> gtk4::CheckButton {
        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        col.set_margin_start(10);
        col.append(&label(title, "oobe-choice-title"));
        col.append(&label(sub, "oobe-choice-sub"));
        let b = gtk4::CheckButton::new();
        b.add_css_class("oobe-choice");
        b.set_child(Some(&col));
        b
    };
    let phone_no = phone_choice("No", "Phones can't connect to this computer with KDE Connect.");
    let phone_yes = phone_choice("Yes, link my phone", "Phones on networks you mark as home can connect to this computer.");
    phone_yes.set_group(Some(&phone_no));
    phone_no.set_active(true);
    for c in [&phone_no, &phone_yes] {
        c.connect_has_focus_notify(|b| if b.has_focus() { b.set_active(true) });
    }
    let phone_wanted: Rc<dyn Fn() -> bool> = {
        let yes = phone_yes.clone();
        Rc::new(move || yes.is_active())
    };
    let phone_body = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    phone_body.append(&phone_no);
    phone_body.append(&phone_yes);
    pages.add_named(
        &page(&label("Link your phone?", "oobe-title"),
              &label(PHONE_TEXT, "oobe-sub"), &phone_body),
        Some("phone"),
    );

    // live privacy check
    let priv_rows = gtk4::Box::new(gtk4::Orientation::Vertical, 22);
    let priv_note = label("Checking…", "oobe-note");
    priv_note.set_margin_top(30);
    let recheck = gtk4::Button::with_label("Check again");
    recheck.add_css_class("oobe-back");
    recheck.set_halign(gtk4::Align::Start);
    recheck.set_margin_top(10);
    recheck.set_visible(false);
    let priv_body = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    priv_body.append(&priv_rows);
    priv_body.append(&priv_note);
    priv_body.append(&recheck);
    pages.add_named(
        &page(&label("Your privacy settings", "oobe-title"),
              &label("Nizho sets these up on its own. Here's how they stand right now.", "oobe-sub"),
              &priv_body),
        Some("privacy"),
    );

    // the format wheel, practised in a window of its own
    let tut_texts = ["Click a file, or right-click it", "Choose Convert with the format wheel", "Pick a format"];
    let tut_labels: Vec<gtk4::Label> = tut_texts
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let l = label(&format!("{}   {}", i + 1, s), "oobe-tstep");
            l.set_wrap(false);
            l
        })
        .collect();
    let tut_retry = gtk4::Button::with_label("Try it again");
    tut_retry.add_css_class("oobe-back");
    tut_retry.set_halign(gtk4::Align::Start);
    tut_retry.set_visible(false);
    let on_stage: Rc<dyn Fn(tutorial::Stage)> = {
        let (labels, retry) = (tut_labels.clone(), tut_retry.clone());
        Rc::new(move |s: tutorial::Stage| {
            let n = s.number() as usize;
            for (i, l) in labels.iter().enumerate() {
                l.remove_css_class("now");
                l.remove_css_class("done");
                if n > labels.len() || i + 1 < n { l.add_css_class("done") } else if i + 1 == n { l.add_css_class("now") }
            }
            retry.set_visible(n > labels.len());
            if n > 1 && labels[0].is_mapped() {
                announce(&labels[0], &labels.get(n - 1).map_or("Done. You can try it again or finish setup.".into(), |l| l.text()));
            }
        })
    };
    let (tut_area, tut_reset) = tutorial::build(dark.clone(), on_stage.clone());
    on_stage(tutorial::Stage::Click);
    {
        let r = tut_reset.clone();
        tut_retry.connect_clicked(move |_| r());
    }
    let tut_steps = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    for l in &tut_labels {
        tut_steps.append(l);
    }
    let tut_body = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
    tut_body.append(&tut_steps);
    tut_body.append(&tut_area);
    tut_body.append(&tut_retry);
    tut_body.append(&label("Practice only. Your own files are never changed. In your files, right-click one and choose Convert with the format wheel.", "oobe-note"));
    pages.add_named(
        &page(&label("Convert with the wheel", "oobe-title"),
              &label("Three moves to change a picture, sound, video or PDF into another format.", "oobe-sub"), &tut_body),
        Some("wheel"),
    );

    // working
    let spinner = gtk4::Spinner::new();
    spinner.set_size_request(28, 28);
    spinner.set_halign(gtk4::Align::Start);
    let work_body = gtk4::Box::new(gtk4::Orientation::Vertical, 18);
    work_body.append(&spinner);
    pages.add_named(
        &page(&label("Setting things up", "oobe-title"),
              &label("Creating your account. This only takes a moment.", "oobe-sub"), &work_body),
        Some("working"),
    );

    // actions
    let err = label("", "oobe-err");
    err.set_visible(false);
    err.set_valign(gtk4::Align::Center);
    let back = gtk4::Button::with_label("Back");
    back.add_css_class("oobe-back");
    let next = gtk4::Button::with_label("Continue");
    next.add_css_class("oobe-primary");
    let bottom = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    bottom.set_margin_top(12);
    bottom.set_margin_bottom(6);
    bottom.set_margin_start(44);
    bottom.set_margin_end(44);
    let bspace = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    bspace.set_hexpand(true);
    bottom.append(&err);
    bottom.append(&bspace);
    bottom.append(&back);
    bottom.append(&next);

    frame.append(&top);
    frame.append(&pages);
    frame.append(&bottom);
    frame.append(&ridge.area);
    root.add_named(&frame, Some("setup"));

    // ── navigation ────────────────────────────────────────────────────────
    const ORDER: &[&str] = &["look", "accent", "language", "name", "password", "computer", "zone", "signin", "phone", "privacy", "wheel", "working"];
    let cur = Rc::new(Cell::new(0usize));
    // A version of Nizho without the wheel has nothing to practise: the step before is the last one.
    let no_wheel = nizho_shell_common::left_out::is_out("wheel");
    let last_step = if no_wheel { "privacy" } else { "wheel" };

    // Privacy rows: Checking… while nizhod is asked (it may still be starting),
    // then Configured / Needs attention, or Unavailable if it never answers.
    #[derive(Clone, Copy, PartialEq)]
    enum Row { Checking, Configured, Attention, Unavailable }
    let render_privacy = {
        let (rows, note, recheck) = (priv_rows.clone(), priv_note.clone(), recheck.clone());
        move |states: [Row; 6], answered: bool| {
            while let Some(c) = rows.first_child() {
                rows.remove(&c);
            }
            // Each line says what the setting does; only the status column says
            // whether it is in place. "Configured" is not a promise of protection.
            let firewall = firewall_words(nizho_shell_common::send_port::is_open());
            for ((t, s), st) in PRIVACY_LINES.into_iter().zip(states) {
                // The firewall is the one line that changes: a port Phone Transfer has open is named.
                let s = if t == "Firewall" { firewall.as_str() } else { s };
                let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 16);
                let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
                dot.add_css_class("oobe-dot");
                dot.set_valign(gtk4::Align::Start);
                dot.set_margin_top(8);
                match st {
                    Row::Configured => dot.add_css_class("ok"),
                    Row::Attention => dot.add_css_class("warn"),
                    _ => {}
                }
                let col = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
                col.set_hexpand(true);
                col.append(&label(t, "oobe-row-title"));
                col.append(&label(s, "oobe-row-sub"));
                if st == Row::Attention || (st == Row::Unavailable && answered) {
                    col.append(&label("Review it in Privacy settings after setup.", "oobe-row-act"));
                }
                let state = gtk4::Label::new(Some(match st {
                    Row::Checking => "Checking…",
                    Row::Configured => "Configured",
                    Row::Attention => "Needs attention",
                    Row::Unavailable => "Unavailable",
                }));
                state.add_css_class("oobe-row-state");
                match st {
                    Row::Configured => {}
                    Row::Attention => state.add_css_class("warn"),
                    _ => state.add_css_class("off"),
                }
                state.set_valign(gtk4::Align::Start);
                state.set_margin_top(2);
                row.append(&dot);
                row.append(&col);
                row.append(&state);
                rows.append(&row);
            }
            let checking = states.contains(&Row::Checking);
            recheck.set_visible(!checking && states.iter().any(|s| *s != Row::Configured));
            note.set_text(if checking {
                "Checking the Nizho privacy service…"
            } else if answered {
                "Checked just now. This shows what Nizho has set up, and covers only what's listed here."
            } else {
                "Couldn't read the privacy status. You can finish setup and check Privacy settings afterwards."
            });
        }
    };

    // Keep checks fresh while this page is visible. `gen` cancels an old poll.
    // Unavailable data gets a short initialization grace period.
    let gen = Rc::new(Cell::new(0u32));
    let check_privacy: Rc<dyn Fn()> = {
        let (render, gen, cur, body) = (render_privacy.clone(), gen.clone(), cur.clone(), priv_body.clone());
        Rc::new(move || {
            let my = gen.get().wrapping_add(1);
            gen.set(my);
            render([Row::Checking; 6], false);
            let (render, gen, cur, body) = (render.clone(), gen.clone(), cur.clone(), body.clone());
            glib::spawn_future_local(async move {
                const TRIES: u32 = 5;
                let mut attempt = 0u32;
                let mut told = false;
                loop {
                    attempt = attempt.saturating_add(1);
                    let last = attempt >= TRIES;
                    let p = read_privacy().await;
                    if gen.get() != my || ORDER[cur.get()] != "privacy" {
                        return;
                    }
                    let to_row = |r: Reading| match r {
                        Some(true) => Row::Configured,
                        Some(false) => Row::Attention,
                        None if last => Row::Unavailable,
                        None => Row::Checking,
                    };
                    let states = match &p {
                        Some(p) => [to_row(p.dns), to_row(p.mac), to_row(p.hostname), to_row(p.ipv6), to_row(p.sandbox), to_row(p.firewall)],
                        None => [to_row(None); 6],
                    };
                    render(states, p.is_some());
                    // Say the result once: when nothing is being checked any more.
                    if !told && !states.contains(&Row::Checking) {
                        told = true;
                        announce(&body, &a11y::words(&body));
                    }
                    glib::timeout_future(Duration::from_secs(2)).await;
                }
            });
        })
    };
    {
        let c = check_privacy.clone();
        recheck.connect_clicked(move |_| c());
    }

    let motion_on = preview.is_none() || std::env::var("NIZHO_OOBE_MOTION").is_ok();
    let shown_once = Rc::new(Cell::new(false));
    let show_gen = Rc::new(Cell::new(0u32));
    let show: Rc<dyn Fn(usize)> = {
        let (cur, pages, ridge) = (cur.clone(), pages.clone(), ridge.clone());
        let (back, next, err, spinner) = (back.clone(), next.clone(), err.clone(), spinner.clone());
        let (name_entry, pass_entry, light_tile, dark_tile, dark) =
            (name_entry.clone(), pass_entry.clone(), light_tile.clone(), dark_tile.clone(), dark.clone());
        let (check_privacy, step_lbl, gen) = (check_privacy.clone(), step_lbl.clone(), gen.clone());
        let (shown_once, show_gen, tut_reset) = (shown_once.clone(), show_gen.clone(), tut_reset.clone());
        let host_refresh = host_refresh.clone();
        let (phone_no, host_keep, host_own, ask, auto) = (phone_no.clone(), host_keep.clone(), host_own.clone(), ask.clone(), auto.clone());
        let (zone_drop, zone_refresh) = (zone_drop.clone(), zone_refresh.clone());
        let (accent_green, accent_blue) = (accent_green.clone(), accent_blue.clone());
        let (retype, lang_drop) = (retype.clone(), lang_drop.clone());
        Rc::new(move |i: usize| {
            let from = cur.get();
            cur.set(i);
            let name = ORDER[i];
            err.set_visible(name == "password" && retype.get());
            if err.is_visible() { err.set_text("The keyboard changed, so type your password again."); }
            let busy = name == "working";
            step_lbl.set_visible(!busy);
            step_lbl.set_text(&format!("Step {} of {}", i + 1, ORDER.len() - if no_wheel { 2 } else { 1 }));
            // Back stays in place on every step (just disabled on the first)
            // so Continue never moves.
            back.set_visible(!busy);
            back.set_sensitive(i > 0);
            gen.set(gen.get().wrapping_add(1));
            next.set_visible(!busy);
            next.set_sensitive(true);
            next.set_label(if name == last_step { "Finish setup" } else { "Continue" });
            spinner.set_spinning(busy);
            if name == "wheel" {
                tut_reset();
            }

            let animate = motion_on && shown_once.get() && i != from && motion::animations_enabled();
            shown_once.set(true);
            // The phone step shares the sign-in stop on the ridge, so the later stops stay where they were.
            ridge.go_to(if i > 8 { i - 1 } else { i }.min(9), animate);
            let my = show_gen.get().wrapping_add(1);
            show_gen.set(my);

            // Switch to the new page and put focus where typing starts. With motion, the
            // new page's parts are hidden first so they can build in.
            let switch = {
                let (pages, name_entry, pass_entry, light_tile, dark_tile, dark, next) =
                    (pages.clone(), name_entry.clone(), pass_entry.clone(), light_tile.clone(), dark_tile.clone(), dark.clone(), next.clone());
                let (check_privacy, host_refresh) = (check_privacy.clone(), host_refresh.clone());
                let (zone_drop, zone_refresh) = (zone_drop.clone(), zone_refresh.clone());
                let lang_drop = lang_drop.clone();
                let (accent_green, accent_blue) = (accent_green.clone(), accent_blue.clone());
                let (phone_no, host_keep, host_own, ask, auto) = (phone_no.clone(), host_keep.clone(), host_own.clone(), ask.clone(), auto.clone());
                move || {
                    let parts = if animate { pages.child_by_name(name).map(|p| motion::prepare(p.upcast_ref(), "oobe-page")) } else { None };
                    pages.set_visible_child_name(name);
                    if let Some(parts) = parts { motion::play(parts); }
                    match name {
                        "look" => { if dark.get() { dark_tile.grab_focus() } else { light_tile.grab_focus() }; }
                        "name" => { name_entry.grab_focus(); }
                        "password" => { pass_entry.grab_focus(); }
                        "computer" => { host_refresh(); if host_own.is_active() { host_own.grab_focus() } else { host_keep.grab_focus() }; }
                        "zone" => { zone_refresh(); zone_drop.grab_focus(); }
                        "language" => { lang_drop.grab_focus(); }
                        "phone" => { phone_no.grab_focus(); }
                        "signin" => { if ask.is_active() { ask.grab_focus() } else { auto.grab_focus() }; }
                        "accent" => { if accent_blue.is_active() { accent_blue.grab_focus() } else { accent_green.grab_focus() }; }
                        "privacy" => {
                            check_privacy();
                            next.grab_focus();
                        }
                        _ => { next.grab_focus(); }
                    }
                    // The focus is outside the page on these, so its text is not read by itself.
                    if matches!(name, "privacy" | "wheel" | "working") {
                        if let Some(p) = pages.child_by_name(name) { announce(&p, &a11y::words(&p)); }
                    }
                }
            };
            match (animate, pages.visible_child()) {
                (true, Some(old)) => {
                    let show_gen = show_gen.clone();
                    motion::exit(&old, move || { if show_gen.get() == my { switch() } });
                }
                _ => switch(),
            }
        })
    };

    let fail = {
        let err = err.clone();
        move |msg: &str| { err.set_text(msg); err.set_visible(true); announce(&err, msg); }
    };

    let finish: Rc<dyn Fn(String, Vec<String>)> = {
        let (root, bye_lbl, bye_sub, app) = (root.clone(), bye_lbl.clone(), bye_sub.clone(), app.clone());
        let reboot = preview.is_none();
        Rc::new(move |user: String, problems: Vec<String>| {
            root.set_visible_child_name("bye");
            if !problems.is_empty() {
                bye_sub.set_text(&format!("Restarting into your desktop…\n\nThis did not work: {}.", problems.join("; ")));
            }
            let read = if problems.is_empty() { 2600 } else { 12000 };
            let (bye_sub, app) = (bye_sub.clone(), app.clone());
            let l = bye_lbl.clone();
            glib::timeout_add_local_once(Duration::from_millis(700), move || {
                decode_out(&l, &format!("hello {user}"), move || {
                    bye_sub.add_css_class("in");
                    if reboot {
                        let (app, bye_sub) = (app.clone(), bye_sub.clone());
                        glib::timeout_add_local_once(Duration::from_millis(read), move || {
                            match std::process::Command::new("systemctl").arg("reboot").status() {
                                Ok(s) if s.success() => app.quit(),
                                _ => bye_sub.set_text("The computer could not be restarted. Hold the power button to turn it off, then turn it on again."),
                            }
                        });
                    }
                });
            });
        })
    };

    let advance: Rc<dyn Fn()> = {
        let (cur, show, fail, finish) = (cur.clone(), show.clone(), fail.clone(), finish.clone());
        let (name_entry, pass_entry, conf_entry, ask, dark, host_name) =
            (name_entry.clone(), pass_entry.clone(), conf_entry.clone(), ask.clone(), dark.clone(), host_name.clone());
        let zone_name = zone_name.clone();
        let (language_value, keyboard_value, typing_value) = (language_value.clone(), keyboard_value.clone(), typing_value.clone());
        let (accent_name, retype, app) = (accent_name.clone(), retype.clone(), app.clone());
        let (host_own, host_entry) = (host_own.clone(), host_entry.clone());
        let phone_wanted = phone_wanted.clone();
        let (vara_cb, git_cb, commit_name, commit_email) =
            (vara_cb.clone(), git_cb.clone(), commit_name.clone(), commit_email.clone());
        let next_btn = next.clone();
        let preview = preview.is_some();
        let busy = Rc::new(Cell::new(false));
        Rc::new(move || match ORDER[cur.get()] {
            "look" => show(1),
            "accent" => show(2),
            "name" => {
                let name = name_entry.text();
                if !valid_username(&name) { fail("Start with a lowercase letter, then use letters, numbers, _ or -.") }
                // Said here: the helper only refuses it at the very end.
                else if system_has(&name) { fail(&format!("The system uses \u{201c}{name}\u{201d} itself. Choose another username.")) }
                else { show(4) }
            }
            "password" => {
                let (p, c) = (pass_entry.text().to_string(), conf_entry.text().to_string());
                if p.chars().count() < 8 { fail("Use at least 8 characters.") }
                // Pasted with a line break: only its first line would be saved.
                else if p.chars().any(char::is_control) { fail("Leave out line breaks and tabs.") }
                else if p != c { fail("The passwords don't match.") }
                else { retype.set(false); show(5) }
            }
            "computer" => {
                if valid_hostname(&host_name()) { show(6) } else {
                    fail("Start with a lowercase letter, then use letters, numbers or hyphens, up to 30 characters.");
                }
            }
            "zone" => {
                if valid_zone(&zone_name()) { show(7) } else { fail("Choose a time zone from the list.") }
            }
            "language" => {
                let layout = keyboard_value();
                if !valid_locale(&language_value()) || !valid_layout(&layout) {
                    fail("Choose a language and a keyboard layout from the lists.");
                    return;
                }
                // Another keyboard than this window types with: start again with it before anything is typed.
                let keymap = keymap_of(&compared, &layout);
                let file = std::env::var("NIZHO_SETUP_KEYBOARD_FILE").ok().filter(|f| !f.is_empty() && !preview);
                if let (Some(keymap), Some(file), true) = (keymap, file, typing_with() != layout) {
                    let text = keep_choices(&keymap, &[
                        ("layout", layout), ("language", language_value()), ("typing", typing_value().into()),
                        ("dark", dark.get().to_string()), ("accent", accent_name().into()), ("name", name_entry.text().into()),
                        ("own-host", host_own.is_active().to_string()), ("host", host_entry.text().into()), ("zone", zone_name()),
                        ("retype", retype.get().to_string()),
                    ]);
                    if std::fs::write(file, text).is_ok() {
                        app.quit();
                        return;
                    }
                }
                show(3)
            }
            "signin" => {
                if !(vara_cb.is_active() || git_cb.is_active()) {
                    show(8)
                } else if !nizho_shell_common::commit_identity::valid_name(&commit_name.text()) {
                    fail("Enter the name to put on your commits.")
                } else if !nizho_shell_common::commit_identity::valid_email(commit_email.text().trim()) {
                    fail("Enter an email for your commits, like you@example.com.")
                } else {
                    show(8)
                }
            }
            "phone" => show(9),
            "privacy" if !no_wheel => show(10),
            "privacy" | "wheel" => {
                if busy.replace(true) { return; }
                next_btn.set_sensitive(false);
                show(11);
                let host = host_name();
                let zone = zone_name();
                let (locale, typing) = (language_value(), typing_value());
                let keyboard = keyboards_to_set(&keyboard_value(), &typing_with());
                let accent = accent_name();
                let phone = phone_wanted();
                let user = name_entry.text().to_string();
                let (u, p, autologin, d) = (user.clone(), pass_entry.text().to_string(), !ask.is_active(), dark.get());
                let tools: Vec<&str> = [("vara", vara_cb.is_active()), ("git", git_cb.is_active())]
                    .into_iter().filter(|(_, on)| *on).map(|(t, _)| t).collect();
                let dev = (!tools.is_empty()).then(|| (
                    tools.join(","),
                    commit_name.text().trim().to_string(),
                    commit_email.text().trim().to_string(),
                ));
                let (show, busy, fail, finish) = (show.clone(), busy.clone(), fail.clone(), finish.clone());
                glib::spawn_future_local(async move {
                    let res = if preview {
                        Ok(Vec::new())
                    } else {
                        gio::spawn_blocking(move || create_account(&u, &p, autologin, d, &host, dev, &zone, accent, &locale, &keyboard, phone, typing))
                            .await
                            .unwrap_or_else(|_| Err("account helper crashed".into()))
                    };
                    match res {
                        Ok(problems) => finish(user, problems),
                        Err(e) => {
                            busy.set(false);
                            let (words, name) = no_account_words(&e);
                            show(if name { 3 } else if no_wheel { 9 } else { 10 });
                            fail(&words);
                        }
                    }
                });
            }
            _ => {}
        })
    };

    {
        let a = advance.clone();
        next.connect_clicked(move |_| a());
    }
    {
        let (cur, show) = (cur.clone(), show.clone());
        back.connect_clicked(move |_| { let i = cur.get(); if i > 0 { show(i - 1) } });
    }
    {
        let a = advance.clone();
        name_entry.connect_activate(move |_| a());
        let c = conf_entry.clone();
        pass_entry.connect_activate(move |_| { c.grab_focus(); });
        let a = advance.clone();
        conf_entry.connect_activate(move |_| a());
    }

    // Keyboard: Enter continues from any step (text fields already do this
    // through `activate`; plain buttons like Back keep their own Enter), and
    // Escape goes back.
    {
        let keys = gtk4::EventControllerKey::new();
        keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let (a, w, root, cur, show, next, back, pages) =
            (advance.clone(), window.clone(), root.clone(), cur.clone(), show.clone(), next.clone(), back.clone(), pages.clone());
        keys.connect_key_pressed(move |_, key, _, _| {
            use gtk4::gdk::Key;
            if root.visible_child_name().as_deref() != Some("setup") || !next.is_visible() {
                return glib::Propagation::Proceed;
            }
            let focus = gtk4::prelude::GtkWindowExt::focus(&w);
            match key {
                Key::Return | Key::KP_Enter => {
                    let own_enter = focus.as_ref().is_some_and(|f| {
                        f.is::<gtk4::Text>() || f.is::<gtk4::DrawingArea>() || (f.is::<gtk4::Button>() && !f.is::<gtk4::ToggleButton>())
                    });
                    if own_enter || !next.is_sensitive() {
                        return glib::Propagation::Proceed;
                    }
                    a();
                    glib::Propagation::Stop
                }
                // On these two the arrows have nothing else to do, and a page without controls is read this way.
                Key::Down | Key::Up | Key::Page_Down | Key::Page_Up if focus.as_ref().is_some_and(|f| *f == next || *f == back) => {
                    if let Some(scroll) = pages.visible_child().and_downcast::<gtk4::Overlay>().and_then(|p| p.child()).and_downcast::<gtk4::ScrolledWindow>() {
                        let by = match key {
                            Key::Down => gtk4::ScrollType::StepDown,
                            Key::Up => gtk4::ScrollType::StepUp,
                            Key::Page_Down => gtk4::ScrollType::PageDown,
                            _ => gtk4::ScrollType::PageUp,
                        };
                        scroll.emit_scroll_child(by, false);
                    }
                    glib::Propagation::Stop
                }
                Key::Escape if cur.get() > 0 => {
                    show(cur.get() - 1);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        window.add_controller(keys);
    }

    window.set_content(Some(&root));

    // ── start ─────────────────────────────────────────────────────────────
    let begun = Rc::new(Cell::new(false));
    let begin: Rc<dyn Fn()> = {
        let (root, show, begun) = (root.clone(), show.clone(), begun.clone());
        Rc::new(move || {
            if begun.replace(true) { return; }
            root.set_visible_child_name("setup");
            show(0);
        })
    };

    // Started again for another keyboard: the choices are there, and the next page follows.
    let kept = std::env::var("NIZHO_SETUP_KEYBOARD_FILE").ok().filter(|f| !f.is_empty() && preview.is_none()).and_then(|f| {
        let f = format!("{f}.now");
        let text = std::fs::read_to_string(&f).ok()?;
        let _ = std::fs::remove_file(&f);
        Some(kept_choices(&text))
    });
    if let Some(kept) = &kept {
        let get = |k: &str| kept.get(k).map(String::as_str).unwrap_or("");
        if get("dark") == "false" { light_tile.set_active(true) } else { dark_tile.set_active(true) }
        if get("accent") == "blue" { accent_blue.set_active(true) }
        if let Some(i) = LANGUAGES.iter().position(|l| l.1 == get("language")) { lang_drop.set_selected(i as u32) }
        if let Some(i) = TYPING.iter().position(|t| t.1 == get("typing")) { typing_drop.set_selected(i as u32) }
        if let Some(i) = zones.iter().position(|z| z == get("zone")) { zone_drop.set_selected(i as u32) }
        name_entry.set_text(get("name"));
        host_entry.set_text(get("host"));
        if get("own-host") == "true" { host_own.set_active(true) }
        retype.set(get("retype") == "true");
        begin();
        if typing_with() == get("layout") {
            pick_layout(get("layout"));
            show(3);
        } else {
            // The list stays on the keyboard this window has, so that the sign-in gets the one the password is typed with.
            pick_layout(&typing_with());
            show(2);
            fail("This keyboard could not be set. Choose another one.");
        }
    }

    match preview.as_deref() {
        None if kept.is_some() => {}
        None | Some("hello") => {
            root.set_visible_child_name("hello");
            let hint = hint.clone();
            glib::timeout_add_local_once(Duration::from_millis(600), move || {
                decode_out(&hello_lbl, "hello world", move || hint.add_css_class("in"));
            });
            let keys = gtk4::EventControllerKey::new();
            let b = begin.clone();
            keys.connect_key_pressed(move |_, _, _, _| { b(); glib::Propagation::Stop });
            hello_box.add_controller(keys);
            let click = gtk4::GestureClick::new();
            let b = begin.clone();
            click.connect_released(move |_, _, _, _| b());
            hello_box.add_controller(click);
            hello_box.set_focusable(true);
            hello_box.grab_focus();
        }
        Some("bye") => {
            root.set_transition_duration(0);
            finish("kim".into(), Vec::new());
        }
        Some(pg) => {
            root.set_transition_duration(0);
            pages.set_transition_duration(0);
            root.set_visible_child_name("setup");
            let i = ORDER.iter().position(|n| *n == pg).unwrap_or(0);
            if i >= 1 { name_entry.set_text("kim"); }
            show(i);
        }
    }
    window.present();

    // Preview only: NIZHO_OOBE_STEP_AT="1500:2,3000:3" jumps to page 2 at 1.5 s and page 3 at 3 s,
    // so the motion between pages can be captured.
    if preview.is_some() {
        if let Ok(spec) = std::env::var("NIZHO_OOBE_STEP_AT") {
            for part in spec.split(',') {
                if let Some((ms, idx)) = part.split_once(':') {
                    if let (Ok(ms), Ok(idx)) = (ms.trim().parse::<u64>(), idx.trim().parse::<usize>()) {
                        let show = show.clone();
                        glib::timeout_add_local_once(Duration::from_millis(ms), move || show(idx.min(ORDER.len() - 1)));
                    }
                }
            }
        }
    }

    if let (Some(_), Ok(path)) = (preview.as_deref(), std::env::var("NIZHO_OOBE_SHOT")) {
        let w = window.clone();
        let app = app.clone();
        let wait = std::env::var("NIZHO_OOBE_SHOT_MS").ok().and_then(|s| s.parse().ok()).unwrap_or(1800);
        glib::timeout_add_local_once(Duration::from_millis(wait), move || {
            let paintable = gtk4::WidgetPaintable::new(Some(&w));
            let snap = gtk4::Snapshot::new();
            paintable.snapshot(&snap, w.width() as f64, w.height() as f64);
            if let (Some(node), Some(r)) = (snap.to_node(), w.native().and_then(|n| n.renderer())) {
                let _ = r.render_texture(&node, None).save_to_png(&path);
            }
            app.quit();
        });
    }
}

/// The firewall's line, which names the port Phone Transfer has open.
fn firewall_words(transfer_port: bool) -> String {
    nizho_shell_common::send_port::rejects(nizho_shell_common::FIREWALL_WORDS, transfer_port)
}

#[cfg(test)]
mod firewall_tests {
    #[test]
    fn the_firewall_line_names_the_open_port_of_a_transfer() {
        assert_eq!(super::firewall_words(false), nizho_shell_common::FIREWALL_WORDS);
        let open = super::firewall_words(true);
        assert!(open.starts_with("Rejects connections from other computers, except one port that Phone Transfer has open now. At home"), "{open}");
    }
}

#[cfg(test)]
mod scroll_tests {
    use super::*;

    /// (a scroll bar that stays, the line that says there is more)
    fn signs(w: &gtk4::Widget) -> (bool, bool) {
        let own = (w.is::<gtk4::Scrollbar>() && w.is_mapped() && !w.has_css_class("overlay-indicator"), w.has_css_class("oobe-more") && w.is_mapped());
        let mut below = Vec::new();
        let mut child = w.first_child();
        while let Some(c) = child {
            below.push(signs(&c));
            child = c.next_sibling();
        }
        below.into_iter().fold(own, |all, one| (all.0 || one.0, all.1 || one.1))
    }

    fn scroller(w: &gtk4::Widget) -> gtk4::ScrolledWindow {
        let mut at = w.clone();
        while !at.is::<gtk4::ScrolledWindow>() {
            at = at.first_child().expect("a scrolled window");
        }
        at.downcast().unwrap()
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_page_shows_that_there_is_more_to_read() {
        adw::init().expect("GTK display");
        let wait = || {
            let context = glib::MainContext::default();
            for _ in 0..100 {
                context.iteration(false);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        for (tall, long) in [(100, false), (900, true)] {
            let body = gtk4::Box::builder().height_request(tall).build();
            let page = page(&label("Title", "oobe-title"), &label("Words", "oobe-sub"), &body);
            let window = gtk4::Window::builder().default_width(600).default_height(400).child(&page).build();
            window.present();
            wait();
            assert_eq!(signs(page.upcast_ref()), (long, long), "{tall}");
            let at = scroller(page.upcast_ref()).vadjustment();
            // At the end there is no more below, and the bar still says that there is something above.
            at.set_value(at.upper());
            wait();
            assert_eq!(signs(page.upcast_ref()), (long, false), "{tall}");
            window.destroy();
        }
    }
}

#[cfg(test)]
mod privacy_words_tests {
    #[test]
    fn the_address_is_told_as_settings_tells_it_and_where_the_real_one_is_chosen() {
        assert_eq!(super::PRIVATE_ADDRESS, format!("{} You can choose the real one in Settings.", nizho_shell_common::PRIVATE_ADDRESS_WORDS));
    }

    #[test]
    fn the_name_and_the_firewall_are_told_as_settings_tells_them() {
        let words = |name: &str| super::PRIVACY_LINES.iter().find(|l| l.0 == name).unwrap().1;
        assert_eq!(words("Computer name"), "Nizho keeps the name you give this computer, and leaves it out when it asks a network for an address.");
        let firewall = words("Firewall");
        assert!(firewall.contains("At home it lets in phone linking and remote login while they are on"), "{firewall}");
        assert!(firewall.contains("A port opened with another program can stay open."), "{firewall}");
    }
}

#[cfg(test)]
mod freshness_tests {
    #[test]
    fn reject_missing_future_and_stale_checks() {
        assert!(super::fresh_privacy_check(100, 189));
        for (last, now) in [(0, 100), (101, 100), (100, 190), (100, 1000)] {
            assert!(!super::fresh_privacy_check(last, now));
        }
    }
}

#[cfg(test)]
mod helper_tests {
    fn says(script: &str) -> Result<Vec<String>, String> {
        // Its words go through one file of this process.
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        super::run_helper(std::process::Command::new("sh").args(["-c", script]), "a password")
    }

    #[test]
    fn names_of_the_system_and_of_people() {
        let of = |user: &str, line: Option<&str>, group: bool| super::name_of_the_system(user, line, group, "nizhosetup");
        assert!(of("games", None, true) && of("mail", Some("mail:x:8:12::/:/bin/false\n"), true));
        assert!(of("nobody", Some("nobody:x:65534:65534::/:/bin/false"), true) && of("odd", Some("odd:x::"), false));
        assert!(of("nizhosetup", Some("nizhosetup:x:1000:1000::/home/nizhosetup:/bin/bash"), true));
        // One that setup began before the power went has its account and its group already.
        assert!(!of("kim", Some("kim:x:1001:1001::/home/kim:/bin/bash"), true));
        assert!(!of("kim", None, false));
    }

    #[test]
    fn the_same_name_is_asked_for_only_when_the_helper_says_so() {
        let kept = says("cat >/dev/null; echo 'nizho-oobe-apply: the password could not be saved' >&2; echo 'nizho-oobe-apply: keep the same username to continue' >&2; exit 1").unwrap_err();
        assert_eq!(kept, "the password could not be saved; keep the same username to continue");
        assert!(super::no_account_words(&kept).0.contains("Keep the same name and choose Finish setup again."));
        let kept = says("cat >/dev/null; echo 'nizho-oobe-apply: keep the same username to continue' >&2; exit 1").unwrap_err();
        assert!(super::no_account_words(&kept).0.ends_with("photograph this: account setup failed (exit status: 1)"));
        assert!(!super::no_account_words("could not create the account").0.contains("same name"));
        assert_eq!(super::no_account_words("setup stopped earlier while creating the account 'kim'; use that username to continue"),
                   ("Setup stopped earlier while creating the account 'kim'; use that username to continue.".into(), true));
    }

    #[test]
    fn what_the_helper_says_reaches_the_person() {
        assert_eq!(says("read -r p; [ \"$p\" = 'a password' ]"), Ok(vec![]));
        assert_eq!(
            says("cat >/dev/null; echo 'nizho-oobe-apply: warning: could not set the time zone' >&2; echo other >&2"),
            Ok(vec!["could not set the time zone".to_string()])
        );
        // The last reason counts, and a helper that ends before it read the password is not a broken pipe.
        assert_eq!(says("echo 'nizho-oobe-apply: account already exists; choose a new username' >&2; exit 2").unwrap_err(), "account already exists; choose a new username");
        assert_eq!(says("cat >/dev/null; echo 'nizho-oobe-apply: warning: x' >&2; exit 3").unwrap_err(), "account setup failed (exit status: 3)");
        // A program that the helper leaves running does not hold setup up.
        let start = std::time::Instant::now();
        assert_eq!(says("cat >/dev/null; sleep 20 & exit 0"), Ok(vec![]));
        assert!(start.elapsed().as_secs() < 5);
    }
}

#[cfg(test)]
mod hostname_tests {
    #[test]
    fn computer_names_follow_the_helper_rule() {
        for ok in ["nizho", "kim-pc", "a", "laptop2"] {
            assert!(super::valid_hostname(ok), "{ok}");
        }
        for bad in ["", "1abc", "a-", "Abc", "my pc", "a_b", &"b".repeat(31)] {
            assert!(!super::valid_hostname(bad), "{bad}");
        }
    }
}

#[cfg(test)]
mod zone_tests {
    #[test]
    fn zone_names_follow_the_helper_rule() {
        for ok in ["UTC", "Europe/Berlin", "America/Argentina/Buenos_Aires", "Etc/GMT+5", "America/Port-au-Prince"] {
            assert!(super::valid_zone(ok), "{ok}");
        }
        for bad in ["", "/", "Europe/", "/Europe", "Europe//Berlin", "../etc/passwd", "Europe/../Berlin",
                    "a/b/c/d", "Europe/Berlin ", "Europe/Berlin\nUTC", "$(id)", "Europe/Berlin;reboot", "Zürich/Mitte"] {
            assert!(!super::valid_zone(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_zone_table_gives_a_sorted_list_with_utc() {
        let table = "# comment\nIN\t+2232+08822\tAsia/Kolkata\tIndia\nDE,DK\t+5230+01322\tEurope/Berlin\tmost of Germany\nbad line\n";
        assert_eq!(super::parse_zone_table(table), vec!["Asia/Kolkata", "Europe/Berlin", "UTC"]);
    }

    #[test]
    fn an_unreadable_table_still_offers_utc() {
        assert_eq!(super::parse_zone_table(""), vec!["UTC"]);
    }

    #[test]
    fn a_bad_zone_has_no_local_time() {
        assert!(super::local_time_in("../etc/passwd").is_none());
    }

    #[test]
    fn a_real_zone_reports_a_clock() {
        // `date` and the tz database exist wherever these tests run.
        if std::path::Path::new("/usr/share/zoneinfo/Europe/Berlin").exists() {
            let t = super::local_time_in("Europe/Berlin").expect("a time");
            assert!(t.contains(':'), "{t}");
        }
    }
}

#[cfg(test)]
mod language_tests {
    const LST: &str = "! model\n  pc105  Generic 105-key PC\n\n! layout\n  us   English (US)\n  de   German\n  in   Indian\n\n! variant\n  intl  us: English (US, intl.)\n";

    #[test]
    fn layouts_are_read_from_the_layout_section_only() {
        let l = super::parse_layouts(LST);
        assert_eq!(l, vec![("us".to_string(), "English (US)".to_string()), ("de".to_string(), "German".to_string()),
                           ("in".to_string(), "Indian".to_string())]);
    }

    #[test]
    fn the_keyboard_of_the_installer_is_kept_when_the_list_has_it() {
        let mut l = super::parse_layouts(LST);
        assert_eq!(super::installed_layout("de", COMPARED, &mut l).as_deref(), Some("de"));
        for none in ["", "xx", "de(zz)"] { assert_eq!(super::installed_layout(none, COMPARED, &mut l), None); }
        assert_eq!(l.len(), 3);
        // A variant, which the list does not have, is put into it.
        assert_eq!(super::installed_layout("de(nodeadkeys)", COMPARED, &mut l).as_deref(), Some("de(nodeadkeys)"));
        assert_eq!(l[0], ("de(nodeadkeys)".into(), "German (no dead keys)".into()));
    }

    const COMPARED: &str = "us\tus\t\tEnglish (US)\t<>\t\nde-nodeadkeys\tde\tnodeadkeys\tGerman (no dead keys)\t\t\nde\tde\t\tGerman\t\t\n";

    #[test]
    fn a_keyboard_without_latin_letters_comes_behind_the_one_that_types_the_password() {
        let set = super::keyboards_to_set;
        assert_eq!(set("ru", "us"), "us,ru");
        assert_eq!(set("ru", "de(nodeadkeys)"), "de(nodeadkeys),ru");
        // A Latin one the window could not start again with: the password was typed with the first, so it stays first.
        assert_eq!((set("de", "us"), set("de(nodeadkeys)", "de(nodeadkeys)")), ("us,de".into(), "de(nodeadkeys)".into()));
        assert!(super::other_keyboard_note("English (US)").contains("Alt and Shift"));
        assert!(super::valid_layout("us(dvorak-intl)") && !super::valid_layout("us()") && !super::valid_layout("us(a;b)"));
    }

    #[test]
    fn the_language_page_names_the_keyboard_the_password_is_typed_with() {
        let note = |list: &str, chosen: &str, now: &str| super::keyboard_note(list, chosen, now, "English (US)");
        let other = super::other_keyboard_note("English (US)");
        assert_eq!((note(COMPARED, "de", "us"), note(COMPARED, "ru", "us")), (super::LANGUAGE_NOTE.to_string(), other.clone()));
        // An image without the compared list can't start this window again with another keyboard.
        assert_eq!((note("", "de", "us"), note("", "ru", "us")), (other.clone(), other));
        // The one this window has already.
        assert_eq!(note("", "us", "us"), super::LANGUAGE_NOTE);
        assert_eq!(note(COMPARED, "us", "us"), super::LANGUAGE_NOTE);
    }

    #[test]
    fn the_setup_starts_again_with_a_keyboard_it_can_type_with() {
        assert_eq!(super::keymap_of(COMPARED, "de").as_deref(), Some("de"));
        assert_eq!(super::keymap_of(COMPARED, "de(nodeadkeys)").as_deref(), Some("de-nodeadkeys"));
        assert_eq!(super::keymap_of(COMPARED, "ru"), None);
        let text = super::keep_choices("de", &[("layout", "de".into()), ("host", "a=b\nc".into())]);
        assert_eq!(text.lines().next(), Some("de"));
        let kept = super::kept_choices(&text);
        assert_eq!((kept["layout"].as_str(), kept["host"].as_str(), kept.len()), ("de", "a=b c", 2));
    }

    #[test]
    fn locale_and_layout_names_follow_the_helper_rule() {
        for ok in ["en_US.UTF-8", "ta_IN.UTF-8", "fil_PH.UTF-8"] { assert!(super::valid_locale(ok), "{ok}"); }
        for bad in ["", "en_US", "EN_us.UTF-8", "en_US.UTF-8;reboot", "../x", "C", "en_US.UTF-8 "] { assert!(!super::valid_locale(bad), "{bad}"); }
        for ok in ["us", "de", "latam"] { assert!(super::valid_layout(ok), "{ok}"); }
        for bad in ["", "US", "u", "de us", "us;x", "-us", "abcdefghi"] { assert!(!super::valid_layout(bad), "{bad}"); }
    }

    #[test]
    fn every_listed_language_is_a_valid_locale_with_a_valid_layout() {
        for (name, locale, layout) in super::LANGUAGES {
            assert!(super::valid_locale(locale), "{name}");
            assert!(super::valid_layout(layout), "{name}");
        }
    }

    #[test]
    fn tamil_and_hindi_suggest_typing_by_sound_and_others_suggest_nothing() {
        for (name, locale, _) in super::LANGUAGES {
            let expected = match *locale { "ta_IN.UTF-8" => "ta-sound", "hi_IN.UTF-8" => "hi-sound", _ => "" };
            assert_eq!(super::TYPING[super::typing_for(locale) as usize].1, expected, "{name}");
        }
    }

    #[test]
    fn the_typing_note_names_the_switch_only_when_there_is_one() {
        assert_eq!(super::typing_note(0), "");
        assert_eq!(super::typing_note(99), "");
        for at in 1..super::TYPING.len() as u32 { assert!(super::typing_note(at).contains("Windows key + Space")); }
    }

    #[test]
    fn the_typing_choice_is_the_helpers_last_argument() {
        let args = super::apply_args("alice", true, true, "nizho", None, "", "green", "ta_IN.UTF-8", "us", false, "ta-sound");
        assert_eq!(args[args.len() - 4..], ["ta_IN.UTF-8", "us", "no", "ta-sound"]);
    }
}

#[cfg(test)]
mod phone_tests {
    fn args(phone: bool) -> Vec<String> {
        super::apply_args("alice", true, true, "nizho", None, "", "green", "", "", phone, "")
    }

    #[test]
    fn the_phone_answer_has_its_place_and_defaults_to_no() {
        assert_eq!(args(false)[13], "no");
        assert_eq!(args(true)[13], "yes");
    }

    #[test]
    fn the_old_arguments_keep_their_places() {
        let a = args(true);
        assert_eq!(&a[..6], ["-n", "/usr/libexec/nizho-oobe-apply", "alice", "1", "dark", "nizho"]);
        // tools, name, email, zone, accent, language, keyboard, phone, then typing
        assert_eq!(a.len(), 6 + 3 + 4 + 2);
        assert_eq!(a[9..13], ["", "green", "", ""]);
    }

    #[test]
    fn the_text_is_the_agreed_wording() {
        assert_eq!(super::PHONE_TEXT,
            "KDE Connect lets your phone and this computer share files, notifications and the clipboard over your home network. \
If you say yes, phones can connect only on networks you mark as home. \
On other networks the ports stay closed, but other devices there can still see that this computer runs KDE Connect. \
You mark your home network, or change this, in Settings, Wi-Fi.");
    }
}

#[cfg(test)]
mod keyboard_page_tests {
    use super::*;

    fn wait(ms: u64) {
        let end = std::time::Instant::now() + Duration::from_millis(ms);
        while std::time::Instant::now() < end {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// Every widget of a type that is on screen.
    fn on_screen<T: IsA<gtk4::Widget>>(w: &gtk4::Widget, out: &mut Vec<T>) {
        if let Some(t) = w.downcast_ref::<T>().filter(|t| t.as_ref().is_mapped()) { out.push(t.clone()) }
        let mut child = w.first_child();
        while let Some(c) = child {
            on_screen(&c, out);
            child = c.next_sibling();
        }
    }

    struct Setup(gtk4::Widget);
    impl Setup {
        fn start(app: &adw::Application) -> Setup {
            for w in app.windows() { w.destroy() }
            build_ui(app);
            wait(300);
            Setup(app.windows()[0].clone().upcast())
        }
        fn all<T: IsA<gtk4::Widget>>(&self) -> Vec<T> { let mut v = Vec::new(); on_screen(&self.0, &mut v); v }
        fn says(&self, text: &str) -> bool { self.all::<gtk4::Label>().iter().any(|l| l.text() == text) }
        fn press(&self, name: &str) {
            self.all::<gtk4::Button>().iter().find(|b| b.label().as_deref() == Some(name)).expect(name).emit_clicked();
            wait(700);
        }
        fn fields(&self) -> Vec<gtk4::PasswordEntry> { self.all() }
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_keyboard_comes_first_and_a_change_empties_the_password() {
        let dir = std::env::temp_dir().join(format!("nizho-setup-keyboard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (list, file, now) = (dir.join("list"), dir.join("asked"), dir.join("asked.now"));
        std::fs::write(&list, "us\tus\t\tEnglish (US)\t<>\t\nfr\tfr\t\tFrench\t\tshift\n").unwrap();
        std::env::set_var("NIZHO_KEYBOARDS", &list);
        std::env::set_var("NIZHO_SETUP_KEYBOARD_FILE", &file);
        std::env::set_var("XKB_DEFAULT_LAYOUT", "fr");
        let app = adw::Application::builder().application_id(APP_ID).flags(gtk4::gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(gtk4::gio::Cancellable::NONE).expect("GTK display");
        let choices = |layout: &str, retype: &str| keep_choices(layout, &[
            ("layout", layout.into()), ("language", "fr_FR.UTF-8".into()), ("dark", "false".into()), ("name", "ann".into()), ("retype", retype.into())]);

        // Started again for French: the next page is the name, step 4, with what was typed there.
        std::fs::write(&now, choices("fr", "false")).unwrap();
        let s = Setup::start(&app);
        assert!(s.says("Step 4 of 11") && !now.exists());
        assert!(s.all::<gtk4::Entry>().iter().any(|e| e.text() == "ann"));
        s.press("Continue");
        assert!(s.says("Step 5 of 11") && !s.says("The keyboard changed, so type your password again."));
        for f in s.fields() { f.set_text("azerty99\nmore") }
        s.press("Continue");
        assert!(s.says("Step 5 of 11") && s.says("Leave out line breaks and tabs."));
        for f in s.fields() { f.set_text("azerty99") }

        // Back to the keyboard page, another layout: the password is empty and the reason is said.
        s.press("Back");
        s.press("Back");
        assert!(s.says("Language and keyboard") && s.says("Step 3 of 11"));
        let keyboard = s.all::<gtk4::DropDown>()[1].clone();
        let french = keyboard.selected();
        keyboard.set_selected(if french == 0 { 1 } else { 0 });
        keyboard.set_selected(french);
        s.press("Continue");
        assert!(!file.exists(), "this window types French already");
        s.press("Continue");
        assert!(s.says("The keyboard changed, so type your password again."));
        assert!(s.fields().len() == 2 && s.fields().iter().all(|f| f.text().is_empty()));

        // From a US window to French: it asks to be started again, without the password in the file.
        std::env::set_var("XKB_DEFAULT_LAYOUT", "us");
        std::fs::write(&now, choices("us", "true")).unwrap();
        let s = Setup::start(&app);
        s.press("Continue");
        assert!(s.says("The keyboard changed, so type your password again."), "also after the restart");
        for f in s.fields() { f.set_text("secret-words") }
        s.press("Back");
        s.press("Back");
        s.all::<gtk4::DropDown>()[1].set_selected(french);
        s.press("Continue");
        let asked = std::fs::read_to_string(&file).unwrap();
        assert!(asked.starts_with("fr\nlayout=fr\n") && asked.contains("name=ann\n") && asked.contains("retype=true\n"), "{asked}");
        assert!(!asked.contains("secret"));

        // It could not be set: the page says so and does not ask again by itself.
        std::fs::remove_file(&file).unwrap();
        std::fs::write(&now, choices("fr", "false")).unwrap();
        let s = Setup::start(&app);
        assert!(s.says("Step 3 of 11") && s.says("This keyboard could not be set. Choose another one."));
        s.press("Continue");
        assert!(s.says("Step 4 of 11") && !file.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Programs of this computer that setup starts, with stand-ins: nothing here may reach the real ones.
    fn stand_ins(dir: &std::path::Path, helper: &str) {
        use std::os::unix::fs::PermissionsExt;
        let group = "case $1.$2 in group.games|group.users) echo $2:x:20:;; passwd.mail) echo mail:x:8:12::/:/bin/false;; passwd.half) echo half:x:1001:1001::/home/half:/bin/bash;; *) exit 2;; esac";
        for (name, does) in [("getent", group), ("sudo", helper), ("systemctl", "exit 1")] {
            let file = dir.join(name);
            std::fs::write(&file, format!("#!/bin/sh\n{does}\n")).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::env::set_var("PATH", format!("{}:/usr/bin", dir.display()));
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_name_the_system_has_is_refused_where_it_is_typed() {
        let dir = std::env::temp_dir().join(format!("nizho-setup-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (list, file, now) = (dir.join("list"), dir.join("asked"), dir.join("asked.now"));
        std::fs::write(&list, "us\tus\t\tEnglish (US)\t<>\t\nfr\tfr\t\tFrench\t\tshift\n").unwrap();
        std::env::set_var("NIZHO_KEYBOARDS", &list);
        std::env::set_var("NIZHO_SETUP_KEYBOARD_FILE", &file);
        std::env::set_var("XKB_DEFAULT_LAYOUT", "fr");
        stand_ins(&dir, "cat >/dev/null; cat \"$(dirname \"$0\")/why\" >&2; exit 2");
        let app = adw::Application::builder().application_id(APP_ID).flags(gtk4::gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(gtk4::gio::Cancellable::NONE).expect("GTK display");
        std::fs::write(&now, keep_choices("fr", &[("layout", "fr".into()), ("language", "fr_FR.UTF-8".into()), ("name", "games".into()), ("retype", "false".into())])).unwrap();
        let s = Setup::start(&app);
        let name = |s: &Setup, to: &str| s.all::<gtk4::Entry>()[0].set_text(to);
        for taken in ["games", "users", "mail"] {
            name(&s, taken);
            s.press("Continue");
            assert!(s.says("Step 4 of 11") && s.says(&format!("The system uses \u{201c}{taken}\u{201d} itself. Choose another username.")), "{taken}");
        }
        // An account that setup began earlier may be continued: only the helper knows.
        name(&s, "half");
        s.press("Continue");
        assert!(s.says("Step 5 of 11"));
        for f in s.fields() { f.set_text("azerty99") }
        for step in 6..=11 { s.press("Continue"); assert!(s.says(&format!("Step {step} of 11")), "step {step}"); }

        // Refused for the name: back to the name, with the reason, and never "Keep the same name".
        std::fs::write(dir.join("why"), "nizho-oobe-apply: account already exists; choose a new username\n").unwrap();
        s.press("Finish setup");
        wait(800);
        assert!(s.says("Step 4 of 11") && s.says("Account already exists; choose a new username."));
        for step in 5..=11 { s.press("Continue"); assert!(s.says(&format!("Step {step} of 11")), "again, step {step}"); }

        // Stopped after the account was begun: the same name continues it.
        std::fs::write(dir.join("why"), "nizho-oobe-apply: the password could not be saved\nnizho-oobe-apply: keep the same username to continue\n").unwrap();
        s.press("Finish setup");
        wait(800);
        assert!(s.says("Step 11 of 11") && s.says("Your account could not be made. Keep the same name and choose Finish setup again. If it fails again, photograph this: the password could not be saved"));

        // Nothing was begun: no advice about the name.
        std::fs::write(dir.join("why"), "nizho-oobe-apply: could not create the account\n").unwrap();
        s.press("Finish setup");
        wait(800);
        assert!(s.says("Your account could not be made. Choose Finish setup again. If it fails again, photograph this: could not create the account"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
