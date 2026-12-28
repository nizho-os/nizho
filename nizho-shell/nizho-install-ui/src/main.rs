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
use nizho_shell_common::motion;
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
/// Under "Installing Nizho", until the backend has said more.
const WAIT: &str = "This takes a few minutes. Keep the computer on until it finishes.";
/// The backend's steps, in order, with what the person reads for each.
const STEPS: &[(&str, &str)] = &[
    ("check", "Checking the disk again"),
    ("partition", "Creating the Nizho partitions"),
    ("keys", "Setting up the disk keys"),
    ("install", "Copying Nizho onto the disk"),
    ("verify", "Checking the result"),
    ("boot-menu", "Adding the start-up entries"),
];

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

fn clear(b: &gtk4::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

/// A page: title, subtitle, body, in a centred column at most 680px wide that scrolls when
/// the screen is short. Same shape as the setup's pages (motion.rs looks for `oobe-page`).
fn page(title: &str, sub: &gtk4::Label, body: &impl IsA<gtk4::Widget>) -> gtk4::ScrolledWindow {
    let col = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    col.add_css_class("oobe-page");
    sub.set_margin_top(sp(14));
    body.as_ref().set_margin_top(sp(36));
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
fn check_line(item: &backend::CheckItem, status: &str) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, sp(14));
    let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    dot.add_css_class("ai-dot");
    dot.add_css_class(match status {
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
    /// The file that holds exactly that plan; `apply` gets this one.
    plan_file: Option<String>,
    /// An install that another window started is on screen.
    following: bool,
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
    /// The number of the last plan that was asked for the review: an answer to an older one is dropped.
    planning: Cell<u32>,
    run: String,
    st: RefCell<St>,
    image: String,
    preview: Option<String>,
    // check
    check_body: gtk4::Box,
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
    /// The line under "Installing Nizho".
    install_sub: gtk4::Label,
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
        wbody.append(&label("Keyboard layout", "ai-section"));
        wbody.append(&keymap);
        wbody.append(&label("You type the disk PIN or passphrase with it, here and each time the computer starts. If you change it, the screen goes dark for a moment.", "oobe-note"));
        let before = gtk4::Box::new(gtk4::Orientation::Vertical, sp(12));
        before.set_margin_top(sp(36));
        before.append(&label("Before you start", "ai-section"));
        before.append(&dot_line("Back up the files you can't lose. Installing changes a disk.", ""));
        before.append(&dot_line(
            "If Windows uses BitLocker, save its recovery key first. Windows may ask for it once after Nizho is installed.",
            "",
        ));
        before.append(&dot_line(
            "Installing next to Windows is new in this Developer Preview. It has been tested in virtual machines and on one laptop. Using a whole disk has not been tried on a laptop.",
            "",
        ));
        if backend::on_battery() {
            before.append(&dot_line("This computer is running on battery. Connect the charger before installing.", "erase"));
        }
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
        let details = gtk4::Expander::new(Some("Details"));
        details.add_css_class("ai-adv");
        details.set_margin_top(sp(20));
        let log_lbl = label("", "ai-log");
        log_lbl.set_selectable(true);
        details.set_child(Some(&log_lbl));
        ibody.append(&details);
        let isub = label(WAIT, "oobe-sub");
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
            planning: Cell::new(0),
            run: new_run(),
            st: RefCell::new(St { keyboard: keyboards[us].clone(), encrypt: true, tpm_chip, use_tpm: tpm_chip, ..Default::default() }),
            image,
            preview,
            check_body,
            where_body,
            pass: pass.clone(),
            again: again.clone(),
            no_encrypt: no_encrypt.clone(),
            use_pass: use_pass.clone(),
            pass_box,
            enc_note,
            enc_sub: esub,
            review_body,
            install_sub: isub,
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
        };
        match (animate, self.pages.visible_child()) {
            (true, Some(old)) => motion::exit(&old, switch),
            _ => switch(),
        }
        self.step_lbl.set_text(&if i < 5 { format!("{} of 5", i + 1) } else { String::new() });
        self.err.set_visible(false);
        self.refresh();
    }

    /// Buttons for the current page and state.
    fn refresh(self: &Rc<Self>) {
        let st = self.st.borrow();
        let name = self.name();
        self.back.set_visible(matches!(name, "check" | "where" | "encrypt" | "review"));
        // "Try again" only when an install could not be heard.
        self.next.set_visible(name != "installing" || !st.installing);
        self.next.remove_css_class("ai-danger");
        let (text, ok) = match name {
            "welcome" => ("Continue", true),
            "check" => ("Continue", !st.checking),
            "where" => ("Continue", st.picked.is_some()),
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
                self.pass.set_property("placeholder-text", if pin { "PIN" } else { "Passphrase" });
                self.use_pass.set_sensitive(st.encrypt);
                self.enc_sub.set_text(if pin {
                    "Nizho keeps your files and settings on an encrypted partition. When the computer starts, its TPM security chip unlocks it after you type this PIN, as long as Secure Boot is set up as it is now. At the end of the install you get a recovery key, for when the chip can't unlock it."
                } else {
                    "Nizho keeps your files and settings on an encrypted partition. They can be read only after this passphrase is typed when the computer starts. At the end of the install you get a recovery key, for when the passphrase is forgotten."
                });
                let typed = !self.pass.text().is_empty() || !self.again.text().is_empty();
                let show_problem = typed && problem.is_some();
                let hint = backend::typing_hint(&st.keyboard, here);
                let note = match (&problem, typed) {
                    (Some(p), true) => p.clone(),
                    _ if !here => format!("At least {} digits.{hint}", if pin { 6 } else { 8 }),
                    _ if pin => format!("At least 6 characters. Digits are quickest to type; letters work too.{hint}"),
                    _ => format!("At least 8 characters. A few unrelated words are easier to type and remember than a short password.{hint}"),
                };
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
            "failed" => ("Start over", !st.key_shown || st.key_saved),
            _ => ("Try again", true),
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
            "where" => self.go("encrypt"),
            "encrypt" => {
                self.go("review");
                self.load_plan();
            }
            "review" => self.confirm_install(),
            "done" => self.restart(),
            "failed" => {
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
        if said == Said::Refused(backend::BUSY.into()) {
            return self.follow();
        }
        match said {
            Said::Ok(r) => {
                let groups = backend::grouped(&r);
                let count = |k: &str| groups.iter().find(|g| g.0 == k).map_or(0, |g| g.2.len());
                let need = match count("action") {
                    1 => "1 needs action".to_string(),
                    n => format!("{n} need action"),
                };
                self.check_body.append(&label(&format!("{need} · {} could not be checked · {} fine", count("unknown"), count("fine")), "ai-disk"));
                for (status, heading, items) in &groups {
                    let g = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
                    g.set_margin_top(sp(14));
                    g.append(&label(heading, "ai-section"));
                    let list = gtk4::ListBox::new();
                    list.add_css_class("ai-list");
                    list.set_selection_mode(gtk4::SelectionMode::None);
                    list.set_show_separators(true);
                    for item in items {
                        list.append(&check_line(item, status));
                    }
                    g.append(&list);
                    self.check_body.append(&g);
                }
            }
            Said::Refused(m) | Said::Failed(m) => {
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
        if self.preview.is_none() && backend::unseen() {
            return self.follow();
        }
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
            self.err.set_visible(true);
        }
    }

    /// Asks the backend for every disk and every way to install on it.
    fn load_choices(self: &Rc<Self>) {
        clear(&self.where_body);
        self.where_body.append(&busy("Reading the disks…"));
        self.st.borrow_mut().picked = None;
        self.refresh();
        let (keymap, image) = (self.st.borrow().keyboard.keymap.clone(), self.image.clone());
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
            Err(m) if m == backend::BUSY => return self.follow(),
            Err(m) => {
                self.where_body.append(&label(&m, "oobe-err"));
                self.where_body.append(&label("Go back and continue to read the disks again.", "oobe-note"));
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
                return;
            }
        };
        // Grouped like a summary people already know from other installers: what happens to
        // the disk, what changes at start-up, and how Nizho is protected.
        let head = gtk4::Box::new(gtk4::Orientation::Vertical, sp(2));
        head.append(&label(&p.disk.name(), "ai-disk"));
        head.append(&label(&format!("{} · {}", backend::gb(p.disk.size_bytes), p.disk.path), "ai-card-disk"));
        self.review_body.append(&head);
        let mut warnings = p.warnings.clone();
        if backend::on_battery() {
            warnings.insert(0, "This computer is running on battery. Connect the charger first. If the computer switches off during the install, Nizho is left half-installed.".into());
        }
        if !warnings.is_empty() {
            self.review_body.append(&warnbox(&warnings));
        }
        let group = |title: &str| {
            let g = gtk4::Box::new(gtk4::Orientation::Vertical, sp(10));
            g.set_margin_top(sp(14));
            g.append(&label(title, "ai-section"));
            g
        };
        let disk = group("Partitions");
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
        if let Some(note) = &p.windows_note {
            start.append(&dot_line(note, if p.windows_in_menu { "create" } else { "" }));
        } else if p.windows_in_menu {
            start.append(&dot_line("Adds Windows to the menu Nizho shows at start-up.", "create"));
        }
        self.review_body.append(&start);
        let security = group("Security");
        if p.encrypt {
            let keyboard = self.st.borrow().keyboard.shown();
            let what = if p.tpm { "PIN" } else { "passphrase" };
            if p.tpm {
                security.append(&dot_line("Encrypted. The TPM chip unlocks it at start-up with the PIN you chose, while Secure Boot stays as it is now.", "create"));
            } else {
                security.append(&dot_line("Encrypted with the passphrase you chose.", "create"));
            }
            security.append(&dot_line("A recovery key is made and shown once, at the end of the install.", "create"));
            security.append(&dot_line(&format!("Keyboard for the {what} at start-up: {keyboard}."), ""));
        } else {
            security.append(&dot_line("Not encrypted.", "erase"));
        }
        self.review_body.append(&security);
        self.st.borrow_mut().plan = Some(p);
        self.refresh();
        if self.preview.is_some() {
            self.auto();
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
        self.install_sub.set_text(WAIT);
        self.listen(|tx| backend::apply(file.into(), sure, passphrase, tx));
    }

    /// Shows an install that this window did not start, from its first step to its end. No page that offers a
    /// restart or another disk is open meanwhile.
    fn follow(self: &Rc<Self>) {
        self.st.borrow_mut().following = true;
        self.install_sub.set_text(backend::BUSY);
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
        start(tx);
        let a = self.clone();
        glib::timeout_add_local(Duration::from_millis(120), move || {
            if let Some((k, t)) = a.st.borrow().step_start {
                a.step_rows[k].time.set_text(&mmss(t.elapsed()));
            }
            while let Ok(e) = rx.try_recv() {
                match e {
                    Event::Step(s) => a.mark_step(&s),
                    Event::Awake(held) => {
                        let before = if a.st.borrow().following { format!("{} ", backend::BUSY) } else { String::new() };
                        a.install_sub.set_text(&format!("{before}{}", backend::while_writing(held)));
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
        {
            let mut st = self.st.borrow_mut();
            st.last_step = Some(shown.to_string());
            // When a step of an install that another window started began is not known: no time beside it.
            if !st.following && st.step_start.map(|(i, _)| i) != Some(k) {
                st.step_start = Some((k, std::time::Instant::now()));
            }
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
        let key = label(&shown, "ai-key");
        key.set_selectable(true);
        kb.append(&key);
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
            if st.following && st.plan.is_none() && r.is_err() {
                // The backend could not be asked, for example because no password was given.
                drop(st);
                return self.not_heard("An install may still be running, or it ended and nobody has seen how. Leave the computer on and try again.");
            }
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
                match o.other_nizho_back {
                    Some(true) => checked.append(&dot_line("The start option of the Nizho on your other disk is back, behind the new one. Both are called Nizho.", "create")),
                    Some(false) => checked.append(&dot_line(
                        "The start option of the Nizho on your other disk could not be put back. That disk is not changed. To start it, try picking that disk in the computer's boot menu.",
                        "",
                    )),
                    None if o.other_nizho_unchecked => checked.append(&dot_line(
                        "Nizho could not check whether a Nizho on another disk still has its start option. Other disks are not changed. If that Nizho is missing from the computer's boot menu, try picking its disk there.",
                        "",
                    )),
                    None => {}
                }
                if let Some(e) = &o.boot_entry {
                    let name = e.split_once(' ').map(|(_, n)| n).unwrap_or(e);
                    checked.append(&dot_line(&format!("The start-up entry “{name}” is in place."), "create"));
                }
                self.done_body.append(&checked);
                {
                    let mut st = self.st.borrow_mut();
                    st.key_shown = o.recovery_key.is_some();
                    st.key_saved = false;
                }
                if let Some(k) = &o.recovery_key {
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
                let note = self.st.borrow().plan.as_ref().and_then(|p| p.windows_note.clone().filter(|_| !p.windows_in_menu));
                if let Some(note) = note {
                    next.append(&dot_line(&note, ""));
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
        a.st.borrow_mut().use_tpm = true;
        a.show(3, false);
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
        assert!(a.install_sub.text().starts_with(&format!("{} This takes a few minutes. You can close the lid", backend::BUSY)), "{}", a.install_sub.text());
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

        // An install that failed: its message and the key, and after that it is forgotten.
        std::fs::write(dir.join("end"), r#"{"event":"error","message":"The installer stopped without a result."}"#).unwrap();
        let a = App::build(&app);
        page(&a, "failed");
        let said = words(&a);
        assert!(said.contains(&half) && said.contains("treat what was on it as gone") && !said.contains("Nothing was written"), "{said}");
        tick(&a);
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
}
