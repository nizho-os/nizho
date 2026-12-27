//! Nizho Install: the screens that install Nizho from the live system, next to Windows, on an
//! empty disk, or over a whole disk. They run unprivileged and leave every disk decision to the
//! backend (`nizho-install`, see backend.rs): it reads the disks, plans the change with
//! systemd-repart's dry run, and writes only after the review.
//!
//! Pages: welcome (keyboard, before you start) → check this laptop (readable without installing) → where (one card per possible install) →
//! encryption → review (the backend's plan, line by line) → installing → done / failed.
//!
//! Previews for design review: NIZHO_INSTALL_PREVIEW=<page> opens a window that walks itself to
//! that page (with NIZHO_INSTALL_BACKEND pointing at a fake backend), NIZHO_INSTALL_SIZE=WxH sets
//! the window, NIZHO_INSTALL_THEME=light|dark the look, NIZHO_SHOT=<png> saves a picture.

mod backend;
mod look;
mod power;
use nizho_shell_common::{a11y, motion};
#[path = "../../nizho-oobe/src/ridge.rs"]
#[allow(dead_code)]
mod ridge;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use adw::prelude::*;
use backend::{Choice, Disk, Event, Outcome, Plan, Said};
use gtk4::{gio, glib};
use libadwaita as adw;
use look::sp;
use power::{PowerLine, Say};

const APP_ID: &str = "org.nizho.install";
const PLAN_FILE: &str = "/run/nizho-install/plan.json";
const PAGES: &[&str] = &["welcome", "check", "where", "encrypt", "review", "installing", "done", "failed"];
/// Ridge peak for each page (the setup's ridge has nine).
const STOPS: &[usize] = &[0, 1, 2, 4, 6, 7, 8, 7];
/// The backend's steps, in order, with what the person reads for each.
const STEPS: &[(&str, &str)] = &[
    ("check", "Checking the disk again"),
    ("partition", "Creating the Nizho partitions"),
    ("keys", "Setting up the disk keys"),
    ("install", "Copying Nizho onto the disk"),
    ("verify", "Checking the result"),
    ("boot-menu", "Adding the start-up entries"),
];
/// Shown while the computer runs on battery: before starting, on the review, during the install.
const POWER_BEFORE: &str = "This computer is running on battery. Connect the charger before installing.";
const POWER_REVIEW: &str = "This computer is running on battery. Connect the charger first. If the computer switches off during the install, Nizho is left half-installed.";
const POWER_INSTALLING: &str = "This computer is running on battery. Connect the charger. If the computer switches off before the install finishes, Nizho is left half-installed.";
/// On the review when the battery is also low, after a first sentence with the percentage.
const POWER_LOW: &str = "Connect the charger first. If it is plugged in, check the cable and the socket. If the computer switches off during the install, Nizho is left half-installed.";

fn low_battery(percent: u8) -> String {
    format!("The battery is at {percent}% and no charger is detected.")
}

/// The review's battery line.
fn review_says(p: &backend::Power) -> Say {
    match p.low() {
        Some(n) => Say::Low(low_battery(n), POWER_LOW),
        None => Say::on_battery(p, POWER_REVIEW),
    }
}

/// The text label a row or box from `dot_line` or `warnbox` holds; the battery line is the
/// first one in a box.
fn first_label(w: &gtk4::Box) -> gtk4::Label {
    std::iter::successors(w.first_child(), |c| c.next_sibling()).find_map(|c| c.downcast().ok()).expect("a label")
}

fn main() {
    let mut flags = gio::ApplicationFlags::empty();
    if std::env::var_os("NIZHO_INSTALL_PREVIEW").is_some() {
        // Several previews can render at once.
        flags |= gio::ApplicationFlags::NON_UNIQUE;
    }
    let app = adw::Application::builder().application_id(APP_ID).flags(flags).build();
    app.connect_activate(|app| {
        if let Some(w) = app.active_window() {
            w.present();
            return;
        }
        App::build(app);
    });
    std::process::exit(app.run().value());
}

fn label(text: &str, class: &str) -> gtk4::Label {
    let l = gtk4::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l.set_halign(gtk4::Align::Fill);
    l.set_wrap(true);
    l.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    // Wrapped labels otherwise ask for a narrow natural width and break lines early.
    l.set_max_width_chars(90);
    l
}

/// The recovery key as it stands on the screen. A screen reader finds a button here and not the key:
/// it would read the key to the whole room. Each press of Enter or Space reads one group.
fn key_field(shown: &str) -> gtk4::Overlay {
    let key = label(shown, "ai-key");
    // The mouse can still select it; the focus goes to the button around it.
    key.set_selectable(true);
    key.set_can_focus(false);
    a11y::keep_silent(&key);
    // An overlay, because a box passes the focus on to what is in it and never has it.
    let field = gtk4::Overlay::builder().accessible_role(gtk4::AccessibleRole::Button).focusable(true).child(&key).build();
    field.add_css_class("ai-keyfield");
    a11y::name(&field, "Read the recovery key aloud");
    field.update_property(&[gtk4::accessible::Property::Description(
        "Recovery key, hidden from the screen reader until you ask. People near you can hear it.",
    )]);
    // 0: nothing said yet. 1: the warning was said. 2 and up: that group, counted from 2.
    let said = Rc::new(Cell::new(0));
    let keys = gtk4::EventControllerKey::new();
    let (at, from, text) = (said.clone(), field.clone(), shown.to_string());
    keys.connect_key_pressed(move |_, k, _, _| {
        use gtk4::gdk::Key;
        match k {
            Key::Return | Key::KP_Enter | Key::ISO_Enter | Key::space => at.set(if at.get() > groups(&text).len() { 2 } else { at.get() + 1 }),
            Key::Left if at.get() > 1 => {}
            _ => return glib::Propagation::Proceed,
        }
        power::announce(&from, &key_speech(&text, at.get()));
        glib::Propagation::Stop
    });
    field.add_controller(keys);
    // The next person to come here is warned again.
    let focus = gtk4::EventControllerFocus::new();
    focus.connect_leave(move |_| said.set(0));
    field.add_controller(focus);
    field
}

fn groups(key: &str) -> Vec<&str> {
    key.split(['-', '\n']).filter(|g| !g.is_empty()).collect()
}

/// What is said for a press on the recovery key: first a warning without the key, then one group at a time.
fn key_speech(key: &str, press: usize) -> String {
    let groups = groups(key);
    let n = groups.len();
    match press.checked_sub(2).and_then(|i| groups.get(i).map(|g| (i + 1, g))) {
        None => format!("People near you will hear the recovery key. It has {n} groups, with a dash between them. Each press of Enter reads one group. Left arrow reads it again. Press Enter to start."),
        Some((i, group)) => {
            let letters: Vec<String> = group.chars().map(String::from).collect();
            let end = if i == n { " That was the last group." } else { "" };
            format!("Group {i} of {n}: {}.{end}", letters.join(", "))
        }
    }
}

/// Lets `part` take the focus once, when its page opens, so that a screen reader starts with it. After
/// that Tab passes it by, as before.
fn read_first(part: &gtk4::Overlay, then: &str) {
    a11y::name(part, &format!("{} {then}", a11y::words(part)));
    part.set_focusable(true);
    part.add_css_class("ai-first");
    let focus = gtk4::EventControllerFocus::new();
    let p = part.downgrade();
    focus.connect_leave(move |_| {
        if let Some(p) = p.upgrade() {
            glib::idle_add_local_once(move || p.set_focusable(false));
        }
    });
    part.add_controller(focus);
}

fn clear(b: &gtk4::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

/// A page: title, subtitle, body, in a centred column at most 680px wide that scrolls when
/// the screen is short. Same shape as the setup's pages (motion.rs looks for `oobe-page`).
fn page(title: &str, sub: &gtk4::Label, body: &impl IsA<gtk4::Widget>) -> gtk4::ScrolledWindow {
    // A named group: a screen reader says the page's title, and the text in it, when the focus comes into it.
    let col = gtk4::Box::builder().orientation(gtk4::Orientation::Vertical).accessible_role(gtk4::AccessibleRole::Group).build();
    col.add_css_class("oobe-page");
    sub.set_margin_top(sp(14));
    body.as_ref().set_margin_top(sp(36));
    a11y::name(&col, title);
    col.append(&label(title, "oobe-title"));
    col.append(sub);
    col.append(body);
    let clamp = adw::Clamp::builder()
        .maximum_size(sp(680))
        .tightening_threshold(sp(560))
        .child(&col)
        .valign(gtk4::Align::Center)
        .margin_start(sp(24))
        .margin_end(sp(24))
        .margin_top(sp(24))
        .margin_bottom(sp(24))
        .build();
    gtk4::ScrolledWindow::builder().hscrollbar_policy(gtk4::PolicyType::Never).child(&clamp).build()
}

/// A line with a leading dot, for the review.
fn dot_line(text: &str, kind: &str) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(14));
    let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    dot.add_css_class("ai-dot");
    if !kind.is_empty() {
        dot.add_css_class(kind);
    }
    dot.set_valign(gtk4::Align::Start);
    dot.set_margin_top(sp(8));
    row.append(&dot);
    let l = label(text, "ai-line");
    l.set_hexpand(true);
    row.append(&l);
    row
}

fn warnbox(lines: &[String]) -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Vertical, sp(8));
    b.add_css_class("ai-warnbox");
    for w in lines {
        b.append(&label(w, "ai-line"));
    }
    b
}

