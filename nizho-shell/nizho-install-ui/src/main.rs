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
mod screens;
use nizho_shell_common::{a11y, motion};
#[path = "../../nizho-oobe/src/ridge.rs"]
#[allow(dead_code)]
mod ridge;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use adw::prelude::*;
use backend::{Choice, Disk, Event, Lock, Outcome, Plan, Said};
use gtk4::{gio, glib};
use libadwaita as adw;
use look::sp;
use power::{PowerLine, Say};
use screens::Seg;

const APP_ID: &str = "org.nizho.install";
/// A name for this run of the window. The numbers of its plans start at 1 again when it is started
/// again, as for another keyboard.
fn new_run() -> String {
    glib::uuid_string_random().into()
}
/// Every plan for the review gets a file of its own: a plan that answers late, also one that an
/// earlier run of the window asked for, can't write over the one that is on screen.
fn plan_file(run: &str, n: u32) -> String {
    format!("/run/nizho-install/plan-{run}-{n}.json")
}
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
    ("boot-menu", "Adding the start options"),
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
/// the screen is short. Then a scroll bar stays in view and a line marks where the text goes on
/// below. Same shape as the setup's pages (motion.rs looks for `oobe-page`).
fn page(title: &str, sub: &gtk4::Label, body: &impl IsA<gtk4::Widget>) -> gtk4::Overlay {
    page_in(&label(title, "oobe-title"), sub, body, 680, 36)
}

/// The two-column pages, for a title that can change.
fn page_wide(title: &gtk4::Label, sub: &gtk4::Label, body: &impl IsA<gtk4::Widget>) -> gtk4::Overlay {
    page_in(title, sub, body, 1040, 30)
}

fn page_in(title: &gtk4::Label, sub: &gtk4::Label, body: &impl IsA<gtk4::Widget>, width: i32, gap: i32) -> gtk4::Overlay {
    // A named group: a screen reader says the page's title, and the text in it, when the focus comes into it.
    let col = gtk4::Box::builder().orientation(gtk4::Orientation::Vertical).accessible_role(gtk4::AccessibleRole::Group).build();
    col.add_css_class("oobe-page");
    sub.set_margin_top(sp(14));
    body.as_ref().set_margin_top(sp(gap));
    a11y::name(&col, &title.text());
    let named = col.downgrade();
    title.connect_label_notify(move |t| {
        if let Some(c) = named.upgrade() {
            a11y::name(&c, &t.text());
        }
    });
    col.append(title);
    col.append(sub);
    col.append(body);
    let clamp = adw::Clamp::builder()
        .maximum_size(sp(width))
        .tightening_threshold(sp(width - 120))
        .child(&col)
        .valign(gtk4::Align::Center)
        .margin_start(sp(24))
        .margin_end(sp(24))
        .margin_top(sp(24))
        .margin_bottom(sp(24))
        .build();
    let scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::External)
        .child(&clamp)
        .build();
    // Over the page and not beside it, so the text stays where it is on the other pages.
    let at = scroll.vadjustment();
    let bar = gtk4::Scrollbar::builder()
        .orientation(gtk4::Orientation::Vertical)
        .adjustment(&at)
        .halign(gtk4::Align::End)
        .margin_top(sp(12))
        .margin_bottom(sp(12))
        .margin_end(sp(44))
        .build();
    bar.add_css_class("oobe-bar");
    let more = gtk4::Separator::builder().valign(gtk4::Align::End).margin_start(sp(44)).margin_end(sp(44)).can_target(false).build();
    more.add_css_class("oobe-more");
    let whole = gtk4::Overlay::builder().child(&scroll).build();
    whole.add_overlay(&more);
    whole.add_overlay(&bar);
    let show = move |at: &gtk4::Adjustment| {
        // Only the blank space under the text is no reason to scroll.
        let hidden = at.upper() - at.page_size() - f64::from(sp(24));
        bar.set_visible(hidden > 0.0);
        more.set_visible(hidden - at.value() > 0.0);
    };
    show(&at);
    at.connect_changed(show.clone());
    at.connect_value_changed(show);
    whole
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

/// Two columns: `right` at most as wide as given, `left` takes the rest.
fn columns(left: &impl IsA<gtk4::Widget>, right: &impl IsA<gtk4::Widget>) -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(64));
    left.as_ref().set_hexpand(true);
    left.as_ref().set_valign(gtk4::Align::Start);
    b.append(left);
    let side = adw::Clamp::builder().maximum_size(sp(400)).tightening_threshold(sp(400)).child(right).valign(gtk4::Align::Start).build();
    side.set_width_request(sp(400));
    side.set_hexpand(false);
    b.append(&side);
    b
}

fn column() -> gtk4::Box {
    gtk4::Box::new(gtk4::Orientation::Vertical, 0)
}

fn heading(text: &str, above: i32) -> gtk4::Label {
    let l = label(text, "ai-section");
    l.set_margin_top(sp(above));
    l.set_margin_bottom(sp(12));
    l.set_accessible_role(gtk4::AccessibleRole::Heading);
    l
}

/// A numbered step, with a heading or without.
fn step_line(n: usize, head: Option<&str>, text: &str) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(14));
    let num = label(&n.to_string(), "ai-step-no");
    num.set_width_request(sp(18));
    num.set_valign(gtk4::Align::Start);
    row.append(&num);
    let t = gtk4::Box::new(gtk4::Orientation::Vertical, sp(4));
    t.set_hexpand(true);
    if let Some(h) = head {
        t.append(&label(h, "ai-step-head"));
        t.append(&label(text, "ai-card-sub"));
    } else {
        t.append(&label(text, "ai-line"));
    }
    row.append(&t);
    row
}

/// Whole-pixel places (x, width) of the parts of a bar, with 2 px between them.
fn bar_places(sizes: &[u64], width: i32) -> Vec<(i32, i32)> {
    const GAP: i32 = 2;
    const LEAST: i32 = 3;
    let n = sizes.len() as i32;
    let total: u64 = sizes.iter().sum::<u64>().max(1);
    let room = (width - GAP * (n - 1) - LEAST * n).max(0) as u64;
    let (mut x, mut before, mut out) = (0, 0u64, vec![]);
    for s in sizes {
        let from = (before * room / total) as i32;
        before += s;
        let w = LEAST + (before * room / total) as i32 - from;
        out.push((x, w));
        x += w + GAP;
    }
    out
}

/// The bar of a disk. `name` is what a screen reader says for it.
fn disk_bar(parts: Vec<(Seg, u64)>, name: &str) -> gtk4::DrawingArea {
    let a = gtk4::DrawingArea::builder().accessible_role(gtk4::AccessibleRole::Img).content_height(sp(14)).margin_top(sp(8)).margin_bottom(sp(8)).build();
    a.update_property(&[gtk4::accessible::Property::Label(name)]);
    a.set_draw_func(move |_, cr, w, h| {
        let dark = adw::StyleManager::default().is_dark();
        let rgb = |x: u32| (f64::from(x >> 16 & 255) / 255.0, f64::from(x >> 8 & 255) / 255.0, f64::from(x & 255) / 255.0);
        let (kept, used) = if dark { (rgb(0x6b6f78), rgb(0xf1f1f1)) } else { (rgb(0x7a7a74), rgb(0x111111)) };
        let sizes: Vec<u64> = parts.iter().map(|p| p.1).collect();
        for ((seg, _), (x, len)) in parts.iter().zip(bar_places(&sizes, w)) {
            let (r, g, b) = if *seg == Seg::Used { used } else { kept };
            cr.set_source_rgb(r, g, b);
            if *seg == Seg::Free {
                cr.set_line_width(1.0);
                cr.set_dash(&[4.0, 3.0], 0.0);
                cr.rectangle(f64::from(x) + 0.5, 0.5, f64::from(len - 1), f64::from(h - 1));
                let _ = cr.stroke();
                cr.set_dash(&[], 0.0);
            } else {
                let (x, len, h) = (f64::from(x), f64::from(len), f64::from(h));
                let r = 3f64.min(len / 2.0);
                let quarter = std::f64::consts::FRAC_PI_2;
                cr.new_sub_path();
                cr.arc(x + len - r, r, r, -quarter, 0.0);
                cr.arc(x + len - r, h - r, r, 0.0, quarter);
                cr.arc(x + r, h - r, r, quarter, 2.0 * quarter);
                cr.arc(x + r, r, r, 2.0 * quarter, 3.0 * quarter);
                cr.close_path();
                let _ = cr.fill();
            }
        }
    });
    a
}

/// The words under or over a bar: one at each end.
/// Under the heading while the PIN is chosen.
const PIN_WORDS: &str = "Nizho encrypts your files and settings. You type this PIN every time the computer starts. It is not your Windows PIN, and not the sign-in password you choose later. After some firmware or Secure Boot updates the chip can refuse the PIN. Then the Nizho recovery key, which you get at the end, opens the disk. If you lose both, there is no other way for you or for us to open your files.";

fn bar_words(left: &str, right: &str) -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(12));
    let l = label(left, "ai-key-line");
    l.set_hexpand(true);
    b.append(&l);
    let r = label(right, "ai-key-line");
    r.set_xalign(1.0);
    b.append(&r);
    b
}

/// Every install choice card under `w`, in order.
fn cards(w: &gtk4::Widget, out: &mut Vec<gtk4::ToggleButton>) {
    if let Some(b) = w.downcast_ref::<gtk4::ToggleButton>().filter(|b| b.has_css_class("ai-card")) {
        out.push(b.clone());
        return;
    }
    let mut c = w.first_child();
    while let Some(k) = c {
        cards(&k, out);
        c = k.next_sibling();
    }
}

/// A heading with "Details" at its end, which shows `log` below. It takes no room of its own.
fn with_details(title: gtk4::Label, log: &str) -> (gtk4::Box, gtk4::Label) {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(12));
    title.set_hexpand(true);
    let more = gtk4::ToggleButton::with_label("Details");
    more.add_css_class("ai-details");
    more.set_valign(title.valign());
    row.set_margin_top(title.margin_top());
    row.set_margin_bottom(title.margin_bottom());
    title.set_margin_top(0);
    title.set_margin_bottom(0);
    row.append(&title);
    row.append(&more);
    let all = label(log, "ai-log");
    all.set_selectable(true);
    all.set_visible(false);
    let shown = all.clone();
    more.connect_toggled(move |b| shown.set_visible(b.is_active()));
    (row, all)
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
    row: gtk4::Box,
    /// "The installer can't tell how much is left.", under the step that runs.
    note: gtk4::Label,
    name: &'static str,
}

