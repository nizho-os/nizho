use adw::prelude::*;
use gtk4::{gdk, gio, glib, pango, Align, Orientation};
use libadwaita as adw;
use nizho_shell_common::{a11y, gestures, theme};
use nizho_wifi::nm::{self, InUse, Nm, Online, Via};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod apps;
mod lookup;
mod tip;

use apps::{len, Reach, Size};

const APP_ID: &str = "org.nizho.welcome";

fn marker_path() -> PathBuf {
    let mut p = glib::user_data_dir();
    p.push("nizho");
    p.push("welcome-shown");
    p
}

/// The argument of the autostart entry that a new account gets from /etc/skel.
const FIRST_LOGIN: &str = "--first-login";

fn mark_shown(p: &Path) {
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(p, "1");
}

/// A start from the menu always opens. The sign-in start opens once per account: it is marked as
/// done as soon as it opens, so closing the window any way at all does not bring it back.
fn should_open(args: &[String], marker: &Path) -> bool {
    if !args.iter().any(|a| a == FIRST_LOGIN) {
        return true;
    }
    if marker.exists() {
        return false;
    }
    mark_shown(marker);
    true
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if !should_open(&args, &marker_path()) {
        return;
    }

    let app = adw::Application::builder().application_id(APP_ID).build();
    nizho_shell_common::app::activate_once(&app, build_ui);
    // --first-login is read above; GApplication would refuse it as unknown.
    std::process::exit(app.run_with_args(&args[..1]).value());
}

const APP_LIBRARY: &str = "nizho-capsule";

