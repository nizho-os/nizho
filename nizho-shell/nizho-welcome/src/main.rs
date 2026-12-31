use adw::prelude::*;
use gtk4::{gdk, gio, glib, pango, Align, Orientation};
use libadwaita as adw;
use nizho_shell_common::{a11y, gestures, theme};
use nizho_shell_common::dns_pause;
use nizho_wifi::nm::{self, InUse, Nm, Online, Via};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod apps;
mod lookup;
mod network;
mod tip;

use apps::{len, Reach, Size};

const APP_ID: &str = "org.nizho.welcome";

/// Starts another app, which goes on by itself. When it is closed it would stay in the list of processes as
/// "defunct" for as long as this window is open; the thread takes it off.
fn start(app: &mut std::process::Command) -> std::io::Result<()> {
    let mut app = app.spawn()?;
    std::thread::spawn(move || app.wait());
    Ok(())
}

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
.fa-win menubutton.fa-link > button { padding: 0; border: none; border-radius: 4px; background: none; box-shadow: none; color: @accent; font-weight: 600; }
.fa-win button.fa-link:focus-visible, .fa-win menubutton.fa-link > button:focus-visible { outline-offset: 2px; }
.fa-win menubutton.fa-link popover { color: @text_hi; font-weight: 400; }
.fa-rest { outline: none; }
.fa-win button.fa-pill { padding: 0; border: none; border-radius: 999px; font-weight: 600; font-size: 14px; box-shadow: none; }
.fa-win button.fa-not-now { background: none; color: @text_hi; box-shadow: inset 0 0 0 1px @border_emph; }
.fa-win button.fa-not-now:hover { background-color: @row_hover; }
.fa-win button.fa-go { background-color: @text_hi; color: @bg_base; }
.fa-win button.fa-go:hover { background-color: alpha(@text_hi, 0.85); }
.fa-win button.fa-go:disabled { background-color: #eceef1; color: @text_lo; opacity: 1; filter: none; }
.fa-win.fa-dark button.fa-go:disabled { background-color: #32363e; }
@keyframes fa-turn { to { transform: rotate(360deg); } }
.fa-turn { animation: fa-turn 1s linear infinite; }
.fa-bone { background-color: #eceef1; border-radius: 9px; }
.fa-dark .fa-bone { background-color: #32363e; }
.fa-win button.fa-row:disabled { color: @text_lo; opacity: 1; filter: none; }
.fa-ok { color: @accent; }
.fa-bad { color: @danger; }
.fa-win button.fa-tile.fa-have:hover { background: none; }
.fa-net { font-size: 15px; }
.fa-win button.fa-row { padding: 0; border: none; border-radius: 8px; background: none; box-shadow: none; font-weight: 400; color: @text_hi; }
.fa-win button.fa-row:hover { background-color: @row_hover; }
.fa-win button.fa-row:focus-visible { outline: 2px solid @text_hi; outline-offset: -2px; }
.fa-win entry.fa-field { min-height: 0; padding: 0 12px; border: 2px solid @accent; border-radius: 8px; background: @bg_base; color: @text_hi; box-shadow: none; outline: none; font-size: 14px; }
.fa-win.fa-hc entry.fa-field { border-color: @text_hi; }
.fa-win entry.fa-field.fa-dots { font-size: 18px; }
.fa-win entry.fa-field:disabled { border: 1px solid @border_emph; color: @text_lo; opacity: 1; filter: none; }
.fa-win entry.fa-field.fa-wrong { border-color: @danger; }
.fa-win entry.fa-field.fa-wrong selection { background-color: #f4dad7; color: @text_hi; }
.fa-win.fa-dark entry.fa-field.fa-wrong selection { background-color: #573836; }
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

/// "2 more", which opens the list of what is not on the line.
fn rest_link(f: f64, left: &[&str], sometimes: &[&str]) -> gtk4::MenuButton {
    let list = gtk4::Box::new(Orientation::Vertical, len(f, 10, 12));
    for side in [gtk4::Box::set_margin_top, gtk4::Box::set_margin_bottom, gtk4::Box::set_margin_start, gtk4::Box::set_margin_end] {
        side(&list, len(f, 8, 10));
    }
    let head = "It can also reach";
    list.append(&label(head, &["fa-small", "fa-quiet"]));
    let said: Vec<String> = left.iter().map(|word| apps::word_said(word, sometimes)).collect();
    for (word, said) in left.iter().zip(&said) {
        let item = gtk4::Box::new(Orientation::Horizontal, len(f, 9, 10));
        item.append(&sign(apps::reach_icon(word), len(f, 18, 23)));
        item.append(&label(said, &["fa-body"]));
        list.append(&item);
    }
    // The list is what a screen reader reads when it opens; Esc closes it and goes back to the link.
    list.set_focusable(true);
    list.add_css_class("fa-rest");
    list.update_property(&[gtk4::accessible::Property::Label(&format!("{head} {}", said.join(", ")))]);
    let popover = gtk4::Popover::builder().child(&list).build();
    let words = label(&format!("{} more", left.len()), &["fa-body"]);
    let link = gtk4::MenuButton::builder().child(&words).popover(&popover).direction(gtk4::ArrowType::Up).valign(Align::Center).build();
    link.add_css_class("fa-link");
    link.set_widget_name("rest");
    if let Some(button) = link.first_child() {
        button.update_property(&[gtk4::accessible::Property::Label(&format!("{} more it can reach", left.len()))]);
    }
    link
}

struct Ui {
    apps: Vec<apps::App>,
    /// The text scale and the window's width, read once when the window opens.
    f: f64,
    width: i32,
    picks: RefCell<apps::Picks>,
    lookup: lookup::Lookup,
    first: gtk4::Box,
    /// The line under the first sentence; hidden for the apps that have none.
    more: gtk4::Label,
    second: gtk4::Box,
    /// The app and the words `second` shows now.
    reach: RefCell<Option<(usize, Reach)>>,
    size_line: gtk4::Label,
    note_line: gtk4::Label,
    go: gtk4::Button,
    starting: Cell<bool>,
    start_failed: Cell<bool>,
    said: RefCell<String>,
    /// Where installed apps are looked for, which of the apps are there, and their tiles.
    folders: [PathBuf; 2],
    have: RefCell<Vec<bool>>,
    tiles: RefCell<Vec<Tile>>,
    not_now: gtk4::Button,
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
        let (outside, words, left, sometimes) = match reach {
            Reach::Sentence(text) => return self.second.append(&wrapping(text, &["fa-body", "fa-quiet"])),
            Reach::Words { outside, words, left, sometimes } => (outside, words, left, sometimes),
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
            let left: Vec<&str> = words[shown..].iter().chain(&left).copied().collect();
            if !left.is_empty() {
                let end = gtk4::Box::new(Orientation::Horizontal, 0);
                end.append(&label("and ", &["fa-body", "fa-quiet"]));
                end.append(&rest_link(self.f, &left, &sometimes));
                self.second.append(&end);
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
        let link = self.link("App Library", "library");
        link.connect_clicked(|_| {
            let _ = start(&mut std::process::Command::new(APP_LIBRARY));
        });
        self.second.append(&link);
        self.second.append(&label(".", &["fa-body", "fa-quiet"]));
    }

    /// Shows or hides the third line. The room around the lines gives way to it, so the window
    /// is as tall with it as without.
    fn third_line(&self, text: Option<&str>) {
        let (top, gap, bottom) = (self.l(15, 17), self.l(8, 9), self.l(16, 19));
        let (top, gap, bottom) = match text {
            None => (top, gap, bottom),
            Some(_) => {
                let left = (top + gap + bottom - self.l(20, 25) - 4).max(0);
                (left / 2, 2, left - left / 2)
            }
        };
        self.first.set_margin_top(top);
        self.second.set_margin_top(gap);
        self.second.set_margin_bottom(bottom);
        self.more.set_label(text.unwrap_or_default());
        self.more.set_visible(text.is_some());
    }

    /// What is left for the grid on a low screen, from the heights the rest really has.
    fn fit(&self) {
        let fixed: i32 = self.still.iter().map(|w| w.measure(Orientation::Vertical, self.width).1).sum();
        self.scroll.set_max_content_height((self.screen_height - 132 - fixed).max(0));
    }

    fn all_have(&self) -> bool {
        !self.apps.is_empty() && self.have.borrow().iter().all(|&h| h)
    }

    /// Marks the apps that are on the computer now and takes them out of the picks. True when the
    /// picks changed.
    fn look_for_installed(&self) -> bool {
        let mut taken = false;
        for (at, app) in self.apps.iter().enumerate() {
            let have = apps::installed(&app.id, &self.folders);
            let was = std::mem::replace(&mut self.have.borrow_mut()[at], have);
            if have == was {
                continue;
            }
            if let Some(tile) = self.tiles.borrow().get(at) {
                tile.mark(app, have);
            }
            if have && self.picks.borrow().all().contains(&at) {
                self.picks.borrow_mut().set(at, false);
                taken = true;
            }
        }
        taken
    }

    /// What is wrong with the picks, in place of the lines about the app.
    fn trouble(&self, head: &str) {
        let k = self.l(20, 25);
        let mark = sign("nizho-warning-circle-symbolic", k);
        mark.add_css_class("fa-bad");
        mark.set_valign(Align::Start);
        self.first.append(&mark);
        let head = wrapping(head, &["fa-body", "fa-bold"]);
        head.set_margin_start(self.l(10, 10));
        self.first.append(&head);
    }

    /// A button in a line of text.
    fn link(&self, words: &str, name: &str) -> gtk4::Button {
        let link = gtk4::Button::builder().label(words).accessible_role(gtk4::AccessibleRole::Link).valign(Align::Center).build();
        link.add_css_class("fa-link");
        link.add_css_class("fa-body");
        link.set_widget_name(name);
        link
    }

    fn what_to_do(&self, size: Size, picked: usize) {
        let indent = self.l(30, 35);
        if size == Size::NoAnswer {
            let what = wrapping(apps::NO_ANSWER[1], &["fa-body", "fa-quiet"]);
            what.set_margin_start(indent);
            return self.second.append(&what);
        }
        self.second.set_spacing(0);
        let [before, after] = apps::full_advice(picked);
        let before = label(before, &["fa-body", "fa-quiet"]);
        before.set_margin_start(indent);
        self.second.append(&before);
        let link = self.link("Files", "files");
        link.connect_clicked(|_| {
            // The home folder, in the file manager.
            if let Ok(home) = glib::filename_to_uri(glib::home_dir(), None) {
                let _ = gio::AppInfo::launch_default_for_uri(&home, None::<&gio::AppLaunchContext>);
            }
        });
        self.second.append(&link);
        self.second.append(&label(after, &["fa-body", "fa-quiet"]));
    }

    /// The two lines about the app, the two at the foot and the button.
    fn render(&self) {
        let picks = self.picks.borrow();
        let found = self.lookup.found();
        empty(&self.first);
        let mut note = None;
        let all = self.all_have();
        let size = if picks.all().is_empty() { Size::Nothing } else { found.size };
        let trouble = match size {
            Size::NoAnswer => Some(apps::NO_ANSWER[0].to_string()),
            Size::Full { .. } => Some(apps::full_head(picks.all().len())),
            _ => None,
        };
        // The line stays as it is while only the size changes, or its open list would close.
        let reach = picks.shown().filter(|_| !all && trouble.is_none()).and_then(|at| {
            found.reach.get(&self.apps[at].id).map(|text| (at, apps::reach_of(text.as_deref())))
        });
        let same = reach.is_some() && *self.reach.borrow() == reach;
        if !same {
            empty(&self.second);
            self.second.set_spacing(self.l(18, 23));
        }
        match picks.shown() {
            _ if all => {
                self.first.append(&wrapping(apps::ALL_HERE, &["fa-body"]));
                self.app_library_line();
            }
            Some(_) if trouble.is_some() => {
                self.trouble(trouble.as_deref().unwrap_or_default());
                self.what_to_do(size, picks.all().len());
            }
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
                note = app.note.as_deref();
                match &reach {
                    None => self.second.append(&wrapping(apps::LOOKING_REACH, &["fa-body", "fa-quiet"])),
                    Some((_, reach)) if !same => self.reach_line(reach.clone()),
                    Some(_) => {}
                }
            }
        }
        self.reach.replace(reach);
        self.third_line(note);
        let (first, note) = apps::foot_words(size);
        self.size_line.set_label(&first);
        self.note_line.set_label(match () {
            _ if all => "",
            _ if self.start_failed.get() => apps::START_FAILED,
            _ => &note,
        });
        self.not_now.set_visible(!all);
        // Not before what every pick can reach has been read, or could not be.
        let read = found.read_all(picks.all().iter().map(|&i| self.apps[i].id.as_str()));
        let (words, on) = apps::main_button(size, picks.all().len(), read, all, self.starting.get());
        self.go.set_label(&words);
        self.go.set_sensitive(on);
        if matches!(size, Size::Known { .. } | Size::Unknown | Size::Full { .. } | Size::NoAnswer) {
            let first = trouble.map_or(first.clone(), |head| format!("{head} {first}"));
            if *self.said.borrow() != first {
                nizho_shell_common::announce(&self.size_line, &first);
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

struct Tile {
    button: gtk4::ToggleButton,
    name: gtk4::Label,
    purpose: gtk4::Label,
}

impl Tile {
    /// An installed app says so under its name and cannot be picked; the arrows still go over it.
    fn mark(&self, app: &apps::App, have: bool) {
        self.purpose.set_label(if have { apps::HAVE } else { &app.purpose });
        for (on, widget, class) in [
            (have, self.purpose.upcast_ref::<gtk4::Widget>(), "fa-ok"),
            (!have, self.purpose.upcast_ref(), "fa-quiet"),
            (have, self.name.upcast_ref(), "fa-quiet"),
            (have, self.button.upcast_ref(), "fa-have"),
        ] {
            if on {
                widget.add_css_class(class);
            } else {
                widget.remove_css_class(class);
            }
        }
        a11y::name(&self.button, &format!("{}, {}", app.name, if have { apps::HAVE } else { &app.purpose }));
        if have {
            self.button.set_active(false);
        }
    }
}

fn tile(ui: &Ui, at: usize) -> Tile {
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
    let [app_name, purpose] = [
        (&app.name, ["fa-small", "fa-name"], ui.l(70, 71), "name"),
        (&app.purpose, ["fa-tiny", "fa-quiet"], ui.l(89, 95), "purpose"),
    ]
    .map(|(text, classes, y, name)| {
        let l = label(text, &classes);
        l.set_xalign(0.5);
        l.set_ellipsize(pango::EllipsizeMode::End);
        l.set_max_width_chars(1);
        l.set_size_request(w, line);
        l.set_widget_name(&format!("{name}{at}"));
        inside.put(&l, 0.0, y as f64);
        l
    });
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
    Tile { button, name: app_name, purpose }
}

/// The grid is one stop for the Tab key: only the tile the arrows are on can take the focus.
fn grid(ui: &Rc<Ui>, window: &adw::ApplicationWindow, columns: usize) -> gtk4::Grid {
    let grid = gtk4::Grid::builder()
        .column_spacing(ui.l(116, 140) - ui.l(108, 132))
        .row_spacing(8)
        .margin_start(40)
        .halign(Align::Start)
        .build();
    ui.tiles.replace((0..ui.apps.len()).map(|at| tile(ui, at)).collect());
    let tiles: Rc<Vec<gtk4::ToggleButton>> = Rc::new(ui.tiles.borrow().iter().map(|t| t.button.clone()).collect());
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
                if ui.have.borrow()[at] {
                    b.set_active(false);
                    return;
                }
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
        (Online::Offline, None) => "nizho-wifi-slash-symbolic",
        (Online::SignIn, _) => "nizho-globe-simple-symbolic",
        (_, Some(Via::Wifi(_))) => "nizho-wifi-high-symbolic",
        (_, Some(Via::Cable)) => "nizho-plugs-symbolic",
        _ => "nizho-globe-simple-symbolic",
    }
}

/// The title, the connection in use and the window's own buttons, on one line.
/// Told of each new connection.
type Heard = Rc<dyn Fn(&InUse)>;

struct Head {
    handle: gtk4::WindowHandle,
    bar: gtk4::Box,
    title: gtk4::Label,
    /// Asks again what the connection is.
    ask: Rc<dyn Fn()>,
}

fn header(f: f64, width: i32, heard: Heard) -> Head {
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
        let heard = heard.clone();
        move || {
            let heard = heard.clone();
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
                heard(&now);
            });
        }
    };
    let refresh: Rc<dyn Fn()> = Rc::new(refresh);
    refresh();
    // NetworkManager says when the connection changes, also one made from the top bar.
    let again = refresh.clone();
    glib::spawn_future_local(async move {
        if let Ok(bus) = gio::bus_get_future(gio::BusType::System).await {
            const NM: &str = "org.freedesktop.NetworkManager";
            bus.signal_subscribe(Some(NM), Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged"), Some("/org/freedesktop/NetworkManager"), None, gio::DBusSignalFlags::NONE, move |_, _, _, _, _, _| again());
        }
    });
    let ask = refresh.clone();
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
    Head { handle, bar, title, ask }
}

fn build_ui(app: &adw::Application) {
    // Follow the desktop look (Light/Dark) instead of forcing dark.
    theme::follow_look();
    let display = gdk::Display::default().expect("display");
    let f = theme::text_scale();
    let l = move |g, big| len(f, g, big);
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
    let more = wrapping("", &["fa-body", "fa-quiet"]);
    more.set_height_request(line);
    more.set_margin_top(2);
    more.set_margin_start(40);
    more.set_margin_end(40);
    more.set_visible(false);
    more.set_widget_name("more");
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

    // Told of each new connection; filled in once the window is built.
    let heard: Rc<RefCell<Option<Heard>>> = Default::default();
    let told = heard.clone();
    let Head { handle: head, bar, title, ask } = header(f, width, Rc::new(move |now| {
        let told = told.borrow().clone();
        if let Some(told) = told {
            told(now);
        }
    }));
    // The line under the grid and the two lines about the app.
    let lower = gtk4::Box::new(Orientation::Vertical, 0);
    let foot = gtk4::Box::new(Orientation::Vertical, 0);
    let scroll = gtk4::ScrolledWindow::builder().hscrollbar_policy(gtk4::PolicyType::Never).propagate_natural_height(true).build();

    let ui = Rc::new(Ui {
        folders: apps::flatpak_folders(&glib::user_data_dir()),
        have: RefCell::new(vec![false; found.len()]),
        tiles: Default::default(),
        not_now: not_now.clone(),
        apps: found,
        f,
        width,
        picks: Default::default(),
        lookup: Default::default(),
        first: first.clone(),
        more: more.clone(),
        second: second.clone(),
        reach: RefCell::default(),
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
    lower.append(&more);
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
    ui.look_for_installed();
    ui.render();

    // Back in this window: an app may have been installed meanwhile, or room may have been made.
    let me = Rc::downgrade(&ui);
    window.connect_is_active_notify(move |window| {
        let Some(ui) = me.upgrade() else { return };
        if !window.is_active() || ui.starting.get() {
            return;
        }
        let taken = ui.look_for_installed();
        let full = matches!(ui.lookup.found().size, Size::Full { .. });
        if taken || full {
            pick_changed(&ui);
        } else {
            ui.render();
        }
    });

    let weak = window.downgrade();
    not_now.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });
    let (weak, me) = (window.downgrade(), Rc::downgrade(&ui));
    go.connect_clicked(move |_| {
        let Some(ui) = me.upgrade() else { return };
        if ui.all_have() {
            if let Some(window) = weak.upgrade() {
                window.close();
            }
            return;
        }
        if ui.lookup.found().size == Size::NoAnswer {
            return pick_changed(&ui);
        }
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

    let apps_parts: Rc<[gtk4::Widget; 3]> = Rc::new([scroll.clone().upcast(), lower.clone().upcast(), foot.clone().upcast()]);
    let focus_apps = {
        let tiles = tiles.clone();
        move |window: &adw::ApplicationWindow| {
            // The first tile has the keyboard, without an outline until a key is used.
            if let Some(first_tile) = tiles.as_ref().and_then(|t| t.child_at(0, 0)) {
                first_tile.grab_focus();
                window.set_focus_visible(false);
            }
        }
    };
    let pages = Rc::new(Pages {
        f,
        width,
        screen_height: screen.1,
        all: all.downgrade(),
        window: window.downgrade(),
        parts: apps_parts,
        bar,
        title,
        ask,
        shown: Default::default(),
        turn: Default::default(),
        asking: Default::default(),
        focus: Box::new(focus_apps.clone()),
    });

    // To the apps once the internet is there; a size that could not be had is asked for again.
    let (me, their) = (Rc::downgrade(&ui), Rc::downgrade(&pages));
    heard.replace(Some(Rc::new(move |now: &InUse| {
        let (Some(ui), Some(pages)) = (me.upgrade(), their.upgrade()) else { return };
        let goes = network::goes_on(&now.online, pages.shown.borrow().as_ref().is_some_and(network::Wifi::joined));
        if !goes {
            if let Some(page) = pages.shown.borrow().as_ref() {
                page.heard(now);
            }
            // Wi-Fi may have been switched on, or a card plugged in: NetworkManager says something
            // changed, and the page that had nothing to offer asks again.
            let stale = matches!(pages.shown.borrow().as_ref().map(|p| &p.kind), Some(network::Screen::Off | network::Screen::NoCard));
            if stale {
                pages.look(Look::Quietly);
            }
            return;
        }
        if pages.to_apps() {
            ui.fit();
        }
        let unknown = matches!(ui.lookup.found().size, Size::Unknown | Size::NoAnswer) && !ui.picks.borrow().all().is_empty();
        if unknown && !ui.starting.get() {
            pick_changed(&ui);
        }
    })));

    let presented = Rc::new(Cell::new(false));
    let present = {
        let (presented, pages, weak, focus) = (presented.clone(), pages.clone(), window.downgrade(), focus_apps.clone());
        move || {
            let Some(window) = weak.upgrade() else { return };
            if presented.replace(true) {
                return;
            }
            window.present();
            match pages.shown.borrow().as_ref() {
                Some(page) => {
                    page.focus();
                    window.set_focus_visible(false);
                }
                None => focus(&window),
            }
            theme::preview_shot(&window);
        }
    };
    let present: Rc<dyn Fn()> = Rc::new(present);
    // Which page is decided before the window shows, and it shows after half a second at the latest.
    // A later answer changes the page only while nothing is picked.
    let show = present.clone();
    glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || show());
    let (me, shown, their) = (Rc::downgrade(&ui), presented.clone(), pages.clone());
    glib::spawn_future_local(async move {
        let online = gio::spawn_blocking(network::in_use).await.ok().flatten();
        let Some(ui) = me.upgrade() else { return };
        let free = !shown.get() || ui.picks.borrow().all().is_empty();
        match online.filter(|_| free) {
            // Offline: the page is there at once and says that it is looking.
            Some(network::Start::Offline) => {
                their.show(network::Screen::Looking, false);
                their.look(Look::First(present));
            }
            // Already on a network where no internet was found: its row says so, and "Continue"
            // goes on to the apps.
            Some(network::Start::NoInternet(name)) => {
                let found = gio::spawn_blocking(move || network::look(false)).await.ok().flatten();
                if let Some(network::Screen::Networks(list)) = found {
                    let free = !shown.get() || ui.picks.borrow().all().is_empty();
                    if free && list.iter().any(|n| network::is_named(n, &name)) {
                        their.show(network::Screen::Networks(list), false);
                        if let Some(page) = their.shown.borrow().as_ref() {
                            let (ui, pages) = (Rc::downgrade(&ui), Rc::downgrade(&their));
                            page.joined_without_internet(&name, Rc::new(move || {
                                if let (Some(ui), Some(pages)) = (ui.upgrade(), pages.upgrade()) {
                                    if pages.to_apps() {
                                        ui.fit();
                                    }
                                }
                            }));
                        }
                    }
                }
                present();
            }
            // A sign-in page: only its own network has something to say.
            Some(network::Start::SignIn) => {
                let found = gio::spawn_blocking(move || network::look(false)).await.ok().flatten();
                if let Some(network::Screen::Networks(list)) = found {
                    let free = !shown.get() || ui.picks.borrow().all().is_empty();
                    if free && list.iter().any(|n| n.in_use) {
                        their.show(network::Screen::Networks(list), false);
                    }
                }
                present();
            }
            None => present(),
        }
    });
    // The pages are used by their buttons for as long as the window is there.
    window.connect_close_request(move |_| {
        pages.say_asking(false);
        glib::Propagation::Proceed
    });
}

/// How the networks are asked for.
enum Look {
    /// The first time, with the window perhaps still to be shown.
    First(Rc<dyn Fn()>),
    /// After "Look again": the page says it is looking.
    Again,
    /// After "Turn on Wi-Fi".
    Woken,
    /// The page stays as it is unless the answer differs.
    Quietly,
}

/// The pages shown in place of the apps while the computer is not online.
struct Pages {
    f: f64,
    width: i32,
    screen_height: i32,
    all: glib::WeakRef<gtk4::Box>,
    window: glib::WeakRef<adw::ApplicationWindow>,
    /// The grid, what is said under it, and the foot.
    parts: Rc<[gtk4::Widget; 3]>,
    bar: gtk4::Box,
    title: gtk4::Label,
    ask: Rc<dyn Fn()>,
    /// The page that is shown; None: the apps.
    shown: RefCell<Option<network::Wifi>>,
    /// Counts the questions; an answer to an older one is not used.
    turn: Cell<u64>,
    /// Owned on the session bus while a Wi-Fi page is shown, so the privacy tray does not ask
    /// what the page asks.
    asking: RefCell<Option<gio::OwnerId>>,
    focus: Box<dyn Fn(&adw::ApplicationWindow)>,
}

impl Pages {
    fn say_asking(&self, asking: bool) {
        let mut owned = self.asking.borrow_mut();
        match (asking, owned.is_some()) {
            (true, false) => {
                let flags = gio::BusNameOwnerFlags::NONE;
                *owned = Some(gio::bus_own_name(gio::BusType::Session, dns_pause::ASKING_NAME, flags, |_, _| {}, |_, _| {}, |_, _| {}));
            }
            (false, true) => {
                if let Some(id) = owned.take() {
                    gio::bus_unown_name(id);
                }
            }
            _ => {}
        }
    }

    fn take_down(&self) -> bool {
        let (Some(all), Some(page)) = (self.all.upgrade(), self.shown.take()) else { return false };
        all.remove(&page.scroll);
        all.remove(&page.foot);
        true
    }

    fn name(&self, words: &str, height: i32) {
        self.title.set_label(words);
        self.bar.set_height_request(height);
        if let Some(window) = self.window.upgrade() {
            window.set_title(Some(words));
        }
    }

    /// Back to the apps. True when a page was there.
    fn to_apps(&self) -> bool {
        self.turn.set(self.turn.get() + 1);
        if !self.take_down() {
            return false;
        }
        self.say_asking(false);
        self.parts.iter().for_each(|w| w.set_visible(true));
        self.name("Pick your first apps", len(self.f, 72, 80));
        if let Some(window) = self.window.upgrade() {
            (self.focus)(&window);
        }
        true
    }

    /// `held`: Wi-Fi was asked to switch on and did not.
    fn show(self: &Rc<Self>, screen: network::Screen, held: bool) {
        let Some(all) = self.all.upgrade() else { return };
        let f = self.f;
        // The window keeps the size the apps need; the page has what is between title and foot.
        let head = len(f, 64, 72);
        let below = 1 + len(f, 25, 31) + len(f, 44, 52) + 30;
        let height = (len(f, 500, 568).min(self.screen_height - 132) - head - below).max(len(f, 126, 150));
        let page = network::page(f, self.width, height, screen, held, self.ask.clone());
        self.take_down();
        self.parts.iter().for_each(|w| w.set_visible(false));
        all.append(&page.scroll);
        all.append(&page.foot);
        self.name(page.title, head);
        let (weak, their) = (self.window.clone(), Rc::downgrade(self));
        page.not_now.connect_clicked(move |_| {
            let go_on = their.upgrade().and_then(|pages| {
                let shown = pages.shown.borrow();
                shown.as_ref().and_then(|page| page.go_on.borrow().clone())
            });
            match go_on {
                Some(go_on) => go_on(),
                None => {
                    if let Some(window) = weak.upgrade() {
                        window.close();
                    }
                }
            }
        });
        if let Some(action) = &page.action {
            let (their, off) = (Rc::downgrade(self), page.kind == network::Screen::Off);
            action.connect_clicked(move |button| {
                let Some(pages) = their.upgrade() else { return };
                button.set_sensitive(false);
                pages.show(network::Screen::Looking, false);
                if !off {
                    return pages.look(Look::Again);
                }
                let turn = pages.turn.get() + 1;
                pages.turn.set(turn);
                glib::spawn_future_local(async move {
                    let on = gio::spawn_blocking(network::turn_on).await.unwrap_or(false);
                    if pages.turn.get() != turn {
                        return;
                    }
                    if on {
                        pages.look(Look::Woken);
                    } else {
                        pages.show(network::Screen::Off, true);
                    }
                });
            });
        }
        self.shown.replace(Some(page));
        self.say_asking(true);
        if let Some(window) = self.window.upgrade().filter(|w| w.is_visible()) {
            if let Some(page) = self.shown.borrow().as_ref() {
                page.focus();
            }
            window.set_focus_visible(false);
        }
    }

    /// Asks for the networks beside the window and shows what comes of it, unless the page was
    /// left meanwhile.
    fn look(self: &Rc<Self>, how: Look) {
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        let pages = self.clone();
        glib::spawn_future_local(async move {
            // A card that was just switched on or plugged in needs a moment before it finds anything.
            let woken = matches!(how, Look::Woken | Look::Quietly);
            let found = gio::spawn_blocking(move || network::look(woken)).await.ok().flatten();
            if pages.turn.get() == turn {
                let kind = pages.shown.borrow().as_ref().map(|p| p.kind.clone());
                match found {
                    // Still off after it was switched on: a key or a switch holds it.
                    Some(network::Screen::Off) if matches!(how, Look::Woken) => pages.show(network::Screen::Off, true),
                    Some(screen) if matches!(how, Look::Quietly) && Some(&screen) == kind.as_ref() => {}
                    Some(screen) => pages.show(screen, false),
                    // The list could not be had: nothing is claimed, and the apps are there.
                    None if !matches!(how, Look::Quietly) => {
                        pages.to_apps();
                    }
                    None => {}
                }
            }
            if let Look::First(present) = how {
                present();
            }
        });
    }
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

    #[test]
    #[ignore = "requires a display; run alone in a hidden session: GTK allows one test thread"]
    fn n_more_is_reached_by_keyboard_and_opens_what_is_left_out() {
        adw::init().expect("GTK display for the link test");
        let settle = || for _ in 0..200 {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        let link = rest_link(1.0, &["other files", apps::UNNAMED], &["other files"]);
        let line = row(18, 20);
        line.append(&label("and ", &[]));
        line.append(&link);
        let window = gtk4::Window::builder().child(&line).build();
        window.present();
        settle();
        let texts = |from: &gtk4::Widget| {
            fn walk(w: &gtk4::Widget, out: &mut Vec<String>) {
                if let Some(l) = w.downcast_ref::<gtk4::Label>().filter(|l| l.is_mapped()) { out.push(l.text().into()); }
                for c in std::iter::successors(w.first_child(), |c| c.next_sibling()) { walk(&c, out); }
            }
            let mut out = Vec::new();
            walk(from, &mut out);
            out
        };
        assert_eq!(texts(link.upcast_ref()), ["2 more"], "the number is that of the lines behind it");
        assert!(window.child_focus(gtk4::DirectionType::TabForward), "Tab reaches it");
        let at = gtk4::prelude::GtkWindowExt::focus(&window).expect("focus");
        assert!(at.is_ancestor(&link), "{at:?}");
        at.activate(); // Enter and Space
        settle();
        let popover = link.popover().unwrap();
        assert!(popover.is_mapped());
        assert_eq!(texts(popover.upcast_ref()), ["It can also reach", "other files (only in some sessions)", apps::UNNAMED]);
        popover.popdown();
        settle();
        assert!(!popover.is_mapped());
        assert!(gtk4::prelude::GtkWindowExt::focus(&window).is_some_and(|w| w.is_ancestor(&link)), "and the keyboard is back at it");
        window.destroy();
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

    /// An app that was closed used to stay in the list of processes until this window closed too.
    #[test]
    fn an_app_that_was_closed_leaves_nothing_behind() {
        let note = std::env::temp_dir().join(format!("nizho-welcome-start-{}", std::process::id()));
        // By its full path: another test (lookup.rs) changes PATH while this one runs.
        start(std::process::Command::new("/bin/sh").args(["-c", "echo $$ > \"$1\"", "sh"]).arg(&note)).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let gone = loop {
            let pid = std::fs::read_to_string(&note).unwrap_or_default();
            if pid.ends_with('\n') && !Path::new("/proc").join(pid.trim()).exists() {
                break true;
            }
            if std::time::Instant::now() > until {
                break false;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let _ = std::fs::remove_file(&note);
        assert!(gone, "the closed app is still in the list of processes");
        assert!(start(&mut std::process::Command::new("/nonexistent/app")).is_err());
        // No other place in this program starts an app and forgets about it.
        for code in [include_str!("main.rs"), include_str!("network.rs"), include_str!("tip.rs"), include_str!("apps.rs"), include_str!("lookup.rs")] {
            let code = code.split("#[cfg(test)]").next().unwrap();
            assert_eq!(code.matches(".spawn()").count(), code.matches("app.spawn()?").count());
        }
    }

    #[test]
    fn every_program_the_window_starts_is_in_the_image() {
        let image = include_str!("../../../Containerfile");
        for program in [lookup::PROGRAM, APP_LIBRARY, network::SETTINGS] {
            let path = format!("/usr/bin/{program}");
            assert!(image.contains(&path), "{path} is not installed by the Containerfile");
        }
    }
}