fn busy(text: &str) -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(12));
    let s = gtk4::Spinner::new();
    s.start();
    b.append(&s);
    b.append(&label(text, "oobe-sub"));
    b
}

/// One line on the installing page: a mark (waiting ring, spinner, done dot), the step, and
/// how long it has taken.
struct StepRow {
    mark: gtk4::Stack,
    spinner: gtk4::Spinner,
    text: gtk4::Label,
    time: gtk4::Label,
}

fn mmss(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

/// One line of the laptop check: a mark, what it is, what was read and, if any, what to do.
/// It sits in a list, so Tab and the arrow keys walk (and so scroll) the lines.
fn check_line(item: &backend::CheckItem) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(14));
    let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    dot.add_css_class("ai-dot");
    dot.add_css_class(match backend::group(item) {
        "action" => "warn",
        "fine" => "create",
        _ => "wait",
    });
    dot.set_valign(gtk4::Align::Start);
    dot.set_margin_top(sp(7));
    row.append(&dot);
    let text = gtk4::Box::new(gtk4::Orientation::Vertical, sp(3));
    text.set_hexpand(true);
    text.append(&label(&item.title, "ai-check-title"));
    text.append(&label(&item.detail, "ai-card-sub"));
    if !item.action.is_empty() {
        text.append(&label(&item.action, "ai-line"));
    }
    row.append(&text);
    row
}

/// The laptop check on screen: its count line, and a list under each heading.
struct CheckView {
    report: backend::Report,
    counts: gtk4::Label,
    /// In the order of `backend::GROUPS`; one with no lines is hidden.
    groups: Vec<(&'static str, gtk4::Box, gtk4::ListBox)>,
    /// The Power line's place in the report, and its row.
    power: Option<(usize, gtk4::ListBoxRow)>,
}

impl CheckView {
    fn new(report: backend::Report, body: &gtk4::Box) -> Self {
        let counts = label(&backend::counts(&report), "ai-disk");
        body.append(&counts);
        let mut power = None;
        let mut groups = vec![];
        for (status, heading) in backend::GROUPS {
            let g = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
            g.set_margin_top(sp(14));
            g.append(&label(heading, "ai-section"));
            let list = gtk4::ListBox::new();
            list.add_css_class("ai-list");
            list.set_selection_mode(gtk4::SelectionMode::None);
            list.set_show_separators(true);
            for (i, item) in report.items.iter().enumerate().filter(|(_, i)| backend::group(i) == status) {
                let row = gtk4::ListBoxRow::new();
                row.set_child(Some(&check_line(item)));
                list.append(&row);
                if item.id == "power" {
                    power = Some((i, row));
                }
            }
            g.append(&list);
            g.set_visible(list.first_child().is_some());
            body.append(&g);
            groups.push((status, g, list));
        }
        Self { report, counts, groups, power }
    }