impl StepRow {
    /// The time on the row, and what a screen reader says for the whole row.
    fn say(&self, state: &str, time: Option<Duration>) {
        if let Some(t) = time {
            self.time.set_text(&screens::mmss(t));
        }
        let name = format!("{}, {state} {}", self.name, self.time.text());
        self.row.update_property(&[gtk4::accessible::Property::Label(name.trim_end())]);
    }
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
    /// The keyboard chosen on the first page.
    keyboard: backend::Keyboard,
    choices: Vec<Choice>,
    /// Disk names for the erase confirmation, by path.
    disks: Vec<Disk>,
    picked: Option<usize>,
    /// "I have the BitLocker recovery key", for the choice that is picked.
    key_ticked: bool,
    encrypt: bool,
    /// What the chip's test said: None until it answers, then why there can be no PIN, or an empty text.
    chip: Option<String>,
    /// Unlock with the chip and a PIN (else a disk password).
    use_tpm: bool,
    /// The last page shows a recovery key and the person said it is saved.
    key_shown: bool,
    key_saved: bool,
    /// The failure on screen.
    stopped: Option<screens::Stop>,
    start_over: bool,
    /// The recovery key of this install, kept for the failure page.
    late_key: Option<String>,
    plan: Option<Plan>,
    /// The file that holds exactly that plan; `apply` gets this one.
    plan_file: Option<String>,
    /// An install that another window started is on screen.
    following: bool,
    last_step: Option<String>,
    installing: bool,
    clock: screens::StepClock,
    /// Whether the lid and the power button are held off, once the backend said.
    held: Option<bool>,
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
    /// The number of the last plan that was asked for the review: an answer to an older one is dropped.
    planning: Cell<u32>,
    run: String,
    st: RefCell<St>,
    image: String,
    preview: Option<String>,
    // check
    check_body: gtk4::Box,
    /// The lines on it; None while it is being read.
    check_view: RefCell<Option<CheckView>>,
    // where
    where_body: gtk4::Box,
    where_title: gtk4::Label,
    where_sub: gtk4::Label,
    /// The page is "Make room in Windows first".
    room_page: Cell<bool>,
    /// Under the cards and beside them: what goes with the picked choice.
    where_under: RefCell<gtk4::Box>,
    where_side: RefCell<gtk4::Box>,
    /// The number of the last reading of the disks that was begun: an answer to an older one is dropped.
    reading: Cell<u32>,
    /// The one group of all cards on the page: at most one of them is pressed, folded away or not.
    card_group: RefCell<Option<gtk4::ToggleButton>>,
    /// "Tick the box to go on", beside the buttons.
    note: gtk4::Label,
    // encryption
    pass: gtk4::PasswordEntry,
    again: gtk4::PasswordEntry,
    no_encrypt: gtk4::CheckButton,
    use_pin: gtk4::CheckButton,
    pin_note: gtk4::Label,
    pass_box: gtk4::Box,
    enc_note: gtk4::Label,
    enc_sub: gtk4::Label,
    // review
    review_body: gtk4::Box,
    /// Its battery line; None while there is no plan on screen.
    review_power: RefCell<Option<PowerLine>>,
    /// The lines under "While it runs".
    /// Under "Installing Nizho".
    install_sub: gtk4::Label,
    runs: gtk4::Box,
    /// The question about installing on a low battery, while it is open.
    low_dialog: RefCell<Option<adw::AlertDialog>>,
    // installing
    step_rows: Vec<StepRow>,
    log_lbl: gtk4::Label,
    // done / failed
    done_body: gtk4::Box,
    fail_title: gtk4::Label,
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
        let keyboards = backend::keyboards();
        let shown: Vec<String> = keyboards.iter().map(backend::Keyboard::shown).collect();
        let refs: Vec<&str> = shown.iter().map(String::as_str).collect();
        let keymap = gtk4::DropDown::from_strings(&refs);
        keymap.add_css_class("oobe-field");
        keymap.set_enable_search(true);
        keymap.set_expression(Some(gtk4::PropertyExpression::new(gtk4::StringObject::static_type(), None::<gtk4::Expression>, "string")));
        // Started again for another keyboard: go on where the person was.
        let asked = if preview.is_none() { backend::asked_for_keyboard() } else { None };
        let now = asked.clone().or_else(backend::typing_with).unwrap_or_else(|| "us".into());
        let us = keyboards.iter().position(|k| k.keymap == now).or_else(|| keyboards.iter().position(|k| k.keymap == "us")).unwrap_or(0);
        keymap.set_selected(us as u32);
        let wbody = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
        a11y::name_drop_down(&keymap, "Keyboard layout");
        wbody.append(&label("Keyboard layout", "ai-section"));
        wbody.append(&keymap);
        wbody.append(&label("You type the disk password or disk PIN with it, here and each time the computer starts. If you change it, the screen goes dark for a moment.", "oobe-note"));
        let before = gtk4::Box::new(gtk4::Orientation::Vertical, sp(12));
        before.set_margin_top(sp(36));
        before.append(&label("Before you start", "ai-section"));
        before.append(&dot_line("Back up the files you can't lose to another disk, then unplug that disk. Installing changes a disk.", ""));
        before.append(&dot_line(
            "If Windows is on this computer, start this stick from Windows with Restart, not Shut down. After Shut down, Windows can leave its disk half open (Fast Startup).", ""));
        before.append(&dot_line(
            "Windows may have locked its disk with BitLocker, even if you never turned it on. Find the BitLocker recovery key now and write it down. For a personal Microsoft account it is often at account.microsoft.com/devices/recoverykey.",
            "",
        ));
        before.append(&dot_line(
            "This is Nizho Preview, for spare computers and virtual machines. Installing next to Windows is new. It has been tested in virtual machines and on one laptop. Erasing a whole disk has only been tried in virtual machines.",
            "",
        ));
        let row = dot_line(POWER_BEFORE, "erase");
        before.append(&row);
        let line = PowerLine::new(&row, first_label(&row), false);
        power::follow(&wbody, move |p| line.show(Say::on_battery(p, POWER_BEFORE)));
        wbody.append(&before);
        let wsub = label("This stick only installs Nizho; it has no desktop to try. Nothing is written to any disk until you confirm on the review page.", "oobe-sub");
        pages.add_named(&page("Before you install", &wsub, &wbody), Some("welcome"));

        // ── check this laptop ──
        let check_body = gtk4::Box::new(gtk4::Orientation::Vertical, sp(12));
        let csub = label("Reads this laptop's hardware and disks and changes nothing. Only what is listed was checked: this is not a test of Nizho on this laptop.", "oobe-sub");
        pages.add_named(&page("Check this laptop", &csub, &check_body), Some("check"));

        // ── where ──
        let where_body = gtk4::Box::new(gtk4::Orientation::Vertical, sp(12));
        let where_sub = label("Pick one. You can still go back after this.", "oobe-sub");
        let where_title = label("Where to install", "oobe-title");
        pages.add_named(&page_wide(&where_title, &where_sub, &where_body), Some("where"));

        // ── encryption ──
        let ebody = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
        let pass_box = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
        let pass = gtk4::PasswordEntry::new();
        pass.set_show_peek_icon(true);
        pass.set_property("placeholder-text", "Disk password");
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
        let use_pin = gtk4::CheckButton::with_label("Use a PIN instead of a disk password");
        use_pin.add_css_class("oobe-tool");
        use_pin.set_margin_top(sp(24));
        ebody.append(&use_pin);
        let pin_note = label("", "oobe-note");
        ebody.append(&pin_note);
        let no_encrypt = gtk4::CheckButton::with_label("Don't encrypt Nizho");
        no_encrypt.add_css_class("oobe-tool");
        no_encrypt.set_margin_top(sp(4));
        ebody.append(&no_encrypt);
        let esub = label("", "oobe-sub");
        pages.add_named(&page("Disk encryption", &esub, &ebody), Some("encrypt"));

        // ── review ──
        let review_body = gtk4::Box::new(gtk4::Orientation::Vertical, sp(14));
        let rsub = label("Nothing has been written yet. This is the plan the installer will carry out.", "oobe-sub");
        pages.add_named(&page("Review", &rsub, &review_body), Some("review"));

        // ── installing ──
        let ibody = column();
        let mut step_rows = vec![];
        for (_, name) in STEPS {
            let row = gtk4::Box::builder().orientation(gtk4::Orientation::Horizontal).spacing(sp(14)).accessible_role(gtk4::AccessibleRole::Group).build();
            row.set_margin_bottom(sp(16));
            let mark = gtk4::Stack::new();
            mark.set_size_request(sp(18), sp(18));
            mark.set_valign(gtk4::Align::Start);
            mark.set_margin_top(sp(2));
            for (kind_name, kind) in [("wait", "wait"), ("done", "create")] {
                let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
                dot.add_css_class("ai-dot");
                dot.add_css_class(kind);
                dot.set_halign(gtk4::Align::Center);
                dot.set_valign(gtk4::Align::Center);
                mark.add_named(&dot, Some(kind_name));
            }
            let spinner = gtk4::Spinner::new();
            mark.add_named(&spinner, Some("now"));
            mark.set_visible_child_name("wait");
            let words = gtk4::Box::new(gtk4::Orientation::Vertical, sp(6));
            words.set_hexpand(true);
            let text = label(name, "oobe-tstep");
            let note = label("The installer can’t tell how much is left.", "ai-now");
            note.set_visible(false);
            words.append(&text);
            words.append(&note);
            let time = label("", "ai-time");
            time.set_hexpand(false);
            time.set_wrap(false);
            time.set_valign(gtk4::Align::Start);
            row.append(&mark);
            row.append(&words);
            row.append(&time);
            ibody.append(&row);
            step_rows.push(StepRow { mark, spinner, text, time, row, note, name });
        }
        let details = gtk4::Expander::new(Some("Details"));
        details.add_css_class("ai-adv");
        details.set_margin_top(sp(4));
        let log_lbl = label("", "ai-log");
        log_lbl.set_selectable(true);
        details.set_child(Some(&log_lbl));
        ibody.append(&details);
        let iside = column();
        iside.append(&heading("While it runs", 0));
        let runs = column();
        iside.append(&runs);
        // The install never waits for the charger.
        let warn = warnbox(&[POWER_INSTALLING.into()]);
        warn.set_margin_top(sp(6));
        iside.append(&warn);
        let line = PowerLine::new(&warn, first_label(&warn), false);
        power::follow(&ibody, move |p| line.show(Say::on_battery(p, POWER_INSTALLING)));
        let isub = label(screens::TAKES, "oobe-sub");
        let ititle = label("Installing Nizho", "oobe-title");
        pages.add_named(&page_wide(&ititle, &isub, &columns(&ibody, &iside)), Some("installing"));

        // ── done / failed ──
        let done_body = gtk4::Box::new(gtk4::Orientation::Vertical, sp(14));
        // The installer runs from the USB stick: taking it out first leaves nothing to restart with.
        let dsub = label("Click Restart. Take out the USB stick or disc when the screen goes dark.", "oobe-sub");
        pages.add_named(&page("Nizho is installed", &dsub, &done_body), Some("done"));
        let fail_body = gtk4::Box::new(gtk4::Orientation::Vertical, sp(14));
        let fail_sub = label("", "oobe-sub");
        let fail_title = label("The install stopped", "oobe-title");
        pages.add_named(&page_wide(&fail_title, &fail_sub, &fail_body), Some("failed"));

