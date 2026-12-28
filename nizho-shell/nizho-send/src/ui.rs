//! The window: draws what `view` says and feeds what happens back into `screen`.

use adw::prelude::*;
use gtk4::{gdk, gio, glib, pango};
use libadwaita as adw;
use nizho_send::code::Code;
use nizho_send::net::{Network, Reach};
use nizho_send::screen::{Action, Effect, Event, File, Kind, Model};
use nizho_send::session::{self, Preview, Session};
use nizho_send::view::{view, Choice, Focus, Left, Row, RowEnd, Under, View, CODE_LABEL, TITLE};
use nizho_send::way::{self, Way};
use nizho_send::{files, since_boot};
use nizho_shell_common::theme;
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A press this soon after the screen changed was meant for the one before.
const SETTLE: Duration = Duration::from_millis(500);

/// What the programs and the network are, and, in debug builds, what stands in for them.
pub struct Setup {
    pub network: Arc<dyn Network>,
    pub helper: Vec<OsString>,
    pub page: Vec<OsString>,
    /// The Quick Share program, in a window built with that way.
    pub quick: Vec<OsString>,
    pub seconds: u64,
    pub helper_wait: Duration,
}

/// Text sizes are in `rem`, so they follow the desktop's font size: 1 rem is 10 pt unless the user changes it.
const CSS: &str = "
.send-window { border-radius: 14px; }
.send-title { font-family: 'Noto Serif', serif; font-size: 2.25rem; font-weight: 500; line-height: 3rem; }
.send-heading { outline: none; }
.send-sub { font-size: 1.05rem; line-height: 1.5rem; color: @text_lo; }
.send-list { border-top: 1px solid @border_ui; border-bottom: 1px solid @border_ui; }
/* 58 with its line. The line between two rows belongs to the upper one, and the ring of a chosen row covers it. */
.send-row { padding: 7px 10px 5px; min-height: 45px; border-bottom: 1px solid @border_sub; }
.send-row.last { padding: 6px 10px; min-height: 46px; border-bottom: none; }
.send-row.off .send-row-title { color: @text_lo; }
button.send-rowbutton { padding: 1px 0 0; margin: -1px 0 0; border: none; border-radius: 6px; background: none; box-shadow: none; font-weight: normal; }
button.send-rowbutton:hover { background-color: @row_hover; }
button.send-rowbutton:focus-visible { outline: 2px solid @ok; outline-offset: -2px; }
button.send-rowbutton:focus-visible .send-row { border-bottom-color: transparent; }
.send-icon { color: @text_lo; }
.send-row-title { font-size: 1.05rem; line-height: 1.5rem; font-weight: 600; }
.send-clock { font-feature-settings: 'tnum'; }
.send-row-sub { font-size: 0.9rem; line-height: 1.2rem; color: @text_lo; }
/* 1.349: 18 pixels at the usual size. With 1.35 the height is rounded up to 19. */
.send-foot { font-size: 0.9rem; line-height: 1.349rem; color: @text_lo; }
.send-under-name { font-size: 0.975rem; line-height: 1.349rem; font-weight: 500; color: @text_hi; }
/* A label that is shortened with dots is measured by GTK without its CSS line height and then drawn with it,
   which cut the bottom of g, j, p and of Tamil vowel signs. Such labels keep the font's own line and get
   the height as a minimum instead. */