    /// Keeps the Power line true: its words, the heading it is under and the count.
    fn follow(&mut self, p: &backend::Power) {
        let (Some((i, row)), Some(item)) = (&self.power, backend::power_item(p)) else { return };
        let old = std::mem::replace(&mut self.report.items[*i], item);
        let item = &self.report.items[*i];
        if old == *item {
            return;
        }
        let (was, now) = (backend::group(&old), backend::group(item));
        let find = |k: &str| self.groups.iter().find(|g| g.0 == k).expect("a heading for every line");
        let focused = row.is_focus();
        let (_, g, list) = find(was);
        let below = power::below(row).or_else(|| power::below(g));
        if was == now {
            power::keep_place(below, || row.set_child(Some(&check_line(item))));
            return;
        }
        power::keep_place(below, || {
            list.remove(row);
            g.set_visible(list.first_child().is_some());
        });
        let (_, g, list) = find(now);
        let at = self.report.items[..*i].iter().filter(|x| backend::group(x) == now).count() as i32;
        let below = list.row_at_index(at).map(|r| r.upcast()).or_else(|| power::below(g));
        power::keep_place(below, || {
            row.set_child(Some(&check_line(item)));
            list.insert(row, at);
            g.set_visible(true);
        });
        if focused {
            row.grab_focus();
        }
        self.counts.set_text(&backend::counts(&self.report));
        if now == "action" {
            power::announce(&self.counts, &format!("{} {}", item.detail, item.action));
        }
    }
}

#[derive(Default)]
struct St {
    /// A laptop check is running.
    checking: bool,
    keymap: String,
    choices: Vec<Choice>,
    /// Disk names for the erase confirmation, by path.
    disks: Vec<Disk>,
    picked: Option<usize>,
    encrypt: bool,
    /// This computer has a TPM 2.0 chip.
    tpm_chip: bool,
    /// Unlock with the chip and a PIN (else a passphrase).
    use_tpm: bool,
    /// The last page shows a recovery key and the person said it is saved.
    key_shown: bool,
    key_saved: bool,
    /// The recovery key of this install, kept for the failure page.
    late_key: Option<String>,
    plan: Option<Plan>,
    last_step: Option<String>,
    installing: bool,
    /// The step on screen now and when it started.
    step_start: Option<(usize, std::time::Instant)>,
    log: Vec<String>,
}

struct App {
    window: adw::ApplicationWindow,
    pages: gtk4::Stack,
    ridge: Rc<ridge::Ridge>,
    step_lbl: gtk4::Label,
    back: gtk4::Button,
    next: gtk4::Button,
    err: gtk4::Label,
    cur: Cell<usize>,
    st: RefCell<St>,
    image: String,
    preview: Option<String>,
    // check
    check_body: gtk4::Box,
    /// The lines on it; None while it is being read.
    check_view: RefCell<Option<CheckView>>,
    // where
    where_body: gtk4::Box,
    // encryption
    pass: gtk4::PasswordEntry,
    again: gtk4::PasswordEntry,
    no_encrypt: gtk4::CheckButton,
    use_pass: gtk4::CheckButton,
    pass_box: gtk4::Box,
    enc_note: gtk4::Label,
    enc_sub: gtk4::Label,
    // review
    review_body: gtk4::Box,
    /// Its battery line; None while there is no plan on screen.
    review_power: RefCell<Option<PowerLine>>,
    /// The question about installing on a low battery, while it is open.
    low_dialog: RefCell<Option<adw::AlertDialog>>,
    // installing
    step_rows: Vec<StepRow>,
    log_lbl: gtk4::Label,
    // done / failed
    done_body: gtk4::Box,
    fail_sub: gtk4::Label,
    fail_body: gtk4::Box,
}

impl App {
    fn build(app: &adw::Application) -> Rc<Self> {
        let preview = std::env::var("NIZHO_INSTALL_PREVIEW").ok();
        let size = std::env::var("NIZHO_INSTALL_SIZE").ok().and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?))
        });
        let screen = size.or_else(|| {
            let monitors = gtk4::gdk::Display::default()?.monitors();
            let m = monitors.item(0)?.downcast::<gtk4::gdk::Monitor>().ok()?;
            Some((m.geometry().width(), m.geometry().height()))
        });
        if let Some((w, h)) = screen {
            look::SCALE.with(|s| s.set(look::scale_for(w, h)));
        }

        // Light unless the session asks for dark (or a preview forces one).
        let manager = adw::StyleManager::default();
        match std::env::var("NIZHO_INSTALL_THEME").as_deref() {
            Ok("dark") => manager.set_color_scheme(adw::ColorScheme::ForceDark),
            Ok("light") => manager.set_color_scheme(adw::ColorScheme::ForceLight),
            _ => manager.set_color_scheme(adw::ColorScheme::PreferLight),
        }
        let dark = Rc::new(Cell::new(manager.is_dark()));
        let provider = gtk4::CssProvider::new();
        gtk4::style_context_add_provider_for_display(
            &gtk4::gdk::Display::default().expect("display"),
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER,
        );
        provider.load_from_string(&look::scale_css(&look::css(dark.get()), look::SCALE.with(Cell::get)));

        let window = adw::ApplicationWindow::builder().application(app).title("Install Nizho").default_width(1280).default_height(800).build();
        if let Some((w, h)) = size {
            window.set_default_size(w, h);
        }
        if preview.is_none() {
            window.fullscreen();
        }

        let frame = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        frame.add_css_class("oobe-root");
        let top = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(10));
        top.set_margin_top(sp(36));
        top.set_margin_start(sp(44));
        top.set_margin_end(sp(44));
        if let Ok(tex) = gtk4::gdk::Texture::from_bytes(&glib::Bytes::from_static(include_bytes!("../../nizho-oobe/src/logo.png"))) {
            let img = gtk4::Image::from_paintable(Some(&tex));
            img.set_pixel_size(sp(34));
            top.append(&img);
        }
        top.append(&label("Install Nizho", "oobe-brand"));
        let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        top.append(&spacer);
        let step_lbl = label("", "oobe-step");
        top.append(&step_lbl);

        let pages = gtk4::Stack::new();
        pages.set_transition_type(gtk4::StackTransitionType::None);
        pages.set_vexpand(true);

        // ── welcome ──
        let keymaps = backend::keymaps();
        let shown: Vec<String> = keymaps.iter().map(|k| backend::keymap_name(k)).collect();
        let refs: Vec<&str> = shown.iter().map(String::as_str).collect();
        let keymap = gtk4::DropDown::from_strings(&refs);
        keymap.add_css_class("oobe-field");
        keymap.set_enable_search(true);
        keymap.set_expression(Some(gtk4::PropertyExpression::new(gtk4::StringObject::static_type(), None::<gtk4::Expression>, "string")));
        let us = keymaps.iter().position(|k| k == "us").unwrap_or(0);
        keymap.set_selected(us as u32);
        let wbody = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
        a11y::name_drop_down(&keymap, "Keyboard layout");
        wbody.append(&label("Keyboard layout", "ai-section"));
        wbody.append(&keymap);
        wbody.append(&label("The layout you will type the disk PIN or passphrase with when the computer starts.", "oobe-note"));
        let before = gtk4::Box::new(gtk4::Orientation::Vertical, sp(12));
        before.set_margin_top(sp(36));
        before.append(&label("Before you start", "ai-section"));
        before.append(&dot_line("Back up the files you can't lose. Installing changes a disk.", ""));
        before.append(&dot_line(
            "If Windows uses BitLocker, save its recovery key first. Windows may ask for it once after Nizho is installed.",
            "",
        ));
        before.append(&dot_line(
            "Installing next to Windows is new in this Developer Preview. It has been tested in virtual machines and on one laptop.",
            "",
        ));
        let row = dot_line(POWER_BEFORE, "erase");
        before.append(&row);
        let line = PowerLine::new(&row, first_label(&row), false);
        power::follow(&wbody, move |p| line.show(Say::on_battery(p, POWER_BEFORE)));
        wbody.append(&before);
        let wsub = label("Nothing is written to any disk until you confirm on the review page.", "oobe-sub");
        pages.add_named(&page("Before you install", &wsub, &wbody), Some("welcome"));

        // ── check this laptop ──
        let check_body = gtk4::Box::new(gtk4::Orientation::Vertical, sp(12));
        let csub = label("Reads this laptop's hardware and disks and changes nothing. Only what is listed was checked: this is not a test of Nizho on this laptop.", "oobe-sub");
        pages.add_named(&page("Check this laptop", &csub, &check_body), Some("check"));

        // ── where ──
        let where_body = gtk4::Box::new(gtk4::Orientation::Vertical, sp(12));
        let where_sub = label("Pick one. You can still go back after this.", "oobe-sub");
        pages.add_named(&page("Where to install", &where_sub, &where_body), Some("where"));

        // ── encryption ──
        let ebody = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
        let pass_box = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
        let pass = gtk4::PasswordEntry::new();
        pass.set_show_peek_icon(true);
        pass.set_property("placeholder-text", "Passphrase");
        pass.add_css_class("oobe-field");
        let again = gtk4::PasswordEntry::new();
        again.set_show_peek_icon(true);
        again.set_property("placeholder-text", "Type it again");
        again.add_css_class("oobe-field");
        a11y::name(&again, "Type it again");
        pass_box.append(&pass);
        pass_box.append(&again);
        let enc_note = label("", "oobe-note");
        pass_box.append(&enc_note);
        ebody.append(&pass_box);
        let tpm_chip = backend::has_tpm2();
        let use_pass = gtk4::CheckButton::with_label("Use a long passphrase instead of the TPM chip");
        use_pass.add_css_class("oobe-tool");
        use_pass.set_margin_top(sp(24));
        use_pass.set_visible(tpm_chip);
        ebody.append(&use_pass);
        let no_encrypt = gtk4::CheckButton::with_label("Don't encrypt Nizho");
        no_encrypt.add_css_class("oobe-tool");
        no_encrypt.set_margin_top(sp(if tpm_chip { 4 } else { 24 }));
        ebody.append(&no_encrypt);
        let esub = label("", "oobe-sub");
        pages.add_named(&page(if tpm_chip { "Disk encryption" } else { "Choose a disk passphrase" }, &esub, &ebody), Some("encrypt"));

        // ── review ──
        let review_body = gtk4::Box::new(gtk4::Orientation::Vertical, sp(14));
        let rsub = label("Nothing has been written yet. This is the plan the installer will carry out.", "oobe-sub");
        pages.add_named(&page("Review", &rsub, &review_body), Some("review"));

        // ── installing ──
        let ibody = gtk4::Box::new(gtk4::Orientation::Vertical, sp(16));
        let mut step_rows = vec![];
        for (_, text) in STEPS {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(14));
            let mark = gtk4::Stack::new();
            mark.set_size_request(sp(18), sp(18));
            mark.set_valign(gtk4::Align::Center);
            for (name, kind) in [("wait", "wait"), ("done", "create")] {
                let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
                dot.add_css_class("ai-dot");
                dot.add_css_class(kind);
                dot.set_halign(gtk4::Align::Center);
                dot.set_valign(gtk4::Align::Center);
                mark.add_named(&dot, Some(name));
            }
            let spinner = gtk4::Spinner::new();
            mark.add_named(&spinner, Some("now"));
            mark.set_visible_child_name("wait");
            let text = label(text, "oobe-tstep");
            text.set_hexpand(true);
            let time = label("", "ai-time");
            time.set_hexpand(false);
            row.append(&mark);
            row.append(&text);
            row.append(&time);
            ibody.append(&row);
            step_rows.push(StepRow { mark, spinner, text, time });
        }
        // Below the steps, so their order on screen does not change. The install never waits for it.
        let warn = warnbox(&[POWER_INSTALLING.into()]);
        warn.set_margin_top(sp(8));
        ibody.append(&warn);
        let line = PowerLine::new(&warn, first_label(&warn), false);
        power::follow(&ibody, move |p| line.show(Say::on_battery(p, POWER_INSTALLING)));
        let details = gtk4::Expander::new(Some("Details"));
        details.add_css_class("ai-adv");
        details.set_margin_top(sp(20));
        let log_lbl = label("", "ai-log");
        log_lbl.set_selectable(true);
        details.set_child(Some(&log_lbl));
        ibody.append(&details);
        let isub = label("This takes a few minutes. Keep the computer on until it finishes.", "oobe-sub");
        pages.add_named(&page("Installing Nizho", &isub, &ibody), Some("installing"));

        // ── done / failed ──
        let done_body = gtk4::Box::new(gtk4::Orientation::Vertical, sp(14));
        // The installer runs from the USB stick: taking it out first leaves nothing to restart with.
        let dsub = label("Click Restart. Take out the USB stick or disc when the screen goes dark.", "oobe-sub");
        pages.add_named(&page("Nizho is installed", &dsub, &done_body), Some("done"));
        let fail_body = gtk4::Box::new(gtk4::Orientation::Vertical, sp(14));
        let fail_sub = label("", "oobe-sub");
        pages.add_named(&page("The install stopped", &fail_sub, &fail_body), Some("failed"));

        // ── bottom bar ──
        let err = label("", "oobe-err");
        err.set_visible(false);
        err.set_valign(gtk4::Align::Center);
        let back = gtk4::Button::with_label("Back");
        back.add_css_class("oobe-back");
        let next = gtk4::Button::with_label("Continue");
        next.add_css_class("oobe-primary");
        let bottom = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(12));
        bottom.set_margin_bottom(sp(6));
        bottom.set_margin_start(sp(44));
        bottom.set_margin_end(sp(44));
        let bspace = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        bspace.set_hexpand(true);
        bottom.append(&err);
        bottom.append(&bspace);
        bottom.append(&back);
        bottom.append(&next);

        let ridge = ridge::Ridge::new(dark.clone());
        frame.append(&top);
        frame.append(&pages);
        frame.append(&bottom);
        frame.append(&ridge.area);
        window.set_content(Some(&frame));

        let image = std::env::var("NIZHO_INSTALL_IMAGE").unwrap_or_else(|_| backend::default_image());
        let a = Rc::new(App {
            window: window.clone(),
            pages,
            ridge,
            step_lbl,
            back: back.clone(),
            next: next.clone(),
            err,
            cur: Cell::new(0),
            st: RefCell::new(St { keymap: keymaps[us].clone(), encrypt: true, tpm_chip, use_tpm: tpm_chip, ..Default::default() }),
            image,
            preview,
            check_body,
            check_view: RefCell::new(None),
            where_body,
            pass: pass.clone(),
            again: again.clone(),
            no_encrypt: no_encrypt.clone(),
            use_pass: use_pass.clone(),
            pass_box,
            enc_note,
            enc_sub: esub,
            review_body,
            review_power: RefCell::new(None),
            low_dialog: RefCell::new(None),
            step_rows,
            log_lbl,
            done_body,
            fail_sub,
            fail_body,
        });

        {
            let (a2, provider, dark) = (a.clone(), provider.clone(), dark.clone());
            manager.connect_dark_notify(move |m| {
                dark.set(m.is_dark());
                provider.load_from_string(&look::scale_css(&look::css(m.is_dark()), look::SCALE.with(Cell::get)));
                a2.ridge.area.queue_draw();
            });
        }
        {
            let a = a.clone();
            keymap.connect_selected_notify(move |d| {
                if let Some(k) = keymaps.get(d.selected() as usize) {
                    a.st.borrow_mut().keymap = k.clone();
                }
            });
        }
        for e in [&pass, &again] {
            let a1 = a.clone();
            e.connect_changed(move |_| a1.refresh());
            let a = a.clone();
            e.connect_activate(move |_| {
                if a.next.is_sensitive() {
                    a.forward();
                }
            });
        }
        {
            let a = a.clone();
            no_encrypt.connect_toggled(move |c| a.encryption_toggled(c.is_active()));
        }
        {
            let a = a.clone();
            use_pass.connect_toggled(move |c| {
                a.st.borrow_mut().use_tpm = a.st.borrow().tpm_chip && !c.is_active();
                // A PIN and a passphrase are different secrets: start the fields again.
                a.pass.set_text("");
                a.again.set_text("");
                a.refresh();
            });
        }
        {
            let a = a.clone();
            power::follow(&a.review_body.clone(), move |p| {
                if let Some(line) = &*a.review_power.borrow() {
                    line.show(review_says(p));
                }
                a.low_dialog_follow(p);
            });
        }
        {
            let a = a.clone();
            power::follow(&a.check_body.clone(), move |p| {
                if let Some(v) = &mut *a.check_view.borrow_mut() {
                    v.follow(p);
                }
            });
        }
        {
            let a = a.clone();
            back.connect_clicked(move |_| a.backward());
        }
        {
            let a = a.clone();
            next.connect_clicked(move |_| a.forward());
        }
        {
            let a = a.clone();
            window.connect_close_request(move |_| {
                if a.st.borrow().installing {
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }

        a.show(0, false);
        window.present();
        a.shot();
        if a.preview.is_some() {
            a.auto();
        }
        a
    }

    fn name(&self) -> &'static str {
        PAGES[self.cur.get()]
    }

    /// Switches to page `i`: the old page fades, the ridge marker moves, the new page builds in.
    fn show(self: &Rc<Self>, i: usize, animate: bool) {
        let from = self.cur.get();
        self.cur.set(i);
        let animate = animate && i != from && motion::animations_enabled();
        self.ridge.go_to(STOPS[i], animate);
        let a = self.clone();
        let switch = move || {
            let name = PAGES[i];
            let parts = if animate { a.pages.child_by_name(name).map(|p| motion::prepare(p.upcast_ref(), "oobe-page")) } else { None };
            a.pages.set_visible_child_name(name);
            if let Some(parts) = parts {
                motion::play(parts);
            }
            a.arrive(name);
        };
        match (animate, self.pages.visible_child()) {
            (true, Some(old)) => motion::exit(&old, switch),
            _ => switch(),
        }
        self.step_lbl.set_text(&if i < 5 { format!("{} of 5", i + 1) } else { String::new() });
        self.err.set_visible(false);
        self.refresh();
    }

    /// Puts the focus where the page starts, or says the page when its content comes later. Before,
    /// the focus was lost with the old page and nothing told a screen reader that the page changed.
    fn arrive(&self, name: &str) {
        let Some(page) = self.pages.child_by_name(name) else { return };
        match name {
            "where" if self.where_body.child_focus(gtk4::DirectionType::TabForward) => {}
            "check" | "where" | "review" => {
                self.back.grab_focus();
                self.tell_page(name);
            }
            "failed" | "done" => {
                if self.next.is_sensitive() {
                    self.next.grab_focus();
                    self.tell_page(name);
                } else {
                    // A recovery key is on the page. The focus goes to the text above it, never to the key or
                    // its tick box: nothing about the key happens by itself or by a key pressed out of habit.
                    page.child_focus(gtk4::DirectionType::TabForward);
                    if let Some(text) = gtk4::prelude::GtkWindowExt::focus(&self.window).and_downcast::<gtk4::Label>() {
                        text.select_region(0, 0);
                    }
                }
            }
            "encrypt" => {
                // Back on this page the first field gets the focus, and a screen reader reads what it shows.
                for field in [&self.pass, &self.again] {
                    if let Some(text) = field.first_child().and_downcast::<gtk4::Text>() {
                        text.set_visibility(false);
                    }
                }
                page.child_focus(gtk4::DirectionType::TabForward);
            }
            _ => {
                page.child_focus(gtk4::DirectionType::TabForward);
            }
        }
    }

    /// Tells a screen reader all the text on a page.
    fn tell_page(&self, name: &str) {
        if let Some(page) = self.pages.child_by_name(name) {
            power::announce(&page, &a11y::words(&page));
        }
    }

    /// The same for what has just been filled in on page `name`. While the old page is still fading
    /// there is nothing to say: `arrive` tells the whole page.
    fn tell_filled(&self, name: &str, body: &gtk4::Box) {
        if self.pages.visible_child_name().as_deref() == Some(name) {
            power::announce(body, &a11y::words(body));
        }
    }

    /// Buttons for the current page and state.
    fn refresh(self: &Rc<Self>) {
        let st = self.st.borrow();
        let name = self.name();
        self.back.set_visible(matches!(name, "check" | "where" | "encrypt" | "review"));
        self.next.set_visible(name != "installing");
        self.next.remove_css_class("ai-danger");
        let (text, ok) = match name {
            "welcome" => ("Continue", true),
            "check" => ("Continue", !st.checking),
            "where" => ("Continue", st.picked.is_some()),
            "encrypt" => {
                let pin = st.use_tpm;
                let problem = match (st.encrypt, pin) {
                    (false, _) => None,
                    (true, true) => backend::pin_problem(&self.pass.text(), &self.again.text()),
                    (true, false) => backend::passphrase_problem(&self.pass.text(), &self.again.text()),
                };
                self.pass.set_property("placeholder-text", if pin { "PIN" } else { "Passphrase" });
                a11y::name(&self.pass, if pin { "PIN" } else { "Passphrase" });
                self.use_pass.set_sensitive(st.encrypt);
                self.enc_sub.set_text(if pin {
                    "Nizho keeps your files and settings on an encrypted partition. When the computer starts, its TPM security chip unlocks it after you type this PIN, as long as Secure Boot is set up as it is now. At the end of the install you get a recovery key, for when the chip can't unlock it."
                } else {
                    "Nizho keeps your files and settings on an encrypted partition. They can be read only after this passphrase is typed when the computer starts. At the end of the install you get a recovery key, for when the passphrase is forgotten."
                });
                let typed = !self.pass.text().is_empty() || !self.again.text().is_empty();
                let show_problem = typed && problem.is_some();
                let note = match (problem, typed) {
                    (Some(p), true) => p,
                    _ if pin => "At least 6 characters. Digits are quickest to type; letters work too.",
                    _ => "At least 8 characters. A few unrelated words are easier to type and remember than a short password.",
                };
                if show_problem && self.enc_note.text() != note {
                    power::announce(&self.enc_note, note);
                }
                self.enc_note.set_text(note);
                self.enc_note.set_css_classes(&[if show_problem { "oobe-err" } else { "oobe-note" }]);
                ("Continue", problem.is_none())
            }
            "review" => {
                let erase = st.plan.as_ref().is_some_and(|p| p.mode == "erase");
                if erase {
                    self.next.add_css_class("ai-danger");
                }
                (if erase { "Erase and install" } else { "Install Nizho" }, st.plan.is_some())
            }
            "done" => ("Restart", !st.key_shown || st.key_saved),
            "failed" => ("Start over", !st.key_shown || st.key_saved),
            _ => ("Continue", false),
        };
        self.next.set_label(text);
        self.next.set_sensitive(ok);
    }

    fn go(self: &Rc<Self>, name: &str) {
        if let Some(i) = PAGES.iter().position(|p| *p == name) {
            self.show(i, true);
        }
    }

    fn backward(self: &Rc<Self>) {
        let i = self.cur.get();
        if (1..=4).contains(&i) {
            self.show(i - 1, true);
        }
    }

    fn forward(self: &Rc<Self>) {
        match self.name() {
            "welcome" => {
                self.go("check");
                self.run_check();
            }
            "check" => {
                self.go("where");
                self.load_choices();
            }
            "where" => self.go("encrypt"),
            "encrypt" => {
                self.go("review");
                self.load_plan();
            }
            "review" => self.ask_low_battery(),
            "done" => self.restart(),
            "failed" => {
                {
                    let mut st = self.st.borrow_mut();
                    st.picked = None;
                    st.plan = None;
                }
                self.go("welcome");
            }
            _ => {}
        }
    }

    /// Asks the backend to read the laptop. One check at a time: it mounts EFI partitions.
    fn run_check(self: &Rc<Self>) {
        if self.st.borrow().checking {
            return;
        }
        self.st.borrow_mut().checking = true;
        clear(&self.check_body);
        self.check_view.take();
        self.check_body.append(&busy("Checking this laptop…"));
        self.refresh();
        let a = self.clone();
        glib::spawn_future_local(async move {
            let said = gio::spawn_blocking(backend::check).await.unwrap_or_else(|_| Said::Failed(format!("The check stopped unexpectedly. {}", backend::AGAIN)));
            a.fill_check(said);
        });
    }

    fn fill_check(self: &Rc<Self>, said: Said<backend::Report>) {
        clear(&self.check_body);
        self.st.borrow_mut().checking = false;
        match said {
            Said::Ok(r) => {
                self.check_view.replace(Some(CheckView::new(r, &self.check_body)));
            }
            Said::Refused(m) | Said::Failed(m) => {
                power::announce(&self.check_body, &m);
                self.check_body.append(&label(&m, "oobe-err"));
                self.check_body.append(&label("Nothing was changed. You can check again, or continue: the installer still checks each disk before it writes.", "oobe-note"));
            }
        }
        let tools = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(12));
        tools.set_margin_top(sp(20));
        let again = gtk4::Button::with_label("Check again");
        again.add_css_class("oobe-back");
        let a = self.clone();
        again.connect_clicked(move |_| a.run_check());
        let leave = gtk4::Button::with_label("Restart without installing");
        leave.add_css_class("oobe-back");
        let a = self.clone();
        leave.connect_clicked(move |_| a.confirm_restart());
        tools.append(&again);
        tools.append(&leave);
        self.check_body.append(&tools);
        self.refresh();
        if self.name() == "check" {
            self.next.grab_focus();
        }
        if self.preview.is_some() {
            self.auto();
        }
    }

    /// Leaving from the check, for example to change a firmware setting.
    fn confirm_restart(self: &Rc<Self>) {
        let d = adw::AlertDialog::new(Some("Restart the computer?"), Some("Nothing has been installed. Save your work in any other open program first."));
        d.add_response("cancel", "Cancel");
        d.add_response("restart", "Restart");
        d.set_default_response(Some("cancel"));
        d.set_close_response("cancel");
        let a = self.clone();
        d.connect_response(None, move |_, r| {
            if r == "restart" {
                a.restart();
            }
        });
        d.present(Some(&self.window));
    }

    fn restart(&self) {
        if let Err(e) = backend::restart() {
            self.err.set_text(&format!("Could not restart ({e}). Hold the power button to turn the computer off."));
            power::announce(&self.next, &self.err.text());
            self.err.set_visible(true);
        }
    }

    /// Asks the backend for every disk and every way to install on it.
    fn load_choices(self: &Rc<Self>) {
        clear(&self.where_body);
        self.where_body.append(&busy("Reading the disks…"));
        self.st.borrow_mut().picked = None;
        self.refresh();
        let (keymap, image) = (self.st.borrow().keymap.clone(), self.image.clone());
        let a = self.clone();
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(move || match backend::probe() {
                Said::Ok(disks) => {
                    let mut choices = vec![];
                    for d in disks.iter().filter(|d| !d.in_use) {
                        let tag = d.path.trim_start_matches("/dev/").replace('/', "-");
                        let p = |mode: &str| backend::plan(&d.path, mode, true, false, &keymap, &image, &format!("/run/nizho-install/choice-{tag}-{mode}.json"));
                        choices.extend(backend::choices(d, &p("free"), &p("empty"), &p("erase")));
                    }
                    Ok((disks, choices))
                }
                Said::Refused(m) | Said::Failed(m) => Err(m),
            })
            .await
            .unwrap_or_else(|_| Err(format!("Reading the disks stopped unexpectedly. {}", backend::AGAIN)));
            a.fill_choices(found);
        });
    }

    fn fill_choices(self: &Rc<Self>, found: Result<(Vec<Disk>, Vec<Choice>), String>) {
        clear(&self.where_body);
        let (disks, mut choices) = match found {
            Ok(v) => v,
            Err(m) => {
                self.where_body.append(&label(&m, "oobe-err"));
                self.where_body.append(&label("Go back and continue to read the disks again.", "oobe-note"));
                self.tell_filled("where", &self.where_body);
                return;
            }
        };
        // Usable installs first, then the ones that need room made, then erasing.
        choices.sort_by_key(|c| (c.destructive, c.refused.is_some()));
        if choices.iter().all(|c| c.refused.is_some()) {
            self.where_body.append(&label("No disk in this computer can take Nizho as it is. Go back to Check this laptop to see what was found.", "ai-disk"));
        }
        let mut group: Option<gtk4::ToggleButton> = None;
        let mut erase_heading = false;
        for (i, c) in choices.iter().enumerate() {
            if c.destructive && !erase_heading {
                erase_heading = true;
                let h = label("Or erase a disk", "ai-section");
                h.set_margin_top(sp(20));
                self.where_body.append(&h);
            }
            let inner = gtk4::Box::new(gtk4::Orientation::Vertical, sp(4));
            inner.append(&label(&c.title, "ai-card-title"));
            inner.append(&label(&c.disk_line, "ai-card-disk"));
            let text = label(c.refused.as_ref().unwrap_or(&c.sub), if c.refused.is_some() { "ai-card-why" } else { "ai-card-sub" });
            text.set_margin_top(sp(6));
            inner.append(&text);
            for w in &c.warnings {
                inner.append(&label(w, "ai-card-warn"));
            }
            if c.refused.is_some() {
                // Not a button: nothing to pick, only an explanation, kept fully readable.
                inner.add_css_class("ai-card");
                inner.add_css_class("ai-refused");
                self.where_body.append(&inner);
                if c.mode == "free" && c.refused.as_ref().is_some_and(|w| w.contains("free area")) {
                    let how = gtk4::Expander::new(Some("How to make room next to Windows"));
                    how.add_css_class("ai-adv");
                    how.set_child(Some(&label(
                        "In Windows, right-click Start and open Disk Management. Right-click the C: drive, choose Shrink Volume, and enter at least 42000 as the amount to shrink in MB. Then restart into this installer.",
                        "ai-help",
                    )));
                    self.where_body.append(&how);
                }
                continue;
            }
            let card = gtk4::ToggleButton::new();
            card.add_css_class("ai-card");
            if c.destructive {
                card.add_css_class("ai-danger");
            }
            card.set_child(Some(&inner));
            // Without this a screen reader says only "toggle button", for the choice of which disk to erase.
            a11y::name(&card, &a11y::words(&inner));
            card.set_group(group.as_ref());
            if group.is_none() {
                group = Some(card.clone());
            }
            let a = self.clone();
            card.connect_toggled(move |b| {
                if b.is_active() {
                    a.st.borrow_mut().picked = Some(i);
                    a.refresh();
                }
            });
            self.where_body.append(&card);
        }
        if choices.is_empty() {
            self.where_body.append(&label(
                "No disk was found that Nizho can install on. Disks smaller than 40 GB and the disk this installer runs from are not offered. Go back to Check this laptop to see what was found; Check again after plugging in a disk or changing firmware settings.",
                "oobe-sub",
            ));
        }
        {
            let mut st = self.st.borrow_mut();
            st.disks = disks;
            st.choices = choices;
        }
        self.refresh();
        if self.name() == "where" && !self.where_body.child_focus(gtk4::DirectionType::TabForward) {
            self.tell_filled("where", &self.where_body);
        }
        if self.preview.is_some() {
            self.auto();
        }
    }

    fn encryption_toggled(self: &Rc<Self>, off: bool) {
        if !off {
            self.st.borrow_mut().encrypt = true;
            self.pass_box.set_sensitive(true);
            self.refresh();
            return;
        }
        let d = adw::AlertDialog::new(
            Some("Install without encryption?"),
            Some("Anyone who has this computer or its disk can then read the files on Nizho, for example if a laptop is lost or stolen."),
        );
        d.add_response("cancel", "Keep encryption");
        d.add_response("off", "Don't encrypt");
        d.set_response_appearance("off", adw::ResponseAppearance::Destructive);
        d.set_default_response(Some("cancel"));
        d.set_close_response("cancel");
        let a = self.clone();
        d.connect_response(None, move |_, r| {
            if r == "off" {
                a.st.borrow_mut().encrypt = false;
                a.pass_box.set_sensitive(false);
            } else {
                a.no_encrypt.set_active(false);
            }
            a.refresh();
        });
        d.present(Some(&self.window));
    }

    /// The final plan, with the choices from every page; what the review shows is what apply runs.
    fn load_plan(self: &Rc<Self>) {
        clear(&self.review_body);
        self.review_power.take();
        self.review_body.append(&busy("Checking the plan…"));
        self.st.borrow_mut().plan = None;
        self.refresh();
        let st = self.st.borrow();
        let Some(c) = st.picked.and_then(|i| st.choices.get(i)).cloned() else { return };
        let (encrypt, tpm, keymap, image) = (st.encrypt, st.use_tpm, st.keymap.clone(), self.image.clone());
        drop(st);
        let a = self.clone();
        glib::spawn_future_local(async move {
            let said = gio::spawn_blocking(move || backend::plan(&c.disk, c.mode, encrypt, tpm, &keymap, &image, PLAN_FILE))
                .await
                .unwrap_or_else(|_| Said::Failed(format!("Planning stopped unexpectedly. {}", backend::AGAIN)));
            a.fill_review(said);
        });
    }

    fn fill_review(self: &Rc<Self>, said: Said<Plan>) {
        clear(&self.review_body);
        let p = match said {
            Said::Ok(p) => p,
            Said::Refused(m) | Said::Failed(m) => {
                self.review_body.append(&label(&m, "oobe-err"));
                self.review_body.append(&label("Go back to pick another option.", "oobe-note"));
                self.tell_filled("review", &self.review_body);
                return;
            }
        };
        // Grouped like a summary people already know from other installers: what happens to
        // the disk, what changes at start-up, and how Nizho is protected.
        let head = gtk4::Box::new(gtk4::Orientation::Vertical, sp(2));
        head.append(&label(&p.disk.name(), "ai-disk"));
        head.append(&label(&format!("{} · {}", backend::gb(p.disk.size_bytes), p.disk.path), "ai-card-disk"));
        self.review_body.append(&head);
        let warn = warnbox(&[vec![POWER_REVIEW.to_string()], p.warnings.clone()].concat());
        self.review_body.append(&warn);
        let line = PowerLine::new(&warn, first_label(&warn), !p.warnings.is_empty());
        let group = |title: &str| {
            let g = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
            g.set_margin_top(sp(14));
            g.append(&label(title, "ai-section"));
            g
        };
        let disk = group("Partitions");
        // The backup warning of page 1 again, where the change is confirmed.
        if let Some(line) = backend::backup_line(&p.mode) {
            disk.append(&dot_line(line, if p.mode == "erase" { "erase" } else { "" }));
        }
        for line in p.review.iter().skip(1) {
            let kind = if line.starts_with("Creates") {
                "create"
            } else if line.starts_with("Erases") {
                "erase"
            } else {
                ""
            };
            disk.append(&dot_line(line, kind));
        }
        self.review_body.append(&disk);
        let start = group("Start-up");
        start.append(&dot_line(
            &format!("Adds the start-up entry “{}” to this computer and puts it first. The computer's other start-up entries are kept.", p.entry_label),
            "create",
        ));
        if p.mode == "free" && p.disk.has_windows {
            start.append(&dot_line("Adds Windows to the menu Nizho shows at start-up.", "create"));
        }
        self.review_body.append(&start);
        let security = group("Security");
        if p.encrypt {
            let keymap = self.st.borrow().keymap.clone();
            let what = if p.tpm { "PIN" } else { "passphrase" };
            if p.tpm {
                security.append(&dot_line("Encrypted. The TPM chip unlocks it at start-up with the PIN you chose, while Secure Boot stays as it is now.", "create"));
            } else {
                security.append(&dot_line("Encrypted with the passphrase you chose.", "create"));
            }
            security.append(&dot_line("A recovery key is made and shown once, at the end of the install.", "create"));
            security.append(&dot_line(&format!("Keyboard layout for the {what} at start-up: {}.", backend::keymap_name(&keymap)), ""));
        } else {
            security.append(&dot_line("Not encrypted.", "erase"));
        }
        self.review_body.append(&security);
        // Not on screen yet: it is read when the page is.
        if self.review_body.is_mapped() {
            line.show(review_says(&backend::power()));
        }
        self.review_power.replace(Some(line));
        self.st.borrow_mut().plan = Some(p);
        self.refresh();
        // The focus stays on Back: the next button is the one that changes the disk.
        self.tell_filled("review", &self.review_body);
        if self.preview.is_some() {
            self.auto();
        }
    }

    /// Asks once before installing on a low battery. It never refuses: the reading can be wrong.
    fn ask_low_battery(self: &Rc<Self>) {
        let p = backend::power();
        if p.low().is_none() {
            self.confirm_install();
            return;
        }
        let d = adw::AlertDialog::new(None, None);
        d.add_response("cancel", "Not yet");
        d.add_response("install", "Install anyway");
        d.set_default_response(Some("cancel"));
        d.set_close_response("cancel");
        let a = self.clone();
        d.connect_response(None, move |_, r| {
            a.low_dialog.take();
            if r == "install" {
                a.confirm_install();
            }
        });
        self.low_dialog.replace(Some(d.clone()));
        self.low_dialog_follow(&p);
        d.present(Some(&self.window));
    }

    /// Keeps the open question true when the charger is connected or the battery goes down.
    fn low_dialog_follow(&self, p: &backend::Power) {
        let Some(d) = &*self.low_dialog.borrow() else { return };
        let answer = |label: &str, look| {
            d.set_response_label("install", label);
            d.set_response_appearance("install", look);
        };
        if let Some(n) = p.low() {
            answer("Install anyway", adw::ResponseAppearance::Destructive);
            d.set_heading(Some("Install on a low battery?"));
            d.set_body(&format!("{} If the computer switches off during the install, Nizho is left half-installed.", low_battery(n)));
        } else if p.charger == Some(true) {
            answer("Install Nizho", adw::ResponseAppearance::Default);
            d.set_heading(Some("Install now?"));
            d.set_body("The charger is connected.");
        } else if let (true, Some(n)) = (p.on_battery(), p.percent) {
            answer("Install Nizho", adw::ResponseAppearance::Default);
            d.set_heading(Some("Install now?"));
            d.set_body(&format!("The computer runs on its battery, at {n} %. Connect the charger if you can."));
        }
    }

    fn confirm_install(self: &Rc<Self>) {
        let st = self.st.borrow();
        let Some(p) = st.plan.clone() else { return };
        drop(st);
        if p.mode != "erase" {
            self.install();
            return;
        }
        let d = adw::AlertDialog::new(
            Some(&format!("Erase {} ({})?", p.disk.name(), backend::gb(p.disk.size_bytes))),
            Some(&if p.disk.has_windows {
                format!("Everything on {} is deleted, including Windows and its files. This can't be undone.", p.disk.path)
            } else {
                format!("Everything on {} is deleted. This can't be undone.", p.disk.path)
            }),
        );
        d.add_response("cancel", "Cancel");
        d.add_response("erase", "Erase and install");
        d.set_response_appearance("erase", adw::ResponseAppearance::Destructive);
        d.set_default_response(Some("cancel"));
        d.set_close_response("cancel");
        let a = self.clone();
        d.connect_response(None, move |_, r| {
            if r == "erase" {
                a.install();
            }
        });
        d.present(Some(&self.window));
    }

    fn install(self: &Rc<Self>) {
        let passphrase = {
            let mut st = self.st.borrow_mut();
            st.installing = true;
            st.last_step = None;
            st.log.clear();
            st.encrypt.then(|| self.pass.text().to_string())
        };
        // The passphrase leaves the fields as soon as it is handed over.
        self.pass.set_text("");
        self.again.set_text("");
        for r in &self.step_rows {
            r.spinner.stop();
            r.mark.set_visible_child_name("wait");
            r.text.remove_css_class("now");
            r.text.remove_css_class("done");
            r.time.set_text("");
        }
        self.st.borrow_mut().step_start = None;
        self.log_lbl.set_text("");
        {
            let mut st = self.st.borrow_mut();
            st.late_key = None;
            st.key_shown = false;
            st.key_saved = false;
        }
        self.go("installing");
        let (tx, rx) = mpsc::channel();
        backend::apply(PLAN_FILE.into(), passphrase, tx);
        let a = self.clone();
        glib::timeout_add_local(Duration::from_millis(120), move || {
            if let Some((k, t)) = a.st.borrow().step_start {
                a.step_rows[k].time.set_text(&mmss(t.elapsed()));
            }
            while let Ok(e) = rx.try_recv() {
                match e {
                    Event::Step(s) => a.mark_step(&s),
                    Event::Log(l) => {
                        let mut st = a.st.borrow_mut();
                        st.log.push(l);
                        let start = st.log.len().saturating_sub(14);
                        a.log_lbl.set_text(&st.log[start..].join("\n"));
                    }
                    Event::Key(k) => a.st.borrow_mut().late_key = Some(k),
                    Event::Done(o) => {
                        a.finished(Ok(o));
                        return glib::ControlFlow::Break;
                    }
                    Event::Failed(m) => {
                        a.finished(Err(m));
                        return glib::ControlFlow::Break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }

    fn mark_step(&self, step: &str) {
        // "mount" has no line of its own: the line before it stays current.
        if step == "mount" {
            return;
        }
        let shown = step;
        let Some(k) = STEPS.iter().position(|(s, _)| *s == shown) else { return };
        {
            let mut st = self.st.borrow_mut();
            st.last_step = Some(shown.to_string());
            if st.step_start.map(|(i, _)| i) != Some(k) {
                st.step_start = Some((k, std::time::Instant::now()));
            }
        }
        if !self.step_rows[k].text.has_css_class("now") {
            power::announce(&self.log_lbl, STEPS[k].1);
        }
        for (i, r) in self.step_rows.iter().enumerate() {
            r.text.remove_css_class("now");
            r.text.remove_css_class("done");
            if i < k {
                r.text.add_css_class("done");
                r.spinner.stop();
                r.mark.set_visible_child_name("done");
            } else if i == k {
                r.text.add_css_class("now");
                r.mark.set_visible_child_name("now");
                r.spinner.start();
            }
        }
    }

    /// The recovery key with the box that has to be ticked before leaving the page.
    fn key_box(self: &Rc<Self>, k: &str, tpm: bool) -> gtk4::Box {
        let kb = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
        kb.set_margin_top(sp(28));
        kb.append(&label("Recovery key", "ai-section"));
        // Two lines of four groups; the dashes are part of the key when it is typed.
        let groups: Vec<&str> = k.split('-').collect();
        let shown = if groups.len() == 8 { format!("{}-\n{}", groups[..4].join("-"), groups[4..].join("-")) } else { k.to_string() };
        kb.append(&key_field(&shown));
        kb.append(&label(
            if tpm {
                "Nizho asks for this key when the TPM chip can't unlock the disk: for example after Secure Boot is turned off or its keys change, or if the disk is moved to another computer. Type it with the dashes. Write it down or take a photo, and keep it away from this computer. It is shown only now."
            } else {
                "This key opens the disk if the passphrase is forgotten. Write it down or take a photo, and keep it away from this computer. It is shown only now."
            },
            "oobe-note",
        ));
        let saved = gtk4::CheckButton::with_label("I have written down or photographed the recovery key");
        saved.add_css_class("oobe-tool");
        let a = self.clone();
        saved.connect_toggled(move |c| {
            a.st.borrow_mut().key_saved = c.is_active();
            a.refresh();
        });
        kb.append(&saved);
        kb
    }

    fn finished(self: &Rc<Self>, r: Result<Outcome, String>) {
        {
            let mut st = self.st.borrow_mut();
            st.installing = false;
            st.step_start = None;
        }
        for row in &self.step_rows {
            row.spinner.stop();
        }
        match r {
            Ok(o) => {
                clear(&self.done_body);
                let checked = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
                checked.append(&label("Checked after installing", "ai-section"));
                let (free, windows, encrypt, tpm) = {
                    let st = self.st.borrow();
                    let p = st.plan.as_ref();
                    (p.is_some_and(|p| p.mode == "free"), p.is_some_and(|p| p.mode == "free" && p.disk.has_windows), st.encrypt, p.is_some_and(|p| p.tpm))
                };
                // Only next to existing partitions is there anything to have kept.
                if free && o.kept_unchanged {
                    checked.append(&dot_line("The partitions that were already on the disk are where they were, with the same size and type.", "create"));
                }
                if o.windows_boot_files_unchanged == Some(true) {
                    checked.append(&dot_line("Windows Boot Manager's files are unchanged.", "create"));
                }
                if o.fallback_unchanged == Some(false) {
                    checked.append(&dot_line(
                        "The disk's fallback start-up file (EFI\\BOOT\\BOOTX64.EFI) is now Nizho's. Firmware normally uses it only when it has no other start-up entry for this disk.",
                        "",
                    ));
                }
                if !o.firmware.is_empty() {
                    checked.append(&dot_line("The computer's other start-up entries are still there.", "create"));
                }
                if let Some(e) = &o.boot_entry {
                    let name = e.split_once(' ').map(|(_, n)| n).unwrap_or(e);
                    checked.append(&dot_line(&format!("The start-up entry “{name}” is in place."), "create"));
                }
                let checked = gtk4::Overlay::builder().accessible_role(gtk4::AccessibleRole::Group).child(&checked).build();
                self.done_body.append(&checked);
                {
                    let mut st = self.st.borrow_mut();
                    st.key_shown = o.recovery_key.is_some();
                    st.key_saved = false;
                }
                if let Some(k) = &o.recovery_key {
                    read_first(&checked, "Your recovery key is next. Press Tab to go to it.");
                    self.done_body.append(&self.key_box(k, tpm));
                }
                let view = self.st.borrow().plan.as_ref().map(|p| p.windows_view.clone()).unwrap_or_default();
                if !view.is_empty() {
                    let inwin = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
                    inwin.set_margin_top(sp(28));
                    inwin.append(&label("In Windows", "ai-section"));
                    inwin.append(&dot_line(&view, ""));
                    self.done_body.append(&inwin);
                }
                let next = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
                next.set_margin_top(sp(28));
                next.append(&label("After the restart", "ai-section"));
                if windows {
                    next.append(&dot_line(
                        "To start Windows, pick Windows in the menu that appears when the computer starts. Your computer's boot menu key also lists it; the key differs by maker.",
                        "",
                    ));
                    next.append(&dot_line(
                        "If the computer starts Windows straight away, without the Nizho menu, its firmware kept Windows first. Open the firmware settings and put Nizho first in the boot order; on some computers that list is inside the disk's own boot priorities.",
                        "",
                    ));
                }
                next.append(&dot_line(
                    if encrypt && tpm {
                        "Nizho asks for your PIN, then sets up your account the first time it starts."
                    } else if encrypt {
                        "Nizho asks for the disk passphrase, then sets up your account the first time it starts."
                    } else {
                        "Nizho sets up your account the first time it starts."
                    },
                    "",
                ));
                self.done_body.append(&next);
                self.go("done");
            }
            Err(m) => {
                let (sub, next, last, key, tpm) = {
                    let st = self.st.borrow();
                    let mode = st.plan.as_ref().map(|p| p.mode.as_str()).unwrap_or_default();
                    let (sub, next) = backend::after_failure(&m, st.last_step.as_deref(), mode, st.encrypt, st.late_key.is_some());
                    (sub, next, st.last_step.clone(), st.late_key.clone(), st.plan.as_ref().is_some_and(|p| p.tpm))
                };
                self.fail_sub.set_text(sub);
                clear(&self.fail_body);
                let msg = label(&m, "ai-log");
                msg.add_css_class("ai-message");
                msg.set_selectable(true);
                self.fail_body.append(&msg);
                if let Some(s) = last.as_deref().filter(|s| *s != "check") {
                    let text = STEPS.iter().find(|(k, _)| *k == s).map(|(_, t)| *t).unwrap_or(s);
                    self.fail_body.append(&dot_line(&format!("It stopped at: {text}."), "erase"));
                }
                for line in &next {
                    self.fail_body.append(&dot_line(line, ""));
                }
                self.fail_body.append(&dot_line(&format!("The install log is at {}.", backend::LOG), ""));
                if let Some(k) = key {
                    self.st.borrow_mut().key_shown = true;
                    self.fail_body.append(&self.key_box(&k, tpm));
                }
                self.go("failed");
            }
        }
    }

    /// Preview only: walks itself to the page named in NIZHO_INSTALL_PREVIEW.
    fn auto(self: &Rc<Self>) {
        let Some(target) = self.preview.clone() else { return };
        let Some(t) = PAGES.iter().position(|p| *p == target) else { return };
        let a = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            let i = a.cur.get();
            if i >= t || i >= 5 {
                return;
            }
            match a.name() {
                "welcome" => a.forward(),
                // The check forwards once its answer is on screen.
                "check" if !a.st.borrow().checking => a.forward(),
                "where" => {
                    let pick: usize = std::env::var("NIZHO_INSTALL_PICK").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
                    let cards: Vec<gtk4::ToggleButton> = {
                        let mut v = vec![];
                        let mut c = a.where_body.first_child();
                        while let Some(w) = c {
                            if let Ok(b) = w.clone().downcast::<gtk4::ToggleButton>() {
                                if b.is_sensitive() {
                                    v.push(b);
                                }
                            }
                            c = w.next_sibling();
                        }
                        v
                    };
                    let Some(card) = cards.get(pick) else { return };
                    card.set_active(true);
                    a.forward();
                    a.auto();
                }
                "encrypt" => {
                    a.pass.set_text("preview passphrase");
                    a.again.set_text("preview passphrase");
                    a.forward();
                }
                "review" => a.forward(),
                _ => {}
            }
        });
    }

    fn shot(&self) {
        let Ok(path) = std::env::var("NIZHO_SHOT") else { return };
        let wait = std::env::var("NIZHO_SHOT_MS").ok().and_then(|s| s.parse().ok()).unwrap_or(2500);
        let w: gtk4::Window = self.window.clone().upcast();
        glib::timeout_add_local_once(Duration::from_millis(wait), move || {
            let paintable = gtk4::WidgetPaintable::new(Some(&w));
            let snap = gtk4::Snapshot::new();
            paintable.snapshot(&snap, w.width() as f64, w.height() as f64);
            if let (Some(node), Some(r)) = (snap.to_node(), w.native().and_then(|n| n.renderer())) {
                let _ = r.render_texture(&node, None).save_to_png(&path);
            }
            if let Some(app) = w.application() {
                app.quit()
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn the_recovery_key_is_said_only_after_a_warning_and_in_groups() {
        // Made up.
        let key = "cbdefghi-jklnrtuv-cccccccc-bbbbbbbb-\ndddddddd-eeeeeeee-ffffffff-gggggggg";
        for press in [0, 1] {
            let text = key_speech(key, press);
            assert!(text.contains("People near you"), "{text}");
            assert!(groups(key).iter().all(|g| !text.contains(g)), "{text}");
        }
        assert_eq!(key_speech(key, 2), "Group 1 of 8: c, b, d, e, f, g, h, i.");
        assert_eq!(key_speech(key, 9), "Group 8 of 8: g, g, g, g, g, g, g, g. That was the last group.");
        assert_eq!(key_speech("abcd-efgh", 3), "Group 2 of 2: e, f, g, h. That was the last group.");
    }

    /// The label with exactly this text, if it is on screen.
    fn shown(w: &impl IsA<gtk4::Widget>, text: &str) -> Option<gtk4::Label> {
        let w = w.as_ref();
        if let Some(l) = w.downcast_ref::<gtk4::Label>().filter(|l| l.text() == text && l.is_mapped()) {
            return Some(l.clone());
        }
        let mut c = w.first_child();
        while let Some(k) = c {
            if let Some(l) = shown(&k, text) {
                return Some(l);
            }
            c = k.next_sibling();
        }
        None
    }

    /// Runs the window until `done`, for at most `ms`.
    fn run(ms: u64, done: impl Fn() -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            glib::MainContext::default().iteration(false);
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        done()
    }

    #[test]
    #[ignore = "requires a display; run with xvfb-run and --ignored"]
    fn the_battery_line_follows_the_charger_while_its_page_is_on_screen() {
        const WITHIN: u64 = 3000;
        const OTHER: &str = "Another warning.";
        let dir = std::env::temp_dir().join(format!("nizho-power-ui-{}", std::process::id()));
        for (supply, kind) in [("AC", "Mains"), ("BAT0", "Battery")] {
            std::fs::create_dir_all(dir.join(supply)).unwrap();
            std::fs::write(dir.join(supply).join("type"), kind).unwrap();
        }
        let charger = |on: bool| {
            std::fs::write(dir.join("AC/online"), if on { "1" } else { "0" }).unwrap();
            std::fs::write(dir.join("BAT0/status"), if on { "Charging" } else { "Discharging" }).unwrap();
        };
        std::fs::write(dir.join("BAT0/capacity"), "80").unwrap();
        charger(true);
        std::env::set_var("NIZHO_INSTALL_POWER", &dir);
        std::env::set_var("NIZHO_INSTALL_PREVIEW", "welcome");
        std::env::set_var("NIZHO_INSTALL_BACKEND", "/usr/bin/false");
        std::env::set_var("NIZHO_INSTALL_SIZE", "1280x800");
        let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(gio::Cancellable::NONE).expect("GTK display");
        let a = App::build(&app);
        let w = a.window.clone();

        // Before you start.
        assert!(run(WITHIN, || shown(&w, "Before you start").is_some()), "the first page never came up");
        a.next.grab_focus();
        let focus = gtk4::prelude::GtkWindowExt::focus(&w);
        assert!(focus.is_some() && shown(&w, POWER_BEFORE).is_none());
        charger(false);
        assert!(run(WITHIN, || shown(&w, POWER_BEFORE).is_some()), "unplugged on the first page, no line");
        charger(true);
        assert!(run(WITHIN, || shown(&w, POWER_BEFORE).is_none()), "plugged in on the first page, the line stayed");

        // Check this laptop: the Power line changes its words, its heading and the count.
        let report = |power: &str| {
            let item = |id: &str, status: &str| format!(r#"{{"id":"{id}","title":"{id}","status":"{status}","detail":"{id} read","action":""}}"#);
            let power = format!(r#"{{"id":"power","title":"Power","status":"action","detail":"{power}","action":"Connect the charger before installing."}}"#);
            serde_json::from_str(&format!(r#"{{"items":[{},{power},{}]}}"#, item("boot", "fine"), item("memory", "fine"))).unwrap()
        };
        charger(false);
        a.show(1, false);
        a.fill_check(Said::Ok(report("Running on battery. Battery at 80%.")));
        assert!(run(WITHIN, || shown(&w, "Needs action").is_some()));
        a.next.grab_focus();
        assert!(shown(&w, "1 needs action · 0 could not be checked · 2 fine").is_some());
        charger(true);
        assert!(run(WITHIN, || shown(&w, "The charger is connected. Battery at 80%.").is_some()), "plugged in on the check, the line stayed");
        assert!(shown(&w, "Needs action").is_none() && shown(&w, "0 need action · 0 could not be checked · 3 fine").is_some());
        charger(false);
        assert!(run(WITHIN, || shown(&w, "Running on battery. Battery at 80%.").is_some()), "unplugged on the check, no line");
        assert!(shown(&w, "Needs action").is_some() && shown(&w, "Connect the charger before installing.").is_some());
        assert_eq!(gtk4::prelude::GtkWindowExt::focus(&w), focus, "the keyboard focus moved");
        // Someone reading that very line keeps it.
        let row = shown(&w, "Running on battery. Battery at 80%.").unwrap().ancestor(gtk4::ListBoxRow::static_type()).unwrap();
        row.grab_focus();
        charger(true);
        assert!(run(WITHIN, || shown(&w, "The charger is connected. Battery at 80%.").is_some()));
        assert!(row.is_focus(), "the line being read lost the focus");
        // Scrolled past the headings that change: what is being read stays where it is.
        let scrolled = |body: &gtk4::Box, last: &str| {
            assert!(run(WITHIN, || shown(&w, last).is_some_and(|l| l.height() > 0)));
            run(200, || false);
            let adj = body.ancestor(gtk4::ScrolledWindow::static_type()).and_downcast::<gtk4::ScrolledWindow>().unwrap().vadjustment();
            adj.set_value(500.0);
            run(200, || false);
            adj
        };
        let y = |text: &str| shown(&w, text).unwrap().compute_point(&w, &gtk4::graphene::Point::zero()).unwrap().y();
        let mut long: backend::Report = report("Running on battery. Battery at 80%.");
        long.items.rotate_left(1);
        long.items.extend((0..30).map(|i| backend::CheckItem { id: format!("x{i}"), title: format!("Line {i}"), status: "fine".into(), detail: "d".into(), action: "".into() }));
        charger(false);
        a.fill_check(Said::Ok(long));
        scrolled(&a.check_body, "Line 29");
        let before = y("Line 29");
        for on in [true, false] {
            charger(on);
            assert!(run(WITHIN, || shown(&w, "Needs action").is_none() == on));
            run(200, || false);
            assert_eq!(y("Line 29"), before, "the line being read moved");
        }

        // Review, sharing the box with another warning.
        let plan = |review: usize, warnings: &[&str]| Plan {
            mode: "empty".into(),
            disk: Disk::default(),
            encrypt: false,
            tpm: false,
            rows: vec![],
            entry_label: "Nizho".into(),
            warnings: warnings.iter().map(|s| s.to_string()).collect(),
            review: (0..review).map(|i| format!("Creates partition {i}.")).collect(),
            windows_view: String::new(),
        };
        charger(false);
        a.show(4, false);
        a.fill_review(Said::Ok(plan(3, &[OTHER])));
        a.next.grab_focus();
        assert!(run(WITHIN, || shown(&w, POWER_REVIEW).is_some() && shown(&w, OTHER).is_some()));
        charger(true);
        assert!(run(WITHIN, || shown(&w, POWER_REVIEW).is_none()), "plugged in on the review, the line stayed");
        assert!(shown(&w, OTHER).is_some(), "the other warning went with it");
        charger(false);
        assert!(run(WITHIN, || shown(&w, POWER_REVIEW).is_some()), "unplugged on the review, no line");
        assert_eq!(gtk4::prelude::GtkWindowExt::focus(&w), focus, "the keyboard focus moved");

        // Scrolled past the box: what is being read stays where it is, both ways.
        a.fill_review(Said::Ok(plan(40, &[])));
        let last = "Creates partition 39.";
        let adj = scrolled(&a.review_body, last);
        let (before, height) = (y(last), adj.upper());
        for on in [true, false] {
            charger(on);
            assert!(run(WITHIN, || shown(&w, POWER_REVIEW).is_none() == on));
            run(200, || false);
            assert_eq!(y(last), before, "the text being read moved");
        }
        assert_eq!(adj.upper(), height);

        // A low battery: said in the same box, and asked about before installing.
        let capacity = |n: &str| std::fs::write(dir.join("BAT0/capacity"), n).unwrap();
        let low = |n: u8| format!("{} {POWER_LOW}", low_battery(n));
        a.fill_review(Said::Ok(plan(3, &[OTHER])));
        capacity("24");
        assert!(run(WITHIN, || shown(&w, &low(24)).is_some()), "24% on battery is not said to be low");
        assert!(shown(&w, OTHER).is_some());
        capacity("8");
        assert!(run(WITHIN, || shown(&w, &low(8)).is_some()), "the percentage does not follow");
        let press = |name: &str| {
            fn button(w: &gtk4::Widget, name: &str) -> Option<gtk4::Button> {
                if let Some(b) = w.downcast_ref::<gtk4::Button>().filter(|b| b.label().as_deref() == Some(name) && b.is_mapped()) {
                    return Some(b.clone());
                }
                std::iter::successors(w.first_child(), |c| c.next_sibling()).find_map(|c| button(&c, name))
            }
            assert!(run(WITHIN, || button(w.upcast_ref(), name).is_some()), "no button {name}");
            button(w.upcast_ref(), name).unwrap().emit_clicked();
        };
        let question = || w.visible_dialog().and_downcast::<adw::AlertDialog>();
        press("Install Nizho");
        assert!(run(WITHIN, || question().is_some()), "8% on battery, not asked");
        assert!(!a.st.borrow().installing);
        let d = question().unwrap();
        assert_eq!((d.default_response().as_deref(), d.close_response().as_str()), (Some("cancel"), "cancel"));
        assert!(d.body().starts_with("The battery is at 8% and no charger is detected."));
        charger(true);
        assert!(run(WITHIN, || d.body() == "The charger is connected."), "the open question no longer says what is true");
        press("Not yet");
        assert!(run(WITHIN, || question().is_none()) && a.name() == "review" && !a.st.borrow().installing);
        // With the charger, or with enough charge, nothing is asked.
        let installs = |ask: bool| {
            a.show(4, false);
            a.fill_review(Said::Ok(plan(3, &[])));
            press("Install Nizho");
            assert_eq!(question().is_some(), ask);
            if ask {
                press("Install anyway");
            }
            assert!(run(WITHIN, || a.name() != "review"), "it did not install");
            // The stand-in backend stops at once: nothing is installed.
            assert!(run(WITHIN, || a.name() == "failed" && !a.st.borrow().installing));
            run(600, || false);
        };
        installs(false);
        charger(false);
        installs(true);
        capacity("25");
        installs(false);

        // Installing: unplugging adds the line and touches nothing else.
        charger(true);
        a.show(5, false);
        assert!(run(WITHIN, || shown(&w, STEPS[0].1).is_some()) && shown(&w, POWER_INSTALLING).is_none());
        charger(false);
        assert!(run(WITHIN, || shown(&w, POWER_INSTALLING).is_some()), "unplugged while installing, no line");
        let line = shown(&w, POWER_INSTALLING).unwrap();
        charger(true);
        assert!(run(WITHIN, || !line.is_mapped()), "plugged in while installing, the line stayed");

        // Off screen nothing is read; back on screen it is right at once.
        a.show(2, false);
        charger(false);
        run(WITHIN, || false);
        assert!(!line.get_visible(), "still reading for a page that is not shown");
        a.show(5, false);
        assert!(line.is_mapped());
        w.destroy();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