        // ── bottom bar ──
        let err = label("", "oobe-err");
        err.set_visible(false);
        err.set_valign(gtk4::Align::Center);
        let back = gtk4::Button::with_label("Back");
        back.add_css_class("oobe-back");
        let next = gtk4::Button::with_label("Continue");
        next.add_css_class("oobe-primary");
        let bottom = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(12));
        bottom.set_margin_top(sp(12));
        bottom.set_margin_bottom(sp(6));
        bottom.set_margin_start(sp(44));
        bottom.set_margin_end(sp(44));
        // As tall without buttons as with them, so a page sits at the same height either way.
        bottom.set_size_request(-1, sp(50));
        let bspace = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        bspace.set_hexpand(true);
        bottom.append(&err);
        bottom.append(&bspace);
        let note = label("", "oobe-note");
        note.set_wrap(false);
        note.set_valign(gtk4::Align::Center);
        note.set_visible(false);
        bottom.append(&note);
        bottom.append(&back);
        bottom.append(&next);

        // On these two the arrows have nothing else to do, and a page without controls is read this way.
        for button in [&back, &next] {
            let keys = gtk4::EventControllerKey::new();
            let pages = pages.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                use gtk4::gdk::Key;
                let by = match key {
                    Key::Down => gtk4::ScrollType::StepDown,
                    Key::Up => gtk4::ScrollType::StepUp,
                    Key::Page_Down => gtk4::ScrollType::PageDown,
                    Key::Page_Up => gtk4::ScrollType::PageUp,
                    _ => return glib::Propagation::Proceed,
                };
                if let Some(scroll) = pages.visible_child().and_downcast::<gtk4::Overlay>().and_then(|p| p.child()).and_downcast::<gtk4::ScrolledWindow>() {
                    scroll.emit_scroll_child(by, false);
                }
                glib::Propagation::Stop
            });
            button.add_controller(keys);
        }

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
            planning: Cell::new(0),
            run: new_run(),
            st: RefCell::new(St { keyboard: keyboards[us].clone(), encrypt: true, ..Default::default() }),
            image,
            preview,
            check_body,
            check_view: RefCell::new(None),
            where_body,
            where_title,
            where_sub,
            room_page: Cell::new(false),
            where_under: RefCell::new(column()),
            where_side: RefCell::new(column()),
            reading: Cell::new(0),
            card_group: RefCell::new(None),
            note: note.clone(),
            pass: pass.clone(),
            again: again.clone(),
            no_encrypt: no_encrypt.clone(),
            use_pin: use_pin.clone(),
            pin_note,
            pass_box,
            enc_note,
            enc_sub: esub,
            review_body,
            review_power: RefCell::new(None),
            install_sub: isub,
            runs,
            low_dialog: RefCell::new(None),
            step_rows,
            log_lbl,
            done_body,
            fail_title,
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
                if let Some(k) = keyboards.get(d.selected() as usize) {
                    a.st.borrow_mut().keyboard = k.clone();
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
            use_pin.connect_toggled(move |c| {
                a.st.borrow_mut().use_tpm = c.is_active();
                // A PIN and a disk password are different secrets: start the fields again.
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
            let a2 = a.clone();
            power::follow(&a.runs.clone(), move |p| a2.follow_runs(p.on_battery()));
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
        if a.preview.is_none() && backend::unseen() {
            // The window was closed or stopped during an install, or before its end was seen.
            a.follow();
        } else if let Some(asked) = asked {
            a.keyboard_came_back(&asked);
        }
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
            // On the make-room page the first thing to focus is the erase choice: the steps are told instead.
            "where" if !self.room_page.get() && self.where_body.child_focus(gtk4::DirectionType::TabForward) => {}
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
        // After a failure where starting over is possible, both ways are offered.
        let both = name == "failed" && st.start_over;
        self.back.set_visible(both || matches!(name, "check" | "where" | "encrypt" | "review"));
        self.back.set_label(if both { "Restart the computer" } else { "Back" });
        self.back.set_sensitive(!both || !st.key_shown || st.key_saved);
        // "Try again" only when an install could not be heard.
        self.next.set_visible(name != "installing" || !st.installing);
        self.next.remove_css_class("ai-danger");
        let (text, ok) = match name {
            "welcome" => ("Continue", true),
            "check" => ("Continue", !st.checking),
            // With nothing picked, the make-room page leads back to Windows.
            "where" if self.room_page.get() && st.picked.is_none() => ("Restart the computer", true),
            "where" => ("Continue", st.picked.is_some() && !(Self::needs_tick(&st) && !st.key_ticked)),
            "encrypt" => {
                let pin = st.use_tpm;
                let here = self.preview.is_some() || backend::typing_with().as_deref() == Some(st.keyboard.keymap.as_str());
                let signs = backend::typing_problem(&self.pass.text(), &st.keyboard, here);
                let problem = match (st.encrypt, pin) {
                    (false, _) => None,
                    _ if signs.is_some() => signs,
                    (true, true) => backend::pin_problem(&self.pass.text(), &self.again.text()).map(String::from),
                    (true, false) => backend::passphrase_problem(&self.pass.text(), &self.again.text()).map(String::from),
                };
                self.pass.set_property("placeholder-text", if pin { "PIN" } else { "Disk password" });
                a11y::name(&self.pass, if pin { "PIN" } else { "Disk password" });
                self.use_pin.set_sensitive(st.encrypt && st.chip.as_deref() == Some(""));
                self.pin_note.set_text(&match st.chip.as_deref() {
                    None => "Trying out whether this computer's chip can hold a PIN…".into(),
                    Some("") => String::new(),
                    Some(why) => format!("A PIN is not possible here. {why}"),
                });
                self.pin_note.set_visible(st.chip.as_deref() != Some(""));
                self.enc_sub.set_text(if pin {
                    PIN_WORDS
                } else {
                    "Nizho encrypts your files and settings. You type this disk password every time the computer starts. It is not the sign-in password you choose later. At the end you get a Nizho recovery key, for when you forget the disk password. If you lose both, there is no other way for you or for us to open your files."
                });
                let typed = !self.pass.text().is_empty() || !self.again.text().is_empty();
                let show_problem = typed && problem.is_some();
                let hint = backend::typing_hint(&st.keyboard, here);
                let number = !pin && here && backend::number_alone(&self.pass.text());
                let note = match (&problem, typed) {
                    (Some(p), true) => p.clone(),
                    _ if number => backend::NUMBER_ALONE.into(),
                    _ if !here => format!("At least {} digits.{hint}", if pin { 6 } else { 8 }),
                    _ if pin => format!("At least 6 characters. Digits are quickest to type; letters work too.{hint}"),
                    _ => format!("At least 8 characters, because whoever has the disk can try as many passwords as they like. Two or three unrelated words are easy to remember.{hint}"),
                };
                if (show_problem || number) && self.enc_note.text() != note {
                    power::announce(&self.enc_note, &note);
                }
                self.enc_note.set_text(&note);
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
            "failed" => (if st.start_over { "Start over" } else { "Restart the computer" }, !st.key_shown || st.key_saved),
            _ => ("Try again", true),
        };
        let waiting = (name == "where" && Self::needs_tick(&st) && !st.key_ticked) || (name == "failed" && st.key_shown && !st.key_saved);
        self.note.set_text(if waiting { "Tick the box to go on" } else { "" });
        self.note.set_visible(waiting);
        self.next.set_label(text);
        self.next.set_sensitive(ok);
    }

    /// The picked install leaves a Windows with BitLocker in place.
    fn needs_tick(st: &St) -> bool {
        st.picked.and_then(|i| st.choices.get(i)).and_then(|c| c.plan.as_ref()).is_some_and(|p| p.lock == Lock::Yes)
    }

    fn go(self: &Rc<Self>, name: &str) {
        if let Some(i) = PAGES.iter().position(|p| *p == name) {
            self.show(i, true);
        }
    }

    fn backward(self: &Rc<Self>) {
        if self.name() == "failed" {
            self.confirm_restart();
            return;
        }
        let i = self.cur.get();
        if (1..=4).contains(&i) {
            self.show(i - 1, true);
        }
    }

    fn forward(self: &Rc<Self>) {
        match self.name() {
            "welcome" => {
                let keymap = self.st.borrow().keyboard.keymap.clone();
                if backend::typing_with().is_some_and(|now| now != keymap) && backend::ask_for_keyboard(&keymap) {
                    // Nothing was typed or chosen yet. The login script starts the installer again.
                    self.window.close();
                    return;
                }
                self.go("check");
                self.run_check();
            }
            "check" => {
                self.go("where");
                self.load_choices();
            }
            "where" => {
                if self.room_page.get() && self.st.borrow().picked.is_none() {
                    self.confirm_restart();
                } else {
                    self.go("encrypt");
                }
            }
            "encrypt" => {
                self.go("review");
                self.load_plan();
            }
            "review" => self.ask_low_battery(),
            "done" => self.restart(),
            "failed" => {
                if !self.st.borrow().start_over {
                    self.confirm_restart();
                    return;
                }
                {
                    let mut st = self.st.borrow_mut();
                    st.picked = None;
                    st.plan = None;
                    st.encrypt = !self.no_encrypt.is_active();
                }
                // Only now: until here, a window that is started again shows this page and the key again.
                self.next.set_sensitive(false);
                let a = self.clone();
                glib::spawn_future_local(async move {
                    if backend::unseen() {
                        let _ = gio::spawn_blocking(backend::seen).await;
                    }
                    a.go("welcome");
                });
            }
            // An install that could not be heard: ask again.
            "installing" => self.follow(),
            _ => {}
        }
    }

    /// After the restart for another keyboard: the next page, if this window really types with it.
    fn keyboard_came_back(self: &Rc<Self>, asked: &str) {
        if backend::typing_with().as_deref() == Some(asked) && self.st.borrow().keyboard.keymap == asked {
            self.forward();
        } else {
            self.err.set_text("This keyboard could not be set. Choose another one.");
            self.err.set_visible(true);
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
            // After the check, so that an administrator's password is asked for once and not twice at the same time.
            if a.st.borrow().chip.as_deref() != Some("") {
                let why = gio::spawn_blocking(backend::chip).await.unwrap_or_else(|_| Some(backend::NOT_TRIED.into()));
                a.st.borrow_mut().chip = Some(why.unwrap_or_default());
                a.refresh();
            }
        });
    }

    fn fill_check(self: &Rc<Self>, said: Said<backend::Report>) {
        clear(&self.check_body);
        self.st.borrow_mut().checking = false;
        if said == Said::Refused(backend::BUSY.into()) {
            return self.follow();
        }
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
        if self.preview.is_none() && self.name() != "failed" && backend::unseen() {
            return self.follow();
        }
        let after = self.st.borrow().stopped.filter(|_| self.name() == "failed");
        let d = adw::AlertDialog::new(Some("Restart the computer?"), Some(screens::restart_body(after)));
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
        self.where_title.set_text("Where to install");
        self.where_sub.set_text("Pick one. You can still go back after this.");
        self.room_page.set(false);
        self.where_body.append(&busy("Reading the disks…"));
        self.st.borrow_mut().picked = None;
        self.st.borrow_mut().key_ticked = false;
        self.refresh();
        let (keymap, image) = (self.st.borrow().keyboard.keymap.clone(), self.image.clone());
        let reading = self.reading.get().wrapping_add(1);
        self.reading.set(reading);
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
            // A newer reading was begun meanwhile: its answer is the one to show.
            if a.reading.get() == reading {
                a.fill_choices(found);
            }
        });
    }

    fn fill_choices(self: &Rc<Self>, found: Result<(Vec<Disk>, Vec<Choice>), String>) {
        clear(&self.where_body);
        let (disks, mut choices) = match found {
            Ok(v) => v,
            Err(m) if m == backend::BUSY => return self.follow(),
            Err(m) => {
                self.where_body.append(&label(&m, "oobe-err"));
                self.where_body.append(&label("Go back and continue to read the disks again.", "oobe-note"));
                self.tell_filled("where", &self.where_body);
                return;
            }
        };
        // Usable installs first, then the ones that need room made, then erasing.
        choices.sort_by_key(|c| (c.destructive, c.refused.is_some()));
        self.where_under.replace(column());
        self.where_side.replace(column());
        self.card_group.replace(None);
        // The disks and choices are stored first: picking a card reads them. The cards are new and
        // numbered anew, so nothing of the page before stays chosen.
        {
            let mut st = self.st.borrow_mut();
            st.disks = disks.clone();
            st.choices = choices.clone();
            st.picked = None;
            st.key_ticked = false;
        }
        if let Some(d) = screens::make_room(&disks, &choices) {
            self.fill_make_room(d, screens::room_lock(&disks), &choices);
        } else if !choices.is_empty() {
            self.fill_list(&disks, &choices);
        }
        if choices.is_empty() && !self.room_page.get() {
            self.where_body.append(&label(
                "No disk was found that Nizho can install on. Disks smaller than 40 GB and the disk this installer runs from are not offered. Go back to Check this laptop to see what was found; Check again after plugging in a disk or changing BIOS settings.",
                "oobe-sub",
            ));
        }
        self.refresh();
        if self.name() == "where" && self.room_page.get() {
            if self.pages.visible_child_name().as_deref() == Some("where") {
                self.tell_page("where");
            }
        } else if self.name() == "where" && !self.where_body.child_focus(gtk4::DirectionType::TabForward) {
            self.tell_filled("where", &self.where_body);
        }
        if self.preview.is_some() {
            self.auto();
        }
    }

    /// One way to install: a card to pick, or the reason why it can't be picked.
    fn choice_card(self: &Rc<Self>, i: usize, c: &Choice) -> gtk4::Widget {
        let inner = gtk4::Box::new(gtk4::Orientation::Vertical, sp(4));
        inner.set_margin_bottom(sp(2));
        inner.append(&label(&c.title, "ai-card-title"));
        inner.append(&label(&c.disk_line, "ai-card-disk"));
        let text = label(c.refused.as_ref().unwrap_or(&c.sub), if c.refused.is_some() { "ai-card-why" } else { "ai-card-sub" });
        text.set_margin_top(sp(6));
        inner.append(&text);
        for w in &c.warnings {
            // This disk's BitLocker: one line in colour, the rest as text.
            match w.strip_prefix(screens::BITLOCKER_WARNING) {
                Some(rest) => {
                    inner.append(&label(screens::BITLOCKER_WARNING, "ai-card-warn"));
                    inner.append(&label(rest.trim_start(), "ai-card-sub"));
                }
                None => inner.append(&label(w, "ai-card-warn")),
            }
        }
        if c.plan.as_ref().is_some_and(|p| p.lock == Lock::Unread) {
            inner.append(&label(screens::LOCK_UNREAD, "ai-card-sub"));
        }
        if c.refused.is_some() {
            // Not a button: nothing to pick, only an explanation, kept fully readable.
            inner.add_css_class("ai-card");
            inner.add_css_class("ai-refused");
            inner.set_margin_bottom(sp(12));
            return inner.upcast();
        }
        let card = gtk4::ToggleButton::new();
        card.add_css_class("ai-card");
        if c.destructive {
            card.add_css_class("ai-danger");
        }
        card.set_child(Some(&inner));
        card.set_margin_bottom(sp(12));
        // Without this a screen reader says only "toggle button", for the choice of which disk to erase.
        a11y::name(&card, &a11y::words(&inner));
        // One group for the whole page, and a card never leaves it: the cards under "Or erase a
        // disk" and the ones above exclude each other.
        let first = self.card_group.borrow().clone();
        match first {
            Some(first) => card.set_group(Some(&first)),
            None => {
                self.card_group.replace(Some(card.clone()));
            }
        }
        let a = self.clone();
        card.connect_toggled(move |b| {
            if b.is_active() {
                a.pick(i);
            } else {
                // The only card of a page can be pressed off again; folding switches a card off too.
                a.unpick(i);
            }
        });
        card.upcast()
    }

    /// The erase choices, folded away. Folding them again unpicks: nothing hidden stays chosen.
    fn erase_fold(self: &Rc<Self>, choices: &[Choice]) -> Option<gtk4::Expander> {
        if !choices.iter().any(|c| c.destructive) {
            return None;
        }
        let fold = gtk4::Expander::new(Some("Or erase a disk"));
        fold.add_css_class("ai-erase");
        fold.set_margin_top(sp(20));
        let inside = column();
        inside.set_margin_top(sp(8));
        for (i, c) in choices.iter().enumerate().filter(|(_, c)| c.destructive) {
            inside.append(&self.choice_card(i, c));
        }
        fold.set_child(Some(&inside));
        fold.connect_expanded_notify(move |f| {
            if f.is_expanded() {
                return;
            }
            let mut found = vec![];
            if let Some(c) = f.child() {
                cards(&c, &mut found);
            }
            // Switching it off unpicks it (`unpick`); the card stays in the page's group.
            for b in found.iter().filter(|b| b.is_active()) {
                b.set_active(false);
            }
        });
        Some(fold)
    }

    /// "Where to install": the cards on the left, the picked disk drawn on the right.
    fn fill_list(self: &Rc<Self>, disks: &[Disk], choices: &[Choice]) {
        let left = column();
        if choices.iter().all(|c| c.refused.is_some()) {
            left.append(&label("No disk in this computer can take Nizho as it is. Go back to Check this laptop to see what was found.", "ai-disk"));
        }
        for (i, c) in choices.iter().enumerate().filter(|(_, c)| !c.destructive) {
            left.append(&self.choice_card(i, c));
            let room = disks.iter().find(|d| d.path == c.disk).and_then(|d| d.room);
            if let (true, Some(_), Some(room)) = (c.mode == "free", &c.refused, room) {
                let how = gtk4::Expander::new(Some("How to make room next to Windows"));
                how.add_css_class("ai-adv");
                how.set_child(Some(&label(
                    &screens::room_short(room.shrink_mb),
                    "ai-help",
                )));
                left.append(&how);
            }
        }
        left.append(&*self.where_under.borrow());
        let usable = choices.iter().any(|c| !c.destructive && c.refused.is_none());
        if let Some(fold) = self.erase_fold(choices) {
            // With no other way, the erase choices are not hidden away.
            fold.set_expanded(!usable || self.preview_opens_erase());
            left.append(&fold);
        }
        self.where_body.append(&columns(&left, &*self.where_side.borrow()));
        // The first way that deletes nothing is picked to begin with. Erasing never is.
        let mut first = vec![];
        cards(left.upcast_ref(), &mut first);
        match first.first() {
            Some(card) if usable => card.set_active(true),
            _ => self.follow_pick(),
        }
    }

    fn pick(self: &Rc<Self>, i: usize) {
        {
            let mut st = self.st.borrow_mut();
            st.picked = Some(i);
            st.key_ticked = false;
        }
        self.follow_pick();
        self.refresh();
    }

    /// Card `i` is no longer pressed. If it was the choice, nothing is chosen now.
    fn unpick(self: &Rc<Self>, i: usize) {
        {
            let mut st = self.st.borrow_mut();
            if st.picked != Some(i) {
                return;
            }
            st.picked = None;
            st.key_ticked = false;
        }
        self.follow_pick();
        self.refresh();
    }

    /// The tick, the warning and the disk bar of the picked choice.
    fn follow_pick(self: &Rc<Self>) {
        let (under, side) = (self.where_under.borrow().clone(), self.where_side.borrow().clone());
        clear(&under);
        clear(&side);
        let plan = {
            let st = self.st.borrow();
            st.picked.and_then(|i| st.choices.get(i)).and_then(|c| c.plan.clone())
        };
        let Some(p) = plan else { return };
        let locked = p.lock == Lock::Yes;
        if locked {
            let tick = gtk4::CheckButton::with_label("I have the BitLocker recovery key");
            tick.add_css_class("ai-tick");
            tick.set_margin_top(sp(14));
            tick.update_property(&[gtk4::accessible::Property::Description(screens::KEY_AT_LINE)]);
            let a = self.clone();
            tick.connect_toggled(move |c| {
                a.st.borrow_mut().key_ticked = c.is_active();
                a.refresh();
            });
            under.append(&tick);
        }
        // Where that key is found: under the tick, or alone when the lock could not be read.
        if let Some(at) = screens::key_at(p.lock) {
            let at = label(at, "ai-card-sub");
            at.set_margin_start(if locked { sp(31) } else { 0 });
            at.set_margin_top(sp(if locked { 4 } else { 14 }));
            under.append(&at);
        }
        // The make-room page has its own right side and warning: only the tick goes with a pick there.
        if self.room_page.get() {
            return;
        }
        let backup = backend::backup_line(&p.mode).filter(|_| p.mode == "free").map(|l| {
            let b = warnbox(&[l.to_string()]);
            b.set_margin_top(sp(18));
            b
        });
        if let Some(b) = backup.as_ref().filter(|_| !locked) {
            under.append(b);
        }
        let v = screens::disk_view(&p);
        side.append(&heading("What stays and what is used", 0));
        side.append(&disk_bar(v.bar.clone(), &format!("{}. {}.", v.keeps, v.uses)));
        let words = bar_words(&v.keeps, &v.uses);
        words.set_margin_bottom(sp(18));
        side.append(&words);
        for (kind, text) in &v.lines {
            let line = dot_line(text, kind);
            line.set_margin_bottom(sp(14));
            side.append(&line);
        }
        if let Some(b) = backup.as_ref().filter(|_| locked) {
            side.append(b);
        }
    }

    fn preview_opens_erase(&self) -> bool {
        self.preview.is_some() && std::env::var("NIZHO_INSTALL_OPEN").as_deref() == Ok("erase")
    }

    /// Windows leaves too little room beside it: how to make some, and what the disk looks like.
    fn fill_make_room(self: &Rc<Self>, d: &Disk, lock: Lock, choices: &[Choice]) {
        let Some(room) = d.room else { return };
        self.room_page.set(true);
        let gap = d.largest_gap();
        let (sub, now) = screens::room_words(room.min_gb, gap, d.other_system());
        self.where_title.set_text("Make room in Windows first");
        self.where_sub.set_text(&sub);
        let made = screens::room_steps(d.lock, lock, room.shrink_mb);
        let left = gtk4::Box::new(gtk4::Orientation::Vertical, sp(12));
        for (n, (head, text)) in made.steps.iter().enumerate() {
            left.append(&step_line(n + 1, Some(head), text));
        }
        let right = column();
        let disk = format!("{} · {}", d.name(), backend::gb(d.size_bytes));
        right.append(&heading(&disk, 0));
        let used = d.size_bytes.saturating_sub(gap);
        let now_parts = if gap >= 1 << 30 { vec![(Seg::Kept, used), (Seg::Free, gap)] } else { vec![(Seg::Kept, used)] };
        right.append(&bar_words("Now", &now));
        right.append(&disk_bar(now_parts, &format!("Now: {now}")));
        let free = (room.after_gb << 30).min(d.size_bytes);
        let after = format!("At least {} GB free for Nizho", room.after_gb);
        let when = format!("After step {}", made.shrink);
        let words = bar_words(&when, &after);
        words.set_margin_top(sp(14));
        right.append(&words);
        right.append(&disk_bar(vec![(Seg::Kept, d.size_bytes - free), (Seg::Free, free)], &format!("{when}: {after}")));
        let good = column();
        // Closer together than elsewhere: "Or erase a disk" under them must stay on a small screen.
        good.append(&heading("Good to know", 12));
        for t in screens::good_to_know(room.shrink_mb, made.back, lock) {
            let line = dot_line(&t, "");
            line.set_margin_bottom(sp(10));
            good.append(&line);
        }
        right.append(&good);
        if let Some(fold) = self.erase_fold(choices) {
            fold.connect_expanded_notify(move |f| good.set_visible(!f.is_expanded()));
            fold.set_expanded(self.preview_opens_erase());
            right.append(&fold);
        }
        right.append(&*self.where_under.borrow());
        self.where_body.append(&columns(&left, &right));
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
        self.st.borrow_mut().plan_file = None;
        // Counted before anything else, so that an answer still on its way is dropped even when
        // no new plan is asked for.
        let n = self.planning.get().wrapping_add(1);
        self.planning.set(n);
        self.refresh();
        let st = self.st.borrow();
        let Some(c) = st.picked.and_then(|i| st.choices.get(i)).cloned() else { return };
        let (encrypt, tpm, keymap, image) = (st.encrypt, st.use_tpm, st.keyboard.keymap.clone(), self.image.clone());
        drop(st);
        let a = self.clone();
        glib::spawn_future_local(async move {
            let file = plan_file(&a.run, n);
            let out = file.clone();
            let said = gio::spawn_blocking(move || backend::plan(&c.disk, c.mode, encrypt, tpm, &keymap, &image, &out))
                .await
                .unwrap_or_else(|_| Said::Failed(format!("Planning stopped unexpectedly. {}", backend::AGAIN)));
            // Another plan was asked for meanwhile: this answer is not the one to show or to run.
            if a.planning.get() != n {
                return;
            }
            a.fill_review(said);
            if a.st.borrow().plan.is_some() {
                a.st.borrow_mut().plan_file = Some(file);
            }
        });
    }

    fn fill_review(self: &Rc<Self>, said: Said<Plan>) {
        clear(&self.review_body);
        let p = match said {
            Said::Ok(p) => p,
            Said::Refused(m) if m == backend::BUSY => return self.follow(),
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
            &format!("Adds the start option “{}” to this computer and asks the computer to use it first. Some computers keep their own order.", p.entry_label),
            "create",
        ));
        if let Some(note) = &p.windows_note {
            start.append(&dot_line(note, if p.windows_in_menu { "create" } else { "" }));
        } else if p.windows_in_menu {
            start.append(&dot_line("Adds Windows to the menu Nizho shows when the computer starts.", "create"));
        }
        self.review_body.append(&start);
        let security = group("Security");
        if p.encrypt {
            let keyboard = self.st.borrow().keyboard.shown();
            let what = if p.tpm { "PIN" } else { "disk password" };
            if p.tpm {
                security.append(&dot_line("Encrypted. It opens with the PIN you chose. Don't change Secure Boot in the BIOS settings afterwards, or Nizho asks for its recovery key.", "create"));
            } else {
                security.append(&dot_line("Encrypted with the disk password you chose.", "create"));
            }
            security.append(&dot_line("A Nizho recovery key is made and shown once, at the end of the install.", "create"));
            security.append(&dot_line(&format!("Keyboard for the {what} at start-up: {keyboard}."), ""));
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
        let Some(file) = self.st.borrow().plan_file.clone() else { return };
        if p.mode != "erase" {
            self.install(&file, &p);
            return;
        }
        let d = adw::AlertDialog::new(
            Some(&format!("Erase {} ({})?", p.disk.name(), backend::gb(p.disk.size_bytes))),
            Some(&(if p.disk.has_windows {
                format!("Everything on {} is deleted, including the Windows files on it. This can't be undone.", p.disk.path)
            } else {
                format!("Everything on {} is deleted. This can't be undone.", p.disk.path)
            } + if p.disk.usb() { " This is a USB disk: check that your backup is not on it." } else { "" })),
        );
        d.add_response("cancel", "Cancel");
        d.add_response("erase", "Erase and install");
        d.set_response_appearance("erase", adw::ResponseAppearance::Destructive);
        d.set_default_response(Some("cancel"));
        d.set_close_response("cancel");
        let a = self.clone();
        d.connect_response(None, move |_, r| {
            // The file and the plan of this question, whatever came since.
            if r == "erase" {
                a.install(&file, &p);
            }
        });
        d.present(Some(&self.window));
    }

    /// Runs the plan in `file`. `sure` is the plan the person saw and confirmed: the backend
    /// refuses a file that is for another disk or installs in another way.
    fn install(self: &Rc<Self>, file: &str, sure: &Plan) {
        let passphrase = self.st.borrow().encrypt.then(|| self.pass.text().to_string());
        self.st.borrow_mut().following = false;
        self.install_sub.set_text(screens::TAKES);
        self.listen(|tx| backend::apply(file.into(), sure, passphrase, tx));
    }

    /// Shows an install that this window did not start, from its first step to its end. No page that offers a
    /// restart or another disk is open meanwhile.
    fn follow(self: &Rc<Self>) {
        self.st.borrow_mut().following = true;
        self.install_sub.set_text(&format!("{} {}", backend::BUSY, screens::TAKES));
        self.listen(backend::follow);
    }

    fn listen(self: &Rc<Self>, start: impl FnOnce(mpsc::Sender<Event>)) {
        {
            let mut st = self.st.borrow_mut();
            st.installing = true;
            st.last_step = None;
            st.log.clear();
        }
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
        {
            let mut st = self.st.borrow_mut();
            st.clock = Default::default();
            st.held = None;
        }
        let keys = self.st.borrow().encrypt;
        for r in &self.step_rows {
            r.note.set_visible(false);
            r.say("waiting", None);
            r.row.set_visible(keys || r.name != STEPS[2].1);
        }
        self.log_lbl.set_text("");
        {
            let mut st = self.st.borrow_mut();
            st.late_key = None;
            st.stopped = None;
            st.key_shown = false;
            st.key_saved = false;
        }
        self.go("installing");
        let (tx, rx) = mpsc::channel();
        start(tx);
        let a = self.clone();
        glib::timeout_add_local(Duration::from_millis(120), move || {
            let running = a.st.borrow().clock.running(std::time::Instant::now());
            if let Some((k, t)) = running {
                a.step_rows[k].say("running", Some(t));
            }
            while let Ok(e) = rx.try_recv() {
                match e {
                    Event::Step(s) => a.mark_step(&s),
                    Event::Awake(held) => {
                        a.st.borrow_mut().held = Some(held);
                        a.follow_runs(backend::power().on_battery());
                    }
                    Event::Plan(p) => {
                        let mut st = a.st.borrow_mut();
                        st.encrypt = p.encrypt;
                        st.plan = Some(*p);
                    }
                    Event::Nothing | Event::Busy => {
                        a.st.borrow_mut().installing = false;
                        if e == Event::Nothing {
                            a.st.borrow_mut().following = false;
                            a.go("welcome");
                        } else {
                            a.not_heard(&format!("{} What it does now can't be shown.", backend::BUSY));
                        }
                        return glib::ControlFlow::Break;
                    }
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
                    // Another window was faster by a moment.
                    Event::Failed(m) if m == backend::BUSY && !a.st.borrow().following => {
                        a.follow();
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

    /// An install may run, and this window can't hear it: nothing is said about any disk, and it can ask again.
    fn not_heard(self: &Rc<Self>, text: &str) {
        self.install_sub.set_text(text);
        self.refresh();
    }

    fn mark_step(&self, step: &str) {
        // "mount" has no line of its own: the line before it stays current.
        if step == "mount" {
            return;
        }
        let shown = step;
        let Some(k) = STEPS.iter().position(|(s, _)| *s == shown) else { return };
        let ended = {
            let mut st = self.st.borrow_mut();
            st.last_step = Some(shown.to_string());
            // When a step of an install that another window started began is not known: no time beside it.
            if st.following { None } else { st.clock.start(k, std::time::Instant::now()) }
        };
        if let Some((i, t)) = ended {
            self.step_rows[i].say("done,", Some(t));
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
            r.note.set_visible(i == k);
        }
    }

    /// The lines beside the steps, kept true to the lock and the charger.
    fn follow_runs(&self, on_battery: bool) {
        clear(&self.runs);
        for text in screens::while_it_runs(self.st.borrow().held, on_battery) {
            let line = dot_line(text, "");
            line.set_margin_bottom(sp(14));
            self.runs.append(&line);
        }
    }

    /// The recovery key with the box that has to be ticked before leaving the page.
    /// `per_line`: groups of the key on one line.
    fn key_box(self: &Rc<Self>, k: &str, tpm: bool, per_line: usize) -> gtk4::Box {
        let kb = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
        kb.set_margin_top(sp(28));
        kb.append(&label("Nizho recovery key", "ai-section"));
        // Lines of whole groups; the dashes are part of the key when it is typed.
        let groups: Vec<&str> = k.split('-').collect();
        let shown = if groups.len() == 8 { groups.chunks(per_line).map(|c| c.join("-")).collect::<Vec<_>>().join("-\n") } else { k.to_string() };
        kb.append(&key_field(&shown));
        kb.append(&label(
            if tpm {
                "You need this key if you forget the PIN, if Secure Boot is changed, after some firmware updates, or if the disk moves to another computer. Normally you don't need it. It has only letters: what looks like a 1 is the letter l. Type the dashes too. Write it down or take a photo, and keep it away from this computer. It is shown only now."
            } else {
                "This key opens the disk if you forget the disk password. It has only letters: what looks like a 1 is the letter l. Type the dashes too. Write it down or take a photo, and keep it away from this computer. It is shown only now."
            },
            "oobe-note",
        ));
        // Its own label, which wraps: beside the other column, or with large text, one long line
        // would push the rest of the page away.
        let saved = gtk4::CheckButton::new();
        saved.set_child(Some(&label("I have written down or photographed the Nizho recovery key", "ai-line")));
        saved.add_css_class("ai-tick");
        saved.set_margin_top(sp(14));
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
            if st.following && st.plan.is_none() && r.is_err() {
                // The backend could not be asked, for example because no password was given.
                drop(st);
                return self.not_heard("An install may still be running, or it ended and nobody has seen how. Leave the computer on and try again.");
            }
        }
        let ended = self.st.borrow_mut().clock.stop(std::time::Instant::now());
        if let Some((k, t)) = ended {
            self.step_rows[k].say("stopped,", Some(t));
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
                    (p.is_some_and(|p| p.mode == "free"), p.is_some_and(|p| p.windows_in_menu), st.encrypt, p.is_some_and(|p| p.tpm))
                };
                if let Some(note) = &o.start_note {
                    checked.append(&dot_line(note, "warn"));
                }
                // Only next to existing partitions is there anything to have kept.
                if free && o.kept_unchanged {
                    checked.append(&dot_line("The partitions that were already on the disk are where they were, with the same size and type.", "create"));
                }
                if o.windows_boot_files_unchanged == Some(true) {
                    checked.append(&dot_line("Windows Boot Manager's files are unchanged.", "create"));
                }
                if o.fallback_unchanged == Some(false) {
                    checked.append(&dot_line(
                        "The disk's spare start file (EFI\\BOOT\\BOOTX64.EFI) is now Nizho's. A computer normally uses it only when it has no other start option for this disk.",
                        "",
                    ));
                }
                if !o.firmware.is_empty() {
                    checked.append(&dot_line("The computer's other start options are still there.", "create"));
                }
                if let Some(e) = &o.boot_entry {
                    let name = e.split_once(' ').map(|(_, n)| n).unwrap_or(e);
                    checked.append(&dot_line(&format!("The start option “{name}” is in place."), "create"));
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
                    self.done_body.append(&self.key_box(k, tpm, 4));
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
                        "To start Windows, pick Windows Boot Manager in the menu that appears when the computer starts. The computer's own boot menu lists it too; the key for that differs by maker, often F9, F12 or Esc.",
                        "",
                    ));
                    next.append(&dot_line(
                        "The first time, Windows may show a blue page “Choose an option”. Pick Continue. Don't pick Reset this PC: it removes your apps and can remove your files.",
                        "",
                    ));
                    next.append(&dot_line(
                        "Before you change Windows files from Nizho, turn off Fast Startup in Windows: Control Panel, Power Options, Choose what the power buttons do.",
                        "",
                    ));
                }
                // Only an entry that is there can be put first.
                if windows && o.start_note.is_none() {
                    next.append(&dot_line(
                        "If Windows starts at once, without the Nizho menu, the computer kept its own order. Open the BIOS settings (the menu before Windows starts, often F2, Del or F10) and put Nizho first in the boot order. On some computers that list is inside the disk's own line.",
                        "",
                    ));
                }
                let note = self.st.borrow().plan.as_ref().and_then(|p| p.windows_note.clone().filter(|_| !p.windows_in_menu));
                if let Some(note) = note {
                    next.append(&dot_line(&note, ""));
                }
                next.append(&dot_line(
                    if encrypt && tpm {
                        "Nizho asks for your PIN, then sets up your account the first time it starts."
                    } else if encrypt {
                        "Nizho asks for the disk password, then sets up your account the first time it starts."
                    } else {
                        "Nizho sets up your account the first time it starts."
                    },
                    "",
                ));
                self.done_body.append(&next);
                self.go("done");
            }
            Err(m) => self.fill_failed(&m),
        }
    }

    /// The page after a failure, from the step reached and what was written by then.
    fn fill_failed(self: &Rc<Self>, message: &str) {
        let (s, key, tpm, log) = {
            let st = self.st.borrow();
            let plan = st.plan.as_ref();
            let step = st.last_step.as_deref().map(|k| (k, STEPS.iter().find(|s| s.0 == k).map(|s| s.1).unwrap_or(k)));
            let s = screens::stopped(screens::Failure {
                message,
                step,
                mode: plan.map(|p| p.mode.as_str()).unwrap_or_default(),
                windows: plan.is_some_and(|p| screens::windows_stays(&p.mode, p.disk.has_windows, p.windows_in_menu)),
                start_files: plan.is_some_and(|p| p.disk.starts_windows()),
                lock: plan.map(|p| p.lock).unwrap_or_default(),
                shared_start: plan.is_some_and(|p| p.esp_node.is_some()),
                encrypt: st.encrypt,
                has_key: st.late_key.is_some(),
            });
            let log = format!("The install log is at {}.\n{}\n{message}", backend::LOG, st.log.join("\n"));
            (s, st.late_key.clone(), plan.is_some_and(|p| p.tpm), log)
        };
        {
            let mut st = self.st.borrow_mut();
            st.stopped = Some(s.case);
            st.start_over = s.start_over;
            st.key_shown = s.show_key;
            st.key_saved = false;
        }
        self.fail_title.set_text(s.title);
        self.fail_sub.set_text(&s.sub);
        clear(&self.fail_body);
        let dots = |into: &gtk4::Box, lines: &[(&str, String)]| {
            for (kind, text) in lines {
                let line = dot_line(text, kind);
                line.set_margin_bottom(sp(14));
                into.append(&line);
            }
        };
        let numbered = |into: &gtk4::Box, lines: &[String]| {
            for (n, text) in lines.iter().enumerate() {
                let line = step_line(n + 1, None, text);
                line.set_margin_bottom(sp(16));
                into.append(&line);
            }
        };
        let finished = s.case == screens::Stop::Finished;
        let key = key.filter(|_| s.show_key).map(|k| {
            // Beside the other column it has half the width.
            let b = self.key_box(&k, tpm, if finished { 2 } else { 4 });
            b.set_margin_top(0);
            b
        });
        let left = column();
        if finished {
            let (row, all) = with_details(heading("What happened", 0), &log);
            left.append(&row);
            dots(&left, &s.changed);
            left.append(&heading("What to do next", 12));
            numbered(&left, &s.next);
            match &key {
                Some(k) => self.fail_body.append(&columns(&left, k)),
                None => self.fail_body.append(&left),
            }
            self.fail_body.append(&all);
        } else {
            let right = column();
            left.append(&heading("What changed on the disk", 0));
            dots(&left, &s.changed);
            right.append(&heading("What to do next", 0));
            if s.case == screens::Stop::Nothing {
                dots(&right, &s.next.iter().map(|n| ("", n.clone())).collect::<Vec<_>>());
            } else {
                numbered(&right, &s.next);
            }
            let two = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(64));
            two.set_homogeneous(true);
            two.append(&left);
            two.append(&right);
            self.fail_body.append(&two);
            let msg = column();
            msg.add_css_class("ai-msg");
            // Four facts leave no room for it: the message has to be in the photo too.
            msg.set_margin_top(sp(if s.changed.len() > 3 { 0 } else { 12 }));
            let (row, all) = with_details(label("The installer’s own message", "ai-section"), &log);
            msg.append(&row);
            let text = label(&s.message, "ai-log");
            text.set_selectable(true);
            text.set_margin_top(sp(6));
            msg.append(&text);
            all.set_margin_top(sp(12));
            msg.append(&all);
            self.fail_body.append(&msg);
            if let Some(k) = &key {
                k.set_margin_top(sp(20));
                self.fail_body.append(k);
            }
        }
        self.go("failed");
        self.next.grab_focus();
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
                    let mut cards_found = vec![];
                    cards(a.where_body.upcast_ref(), &mut cards_found);
                    let Some(card) = cards_found.get(pick) else { return };
                    card.set_active(true);
                    a.forward();
                    a.auto();
                }
                "encrypt" => {
                    a.pass.set_text("preview passphrase");
                    a.again.set_text("preview passphrase");
                    a.forward();
                }
                // No question in a preview: the plan on screen is run as it is.
                "review" => {
                    let planned = {
                        let st = a.st.borrow();
                        st.plan_file.clone().zip(st.plan.clone())
                    };
                    if let Some((file, plan)) = planned {
                        a.install(&file, &plan);
                    }
                }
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
    fn the_pin_words_promise_nothing_that_is_not_there() {
        // Settings has no page yet that sets a new PIN (it comes with the disk series).
        assert!(PIN_WORDS.contains("recovery key") && !PIN_WORDS.contains("new PIN"), "{PIN_WORDS}");
    }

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

    /// (a scroll bar that stays, the line that says there is more)
    fn signs(w: &gtk4::Widget) -> (bool, bool) {
        let mut all = (w.is::<gtk4::Scrollbar>() && w.is_mapped() && !w.has_css_class("overlay-indicator"), w.has_css_class("oobe-more") && w.is_mapped());
        let mut child = w.first_child();
        while let Some(c) = child {
            let one = signs(&c);
            all = (all.0 || one.0, all.1 || one.1);
            child = c.next_sibling();
        }
        all
    }

    /// A window on "Where to install" and a stand-in backend that plans the disk and the way it is asked for.
    fn where_page(name: &str) -> (Rc<App>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("nizho-pick-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = r#"d=$3; m=$5
case $d in /dev/a) n=Alpha; s=500000000000;; *) n=Beta; s=250000000000;; esac
printf '{"mode":"%s","disk":{"path":"%s","model":"%s","size_bytes":%s},"encrypt":true,"rows":[],"entry_label":"Nizho","warnings":[],"review":["x"]}\n' "$m" "$d" "$n" "$s"
"#;
        std::fs::write(dir.join("plan.sh"), script).unwrap();
        std::env::set_var("NIZHO_INSTALL_BACKEND", format!("/bin/sh {}", dir.join("plan.sh").display()));
        std::env::set_var("NIZHO_INSTALL_POWER", "mains");
        std::env::set_var("NIZHO_INSTALL_SIZE", "1280x800");
        let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(gio::Cancellable::NONE).expect("GTK display");
        let a = App::build(&app);
        a.show(2, false);
        (a, dir)
    }

    /// Disk "a" (Alpha, 500 GB) or "b" (Beta, 250 GB) and the ways to install on it.
    fn offered(letter: &str, windows: bool, beside: bool) -> (Disk, Vec<Choice>) {
        let (model, size) = if letter == "a" { ("Alpha", 500_000_000_000u64) } else { ("Beta", 250_000_000_000) };
        let disk: Disk =
            serde_json::from_str(&format!(r#"{{"path":"/dev/{letter}","model":"{model}","size_bytes":{size},"has_windows":{windows},"partitions":[{{"type":"x"}}]}}"#)).unwrap();
        let plan = |mode: &str, made: u64| -> Said<Plan> {
            Said::Ok(
                serde_json::from_str(&format!(
                    r#"{{"mode":"{mode}","disk":{{"path":"/dev/{letter}","model":"{model}","size_bytes":{size}}},"encrypt":true,"rows":[{{"offset":1048576,"raw_size":{made},"activity":"create"}}],"entry_label":"Nizho","warnings":[],"review":[]}}"#
                ))
                .unwrap(),
            )
        };
        let no = Said::Refused("no".into());
        let choices = backend::choices(&disk, &if beside { plan("free", size / 4) } else { no.clone() }, &no, &plan("erase", size - (2 << 20)));
        (disk, choices)
    }

    fn fill(a: &Rc<App>, disks: Vec<(Disk, Vec<Choice>)>) {
        let (d, c): (Vec<Disk>, Vec<Vec<Choice>>) = disks.into_iter().unzip();
        a.fill_choices(Ok((d, c.concat())));
        run(200, || false);
    }

    /// The cards of the page with the choice each stands for, in the order they are drawn.
    fn drawn(a: &Rc<App>) -> Vec<(usize, gtk4::ToggleButton)> {
        // A folded expander keeps its cards out of the page: they are counted all the same.
        fn all(w: &gtk4::Widget, out: &mut Vec<gtk4::ToggleButton>) {
            if let Some(b) = w.downcast_ref::<gtk4::ToggleButton>().filter(|b| b.has_css_class("ai-card")) {
                return out.push(b.clone());
            }
            std::iter::successors(w.first_child(), |c| c.next_sibling()).for_each(|c| all(&c, out));
            if let Some(inside) = w.downcast_ref::<gtk4::Expander>().filter(|e| !e.is_expanded()).and_then(|e| e.child()) {
                all(&inside, out);
            }
        }
        let mut found = vec![];
        all(a.where_body.upcast_ref(), &mut found);
        let st = a.st.borrow();
        let which: Vec<usize> = st.choices.iter().enumerate().filter(|(_, c)| c.refused.is_none()).map(|(i, _)| i).collect();
        assert_eq!(which.len(), found.len(), "a card for every way that can be picked");
        which.into_iter().zip(found).collect()
    }

    /// The card for this way to install on this disk.
    fn card(a: &Rc<App>, disk: &str, mode: &str) -> gtk4::ToggleButton {
        let at = a.st.borrow().choices.iter().position(|c| c.disk == disk && c.mode == mode && c.refused.is_none()).expect("offered");
        drawn(a).into_iter().find(|(i, _)| *i == at).unwrap().1
    }

    fn fold(a: &Rc<App>) -> gtk4::Expander {
        fn expander(w: &gtk4::Widget) -> Option<gtk4::Expander> {
            w.downcast_ref::<gtk4::Expander>().filter(|e| e.has_css_class("ai-erase")).cloned().or_else(|| std::iter::successors(w.first_child(), |c| c.next_sibling()).find_map(|c| expander(&c)))
        }
        expander(a.where_body.upcast_ref()).expect("Or erase a disk")
    }

    fn until_page(a: &Rc<App>, name: &str) {
        assert!(run(3000, || a.pages.visible_child_name().as_deref() == Some(name)), "the page {name} never came");
        run(100, || false);
    }

    /// What the page shows and what the installer would use must be one thing: the card that looks
    /// chosen, `picked`, the drawing, the disk of the review and the disk of the last question.
    /// Returns (disk, way) of what is chosen.
    fn agree(a: &Rc<App>, when: &str) -> Option<(String, &'static str)> {
        run(100, || false);
        let pressed: Vec<(usize, bool)> = drawn(a).iter().filter(|(_, b)| b.is_active()).map(|(i, b)| (*i, b.is_mapped())).collect();
        assert!(pressed.len() <= 1, "{when}: {} cards look chosen", pressed.len());
        assert!(pressed.iter().all(|p| p.1), "{when}: a card that is folded away is still pressed");
        let picked = a.st.borrow().picked;
        assert_eq!(picked, pressed.first().map(|p| p.0), "{when}: the choice that is used is not the card that looks chosen");
        let side = a.where_side.borrow().clone();
        let Some(i) = picked else {
            assert!(!a.st.borrow().key_ticked, "{when}: a tick without a choice");
            assert!(side.first_child().is_none(), "{when}: a disk is drawn although nothing is chosen");
            assert!(a.room_page.get() || !a.next.is_sensitive(), "{when}: Continue is on although nothing is chosen");
            assert_eq!(a.next.label().as_deref(), Some(if a.room_page.get() { "Restart the computer" } else { "Continue" }), "{when}");
            return None;
        };
        let c = a.st.borrow().choices[i].clone();
        let plan = c.plan.clone().unwrap();
        if !a.room_page.get() {
            let v = screens::disk_view(&plan);
            assert!(shown(&side, &v.keeps).is_some() && shown(&side, &v.uses).is_some(), "{when}: the drawing is not of {} {}", c.mode, c.disk);
        }
        // On through the passphrase to the review and the last question, then back.
        assert!(a.next.is_sensitive(), "{when}: Continue is off");
        a.next.emit_clicked();
        until_page(a, "encrypt");
        a.pass.set_text("a test passphrase");
        a.again.set_text("a test passphrase");
        a.next.emit_clicked();
        until_page(a, "review");
        assert!(run(5000, || a.st.borrow().plan.is_some()), "{when}: no plan came");
        let p = a.st.borrow().plan.clone().unwrap();
        assert_eq!((p.disk.path.as_str(), p.mode.as_str()), (c.disk.as_str(), c.mode), "{when}: the review is of another choice");
        assert!(shown(&a.review_body, &format!("{} · {}", backend::gb(p.disk.size_bytes), c.disk)).is_some(), "{when}: the review names another disk");
        assert_eq!(a.next.label().as_deref(), Some(if c.mode == "erase" { "Erase and install" } else { "Install Nizho" }), "{when}");
        if c.mode == "erase" {
            a.next.emit_clicked();
            run(300, || false);
            let asked = a.window.visible_dialog().and_downcast::<adw::AlertDialog>().expect("the last question");
            assert_eq!(asked.heading().as_deref(), Some(format!("Erase {} ({})?", plan.disk.name(), backend::gb(plan.disk.size_bytes)).as_str()), "{when}");
            assert!(asked.body().contains(&format!("Everything on {} is deleted", c.disk)), "{when}: {}", asked.body());
            asked.force_close();
            run(300, || false);
            assert!(!a.st.borrow().installing, "{when}");
        }
        a.back.emit_clicked();
        until_page(a, "encrypt");
        a.back.emit_clicked();
        until_page(a, "where");
        assert_eq!(a.st.borrow().picked, picked, "{when}: going back changed the choice");
        Some((c.disk, c.mode))
    }

    fn finish(a: Rc<App>, dir: std::path::PathBuf) {
        a.window.destroy();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn pressing_the_erase_card_twice_keeps_what_is_shown_and_what_is_used_the_same() {
        let (a, dir) = where_page("twice");
        fill(&a, vec![offered("a", true, true)]);
        assert_eq!(agree(&a, "at first"), Some(("/dev/a".into(), "free")));
        fold(&a).activate();
        card(&a, "/dev/a", "erase").emit_clicked();
        assert_eq!(agree(&a, "erase pressed"), Some(("/dev/a".into(), "erase")));
        card(&a, "/dev/a", "erase").emit_clicked();
        agree(&a, "erase pressed again");
        finish(a, dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn erase_and_then_next_to_windows_leaves_one_card_chosen() {
        let (a, dir) = where_page("then");
        fill(&a, vec![offered("a", true, true), offered("b", false, false)]);
        fold(&a).activate();
        card(&a, "/dev/b", "erase").emit_clicked();
        assert_eq!(agree(&a, "erase Beta"), Some(("/dev/b".into(), "erase")));
        card(&a, "/dev/a", "free").emit_clicked();
        assert_eq!(agree(&a, "next to Windows"), Some(("/dev/a".into(), "free")));
        card(&a, "/dev/a", "erase").emit_clicked();
        assert_eq!(agree(&a, "erase Alpha"), Some(("/dev/a".into(), "erase")));
        finish(a, dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn folding_the_erase_cards_unpicks_and_they_stay_one_group() {
        let (a, dir) = where_page("fold");
        fill(&a, vec![offered("a", false, false), offered("b", false, false)]);
        assert_eq!(agree(&a, "at first"), None);
        card(&a, "/dev/b", "erase").emit_clicked();
        assert_eq!(agree(&a, "Beta"), Some(("/dev/b".into(), "erase")));
        fold(&a).activate();
        assert!(!fold(&a).is_expanded());
        assert_eq!(agree(&a, "folded"), None);
        fold(&a).activate();
        assert_eq!(agree(&a, "opened again"), None);
        card(&a, "/dev/a", "erase").emit_clicked();
        assert_eq!(agree(&a, "Alpha"), Some(("/dev/a".into(), "erase")));
        card(&a, "/dev/b", "erase").emit_clicked();
        assert_eq!(agree(&a, "Beta after Alpha"), Some(("/dev/b".into(), "erase")));
        card(&a, "/dev/b", "erase").emit_clicked();
        agree(&a, "Beta again");
        // The same on the make-room page, where a folded choice gives the button back to "Restart the computer".
        let full: Disk = serde_json::from_str(
            r#"{"path":"/dev/a","model":"Alpha","size_bytes":500000000000,"has_windows":true,"partitions":[{"type":"x"}],"esps":[{"node":"/dev/a1","has_windows_boot":true}],"room":{"min_gb":40,"shrink_mb":42000,"after_gb":41}}"#,
        )
        .unwrap();
        let (_, erase_a) = offered("a", true, false);
        fill(&a, vec![(full, erase_a), offered("b", false, false)]);
        assert!(a.room_page.get());
        assert_eq!(agree(&a, "make room"), None);
        fold(&a).activate();
        card(&a, "/dev/a", "erase").emit_clicked();
        card(&a, "/dev/b", "erase").emit_clicked();
        assert_eq!(agree(&a, "make room, Beta"), Some(("/dev/b".into(), "erase")));
        card(&a, "/dev/b", "erase").emit_clicked();
        agree(&a, "make room, Beta again");
        fold(&a).activate();
        assert_eq!(agree(&a, "make room, folded"), None);
        fold(&a).activate();
        card(&a, "/dev/a", "erase").emit_clicked();
        card(&a, "/dev/a", "erase").emit_clicked();
        agree(&a, "make room, Alpha twice after folding");
        finish(a, dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_disk_that_goes_or_comes_leaves_nothing_chosen_that_is_not_shown() {
        let (a, dir) = where_page("gone");
        fill(&a, vec![offered("a", true, true), offered("b", false, false)]);
        assert_eq!(agree(&a, "at first"), Some(("/dev/a".into(), "free")));
        // The disk with Windows is gone when the disks are read again: nothing may stay chosen.
        fill(&a, vec![offered("b", false, false)]);
        assert_eq!(agree(&a, "Alpha gone"), None);
        card(&a, "/dev/b", "erase").emit_clicked();
        assert_eq!(agree(&a, "Beta"), Some(("/dev/b".into(), "erase")));
        // A disk comes: the cards are numbered anew, and erasing is never picked for the person.
        fill(&a, vec![offered("a", false, false), offered("b", false, false)]);
        assert_eq!(agree(&a, "Alpha came"), None);
        card(&a, "/dev/b", "erase").emit_clicked();
        assert_eq!(agree(&a, "Beta again"), Some(("/dev/b".into(), "erase")));
        fill(&a, vec![offered("a", false, false)]);
        assert_eq!(agree(&a, "Beta gone"), None);
        finish(a, dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn an_older_reading_of_the_disks_never_replaces_a_newer_one() {
        let (a, dir) = where_page("late");
        // The first reading answers late and still has both disks; the second answers at once, Alpha is gone.
        let script = format!(
            r#"case $1 in
probe) if [ -e {0}/asked ]; then echo '[{{"path":"/dev/b","model":"Beta","size_bytes":250000000000,"partitions":[{{"type":"x"}}]}}]'
  else : > {0}/asked; sleep 2; echo '[{{"path":"/dev/a","model":"Alpha","size_bytes":500000000000,"partitions":[{{"type":"x"}}]}},{{"path":"/dev/b","model":"Beta","size_bytes":250000000000,"partitions":[{{"type":"x"}}]}}]'; fi;;
plan) case $5 in erase) . {0}/plan.sh;; *) echo '{{"event":"refused","message":"no"}}'; exit 3;; esac;;
esac
"#,
            dir.display()
        );
        std::fs::write(dir.join("both.sh"), script).unwrap();
        std::env::set_var("NIZHO_INSTALL_BACKEND", format!("/bin/sh {}", dir.join("both.sh").display()));
        let paths = |a: &Rc<App>| a.st.borrow().disks.iter().map(|d| d.path.clone()).collect::<Vec<_>>();
        a.load_choices();
        assert!(run(1500, || dir.join("asked").exists()), "the first reading never began");
        a.load_choices();
        assert!(run(1500, || paths(&a) == ["/dev/b"]), "the second reading never came: {:?}", paths(&a));
        // Long enough for the late answer of the first reading.
        run(3000, || false);
        assert_eq!(paths(&a), ["/dev/b"], "the older reading replaced the newer one");
        assert_eq!(drawn(&a).len(), 1);
        card(&a, "/dev/b", "erase").emit_clicked();
        assert_eq!(agree(&a, "Beta"), Some(("/dev/b".into(), "erase")));
        finish(a, dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_lock_that_could_not_be_read_still_says_where_the_key_is() {
        let (a, dir) = where_page("unread");
        let (disk, mut choices) = offered("a", true, true);
        choices[0].plan.as_mut().unwrap().lock = Lock::Unread;
        fill(&a, vec![(disk, choices)]);
        assert_eq!(a.st.borrow().picked, Some(0));
        assert!(shown(&a.where_body, screens::LOCK_UNREAD).is_some());
        assert!(shown(&a.where_body, screens::key_at(Lock::Unread).unwrap()).is_some(), "where the key is, is not said");
        // Nothing to tick: Nizho does not know that there is a key.
        assert!(a.next.is_sensitive() && !a.note.is_visible());
        finish(a, dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn erasing_from_the_make_room_page_still_shows_the_bitlocker_tick() {
        std::env::set_var("NIZHO_INSTALL_BACKEND", "/usr/bin/false");
        std::env::set_var("NIZHO_INSTALL_SIZE", "1280x800");
        let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(gio::Cancellable::NONE).expect("GTK display");
        let a = App::build(&app);
        a.show(2, false);
        // Windows fills this disk; another disk's Windows is locked, and it stays when this one is erased.
        let disk: Disk = serde_json::from_str(
            r#"{"path":"/dev/x","size_bytes":500000000000,"has_windows":true,"partitions":[{"type":"x"}],"room":{"min_gb":40,"shrink_mb":42000,"after_gb":41}}"#,
        )
        .unwrap();
        let plan: Plan = serde_json::from_str(
            r#"{"mode":"erase","disk":{"path":"/dev/x","size_bytes":500000000000},"encrypt":true,"rows":[],"entry_label":"Nizho","warnings":[],"review":[],"lock":"yes"}"#,
        )
        .unwrap();
        let choices = backend::choices(&disk, &Said::Refused("full".into()), &Said::Refused("full".into()), &Said::Ok(plan));
        a.fill_choices(Ok((vec![disk], choices)));
        assert!(a.room_page.get() && a.next.is_sensitive());
        let mut found = vec![];
        fn expander(w: &gtk4::Widget) -> Option<gtk4::Expander> {
            w.downcast_ref::<gtk4::Expander>().cloned().or_else(|| std::iter::successors(w.first_child(), |c| c.next_sibling()).find_map(|c| expander(&c)))
        }
        expander(a.where_body.upcast_ref()).expect("Or erase a disk").set_expanded(true);
        run(300, || false);
        cards(a.where_body.upcast_ref(), &mut found);
        found[0].set_active(true);
        run(300, || false);
        fn tick(w: &gtk4::Widget) -> Option<gtk4::CheckButton> {
            w.downcast_ref::<gtk4::CheckButton>().cloned().or_else(|| std::iter::successors(w.first_child(), |c| c.next_sibling()).find_map(|c| tick(&c)))
        }
        let tick = tick(a.where_body.upcast_ref()).expect("the tick Continue waits for");
        assert!(tick.is_mapped() && !a.next.is_sensitive());
        tick.set_active(true);
        assert!(a.next.is_sensitive());
        a.window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_window_started_during_an_install_follows_it_and_shows_its_end() {
        let dir = std::env::temp_dir().join(format!("nizho-follow-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = ["cbdefghi"; 8].join("-");
        // The backend as another window left it: it copies until the file `end` says how it ended.
        let script = format!(
            r#"cd {0}; echo "$1" >> asked
case $1 in
check) echo '{{"event":"refused","message":"{1}"}}'; exit 3;;
seen) rm -f events;;
follow) [ -e deaf ] && exit 126
  if [ -e hidden ]; then echo '{{"event":"busy"}}'; exit; fi
  [ -e events ] || {{ echo '{{"event":"none"}}'; exit; }}
  echo '{{"event":"plan","plan":{{"mode":"erase","disk":{{"path":"/dev/b","size_bytes":5}},"encrypt":true,"tpm":true,"rows":[],"entry_label":"Nizho","warnings":[],"review":[]}}}}'
  echo '{{"event":"awake","held":true}}'
  for s in check partition keys; do echo '{{"event":"step","step":"'$s'"}}'; done
  echo '{{"event":"recovery_key","key":"{2}"}}'; echo '{{"event":"step","step":"install"}}'; echo "copying layers" >&2
  while [ ! -e end ]; do sleep 0.05; done; cat end;;
esac
"#,
            dir.display(), backend::BUSY, key
        );
        std::fs::write(dir.join("follow.sh"), script).unwrap();
        std::env::set_var("NIZHO_INSTALL_BACKEND", format!("/bin/sh {}", dir.join("follow.sh").display()));
        std::env::set_var("NIZHO_INSTALL_EVENTS", dir.join("events"));
        std::env::set_var("NIZHO_INSTALL_POWER", "mains");
        std::env::set_var("NIZHO_INSTALL_SIZE", "1280x800");
        let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(gio::Cancellable::NONE).expect("GTK display");
        fn texts(w: &gtk4::Widget, out: &mut Vec<String>) {
            if let Some(l) = w.downcast_ref::<gtk4::Label>() {
                out.push(l.text().into());
            }
            std::iter::successors(w.first_child(), |c| c.next_sibling()).for_each(|c| texts(&c, out));
        }
        let words = |a: &Rc<App>| { let mut v = vec![]; texts(a.pages.visible_child().unwrap().upcast_ref(), &mut v); v.join("\n") };
        let page = |a: &Rc<App>, name: &str| {
            assert!(run(4000, || a.pages.visible_child_name().as_deref() == Some(name)), "the page {name} never came: {}", words(a));
            run(200, || false);
        };
        let tick = |a: &Rc<App>| {
            fn boxes(w: &gtk4::Widget) -> Option<gtk4::CheckButton> {
                w.downcast_ref::<gtk4::CheckButton>().cloned().or_else(|| std::iter::successors(w.first_child(), |c| c.next_sibling()).find_map(|c| boxes(&c)))
            }
            boxes(a.pages.visible_child().unwrap().upcast_ref()).expect("the recovery key's box").set_active(true);
        };
        let half = format!("{}-", ["cbdefghi"; 4].join("-"));

        // An ordinary start; the install begins elsewhere before this window reads the laptop.
        let a = App::build(&app);
        page(&a, "welcome");
        std::fs::write(dir.join("events"), "").unwrap();
        a.next.emit_clicked();
        page(&a, "installing");
        a.window.destroy();

        // The window is started again during the install: no first page, nothing to restart or choose.
        let a = App::build(&app);
        page(&a, "installing");
        assert!(run(3000, || a.st.borrow().last_step.as_deref() == Some("install")));
        assert!(a.install_sub.text().starts_with(&format!("{} Copying takes longest", backend::BUSY)), "{}", a.install_sub.text());
        assert!(!a.next.is_visible() && !a.back.is_visible(), "a button beside a running install");
        assert!(run(1000, || a.log_lbl.text().contains("copying layers")));
        assert!(a.step_rows.iter().all(|r| r.time.text().is_empty()), "a time that nobody measured");
        a.window.close();
        run(200, || false);
        assert!(a.window.is_visible(), "the window can't be closed during an install");
        std::fs::write(dir.join("end"), format!(r#"{{"event":"done","result":{{"kept_unchanged":true,"windows_boot_files_unchanged":null,"boot_entry":"Boot0001 Nizho","recovery_key":"{key}"}}}}"#)).unwrap();
        page(&a, "done");
        assert!(words(&a).contains(&half) && !a.next.is_sensitive(), "{}", words(&a));
        a.window.destroy();

        // Nobody ticked the box: the next window shows the key again.
        let a = App::build(&app);
        page(&a, "done");
        assert!(words(&a).contains(&half));
        tick(&a);
        assert!(a.next.is_sensitive() && dir.join("events").exists());
        a.window.destroy();

        // The computer's start list did not take Nizho: it is installed, and the page says what to do.
        std::fs::write(dir.join("end"), r#"{"event":"done","result":{"kept_unchanged":true,"boot_entry":null,"start_note":"Pick the disk."}}"#).unwrap();
        let a = App::build(&app);
        page(&a, "done");
        assert!(words(&a).contains("Pick the disk.") && !words(&a).contains("is in place"), "{}", words(&a));
        a.window.destroy();

        // An install that failed: its message, and after that it is forgotten. Its key opens a disk that is erased again.
        std::fs::write(dir.join("end"), r#"{"event":"error","message":"The installer stopped without a result."}"#).unwrap();
        let a = App::build(&app);
        page(&a, "failed");
        let said = words(&a);
        assert!(said.contains("treat what was on it as gone") && !said.contains("Nothing was written"), "{said}");
        a.next.emit_clicked();
        page(&a, "welcome");
        assert!(!dir.join("events").exists(), "the key is still there");
        a.window.destroy();

        // The backend can't be asked, for example without the password: no claim about any disk, and a way to ask again.
        std::fs::write(dir.join("events"), "").unwrap();
        std::fs::write(dir.join("deaf"), "").unwrap();
        let a = App::build(&app);
        assert!(run(3000, || a.next.is_visible() && a.next.label().as_deref() == Some("Try again")), "{}", words(&a));
        assert!(a.name() == "installing" && a.install_sub.text().starts_with("An install may still be running"));
        std::fs::write(dir.join("hidden"), "").unwrap();
        std::fs::remove_file(dir.join("deaf")).unwrap();
        a.next.emit_clicked();
        assert!(run(3000, || a.install_sub.text() == format!("{} What it does now can't be shown.", backend::BUSY)), "{}", words(&a));
        a.window.destroy();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_window_that_is_started_again_never_uses_a_plan_file_twice() {
        let (first, second) = (new_run(), new_run());
        assert_ne!(plan_file(&first, 1), plan_file(&second, 1));
        assert!(plan_file(&first, 1).starts_with("/run/nizho-install/plan-") && plan_file(&first, 1) != plan_file(&first, 2));
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_late_plan_for_another_disk_is_not_the_one_that_is_installed() {
        let dir = std::env::temp_dir().join(format!("nizho-late-plan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The plan for Alpha answers after 6 s, the one for Beta at once. Each is saved under the name
        // --out gives it, in the test's folder; apply only notes what it was given and stops.
        let script = format!(
            r#"case $1 in
plan) d=$3; m=$5; while [ $# -gt 1 ]; do [ "$1" = --out ] && out=$2; shift; done
  case $d in /dev/a) n=Alpha; s=500000000000; sleep 6;; *) n=Beta; s=250000000000;; esac
  printf '{{"mode":"%s","disk":{{"path":"%s","model":"%s","serial":"%s-1","size_bytes":%s}},"encrypt":true,"rows":[],"entry_label":"Nizho","warnings":[],"review":["x"]}}\n' "$m" "$d" "$n" "$n" "$s" | tee "{0}/${{out##*/}}";;
apply) echo "$@" > {0}/applied; cat "{0}/${{3##*/}}" > {0}/applied-plan; echo '{{"event":"error","message":"stopped by the test"}}'; exit 1;;
esac
"#,
            dir.display()
        );
        std::fs::write(dir.join("late.sh"), script).unwrap();
        std::env::set_var("NIZHO_INSTALL_BACKEND", format!("/bin/sh {}", dir.join("late.sh").display()));
        std::env::set_var("NIZHO_INSTALL_POWER", "mains");
        std::env::set_var("NIZHO_INSTALL_SIZE", "1280x800");
        let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(gio::Cancellable::NONE).expect("GTK display");
        let a = App::build(&app);
        a.show(2, false);
        // Two disks that can only be erased.
        let offered = |letter: &str, model: &str, size: u64| -> (Disk, Vec<Choice>) {
            let disk = format!(r#"{{"path":"/dev/{letter}","model":"{model}","size_bytes":{size},"partitions":[{{"type":"x"}}]}}"#);
            let plan = format!(r#"{{"mode":"erase","disk":{disk},"encrypt":true,"rows":[],"entry_label":"Nizho","warnings":[],"review":[]}}"#);
            let disk: Disk = serde_json::from_str(&disk).unwrap();
            let no = Said::Refused("no".into());
            let choices = backend::choices(&disk, &no, &no, &Said::Ok(serde_json::from_str(&plan).unwrap()));
            (disk, choices)
        };
        let ((alpha, erase_alpha), (beta, erase_beta)) = (offered("a", "Alpha", 500_000_000_000), offered("b", "Beta", 250_000_000_000));
        a.fill_choices(Ok((vec![alpha, beta], [erase_alpha, erase_beta].concat())));
        fn all<T: IsA<gtk4::Widget>>(w: &gtk4::Widget, out: &mut Vec<T>) {
            if let Some(b) = w.downcast_ref::<T>() {
                out.push(b.clone());
            }
            std::iter::successors(w.first_child(), |c| c.next_sibling()).for_each(|c| all(&c, out));
        }
        let card = |n: usize| {
            let mut found: Vec<gtk4::ToggleButton> = vec![];
            all(a.where_body.upcast_ref(), &mut found);
            found.retain(|b| b.has_css_class("ai-card"));
            assert_eq!(found.len(), 2, "one card for each disk");
            found[n].clone()
        };
        let page = |name: &str| {
            assert!(run(3000, || a.pages.visible_child_name().as_deref() == Some(name)), "the page {name} never came");
            run(100, || false);
        };
        let on = || {
            a.next.emit_clicked();
            page("encrypt");
            a.pass.set_text("a test passphrase");
            a.again.set_text("a test passphrase");
            a.next.emit_clicked();
            page("review");
        };
        // Erase Alpha, on to the review (its plan is slow), back, erase Beta, on to the review.
        run(200, || false);
        card(0).emit_clicked();
        on();
        a.back.emit_clicked();
        page("encrypt");
        a.back.emit_clicked();
        page("where");
        card(1).emit_clicked();
        on();
        assert!(run(3000, || a.st.borrow().plan.is_some()), "no plan for Beta");
        a.next.emit_clicked();
        run(300, || false);
        let asked = a.window.visible_dialog().and_downcast::<adw::AlertDialog>().expect("the last question");
        assert_eq!(asked.heading().as_deref(), Some("Erase Beta (232.8 GB)?"));
        // The question stays open until the late plan for Alpha has come.
        run(7000, || false);
        assert_eq!(a.st.borrow().plan.as_ref().map(|p| p.disk.path.clone()).as_deref(), Some("/dev/b"), "the late plan took the review's place");
        let mut buttons: Vec<gtk4::Button> = vec![];
        all(asked.upcast_ref(), &mut buttons);
        buttons.iter().find(|b| b.label().as_deref() == Some("Erase and install")).expect("the red button").emit_clicked();
        assert!(run(5000, || dir.join("applied-plan").exists()), "apply never ran");
        run(300, || false);
        let (given, plan) = (std::fs::read_to_string(dir.join("applied")).unwrap(), std::fs::read_to_string(dir.join("applied-plan")).unwrap());
        assert!(plan.contains(r#""path":"/dev/b""#), "the plan that was run is not the confirmed one: {plan}");
        assert!(given.starts_with(&format!("apply --plan {} ", plan_file(&a.run, 2))), "not this run's file: {given}");
        let b = App::build(&app);
        assert_ne!(plan_file(&a.run, 1), plan_file(&b.run, 1), "the window started again uses the file names again");
        b.window.destroy();
        assert!(given.contains("--disk /dev/b --size 250000000000 --serial Beta-1 --mode erase --encrypt yes"), "apply was not told what was confirmed: {given}");
        a.window.destroy();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_page_shows_that_there_is_more_to_read() {
        adw::init().expect("GTK display");
        for (tall, long) in [(100, false), (900, true)] {
            let body = gtk4::Box::builder().height_request(tall).build();
            let page = page("Title", &label("Words", "oobe-sub"), &body);
            let window = gtk4::Window::builder().default_width(600).default_height(400).child(&page).build();
            window.present();
            run(300, || false);
            assert_eq!(signs(page.upcast_ref()), (long, long), "{tall}");
            // At the end there is no more below, and the bar still says that there is something above.
            let at = body.ancestor(gtk4::ScrolledWindow::static_type()).and_downcast::<gtk4::ScrolledWindow>().unwrap().vadjustment();
            at.set_value(at.upper());
            run(300, || false);
            assert_eq!(signs(page.upcast_ref()), (long, false), "{tall}");
            window.destroy();
        }
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn another_keyboard_starts_the_window_again_and_the_pin_follows_it() {
        let dir = std::env::temp_dir().join(format!("nizho-keyboard-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (list, file) = (dir.join("keyboards.tsv"), dir.join("asked"));
        std::fs::write(&list, "us\tus\t\tEnglish (US)\t<>\t\nfr\tfr\t\tFrench\t\"'^`\tshift\n").unwrap();
        std::env::set_var("NIZHO_KEYBOARDS", &list);
        std::env::set_var("NIZHO_INSTALL_KEYBOARD_FILE", &file);
        std::env::set_var("NIZHO_INSTALL_BACKEND", "/usr/bin/false");
        std::env::set_var("NIZHO_INSTALL_SIZE", "1280x800");
        let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(gio::Cancellable::NONE).expect("GTK display");
        let start = || { let a = App::build(&app); run(300, || false); a };

        // The first start, with a US keyboard. French is chosen: its name is left behind and the window closes.
        let a = start();
        a.st.borrow_mut().keyboard = backend::keyboards()[1].clone();
        a.forward();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "fr");
        assert!(run(2000, || !a.window.is_visible()) && a.name() == "welcome");

        // Started again by the login script, which now types French: the next page, once.
        std::env::set_var("NIZHO_KEYBOARD", "fr");
        let a = start();
        assert_eq!((a.name(), a.st.borrow().keyboard.keymap.as_str()), ("check", "fr"));
        assert!(!file.exists());
        a.st.borrow_mut().encrypt = true;
        a.show(3, false);
        // The disk password, typed with the French keyboard as at the start of the computer.
        assert!(a.enc_note.text().ends_with("hold Shift for digits."));
        for (typed, ok) in [("zebre wagon mardi", true), ("zèbre wagon mardi", false), ("wagon d'or", false), ("48159273", true)] {
            a.pass.set_text(typed);
            a.again.set_text(typed);
            assert_eq!(a.next.is_sensitive(), ok, "{typed}: {}", a.enc_note.text());
        }
        // The PIN.
        a.st.borrow_mut().chip = Some(String::new());
        a.refresh();
        a.use_pin.set_active(true);
        assert!(a.enc_note.text().ends_with("hold Shift for digits."));
        for (typed, ok) in [("é\"'(-é", false), ("123456", true), ("12345'", false)] {
            a.pass.set_text(typed);
            a.again.set_text(typed);
            assert_eq!(a.next.is_sensitive(), ok, "{typed}: {}", a.enc_note.text());
        }
        a.window.destroy();

        // The script could not set it: said on the first page, and no loop.
        std::fs::write(&file, "fr").unwrap();
        std::env::set_var("NIZHO_KEYBOARD", "us");
        let a = start();
        assert!(a.name() == "welcome" && a.err.is_visible() && !file.exists());
        a.window.destroy();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "requires a display; run with xvfb-run and --ignored"]
    fn the_disk_password_comes_first_and_a_pin_needs_a_chip_that_works() {
        let dir = std::env::temp_dir().join(format!("nizho-chip-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("chip.sh"), format!("[ \"$1\" = chip ] || exit 1\nwhile ! cat {}; do sleep 0.05; done\n", dir.join("says").display())).unwrap();
        std::env::set_var("NIZHO_INSTALL_BACKEND", format!("/bin/sh {}", dir.join("chip.sh").display()));
        std::env::set_var("NIZHO_INSTALL_SIZE", "1280x800");
        let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(gio::Cancellable::NONE).expect("GTK display");
        for (says, why) in [
            (r#"{"works":true,"why":null}"#, None),
            (r#"{"works":false,"why":"This computer's chip refuses every PIN now."}"#, Some("A PIN is not possible here. This computer's chip refuses every PIN now.")),
            ("no answer", Some("A PIN is not possible here. This computer's chip could not be tried out.")),
        ] {
            let _ = std::fs::remove_file(dir.join("says"));
            let a = App::build(&app);
            a.st.borrow_mut().keyboard = backend::Keyboard { keymap: "us".into(), name: "English (US)".into(), unsafe_signs: "<>".into(), shift_digits: false };
            std::env::set_var("NIZHO_KEYBOARD", "us");
            a.run_check();
            a.show(3, false);
            let field = || a.pass.property::<String>("placeholder-text");
            // The chip has not answered yet: the disk password can be typed already.
            assert_eq!((field().as_str(), a.use_pin.is_active(), a.use_pin.is_sensitive()), ("Disk password", false, false));
            assert!(shown(&a.window, "Trying out whether this computer's chip can hold a PIN…").is_some());
            assert!(a.enc_note.text().starts_with("At least 8 characters, because"), "the reason stands there before anything is typed");
            let ready = |text: &str| {
                a.pass.set_text(text);
                a.again.set_text(text);
                (a.next.is_sensitive(), a.enc_note.text().to_string(), a.enc_note.has_css_class("oobe-err"))
            };
            assert!(!ready("password1").0 && a.enc_note.has_css_class("oobe-err"));
            assert_eq!(ready("48159273"), (true, backend::NUMBER_ALONE.into(), false), "a calm line, and it goes on");
            assert!(ready("river lamp cotton").0);
            std::fs::write(dir.join("new"), says).unwrap();
            std::fs::rename(dir.join("new"), dir.join("says")).unwrap();
            assert!(run(3000, || a.st.borrow().chip.is_some()));
            assert_eq!((a.pass.text().as_str(), a.next.is_sensitive()), ("river lamp cotton", true), "the answer changes nothing that was typed");
            assert_eq!(a.use_pin.is_sensitive(), why.is_none());
            match why {
                Some(why) => assert!(shown(&a.window, why).is_some(), "{}", a.pin_note.text()),
                None => {
                    assert!(!a.pin_note.is_visible());
                    a.use_pin.set_active(true);
                    assert_eq!((field().as_str(), a.pass.text().as_str(), a.st.borrow().use_tpm), ("PIN", "", true));
                    assert!(ready("481592").0);
                    a.use_pin.set_active(false);
                    assert_eq!((field().as_str(), a.pass.text().as_str(), a.st.borrow().use_tpm), ("Disk password", "", false));
                }
            }
            a.window.destroy();
        }
        std::fs::remove_dir_all(&dir).unwrap();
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
        assert!(run(WITHIN, || shown(&w, "To do before installing").is_some()));
        a.next.grab_focus();
        assert!(shown(&w, "1 to do · 0 could not be checked · 2 fine").is_some());
        charger(true);
        assert!(run(WITHIN, || shown(&w, "The charger is connected. Battery at 80%.").is_some()), "plugged in on the check, the line stayed");
        assert!(shown(&w, "To do before installing").is_none() && shown(&w, "0 to do · 0 could not be checked · 3 fine").is_some());
        charger(false);
        assert!(run(WITHIN, || shown(&w, "Running on battery. Battery at 80%.").is_some()), "unplugged on the check, no line");
        assert!(shown(&w, "To do before installing").is_some() && shown(&w, "Connect the charger before installing.").is_some());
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
            assert!(run(WITHIN, || shown(&w, "To do before installing").is_none() == on));
            run(200, || false);
            assert_eq!(y("Line 29"), before, "the line being read moved");
        }

        // Review, sharing the box with another warning.
        let plan = |review: usize, warnings: &[&str]| Plan {
            mode: "empty".into(),
            disk: Disk::default(),
            encrypt: false,
            tpm: false,
            lock: Lock::No,
            rows: vec![],
            entry_label: "Nizho".into(),
            esp_node: None,
            warnings: warnings.iter().map(|s| s.to_string()).collect(),
            review: (0..review).map(|i| format!("Creates partition {i}.")).collect(),
            windows_view: String::new(),
            windows_in_menu: false,
            windows_note: None,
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
            // The review was filled by hand: the file such a plan would be in.
            a.st.borrow_mut().plan_file = Some(plan_file(&a.run, 0));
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