/// The picked tile, the tick in dark and the button that is off are the colours of the approved stills.
const CSS: &str = "
.fa-title { font-size: 20px; font-weight: 600; }
.fa-body { font-size: 14px; }
.fa-small { font-size: 13px; }
.fa-tiny { font-size: 12px; }
.fa-bold { font-weight: 600; }
.fa-quiet { color: @text_lo; }
.fa-ok { color: @accent; }
.fa-line { background-color: @border_ui; }
.fa-win button { min-width: 0; min-height: 0; transition: none; }
.fa-win button.fa-tile { padding: 0; border: none; border-radius: 10px; background: none; box-shadow: none; font-weight: 400; color: @text_hi; }
.fa-win button.fa-tile:hover { background-color: @row_hover; }
.fa-win button.fa-tile:checked { background-color: #eceef1; }
.fa-win.fa-dark button.fa-tile:checked { background-color: #32363e; }
.fa-win button.fa-tile:checked .fa-name { font-weight: 600; }
.fa-win button.fa-tile:focus-visible { outline: 2px solid @text_hi; outline-offset: -2px; }
.fa-tick { background-color: @accent; color: #ffffff; border-radius: 999px; }
.fa-dark .fa-tick { color: #10221b; }
.fa-win button.fa-link { padding: 0; border: none; border-radius: 4px; background: none; box-shadow: none; color: @accent; font-weight: 600; }
.fa-win button.fa-pill { padding: 0; border: none; border-radius: 999px; font-weight: 600; font-size: 14px; box-shadow: none; }
.fa-win button.fa-not-now { background: none; color: @text_hi; box-shadow: inset 0 0 0 1px @border_emph; }
.fa-win button.fa-not-now:hover { background-color: @row_hover; }
.fa-win button.fa-go { background-color: @text_hi; color: @bg_base; }
.fa-win button.fa-go:hover { background-color: alpha(@text_hi, 0.85); }
.fa-win button.fa-go:disabled { background-color: #eceef1; color: @text_lo; opacity: 1; filter: none; }
.fa-win.fa-dark button.fa-go:disabled { background-color: #32363e; }
.fa-head windowcontrols { border-spacing: 13px; }
.fa-win .fa-head windowcontrols > button { padding: 0; margin: 0; }
.fa-win.fa-hc .fa-quiet { color: @text_hi; }
.fa-win.fa-hc .fa-line { background-color: @text_hi; }
.fa-win.fa-hc button.fa-tile { box-shadow: inset 0 0 0 1px @text_hi; }
.fa-win.fa-hc button.fa-tile:checked { box-shadow: inset 0 0 0 2px @text_hi; }
.fa-win.fa-hc button.fa-not-now, .fa-win.fa-hc button.fa-go { box-shadow: inset 0 0 0 1px @text_hi; }
";

/// Closes the window that is open, as its own button does; the app ends with its last window.
fn close_all(app: &adw::Application) {
    app.windows().iter().for_each(|w| w.close());
}

fn label(text: &str, classes: &[&str]) -> gtk4::Label {
    let l = gtk4::Label::builder().label(text).xalign(0.0).build();
    for class in classes {
        l.add_css_class(class);
    }
    l
}

/// A text that takes the room it is given and goes on to a second line, and never makes the window wider.
fn wrapping(text: &str, classes: &[&str]) -> gtk4::Label {
    let l = label(text, classes);
    l.set_wrap(true);
    l.set_max_width_chars(1);
    l.set_hexpand(true);
    l
}

fn sign(name: &str, size: i32) -> gtk4::Image {
    gtk4::Image::builder().icon_name(name).pixel_size(size).accessible_role(gtk4::AccessibleRole::Presentation).build()
}

fn row(spacing: i32, height: i32) -> gtk4::Box {
    let b = gtk4::Box::new(Orientation::Horizontal, spacing);
    b.set_height_request(height);
    b
}

fn rule(top: i32) -> gtk4::Box {
    let line = gtk4::Box::builder().height_request(1).margin_top(top).build();
    line.add_css_class("fa-line");
    line
}

fn empty(b: &gtk4::Box) {
    while let Some(child) = b.first_child() {
        b.remove(&child);
    }
}

/// The smallest connected screen, in the units the window is measured in.
fn smallest_screen(display: &gdk::Display) -> (i32, i32) {
    let monitors = display.monitors();
    let sizes: Vec<gdk::Rectangle> = (0..monitors.n_items())
        .filter_map(|i| monitors.item(i).and_downcast::<gdk::Monitor>())
        .map(|m| m.geometry())
        .collect();
    (sizes.iter().map(|g| g.width()).min().unwrap_or(1366), sizes.iter().map(|g| g.height()).min().unwrap_or(768))
}

struct Ui {
    apps: Vec<apps::App>,
    /// The text scale and the window's width, read once when the window opens.
    f: f64,
    width: i32,
    picks: RefCell<apps::Picks>,
    lookup: lookup::Lookup,
    first: gtk4::Box,
    second: gtk4::Box,
    size_line: gtk4::Label,
    note_line: gtk4::Label,
    go: gtk4::Button,
    starting: Cell<bool>,
    start_failed: Cell<bool>,
    said: RefCell<String>,
    /// The grid scrolls, and nothing else; `still` is what stays above and below it.
    scroll: gtk4::ScrolledWindow,
    still: [gtk4::Widget; 3],
    screen_height: i32,
}

impl Ui {
    fn l(&self, g: i32, l: i32) -> i32 {
        len(self.f, g, l)
    }

    /// "It can reach ...", or "It can run programs outside its sandbox and reach ...", with as many
    /// words as fit on the line.
    fn reach_line(&self, reach: Reach) {
        let (outside, words, more, sometimes) = match reach {
            Reach::Sentence(text) => return self.second.append(&wrapping(text, &["fa-body", "fa-quiet"])),
            Reach::Words { outside, words, more, sometimes } => (outside, words, more, sometimes),
        };
        let mut shown = words.len();
        loop {
            empty(&self.second);
            // 12 px before the first word, 18 between words.
            let start = gtk4::Box::new(Orientation::Horizontal, self.l(12, 14));
            start.append(&label(&apps::lead_said(outside, shown, &sometimes), &["fa-body", "fa-quiet"]));
            self.second.append(&start);
            for (at, word) in words[..shown].iter().enumerate() {
                let item = gtk4::Box::new(Orientation::Horizontal, self.l(7, 7));
                item.append(&sign(apps::reach_icon(word), self.l(18, 23)));
                item.append(&label(&apps::word_said(word, &sometimes), &["fa-body"]));
                if at == 0 {
                    start.append(&item);
                } else {
                    self.second.append(&item);
                }
            }
            if more || shown < words.len() {
                self.second.append(&label("and more", &["fa-body", "fa-quiet"]));
            }
            // A word is left out whole, never cut, and the window is never made wider.
            // The measure includes the line's two 40 px margins.
            if shown == 0 || self.second.measure(Orientation::Horizontal, -1).1 <= self.width {
                return;
            }
            shown -= 1;
        }
    }

    fn app_library_line(&self) {
        self.second.set_spacing(0);
        self.second.append(&label("More apps are in ", &["fa-body", "fa-quiet"]));
        let link = gtk4::Button::builder().label("App Library").accessible_role(gtk4::AccessibleRole::Link).valign(Align::Center).build();
        link.add_css_class("fa-link");
        link.add_css_class("fa-body");
        link.set_widget_name("library");
        link.connect_clicked(|_| {
            let _ = std::process::Command::new(APP_LIBRARY).spawn();
        });
        self.second.append(&link);
        self.second.append(&label(".", &["fa-body", "fa-quiet"]));
    }

    /// What is left for the grid on a low screen, from the heights the rest really has.
    fn fit(&self) {
        let fixed: i32 = self.still.iter().map(|w| w.measure(Orientation::Vertical, self.width).1).sum();
        self.scroll.set_max_content_height((self.screen_height - 132 - fixed).max(0));
    }

    /// The two lines about the app, the two at the foot and the button.
    fn render(&self) {
        let picks = self.picks.borrow();
        let found = self.lookup.found();
        empty(&self.first);
        empty(&self.second);
        self.second.set_spacing(self.l(18, 23));
        match picks.shown() {
            None => {
                let text = if self.apps.is_empty() { apps::UNREAD_LIST } else { apps::PICK_FIRST };
                self.first.append(&wrapping(text, &["fa-body"]));
                self.app_library_line();
            }
            Some(at) => {
                let app = &self.apps[at];
                self.first.append(&label(&app.name, &["fa-body", "fa-bold"]));
                let about = wrapping(&app.about, &["fa-body", "fa-quiet"]);
                about.set_margin_start(self.l(10, 10));
                self.first.append(&about);
                match found.reach.get(&app.id) {
                    None => self.second.append(&wrapping(apps::LOOKING_REACH, &["fa-body", "fa-quiet"])),
                    Some(text) => self.reach_line(apps::reach_of(text.as_deref())),
                }
            }
        }
        let size = if picks.all().is_empty() { Size::Nothing } else { found.size };
        let (first, note) = apps::foot_words(size);
        self.size_line.set_label(&first);
        self.note_line.set_label(if self.start_failed.get() { apps::START_FAILED } else { &note });
        self.go.set_label(&apps::button_words(picks.all().len()));
        // Not before what every pick can reach has been read, or could not be.
        let read = found.read_all(picks.all().iter().map(|&i| self.apps[i].id.as_str()));
        self.go.set_sensitive(!picks.all().is_empty() && read && !self.starting.get());
        if matches!(size, Size::Known { .. } | Size::Unknown) {
            if *self.said.borrow() != first {
                self.size_line.announce(&first, gtk4::AccessibleAnnouncementPriority::Medium);
                self.said.replace(first);
            }
        } else {
            self.said.borrow_mut().clear();
        }
        self.fit();
    }
}

fn pick_changed(ui: &Rc<Ui>) {
    ui.start_failed.set(false);
    let (shown, ids) = {
        let picks = ui.picks.borrow();
        (picks.shown().map(|i| ui.apps[i].id.clone()), picks.all().iter().map(|&i| ui.apps[i].id.clone()).collect())
    };
    let weak = Rc::downgrade(ui);
    ui.lookup.picked(shown, ids, Rc::new(move || {
        if let Some(ui) = weak.upgrade() {
            ui.render();
        }
    }));
}

fn tile(ui: &Ui, at: usize) -> gtk4::ToggleButton {
    let app = &ui.apps[at];
    let (w, h, line) = (ui.l(108, 132), ui.l(112, 126), ui.l(20, 25));
    let picture = match &app.icon {
        Some(file) => gtk4::Image::from_gicon(&gio::FileIcon::new(&gio::File::for_path(file))),
        None => gtk4::Image::from_icon_name("nizho-app-window-symbolic"),
    };
    let size = apps::icon_size(&app.id);
    picture.set_pixel_size(size);
    picture.set_accessible_role(gtk4::AccessibleRole::Presentation);
    picture.set_widget_name(&format!("picture{at}"));
    let inside = gtk4::Fixed::new();
    inside.put(&picture, ((w - size) / 2) as f64, (38 - size / 2) as f64);
    for (text, classes, y, name) in [
        (&app.name, ["fa-small", "fa-name"], ui.l(70, 71), "name"),
        (&app.purpose, ["fa-tiny", "fa-quiet"], ui.l(89, 95), "purpose"),
    ] {
        let l = label(text, &classes);
        l.set_xalign(0.5);
        l.set_ellipsize(pango::EllipsizeMode::End);
        l.set_max_width_chars(1);
        l.set_size_request(w, line);
        l.set_widget_name(&format!("{name}{at}"));
        inside.put(&l, 0.0, y as f64);
    }
    let k = ui.l(18, 22);
    let tick = gtk4::Box::builder().width_request(k).height_request(k).visible(false).build();
    tick.add_css_class("fa-tick");
    let mark = sign("nizho-check-symbolic", k - 6);
    mark.set_hexpand(true);
    tick.append(&mark);
    tick.set_widget_name(&format!("tick{at}"));
    inside.put(&tick, (w - k - 6) as f64, 6.0);

    let button = gtk4::ToggleButton::builder().width_request(w).height_request(h).child(&inside).build();
    button.add_css_class("fa-tile");
    button.set_widget_name(&format!("tile{at}"));
    a11y::name(&button, &format!("{}, {}", app.name, app.purpose));
    button.connect_toggled(move |b| tick.set_visible(b.is_active()));
    button
}

/// The grid is one stop for the Tab key: only the tile the arrows are on can take the focus.
fn grid(ui: &Rc<Ui>, window: &adw::ApplicationWindow, columns: usize) -> gtk4::Grid {
    let grid = gtk4::Grid::builder()
        .column_spacing(ui.l(116, 140) - ui.l(108, 132))
        .row_spacing(8)
        .margin_start(40)
        .halign(Align::Start)
        .build();
    let tiles: Rc<Vec<gtk4::ToggleButton>> = Rc::new((0..ui.apps.len()).map(|at| tile(ui, at)).collect());
    let current = Rc::new(Cell::new(0));
    let move_to = {
        let (tiles, current) = (tiles.clone(), current.clone());
        move |to: usize| {
            let from = current.replace(to);
            tiles[to].set_focusable(true);
            tiles[to].grab_focus();
            if from != to {
                tiles[from].set_focusable(false);
            }
        }
    };
    for (at, b) in tiles.iter().enumerate() {
        grid.attach(b, (at % columns) as i32, (at / columns) as i32, 1, 1);
        b.set_focusable(at == 0);
        let (weak, move_to) = (Rc::downgrade(ui), move_to.clone());
        b.connect_clicked(move |b| {
            move_to(at);
            if let Some(ui) = weak.upgrade() {
                // Install has the picks already; one made now would be lost with the window.
                if ui.starting.get() {
                    b.set_active(ui.picks.borrow().all().contains(&at));
                    return;
                }
                ui.picks.borrow_mut().set(at, b.is_active());
                pick_changed(&ui);
            }
        });
    }
    let keys = gtk4::EventControllerKey::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let (window, count) = (window.downgrade(), tiles.len());
    keys.connect_key_pressed(move |_, key, _, state| {
        if state.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SHIFT_MASK) {
            return glib::Propagation::Proceed;
        }
        let at = current.get();
        let to = match key {
            gdk::Key::Left | gdk::Key::KP_Left => apps::step(at, count, columns, -1, 0),
            gdk::Key::Right | gdk::Key::KP_Right => apps::step(at, count, columns, 1, 0),
            gdk::Key::Up | gdk::Key::KP_Up => apps::step(at, count, columns, 0, -1),
            gdk::Key::Down | gdk::Key::KP_Down => apps::step(at, count, columns, 0, 1),
            gdk::Key::Home | gdk::Key::KP_Home => 0,
            gdk::Key::End | gdk::Key::KP_End => count - 1,
            _ => return glib::Propagation::Proceed,
        };
        if let Some(window) = window.upgrade() {
            window.set_focus_visible(true);
        }
        move_to(to);
        glib::Propagation::Stop
    });
    grid.add_controller(keys);
    grid
}

fn status_sign(now: &InUse) -> &'static str {
    match (&now.online, &now.via) {
        (Online::Offline, _) => "nizho-wifi-slash-symbolic",
        (_, Some(Via::Wifi(_))) => "nizho-wifi-high-symbolic",
        (_, Some(Via::Cable)) => "nizho-plugs-symbolic",
        _ => "nizho-globe-simple-symbolic",
    }
}

/// The title, the connection in use and the window's own buttons, on one line.
fn header(f: f64, width: i32) -> gtk4::WindowHandle {
    let l = |g, big| len(f, g, big);
    let bar = row(0, l(72, 80));
    bar.add_css_class("fa-head");
    let before = gtk4::WindowControls::new(gtk4::PackType::Start);
    before.set_margin_start(40);
    before.set_valign(Align::Start);
    before.set_margin_top(l(22, 24));
    // Whether there are buttons on this side is only known once the window exists.
    before.bind_property("empty", &before, "visible").invert_boolean().sync_create().build();
    before.set_widget_name("before");
    bar.append(&before);
    let title = label("Pick your first apps", &["fa-title"]);
    before.bind_property("empty", &title, "margin-start").transform_to(|_, empty: bool| Some(if empty { 40 } else { 16 })).sync_create().build();
    title.set_valign(Align::Start);
    title.set_margin_top(l(20, 22));
    title.set_height_request(l(28, 35));
    title.set_hexpand(true);
    title.set_widget_name("title");
    bar.append(&title);

    let right_gap = l(23, 23);
    let status = gtk4::Box::builder().orientation(Orientation::Horizontal).spacing(6).valign(Align::Start).margin_top(l(24, 27))
        .height_request(l(20, 25)).margin_start(l(16, 16)).margin_end(right_gap).visible(false).build();
    status.set_widget_name("status");
    let icon = sign("nizho-wifi-high-symbolic", l(18, 23));
    let words = label("", &["fa-small", "fa-quiet"]);
    words.set_ellipsize(pango::EllipsizeMode::Middle);
    words.set_max_width_chars(((width - 400) / 8).clamp(8, 40));
    status.append(&icon);
    status.append(&words);
    bar.append(&status);

    let after = gtk4::WindowControls::new(gtk4::PackType::End);
    after.set_valign(Align::Start);
    after.set_margin_top(l(22, 24));
    after.set_margin_end(40);
    after.set_widget_name("controls");
    after.bind_property("empty", &after, "visible").invert_boolean().sync_create().build();
    // With no buttons on the right, the status ends where everything else ends.
    after.bind_property("empty", &status, "margin-end").transform_to(move |_, empty: bool| Some(if empty { 40 } else { right_gap })).sync_create().build();
    bar.append(&after);

    // Asked beside the window, and again when the system says the network changed.
    let asked = Rc::new(Cell::new(0u64));
    let refresh = {
        let (status, icon, words) = (status.downgrade(), icon.clone(), words.clone());
        move || {
            asked.set(asked.get() + 1);
            let (turn, asked, status, icon, words) = (asked.get(), asked.clone(), status.clone(), icon.clone(), words.clone());
            glib::spawn_future_local(async move {
                let now = gio::spawn_blocking(|| Nm::system().in_use().ok()).await.ok().flatten();
                let Some(status) = status.upgrade() else { return };
                if asked.get() != turn {
                    return;
                }
                // Not known: nothing is said.
                status.set_visible(now.is_some());
                let Some(now) = now else { return };
                // With NetworkManager's check off, whether the internet is there is not known.
                status.set_visible(now.online != Online::Unchecked);
                icon.set_icon_name(Some(status_sign(&now)));
                if now.online == Online::Full {
                    icon.add_css_class("fa-ok");
                    icon.remove_css_class("fa-quiet");
                } else {
                    icon.add_css_class("fa-quiet");
                    icon.remove_css_class("fa-ok");
                }
                words.set_label(&nm::status_words(&now));
            });
        }
    };
    refresh();
    let monitor = gio::NetworkMonitor::default();
    let id = monitor.connect_network_changed(move |_, _| refresh());
    let handle = gtk4::WindowHandle::new();
    handle.set_child(Some(&bar));
    let id = RefCell::new(Some(id));
    handle.connect_destroy(move |_| {
        if let Some(id) = id.take() {
            monitor.disconnect(id);
        }
    });
    handle
}

fn build_ui(app: &adw::Application) {
    // Follow the desktop look (Light/Dark) instead of forcing dark.
    theme::follow_look();
    let display = gdk::Display::default().expect("display");
    let f = theme::text_scale();
    let l = |g, big| len(f, g, big);
    let provider = gtk4::CssProvider::new();
    let controls = format!(".fa-win .fa-head windowcontrols > button > image {{ min-width: 16px; min-height: 16px; padding: {}px; }}", (l(24, 30) - 16) / 2);
    provider.load_from_string(&theme::sizes_follow_font(&format!("{CSS}{controls}")));
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);

    let found = apps::load(&glib::system_data_dirs()).unwrap_or_default();
    let screen = smallest_screen(&display);
    let columns = apps::columns(f, screen.0);
    let width = apps::window_width(f, columns);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Pick your first apps")
        .default_width(width)
        .resizable(false)
        .build();
    window.add_css_class("fa-win");
    let looks = |window: &adw::ApplicationWindow| {
        let manager = adw::StyleManager::default();
        for (class, on) in [("fa-dark", manager.is_dark()), ("fa-hc", manager.is_high_contrast())] {
            if on {
                window.add_css_class(class);
            } else {
                window.remove_css_class(class);
            }
        }
    };
    looks(&window);
    let weak = window.downgrade();
    let again = move || {
        if let Some(window) = weak.upgrade() {
            looks(&window);
        }
    };
    let manager = adw::StyleManager::default();
    let on_dark = again.clone();
    manager.connect_dark_notify(move |_| on_dark());
    manager.connect_high_contrast_notify(move |_| again());

    let line = l(20, 25);
    let first = row(0, line);
    first.set_margin_top(l(15, 17));
    let second = row(l(18, 23), line);
    second.set_margin_top(l(8, 9));
    second.set_margin_bottom(l(16, 19));
    for b in [&first, &second] {
        b.set_margin_start(40);
        b.set_margin_end(40);
    }
    first.set_widget_name("first");
    second.set_widget_name("second");

    let size_line = wrapping("", &["fa-body"]);
    size_line.set_height_request(line);
    size_line.set_margin_top(l(2, 0).max(0));
    size_line.set_widget_name("size");
    let note_line = wrapping("", &["fa-small", "fa-quiet"]);
    note_line.set_height_request(line);
    note_line.set_margin_top(l(0, 2).max(0));
    note_line.set_widget_name("note");
    let pill = |text: &str, class: &str, wide: i32, name: &str| {
        let b = gtk4::Button::builder().label(text).width_request(wide).height_request(l(44, 52)).valign(Align::Start).build();
        b.add_css_class("fa-pill");
        b.add_css_class(class);
        b.set_widget_name(name);
        b
    };
    let not_now = pill("Not now", "fa-not-now", l(96, 120), "notnow");
    let go = pill("Install", "fa-go", l(136, 172), "go");

    let head = header(f, width);
    // The line under the grid and the two lines about the app.
    let lower = gtk4::Box::new(Orientation::Vertical, 0);
    let foot = gtk4::Box::new(Orientation::Vertical, 0);
    let scroll = gtk4::ScrolledWindow::builder().hscrollbar_policy(gtk4::PolicyType::Never).propagate_natural_height(true).build();

    let ui = Rc::new(Ui {
        apps: found,
        f,
        width,
        picks: Default::default(),
        lookup: Default::default(),
        first: first.clone(),
        second: second.clone(),
        size_line: size_line.clone(),
        note_line: note_line.clone(),
        go: go.clone(),
        starting: Cell::new(false),
        start_failed: Cell::new(false),
        said: Default::default(),
        scroll: scroll.clone(),
        still: [head.clone().upcast(), lower.clone().upcast(), foot.clone().upcast()],
        screen_height: screen.1,
    });

    // On a low screen only the grid scrolls: the title, what is said about the app and the buttons stay.
    let tiles = (!ui.apps.is_empty()).then(|| grid(&ui, &window, columns as usize));
    // With no list there is no grid, and nothing that keeps a place for it.
    scroll.set_visible(tiles.is_some());
    if let Some(tiles) = &tiles {
        scroll.set_child(Some(tiles));
        let above = rule(l(16, 18));
        above.set_margin_start(40);
        above.set_margin_end(40);
        above.set_widget_name("line1");
        lower.append(&above);
    }
    lower.append(&first);
    lower.append(&second);

    foot.set_margin_start(40);
    foot.set_margin_end(40);
    foot.set_margin_bottom(30);
    let below = rule(0);
    below.set_widget_name("line2");
    foot.append(&below);
    let buttons = gtk4::Box::builder().orientation(Orientation::Horizontal).spacing(12).margin_top(l(25, 31)).build();
    let words = gtk4::Box::builder().orientation(Orientation::Vertical).hexpand(true).build();
    words.append(&size_line);
    words.append(&note_line);
    buttons.append(&words);
    buttons.append(&not_now);
    buttons.append(&go);
    foot.append(&buttons);

    let all = gtk4::Box::builder().orientation(Orientation::Vertical).width_request(width).build();
    all.append(&head);
    all.append(&scroll);
    all.append(&lower);
    all.append(&foot);
    window.set_content(Some(&all));
    ui.render();

    let weak = window.downgrade();
    not_now.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });
    let (weak, me) = (window.downgrade(), Rc::downgrade(&ui));
    go.connect_clicked(move |_| {
        let Some(ui) = me.upgrade() else { return };
        if ui.starting.replace(true) {
            return;
        }
        ui.start_failed.set(false);
        let ids: Vec<String> = ui.picks.borrow().all().iter().map(|&i| ui.apps[i].id.clone()).collect();
        ui.render();
        let weak = weak.clone();
        glib::spawn_future_local(async move {
            let taken = lookup::queue(&ids).await;
            if taken {
                if let Some(window) = weak.upgrade() {
                    window.close();
                }
            } else {
                ui.starting.set(false);
                ui.start_failed.set(true);
                ui.render();
            }
        });
    });

    // The window holds what is in it; closing it ends the call that may be running.
    let held = RefCell::new(Some(ui.clone()));
    window.connect_close_request(move |_| {
        if let Some(ui) = held.take() {
            ui.lookup.stop();
        }
        glib::Propagation::Proceed
    });
    // Closed in any way, the first sign-in goes on with the touchpad tip, where it is true.
    if std::env::args().any(|a| a == FIRST_LOGIN) {
        let app = app.clone();
        window.connect_close_request(move |_| {
            if tip::wanted(&gestures::input_devices(), &tip::kwinrc()) {
                tip::show(&app);
            }
            glib::Propagation::Proceed
        });
    }

    // Esc = Not now
    let ctl = gtk4::EventControllerKey::new();
    let app2 = app.clone();
    ctl.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            close_all(&app2);
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(ctl);

    window.present();
    // The first tile has the keyboard, without an outline until a key is used.
    if let Some(first_tile) = tiles.and_then(|t| t.child_at(0, 0)) {
        first_tile.grab_focus();
        window.set_focus_visible(false);
    }
    theme::preview_shot(&window);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn the_sign_in_start_opens_once_and_the_menu_every_time() {
        let dir = std::env::temp_dir().join(format!("nizho-welcome-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let marker = dir.join("nizho/welcome-shown");
        assert!(should_open(&args(&["w", FIRST_LOGIN]), &marker));
        assert!(marker.exists());
        assert!(!should_open(&args(&["w", FIRST_LOGIN]), &marker));
        assert!(should_open(&args(&["w"]), &marker));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn find(w: &gtk4::Widget, name: &str) -> Option<gtk4::Widget> {
        if w.widget_name() == name {
            return Some(w.clone());
        }
        std::iter::successors(w.first_child(), |c| c.next_sibling()).find_map(|c| find(&c, name))
    }

    /// Where every part is, one line each: name, x, y, width, height, and a label's text ("CUT" when it is cut).
    fn measure(w: &gtk4::Widget, window: &gtk4::Widget, out: &mut String) {
        if !w.is_visible() || !w.is_child_visible() {
            return;
        }
        let name = w.widget_name();
        let text = w.downcast_ref::<gtk4::Label>().map(|l| {
            let cut = l.layout().is_ellipsized();
            format!("{}{}", if cut { "CUT " } else { "" }, l.text())
        });
        if let Some(b) = w.compute_bounds(window).filter(|_| !name.starts_with("Gtk") && !name.starts_with("Adw") || text.is_some()) {
            // For a label, also where its letters are: the box they are drawn in.
            let letters = w.downcast_ref::<gtk4::Label>().map(|l| {
                let ((x, y), (wide, high)) = (l.layout_offsets(), l.layout().pixel_size());
                format!("{:.1} {:.1} {wide} {high}", b.x() + x as f32, b.y() + y as f32)
            });
            out.push_str(&format!("{name}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{}\t{}\n", b.x(), b.y(), b.width(), b.height(), text.unwrap_or_default(), letters.unwrap_or_default()));
        }
        for c in std::iter::successors(w.first_child(), |c| c.next_sibling()) {
            measure(&c, window, out);
        }
    }

    /// Not a test by itself: opens the window in a hidden session, picks the tiles named in PICKS in that order, shows
    /// the keyboard outline with OUTLINE=1, and writes where the parts are and a picture into NIZHO_OUT.
    #[test]
    #[ignore]
    fn show() {
        let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.connect_activate(|app| {
            build_ui(app);
            let window = app.windows()[0].clone();
            let (app, w) = (app.clone(), window.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || {
                for at in std::env::var("PICKS").unwrap_or_default().split(',').filter(|a| !a.is_empty()) {
                    find(w.upcast_ref(), &format!("tile{at}")).and_downcast::<gtk4::ToggleButton>().unwrap().emit_clicked();
                }
                w.set_focus_visible(std::env::var_os("OUTLINE").is_some());
            });
            glib::timeout_add_local_once(std::time::Duration::from_millis(3000), move || {
                let out = std::env::var("NIZHO_OUT").unwrap();
                let w: gtk4::Widget = window.clone().upcast();
                let mut lines = format!("window\t0\t0\t{}\t{}\t\n", window.width(), window.height());
                measure(&w, &w, &mut lines);
                std::fs::write(format!("{out}/bounds.tsv"), lines).unwrap();
                let paintable = gtk4::WidgetPaintable::new(Some(&window));
                let snap = gtk4::Snapshot::new();
                // At the screen's scale, so that the pictures are checked at the size they are drawn.
                let scale = window.scale_factor() as f32;
                snap.scale(scale, scale);
                paintable.snapshot(&snap, window.width() as f64, window.height() as f64);
                let node = snap.to_node().unwrap();
                window.native().unwrap().renderer().unwrap().render_texture(&node, None).save_to_png(format!("{out}/window.png")).unwrap();
                app.quit();
            });
        });
        app.run_with_args::<&str>(&[]);
    }

    /// Not a test by itself: every app's picture at twice its size, as GTK draws the file, into NIZHO_OUT/icons.png.
    #[test]
    #[ignore]
    fn show_icons() {
        let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.connect_activate(|app| {
            let grid = gtk4::Grid::builder().column_spacing(16).row_spacing(16).margin_top(16).margin_start(16).margin_end(16).margin_bottom(16).build();
            for (at, one) in apps::load(&glib::system_data_dirs()).unwrap().iter().enumerate() {
                let picture = gtk4::Image::from_gicon(&gio::FileIcon::new(&gio::File::for_path(one.icon.as_ref().unwrap())));
                picture.set_pixel_size(2 * apps::icon_size(&one.id));
                picture.set_size_request(112, 112);
                grid.attach(&picture, at as i32 % 6, at as i32 / 6, 1, 1);
            }
            let window = adw::ApplicationWindow::builder().application(app).content(&grid).resizable(false).build();
            window.present();
            let app = app.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(2500), move || {
                let paintable = gtk4::WidgetPaintable::new(Some(&grid));
                let snap = gtk4::Snapshot::new();
                paintable.snapshot(&snap, grid.width() as f64, grid.height() as f64);
                let node = snap.to_node().unwrap();
                let out = format!("{}/icons.png", std::env::var("NIZHO_OUT").unwrap());
                window.native().unwrap().renderer().unwrap().render_texture(&node, None).save_to_png(out).unwrap();
                app.quit();
            });
        });
        app.run_with_args::<&str>(&[]);
    }

    #[test]
    fn every_program_the_window_starts_is_in_the_image() {
        let image = include_str!("../../../Containerfile");
        for program in [lookup::PROGRAM, APP_LIBRARY] {
            let path = format!("/usr/bin/{program}");
            assert!(image.contains(&path), "{path} is not installed by the Containerfile");
        }
    }
}