.send-one-line { line-height: normal; }
.send-under-name.send-one-line { min-height: 1.349rem; }
/* Two sizes on one line stand on one baseline, which makes the line 0.4 pixels taller: 18 again. */
.send-under-name.send-address { line-height: 1.32rem; }
.send-row-title.send-one-line { min-height: 1.5rem; }
progressbar.send-bar { margin-top: 6px; }
progressbar.send-bar > trough { min-height: 4px; border-radius: 2px; background-color: @border_emph; border: none; }
progressbar.send-bar > trough > progress { min-height: 4px; border-radius: 2px; background-color: @ok; border: none; margin: 0; }
button.send-button { font-size: 0.975rem; font-weight: 600; line-height: 1.5rem; min-height: 20px; padding: 7px 16px; border-radius: 999px; border: none; box-shadow: none; color: @text_hi; }
button.send-wb { min-width: 24px; min-height: 24px; padding: 0; border-radius: 12px; border: none; box-shadow: none; }
button.send-wb:focus-visible { outline: 2px solid @ok; outline-offset: 2px; }
button.send-button.ink { background-color: @text_hi; color: @bg_base; }
button.send-button:focus-visible, button.send-number:focus-visible { outline: 2px solid @ok; outline-offset: 2px; }
button.send-number { min-width: 48px; min-height: 63px; padding: 1px 0 0; border-radius: 12px; border: none; box-shadow: none; font-size: 2.25rem; font-weight: 600; font-feature-settings: 'tnum'; }
/* The menu \"Other ways\", as drawn in 9a-other-ways: 296 wide, rows of 52. */
.send-ways > button { font-size: 0.975rem; font-weight: 600; line-height: 1.5rem; min-height: 20px; padding: 7px 8px 7px 12px; border-radius: 999px; border: none; box-shadow: none; color: @text_hi; }
.send-ways > button:focus-visible { outline: 2px solid @ok; outline-offset: 2px; }
popover.send-menu > contents { padding: 6px; border-radius: 12px; background-color: @popover_bg_color; color: @text_hi; }
button.send-choice { min-height: 40px; padding: 6px 10px; border: none; border-radius: 8px; background: none; box-shadow: none; font-weight: normal; }
button.send-choice:hover { background-color: @row_hover; }
button.send-choice:focus-visible { outline: 2px solid @ok; outline-offset: -2px; }
button.send-choice.off { opacity: 1; }
button.send-choice.off .send-row-title { color: @text_lo; }
.send-plate { border-radius: 10px; box-shadow: 0 0 0 1px @border_ui; }
.send-plate.code { background-color: #ffffff; }
.send-plate.type { color: @text_lo; background-color: @bg_raised; }
";

/// The colours that differ by look and are not shared tokens: the quiet button and the window buttons.
fn fill_css(dark: bool) -> String {
    let fill = if dark { "@border_ui" } else { "#eceef1" };
    let window = if dark { "@border_ui" } else { "#f0f0f1" };
    format!("button.send-button, button.send-number, .send-ways > button, button.send-choice.on {{ background-color: {fill}; }} button.send-wb {{ background-color: {window}; }}")
}

struct RowParts {
    title: gtk4::Label,
    sub: gtk4::Label,
    bar: Option<gtk4::ProgressBar>,
    /// The row itself, when it is a button.
    whole: Option<gtk4::Button>,
}

/// The labels that change while a screen stays up.
struct Parts {
    key: (Kind, u8),
    title: gtk4::Label,
    rows: Vec<RowParts>,
}

struct State {
    model: Model,
    path: PathBuf,
    mime: String,
    file: Option<Arc<std::fs::File>>,
    preview: Arc<Preview>,
    picture: Option<Arc<Vec<u8>>>,
    session: Option<Session>,
    /// An ended session the next one must wait for.
    stale: Option<Session>,
    /// Told apart from an earlier session's late events.
    number: u64,
    /// The time of day the download ended, as shown.
    finished: String,
}

pub struct Window {
    app: adw::Application,
    window: adw::ApplicationWindow,
    setup: Setup,
    state: RefCell<State>,
    parts: RefCell<Option<Parts>>,
    last: Cell<Option<(Kind, u8)>>,
    body: gtk4::Box,
    controls: gtk4::Box,
    columns: RefCell<Option<gtk4::Box>>,
    narrow: Cell<bool>,
    /// Too little width for two buttons side by side in the right column.
    tight: Cell<bool>,
    acts: RefCell<Option<gtk4::Box>>,
    shown: Cell<Instant>,
    ticking: RefCell<Option<glib::SourceId>>,
    watching: RefCell<Option<glib::SourceId>>,
    /// Looks whether this computer is still where the code is offered.
    staying: RefCell<Option<glib::SourceId>>,
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    /// The cookie from the power service while sleep is held off.
    awake: Rc<Cell<Option<u32>>>,
    asked_awake: Cell<bool>,
    busy: RefCell<Option<gio::ApplicationBusyGuard>>,
    announced_minute: Cell<bool>,
    /// A screen set up by hand for a picture: no clock, no programs.
    frozen: Cell<Option<f64>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Window>>> = const { RefCell::new(None) };
    /// The file dialog is open: the program does not end under it.
    static ASKING: Cell<bool> = const { Cell::new(false) };
}

pub fn current() -> Option<Rc<Window>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Bring the window forward, unless there is none or it has been closed.
pub fn present() -> bool {
    let shown = current().filter(|w| !w.state.borrow().model.hidden);
    if let Some(window) = &shown {
        window.window.present();
    }
    shown.is_some()
}

pub fn asking() -> bool {
    ASKING.get()
}

/// The file dialog opened, or closed with nothing chosen.
pub fn set_asking(open: bool) {
    ASKING.set(open);
    if !open {
        if let Some(window) = current() {
            window.quit_if_done();
        }
    }
}

/// Run on the window's thread, from any thread.
pub fn later(run: impl FnOnce(&Rc<Window>) + Send + 'static) {
    glib::idle_add_once(move || {
        if let Some(window) = current() {
            run(&window);
        }
    });
}

struct Picked {
    file: File,
    mime: String,
    handle: Option<Arc<std::fs::File>>,
}

fn pick(path: &std::path::Path) -> Picked {
    let opened = files::open(path);
    if let Err(why) = &opened {
        // Not its name: the log outlives the file, and other programs may read it.
        eprintln!("nizho-send: the file could not be opened: {why}");
    }
    let name = files::shown_name(path);
    // By name and by the first bytes, read without moving the file's position.
    let mut head = [0u8; 4096];
    let read = opened.as_ref().ok().and_then(|(f, _)| f.read_at(&mut head, 0).ok()).unwrap_or(0);
    let (content_type, _) = gio::content_type_guess(Some(path), &head[..read]);
    let mime = gio::content_type_get_mime_type(&content_type).map(Into::into).unwrap_or_else(|| "application/octet-stream".to_string());
    let kind = gio::content_type_get_description(&content_type).to_string();
    let readable = opened.is_ok();
    let (handle, size) = match opened {
        Ok((file, size)) => (Some(Arc::new(file)), size),
        Err(_) => (None, 0),
    };
    Picked { file: File { name, kind, mime: mime.clone(), size, readable }, mime, handle }
}

fn start_preview(picked: &Picked) -> Arc<Preview> {
    let preview = Arc::new(Preview::default());
    let (made, handle, mime) = (preview.clone(), picked.handle.clone(), picked.mime.clone());
    std::thread::spawn(move || {
        let picture = handle.and_then(|f| crate::preview::make(&f, &mime)).map(Arc::new);
        made.set(picture.clone());
        later(move |w| w.got_preview(&made, picture));
    });
    preview
}

/// Send this file: in a new window, or in the open one if no phone has opened what it shows.
pub fn open(app: &adw::Application, setup: impl FnOnce() -> Setup, path: PathBuf) {
    if let Some(window) = current() {
        if window.state.borrow().model.replaceable() {
            window.replace(path);
        }
        window.window.present();
        return;
    }
    let window = Window::new(app, setup(), path);
    CURRENT.with(|c| *c.borrow_mut() = Some(window.clone()));
    window.window.present();
    window.render();
    theme::preview_shot(&window.window);
}

impl Window {
    fn new(app: &adw::Application, setup: Setup, path: PathBuf) -> Rc<Window> {
        theme::follow_look();
        let manager = adw::StyleManager::default();
        let provider = gtk4::CssProvider::new();
        provider.load_from_string(&format!("{CSS}{}", fill_css(manager.is_dark())));
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }

        #[cfg(debug_assertions)]
        crate::test::text();
        // Larger text gets a larger window: nobody can widen it by hand to read a cut-off line.
        let dots = gtk4::Settings::default().map_or(1.0, |s| f64::from(s.gtk_xft_dpi()) / (96.0 * 1024.0)).max(1.0);
        let text = dots * theme::text_scale();
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(TITLE)
            .default_width((680.0 * text) as i32)
            // 392 at the usual text size; the picture does not grow, only the lines do.
            .default_height((216.0 + 176.0 * text) as i32)
            // One size: a bigger window would only be empty. A small screen still makes it smaller.
            .resizable(false)
            .width_request(360)
            .height_request(240)
            .build();
        window.add_css_class("send-window");
        nizho_shell_common::focus::keep_ring(&window);
        #[cfg(debug_assertions)]
        crate::test::size(&window);
        let body = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&body)
            .build();
        let handle = gtk4::WindowHandle::new();
        handle.set_child(Some(&scroll));
        let overlay = gtk4::Overlay::new();
        overlay.set_child(Some(&handle));
        // The window has one size, so there is nothing to maximise.
        let controls = gtk4::Box::new(gtk4::Orientation::Horizontal, 13);
        controls.set_halign(gtk4::Align::End);
        controls.set_valign(gtk4::Align::Start);
        controls.set_margin_top(11);
        controls.set_margin_end(11);
        overlay.add_overlay(&controls);
        window.set_content(Some(&overlay));

        let picked = pick(&path);
        let preview = start_preview(&picked);
        let (model, effects) = Model::by(way::remembered(), picked.file, setup.network.current(), None);
        let this = Rc::new(Window {
            app: app.clone(),
            window: window.clone(),
            setup,
            state: RefCell::new(State {
                model,
                path,
                mime: picked.mime,
                file: picked.handle,
                preview,
                picture: None,
                session: None,
                stale: None,
                number: 0,
                finished: String::new(),
            }),
            parts: RefCell::new(None),
            last: Cell::new(None),
            body,
            controls,
            columns: RefCell::new(None),
            narrow: Cell::new(false),
            tight: Cell::new(false),
            acts: RefCell::new(None),
            shown: Cell::new(Instant::now()),
            ticking: RefCell::new(None),
            watching: RefCell::new(None),
            staying: RefCell::new(None),
            hold: RefCell::new(Some(app.hold())),
            awake: Rc::new(Cell::new(None)),
            asked_awake: Cell::new(false),
            busy: RefCell::new(None),
            announced_minute: Cell::new(false),
            frozen: Cell::new(None),
        });

        // The last one that matches wins. Below 600, two columns leave no room for two buttons.
        let below = |width: f64| {
            adw::Breakpoint::new(adw::BreakpointCondition::new_length(
                adw::BreakpointConditionLengthType::MaxWidth,
                width,
                adw::LengthUnit::Px,
            ))
        };
        let tight = below(599.0);
        tight.connect_apply(glib::clone!(#[weak] this, move |_| this.set_tight(true)));
        tight.connect_unapply(glib::clone!(#[weak] this, move |_| this.set_tight(false)));
        window.add_breakpoint(tight);
        let narrow = below(559.0);
        narrow.connect_apply(glib::clone!(#[weak] this, move |_| this.set_narrow(true)));
        narrow.connect_unapply(glib::clone!(#[weak] this, move |_| this.set_narrow(false)));
        window.add_breakpoint(narrow);
        window.connect_close_request(glib::clone!(#[weak] this, #[upgrade_or] glib::Propagation::Proceed, move |_| {
            this.event(Event::CloseWindow);
            glib::Propagation::Stop
        }));
        manager.connect_dark_notify(glib::clone!(#[weak] this, move |m| {
            provider.load_from_string(&format!("{CSS}{}", fill_css(m.is_dark())));
            // The icons carry their colour.
            this.window_buttons();
            this.redraw();
        }));
        this.window_buttons();
        this.carry_out(effects);
        this
    }

    fn now(&self) -> f64 {
        self.frozen.get().unwrap_or_else(since_boot)
    }

    /// Another file, in this window.
    fn replace(self: &Rc<Self>, path: PathBuf) {
        let picked = pick(&path);
        let preview = start_preview(&picked);
        let (model, effects) = Model::by(way::remembered(), picked.file, self.setup.network.current(), None);
        {
            let mut s = self.state.borrow_mut();
            s.retire();
            s.model = model;
            s.path = path;
            s.mime = picked.mime;
            s.file = picked.handle;
            s.preview = preview;
            s.picture = None;
        }
        // A new file is a new screen, even of the same kind.
        self.last.set(None);
        if self.hold.borrow().is_none() {
            *self.hold.borrow_mut() = Some(self.app.hold());
        }
        self.redraw();
        self.carry_out(effects);
    }

    fn got_preview(self: &Rc<Self>, made: &Arc<Preview>, picture: Option<Arc<Vec<u8>>>) {
        {
            let mut s = self.state.borrow_mut();
            if !Arc::ptr_eq(&s.preview, made) || picture.is_none() {
                return;
            }
            s.picture = picture;
        }
        // The same screen with its picture: the settling time does not start again.
        let shown = self.shown.get();
        self.redraw();
        self.shown.set(shown);
    }

    pub fn event(self: &Rc<Self>, event: Event) {
        let now = self.now();
        let failed_before = self.state.borrow().model.mark_failed;
        let effects = {
            let mut s = self.state.borrow_mut();
            let before = s.model.kind;
            let effects = s.model.apply(event, now);
            if s.model.kind == Kind::Sent && before != Kind::Sent {
                s.finished = glib::DateTime::now_local()
                    .and_then(|t| t.format("%l:%M %p"))
                    .map(|t| t.trim().to_string())
                    .unwrap_or_default();
            }
            effects
        };
        self.carry_out(effects);
        self.render();
        if !failed_before && self.state.borrow().model.mark_failed {
            let v = view(&self.state.borrow().model, now, "");
            if let Some(row) = v.rows.iter().find(|r| r.action == Some(Action::MarkHome)) {
                self.announce(&row.sub);
            }
        }
    }

    fn carry_out(self: &Rc<Self>, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Start(reach) => self.start(reach),
                Effect::Choose(number) => {
                    if let Some(session) = &self.state.borrow().session {
                        session.choose(number);
                    }
                }
                Effect::Remember(way) => way::remember(way),
                Effect::TellStop => {
                    if let Some(session) = &self.state.borrow().session {
                        session.stop();
                    }
                }
                Effect::Cancel => {
                    if let Some(session) = &self.state.borrow().session {
                        session.end();
                    }
                }
                Effect::MarkHome(reach) => {
                    let network = self.setup.network.clone();
                    std::thread::spawn(move || {
                        let code = network.mark_home(&reach);
                        let net = network.current();
                        later(move |w| w.event(Event::Marked { code, net }));
                    });
                }
                Effect::OpenWifi => {
                    match std::process::Command::new("nizho-wifi").spawn() {
                        // Collected when it closes, so it does not stay as a zombie.
                        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
                        Err(why) => eprintln!("nizho-send: nizho-wifi: {why}"),
                    }
                }
                Effect::Again => {
                    let (path, allowed, wanted) = {
                        let s = self.state.borrow();
                        (s.path.clone(), s.model.allowed.clone(), s.model.wanted)
                    };
                    let picked = pick(&path);
                    let preview = start_preview(&picked);
                    let (model, effects) = Model::by(wanted, picked.file, self.setup.network.current(), allowed);
                    {
                        let mut s = self.state.borrow_mut();
                        s.retire();
                        s.model = model;
                        s.mime = picked.mime;
                        s.file = picked.handle;
                        s.preview = preview;
                    }
                    self.redraw();
                    self.carry_out(effects);
                }
                Effect::Hide => {
                    self.window.set_visible(false);
                    self.keep_awake(false);
                    self.busy(false);
                    self.quit_if_done();
                }
            }
        }
    }

    fn quit_if_done(&self) {
        let (done, closing) = {
            let s = self.state.borrow();
            (s.model.hidden && s.session.is_none() && !asking(), s.stale.as_ref().is_some_and(|s| !s.finished()))
        };
        if !done {
            return;
        }
        // An ended session still closing its port is looked at again, not waited for here.
        if closing {
            glib::timeout_add_local_once(Duration::from_millis(100), || {
                if let Some(window) = current() {
                    window.quit_if_done();
                }
            });
            return;
        }
        self.hold.borrow_mut().take();
        self.app.quit();
    }

    fn start(self: &Rc<Self>, reach: Reach) {
        let mut s = self.state.borrow_mut();
        let Some(file) = s.file.clone() else { return };
        s.retire();
        s.number += 1;
        let number = s.number;
        let config = session::Config {
            helper: self.setup.helper.clone(),
            way: s.model.way,
            program: match s.model.way {
                Way::Browser => self.setup.page.clone(),
                Way::QuickShare => self.setup.quick.clone(),
            },
            interface: reach.interface,
            address: reach.address,
            file,
            name: s.model.file.name.clone(),
            kind: s.model.file.kind.clone(),
            mime: s.mime.clone(),
            size: s.model.file.size,
            preview: s.preview.clone(),
            seconds: self.setup.seconds,
            helper_wait: self.setup.helper_wait,
        };
        let previous = s.stale.take();
        s.session = Some(Session::start(config, previous, move |event| {
            later(move |w| w.from_session(number, event));
        }));
    }

    fn from_session(self: &Rc<Self>, number: u64, event: Event) {
        if number != self.state.borrow().number {
            return;
        }
        let gone = event == Event::Gone;
        if gone {
            // Its thread is finishing: the handle can go.
            self.state.borrow_mut().session = None;
        }
        self.event(event);
        if gone {
            self.quit_if_done();
        }
    }

    fn keep_awake(&self, on: bool) {
        if on == self.asked_awake.replace(on) {
            return;
        }
        let Some(bus) = self.app.dbus_connection() else { return };
        const NAME: &str = "org.freedesktop.PowerManagement.Inhibit";
        const PATH: &str = "/org/freedesktop/PowerManagement/Inhibit";
        let (awake, asked) = (self.awake.clone(), self.asked_awake.clone());
        if on {
            let release = bus.clone();
            bus.call(
                Some(NAME),
                PATH,
                NAME,
                "Inhibit",
                Some(&("org.nizho.send", TITLE).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                5000,
                gio::Cancellable::NONE,
                move |reply| {
                    let cookie = reply.ok().and_then(|v| v.child_value(0).get::<u32>());
                    let Some(cookie) = cookie else { return };
                    // Over before the answer came: give it straight back.
                    if asked.get() && awake.get().is_none() {
                        awake.set(Some(cookie));
                    } else {
                        release.call(Some(NAME), PATH, NAME, "UnInhibit", Some(&(cookie,).to_variant()), None,
                            gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE, |_| {});
                    }
                },
            );
        } else if let Some(cookie) = awake.take() {
            bus.call(Some(NAME), PATH, NAME, "UnInhibit", Some(&(cookie,).to_variant()), None,
                gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE, |_| {});
        }
    }

    /// The application says "busy" on the bus while a code is up or the file is going: the screen saver waits.
    fn busy(&self, on: bool) {
        let mut guard = self.busy.borrow_mut();
        if on != guard.is_some() {
            *guard = on.then(|| self.app.mark_busy());
        }
    }

    fn set_narrow(&self, narrow: bool) {
        self.narrow.set(narrow);
        if let Some(columns) = &*self.columns.borrow() {
            arrange(columns, narrow);
        }
        self.stack_buttons();
    }

    fn set_tight(&self, tight: bool) {
        self.tight.set(tight);
        self.stack_buttons();
    }

    fn stack_buttons(&self) {
        if let Some(acts) = &*self.acts.borrow() {
            let stacked = self.tight.get() && !self.narrow.get();
            acts.set_orientation(if stacked { gtk4::Orientation::Vertical } else { gtk4::Orientation::Horizontal });
        }
    }

    fn redraw(self: &Rc<Self>) {
        self.parts.borrow_mut().take();
        self.render();
    }

    /// Bring the window up to date: in place while the screen stays the same, so that focus and
    /// the screen reader are not disturbed.
    fn render(self: &Rc<Self>) {
        let (v, key, hidden, awake, busy, remaining, live, waiting_for_network) = {
            let s = self.state.borrow();
            let now = self.now();
            let m = &s.model;
            let key = (m.kind, m.look());
            (view(m, now, &s.finished), key, m.hidden, m.keep_awake(), m.kind.live(), m.remaining(now),
                matches!(m.kind, Kind::Waiting | Kind::Found | Kind::Choose | Kind::TapDownload),
                matches!(m.kind, Kind::NotHome | Kind::Offline))
        };
        if hidden {
            self.timers(false, false);
            self.stay(false);
            return;
        }
        self.keep_awake(awake && self.frozen.get().is_none());
        self.busy(busy && self.frozen.get().is_none());
        let same = self.parts.borrow().as_ref().map(|p| p.key);
        if same == Some(key) {
            self.update(&v);
        } else {
            // `redraw` leaves no key: the screen before it is remembered separately.
            let new_screen = self.last.replace(Some(key)) != Some(key);
            self.build(&v, key);
            if new_screen {
                self.shown.set(Instant::now());
                self.announced_minute.set(false);
                self.announce(&format!("{}. {}", v.title, v.sub));
                crate::test::screen(self, &v, key);
            }
        }
        if live && remaining <= 60 && remaining > 0 && !self.announced_minute.replace(true) {
            if let Some(row) = v.rows.iter().find(|r| matches!(r.end, RowEnd::Button(..))) {
                self.announce(&row.title);
            }
        }
        if self.frozen.get().is_none() {
            self.timers(live || key.0 == Kind::Sending, waiting_for_network);
            self.stay(live || key.0 == Kind::Sending);
        }
    }

    fn announce(&self, message: &str) {
        self.body.announce(message, gtk4::AccessibleAnnouncementPriority::Medium);
    }

    /// A clock only while a time is on screen, and a look at the network only while waiting for one.
    fn timers(self: &Rc<Self>, clock: bool, network: bool) {
        let weak = Rc::downgrade(self);
        let mut ticking = self.ticking.borrow_mut();
        if clock && ticking.is_none() {
            let weak = weak.clone();
            // Whole seconds, so the wake-ups are shared with other timers.
            *ticking = Some(glib::timeout_add_seconds_local(1, move || {
                let Some(this) = weak.upgrade() else { return glib::ControlFlow::Break };
                this.render();
                glib::ControlFlow::Continue
            }));
        } else if !clock {
            if let Some(id) = ticking.take() {
                id.remove();
            }
        }
        let mut watching = self.watching.borrow_mut();
        if network && watching.is_none() {
            *watching = Some(glib::timeout_add_local(Duration::from_secs(2), move || {
                let Some(this) = weak.upgrade() else { return glib::ControlFlow::Break };
                let (network, number) = (this.setup.network.clone(), this.state.borrow().number);
                std::thread::spawn(move || {
                    let reach = network.current();
                    later(move |w| {
                        if w.state.borrow().number == number {
                            w.event(Event::Network(reach));
                        }
                    });
                });
                glib::ControlFlow::Continue
            }));
        } else if !network {
            if let Some(id) = watching.take() {
                id.remove();
            }
        }
    }

    fn stay(self: &Rc<Self>, on: bool) {
        let mut staying = self.staying.borrow_mut();
        if on && staying.is_none() {
            let weak = Rc::downgrade(self);
            *staying = Some(glib::timeout_add_seconds_local(3, move || {
                let Some(this) = weak.upgrade() else { return glib::ControlFlow::Break };
                let (number, reach) = (this.state.borrow().number, this.state.borrow().model.net.clone());
                let Some(reach) = reach else { return glib::ControlFlow::Continue };
                let network = this.setup.network.clone();
                std::thread::spawn(move || {
                    if network.still(&reach) == Some(false) {
                        later(move |w| {
                            if w.state.borrow().number == number {
                                w.event(Event::Moved);
                            }
                        });
                    }
                });
                glib::ControlFlow::Continue
            }));
        } else if !on {
            if let Some(id) = staying.take() {
                id.remove();
            }
        }
    }

    fn update(&self, v: &View) {
        let parts = self.parts.borrow();
        let Some(parts) = &*parts else { return };
        let set = |label: &gtk4::Label, text: &str| {
            if label.text() != text {
                label.set_text(text);
            }
        };
        set(&parts.title, v.title);
        for (row, new) in parts.rows.iter().zip(&v.rows) {
            set(&row.title, &new.title);
            set(&row.sub, &new.sub);
            row.sub.set_visible(!new.sub.is_empty());
            if let Some(whole) = &row.whole {
                whole.update_property(&[gtk4::accessible::Property::Label(&format!("{}. {}", new.title, new.sub))]);
            }
            if let (Some(bar), Some(done)) = (&row.bar, new.bar) {
                bar.set_fraction(done);
            }
        }
    }

    /// A press on a button or row of this window.
    fn press(self: &Rc<Self>, action: Action) {
        if self.shown.get().elapsed() >= SETTLE {
            self.event(Event::Press(action));
        }
    }

    fn button(self: &Rc<Self>, label: &str, action: Action, ink: bool) -> gtk4::Button {
        let button = gtk4::Button::with_label(label);
        button.add_css_class("send-button");
        if ink {
            button.add_css_class("ink");
        }
        button.set_valign(gtk4::Align::Center);
        button.connect_clicked(glib::clone!(#[weak(rename_to = this)] self, move |_| this.press(action)));
        button
    }

    fn colour(&self, warn: bool, ok: bool) -> &'static str {
        match (adw::StyleManager::default().is_dark(), warn, ok) {
            (false, true, _) => "#b45309",
            (true, true, _) => "#fbbf5c",
            (false, _, true) => "#1f7a5c",
            (true, _, true) => "#4db491",
            (false, ..) => "#5c5c5c",
            (true, ..) => "#a6a6a6",
        }
    }

    fn icon(&self, name: &str, size: i32, colour: &str) -> gtk4::Image {
        let image = gtk4::Image::new();
        image.set_pixel_size(size);
        image.set_accessible_role(gtk4::AccessibleRole::Presentation);
        let pixels = size * self.window.scale_factor().max(1);
        let svg = icon_svg(name).replacen("<svg ", &format!("<svg width=\"{pixels}\" height=\"{pixels}\" "), 1).replace("currentColor", colour);
        match gdk::Texture::from_bytes(&glib::Bytes::from_owned(svg.into_bytes())) {
            Ok(texture) => image.set_paintable(Some(&texture)),
            Err(why) => eprintln!("nizho-send: icon {name}: {why}"),
        }
        image
    }

    /// Minimise and close, as in the pictures: drawn here, since a theme's own differ in size and weight.
    fn window_buttons(&self) {
        while let Some(old) = self.controls.first_child() {
            self.controls.remove(&old);
        }
        let colour = if adw::StyleManager::default().is_dark() { "#f1f1f1" } else { "#5c5c5c" };
        for (icon, words) in [("minus", "Minimize"), ("x", "Close")] {
            let button = gtk4::Button::builder().child(&self.icon(icon, 14, colour)).tooltip_text(words).build();
            button.add_css_class("send-wb");
            button.update_property(&[gtk4::accessible::Property::Label(words)]);
            let window = self.window.clone();
            button.connect_clicked(move |_| if icon == "x" { window.close() } else { window.minimize() });
            self.controls.append(&button);
        }
    }

    fn plate(&self, v: &View) -> gtk4::Box {
        let plate = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        plate.add_css_class("send-plate");
        plate.set_size_request(296, 296);
        plate.set_halign(gtk4::Align::Start);
        plate.set_valign(gtk4::Align::Start);
        plate.set_overflow(gtk4::Overflow::Hidden);
        let picture = |texture: &gdk::Texture, label: &str| {
            let image = gtk4::Image::from_paintable(Some(texture));
            image.set_pixel_size(296);
            image.set_accessible_role(gtk4::AccessibleRole::Img);
            image.update_property(&[gtk4::accessible::Property::Label(label)]);
            image
        };
        let s = self.state.borrow();
        match &v.left {
            Left::Code(url) => {
                plate.add_css_class("code");
                let side = (296.0 * f64::from(self.window.scale_factor().max(1))) as usize;
                if let Some(code) = Code::new(url) {
                    let pixels = glib::Bytes::from_owned(code.pixels(side));
                    let texture = gdk::MemoryTexture::new(side as i32, side as i32, gdk::MemoryFormat::R8g8b8, &pixels, side * 3);
                    plate.append(&picture(texture.upcast_ref(), CODE_LABEL));
                }
            }
            Left::Empty => plate.add_css_class("code"),
            Left::Preview(icon) => {
                let texture = s.picture.as_ref().and_then(|p| gdk::Texture::from_bytes(&glib::Bytes::from(p.as_slice())).ok());
                match texture {
                    Some(texture) => plate.append(&picture(&texture, &s.model.file.name)),
                    None => {
                        plate.add_css_class("type");
                        let icon = self.icon(icon, 112, self.colour(false, false));
                        icon.set_vexpand(true);
                        icon.set_valign(gtk4::Align::Center);
                        plate.append(&icon);
                    }
                }
            }
        }
        plate
    }

    fn row(self: &Rc<Self>, row: &Row, last: bool) -> (gtk4::Widget, RowParts, Option<gtk4::Button>) {
        let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        line.add_css_class("send-row");
        if last {
            line.add_css_class("last");
        }
        if row.off {
            line.add_css_class("off");
        }
        let icon = self.icon(row.icon, 20, self.colour(row.warn_icon, false));
        icon.set_valign(gtk4::Align::Center);
        line.append(&icon);
        let text = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        text.set_hexpand(true);
        text.set_valign(gtk4::Align::Center);
        let title = one_line(&row.title, "send-row-title");
        if row.icon == "timer" {
            title.add_css_class("send-clock");
        }
        let sub = wrapped(&row.sub, "send-row-sub");
        sub.set_visible(!row.sub.is_empty());
        text.append(&title);
        text.append(&sub);
        let bar = row.bar.map(|done| {
            let bar = gtk4::ProgressBar::new();
            bar.add_css_class("send-bar");
            bar.set_fraction(done);
            text.append(&bar);
            bar
        });
        line.append(&text);
        let mut button = None;
        match row.end {
            RowEnd::None => {}
            RowEnd::Button(label, action) => {
                let b = self.button(label, action, false);
                button = Some(b.clone());
                line.append(&b);
            }
            RowEnd::Check => line.append(&self.icon("check", 20, self.colour(false, true))),
            RowEnd::Warn => line.append(&self.icon("warning-circle", 20, self.colour(true, false))),
            RowEnd::Chevron => line.append(&self.icon("caret-right", 16, self.colour(false, false))),
        }
        let mut pressable = None;
        let widget: gtk4::Widget = match row.action {
            Some(action) => {
                let whole = gtk4::Button::new();
                whole.add_css_class("send-rowbutton");
                whole.set_child(Some(&line));
                whole.update_property(&[gtk4::accessible::Property::Label(&format!("{}. {}", row.title, row.sub))]);
                whole.connect_clicked(glib::clone!(#[weak(rename_to = this)] self, move |_| this.press(action)));
                button = Some(whole.clone());
                pressable = Some(whole.clone());
                whole.upcast()
            }
            None => line.upcast(),
        };
        (widget, RowParts { title, sub, bar, whole: pressable }, button)
    }

    /// The button at the bottom right, and its menu.
    fn other_ways(self: &Rc<Self>, ways: &[Choice]) -> gtk4::MenuButton {
        let list = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        list.set_size_request(284, -1);
        let menu = gtk4::Popover::builder().child(&list).has_arrow(false).halign(gtk4::Align::End).build();
        menu.add_css_class("send-menu");
        menu.set_offset(0, 6);
        for way in ways {
            let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
            line.append(&self.icon(way.icon, 20, self.colour(false, false)));
            let text = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
            text.set_hexpand(true);
            text.append(&one_line(way.title, "send-row-title"));
            text.append(&wrapped(way.sub, "send-row-sub"));
            line.append(&text);
            if way.on {
                line.append(&self.icon("check", 20, self.colour(false, true)));
            }
            let whole = gtk4::Button::builder().child(&line).build();
            whole.add_css_class("send-choice");
            for (set, class) in [(way.on, "on"), (way.off, "off")] {
                if set {
                    whole.add_css_class(class);
                }
            }
            whole.set_sensitive(!way.off);
            let chosen = if way.on { ". Chosen" } else { "" };
            whole.update_property(&[gtk4::accessible::Property::Label(&format!("{}. {}{chosen}", way.title, way.sub))]);
            let action = Action::Use(way.way);
            whole.connect_clicked(glib::clone!(#[weak(rename_to = this)] self, #[weak] menu, move |_| {
                menu.popdown();
                this.press(action);
            }));
            list.append(&whole);
        }
        let face = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
        face.append(&gtk4::Label::new(Some("Other ways")));
        face.append(&self.icon("caret-down", 12, if adw::StyleManager::default().is_dark() { "#f1f1f1" } else { "#111111" }));
        let button = gtk4::MenuButton::builder().child(&face).popover(&menu).valign(gtk4::Align::End).build();
        button.add_css_class("send-ways");
        button.update_property(&[gtk4::accessible::Property::Label("Other ways")]);
        button
    }

    fn build(self: &Rc<Self>, v: &View, key: (Kind, u8)) {
        while let Some(child) = self.body.first_child() {
            self.body.remove(&child);
        }
        let columns = gtk4::Box::new(gtk4::Orientation::Horizontal, 24);
        columns.set_margin_start(24);
        columns.set_margin_end(24);
        columns.set_margin_top(24);
        columns.set_margin_bottom(24);
        columns.set_vexpand(true);

        let left = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        left.set_halign(gtk4::Align::Center);
        left.set_size_request(296, -1);
        // Or the labels under the picture would make this column take spare width.
        left.set_hexpand(false);
        left.append(&self.plate(v));
        let under = |label: gtk4::Label, top: i32| {
            label.set_margin_top(top);
            left.append(&label);
        };
        match &v.under {
            Under::Name(name, kind) => {
                under(one_line(name, "send-under-name"), 12);
                if !kind.is_empty() {
                    under(wrapped(kind, "send-foot"), 0);
                }
            }
            Under::Text(text) => under(wrapped(text, "send-foot"), 12),
            Under::Address(url) => {
                // The key is the part after #. Typed, it goes into the page, not into the address.
                let (plain, key) = url.split_once("/#").unwrap_or((url.as_str(), ""));
                let line = wrapped("", "send-under-name");
                line.add_css_class("send-address");
                let quiet = self.colour(false, false);
                line.set_markup(&format!("<span size='92%' weight='normal' color='{quiet}'>No camera? Open </span>{}", glib::markup_escape_text(plain)));
                line.set_selectable(true);
                under(line, 12);
                if !key.is_empty() {
                    let groups: Vec<&str> = (0..key.len()).step_by(5).filter_map(|i| key.get(i..(i + 5).min(key.len()))).collect();
                    let shown = wrapped(&format!("Key: {}", groups.join(" ")), "send-under-name");
                    shown.set_selectable(true);
                    under(shown, 0);
                }
            }
            Under::Nothing => {}
        }

        let right = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        // 312 as drawn at 680; narrower between there and one column.
        right.set_size_request(192, -1);
        right.set_hexpand(true);
        // One less, and one more under the title: its letters then stand where they are drawn.
        right.set_margin_top(5);
        // A plain label cannot take the focus, so it sits in a box that can.
        let heading = gtk4::Box::builder()
            .accessible_role(gtk4::AccessibleRole::Heading)
            .focusable(true)
            .css_classes(["send-heading"])
            .build();
        heading.update_property(&[gtk4::accessible::Property::Label(v.title)]);
        let title = wrapped(v.title, "send-title");
        heading.append(&title);
        right.append(&heading);
        let sub = wrapped(&v.sub, "send-sub");
        sub.set_margin_top(5);
        right.append(&sub);

        let mut focus: Option<gtk4::Widget> = (v.focus == Focus::Title).then(|| heading.clone().upcast());
        if !v.numbers.is_empty() {
            let numbers = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
            numbers.set_homogeneous(true);
            numbers.set_margin_top(12);
            for (shown, n) in v.numbers.clone() {
                let b = gtk4::Button::with_label(&shown);
                b.add_css_class("send-number");
                b.update_property(&[gtk4::accessible::Property::Label(&format!("Number {shown}"))]);
                b.connect_clicked(glib::clone!(#[weak(rename_to = this)] self, move |_| this.press(Action::Choose(n))));
                numbers.append(&b);
            }
            right.append(&numbers);
        }

        let mut acts = None;
        let mut rows = Vec::new();
        if !v.rows.is_empty() {
            let list = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
            list.add_css_class("send-list");
            list.set_margin_top(12);
            for (i, row) in v.rows.iter().enumerate() {
                let (widget, parts, button) = self.row(row, i + 1 == v.rows.len());
                list.append(&widget);
                rows.push(parts);
                let wanted = match (v.focus, &row.end) {
                    (Focus::Row(at), _) => i == at,
                    (Focus::Button(label), RowEnd::Button(own, _)) => label == *own,
                    _ => false,
                };
                if wanted {
                    focus = button.map(Cast::upcast);
                }
            }
            right.append(&list);
        }
        if !v.foot.is_empty() {
            let foot = wrapped(&v.foot, "send-foot");
            foot.set_vexpand(true);
            foot.set_valign(gtk4::Align::End);
            if v.ways.is_empty() {
                foot.set_margin_top(12);
                right.append(&foot);
            } else {
                let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
                // Three lines of text beside the button need a little of the usual 12.
                line.set_margin_top(8);
                line.append(&foot);
                line.append(&self.other_ways(&v.ways));
                right.append(&line);
            }
        }
        if !v.buttons.is_empty() {
            let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            buttons.set_halign(gtk4::Align::End);
            buttons.set_valign(gtk4::Align::End);
            buttons.set_vexpand(true);
            buttons.set_margin_top(12);
            for &(label, action, ink) in &v.buttons {
                let b = self.button(label, action, ink);
                if v.focus == Focus::Button(label) {
                    focus = Some(b.clone().upcast());
                }
                buttons.append(&b);
            }
            right.append(&buttons);
            acts = Some(buttons);
        }

        // Never wider than the picture, however long the line under it.
        let clamp = adw::Clamp::builder().maximum_size(296).tightening_threshold(296).child(&left).build();
        columns.append(&clamp);
        columns.append(&right);
        arrange(&columns, self.narrow.get());
        self.body.append(&columns);
        *self.columns.borrow_mut() = Some(columns);
        *self.acts.borrow_mut() = acts;
        self.stack_buttons();
        *self.parts.borrow_mut() = Some(Parts { key, title, rows });
        if let Some(widget) = focus {
            widget.grab_focus();
        }
    }

    /// For the tests and the pictures: set a screen up by hand.
    #[cfg(debug_assertions)]
    pub fn pose(self: &Rc<Self>, model: Model, now: f64, finished: &str) {
        self.frozen.set(Some(now));
        {
            let mut s = self.state.borrow_mut();
            s.retire();
            s.number += 1;
            s.model = model;
            s.finished = finished.into();
        }
        self.timers(false, false);
        self.redraw();
    }

    #[cfg(debug_assertions)]
    pub fn model(&self) -> Model {
        self.state.borrow().model.clone()
    }

    #[cfg(debug_assertions)]
    pub fn gtk(&self) -> &adw::ApplicationWindow {
        &self.window
    }
}

impl State {
    /// End the running session, keeping it for the next one to wait for.
    fn retire(&mut self) {
        if let Some(session) = self.session.take() {
            session.end();
            // Late events from it are not for the next screen.
            self.number += 1;
            self.stale = Some(session);
        }
    }
}

/// Side by side, or one column in a narrow window, with room above it for the window buttons.
fn arrange(columns: &gtk4::Box, narrow: bool) {
    columns.set_orientation(if narrow { gtk4::Orientation::Vertical } else { gtk4::Orientation::Horizontal });
    columns.set_margin_top(if narrow { 44 } else { 24 });
}

fn label(text: &str, class: &str) -> gtk4::Label {
    let label = gtk4::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    // The column gives the width, not the text.
    label.set_max_width_chars(1);
    label.set_hexpand(true);
    label.set_halign(gtk4::Align::Fill);
    label
}

fn wrapped(text: &str, class: &str) -> gtk4::Label {
    let l = label(text, class);
    l.set_wrap(true);
    l.set_wrap_mode(pango::WrapMode::WordChar);
    l
}

/// A name, cut in the middle so that its end still shows.
fn one_line(text: &str, class: &str) -> gtk4::Label {
    let l = label(text, class);
    l.add_css_class("send-one-line");
    l.set_ellipsize(pango::EllipsizeMode::Middle);
    l.set_tooltip_text(Some(text));
    l
}

fn icon_svg(name: &str) -> &'static str {
    macro_rules! icons {
        ($($name:literal)*) => {
            match name {
                $($name => include_str!(concat!("../icons/", $name, ".svg")),)*
                _ => include_str!("../icons/files.svg"),
            }
        };
    }
    icons!("image" "film-strip" "file-pdf" "file-zip" "files" "file-pdf-light" "file-zip-light" "file-archive-light"
        "film-strip-light" "wifi-high" "network" "house" "timer" "check" "warning-circle" "caret-right"
        "globe-simple" "qr-code" "caret-down" "arrows-left-right" "broadcast" "device-mobile" "usb" "share-network" "minus" "x")
}
