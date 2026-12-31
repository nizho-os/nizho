//! The Desktop page: the switches for Nizho's own programs and helpers, and the keys beside them.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gio, glib, Orientation};

use crate::bar::{self, Bar};
use crate::desktop;
use crate::paged::{Content, Mode, Paged};
use crate::parts;

/// One setting that is on or off. `get` reads what is set; `set` is true when the change worked.
#[derive(Clone)]
pub struct Switch {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub get: Arc<dyn Fn() -> bool + Send + Sync>,
    pub set: Arc<dyn Fn(bool) -> bool + Send + Sync>,
}

/// How the Nizho top bars hide. `now` is None where no Nizho bar says anything.
#[derive(Clone)]
pub struct TopBar {
    pub now: Arc<dyn Fn() -> Option<Bar> + Send + Sync>,
    /// True hides it while a window fills the screen. True when the bars then say they do.
    pub set: Arc<dyn Fn(bool, Vec<String>) -> bool + Send + Sync>,
    /// Does a push at the top edge open Crest (and not only bring the bar)?
    pub opens_crest: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Is the switch of the camera and microphone dots on? They move when the bar hides, with or without Crest.
    pub dots: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Told of changes, also those made in Plasma's own panel settings.
    pub watch: Option<std::path::PathBuf>,
}

/// When Crest is there: only while something plays, or always.
#[derive(Clone)]
pub struct Rest {
    pub always: Arc<dyn Fn() -> bool + Send + Sync>,
    pub set: Arc<dyn Fn(bool) -> bool + Send + Sync>,
}

pub struct Desktop {
    pub top_bar: Option<TopBar>,
    pub rest: Option<Rest>,
    pub programs: Vec<Switch>,
    /// None where there is no Crest.
    pub crest: Option<Switch>,
    pub helpers: Vec<Switch>,
    /// Opens the system's page of keys.
    pub change_key: Rc<dyn Fn()>,
}

/// What this computer has.
pub fn system(change_key: impl Fn() + 'static) -> Desktop {
    let no_wheel = nizho_shell_common::left_out::is_out("wheel");
    let programs = desktop::AUTOSTARTS.iter().filter(|a| !(no_wheel && a.file == desktop::WHEEL_FILE)).map(|a| Switch {
        title: a.title,
        subtitle: a.subtitle,
        get: Arc::new(move || desktop::is_on(a)),
        set: Arc::new(move |on| desktop::set(a, on)),
    }).collect();
    let crest = (desktop::crest_state() != desktop::Crest::Unavailable).then(|| Switch {
        title: desktop::CREST_TITLE,
        subtitle: desktop::CREST_SUBTITLE,
        get: Arc::new(|| desktop::crest_state() == desktop::Crest::On),
        set: Arc::new(desktop::crest_set),
    });
    let helpers = desktop::scripts_now().into_iter().map(|(s, _)| Switch {
        title: s.title,
        subtitle: s.subtitle,
        get: Arc::new(move || desktop::script_state(s)),
        set: Arc::new(move |on| desktop::set_script(s, on)),
    }).collect();
    let places = bar::places();
    let rest = crest.is_some().then(|| {
        let (read, write) = (places.crest.clone(), places.crest.clone());
        Rest {
            always: Arc::new(move || bar::rest_always(&std::fs::read_to_string(&read).unwrap_or_default())),
            set: Arc::new(move |always| bar::rest_set(&write, always)),
        }
    });
    let (read, write) = (places.state.clone(), places.clone());
    let top_bar = Some(TopBar {
        now: Arc::new(move || bar::read(&read, &screens())),
        set: Arc::new(move |hidden, screens| bar::set(&write, &screens, hidden, Duration::from_secs(3))),
        // the dots must run too: without them the edge stays Plasma's (desktop/kwin-crest-edge)
        opens_crest: Arc::new(bar::crest_takes_push),
        dots: Arc::new(|| desktop::AUTOSTARTS.first().is_some_and(desktop::is_on)),
        watch: Some(places.state),
    });
    Desktop { top_bar, rest, programs, crest, helpers, change_key: Rc::new(change_key) }
}

/// The names of the screens, as the bars know them.
fn screens() -> Vec<String> {
    let Some(display) = gtk4::gdk::Display::default() else { return Vec::new() };
    let monitors = display.monitors();
    (0..monitors.n_items())
        .filter_map(|i| monitors.item(i).and_downcast::<gtk4::gdk::Monitor>())
        .filter_map(|m| m.connector().map(|c| c.to_string()))
        .collect()
}

/// The switches that did not change since Settings was opened, by title.
type Failed = Rc<RefCell<HashSet<&'static str>>>;

fn problem(still: &str) -> gtk4::Box {
    let line = gtk4::Box::new(Orientation::Horizontal, 8);
    line.set_margin_top(6);
    let sign = parts::icon("warning-circle", 16, "ic-warn");
    sign.set_valign(gtk4::Align::Start);
    sign.set_margin_top(2);
    line.append(&sign);
    let (what, next) = ("Couldn\u{2019}t change this.", format!("It is still {still}. Try again."));
    let words = parts::paragraph(&format!("{what} {next}"), "pg-text");
    words.set_markup(&format!("<b>{what}</b> {next}"));
    line.append(&words);
    line
}

/// Run after any change on the page, so that what depends on it follows.
type After = Rc<RefCell<Vec<Rc<dyn Fn()>>>>;

fn follow(after: &After) {
    let all: Vec<_> = after.borrow().clone();
    all.iter().for_each(|f| f());
}

fn row(item: &Switch, failed: &Failed, height: i32, after: &After) -> parts::Fact {
    let switch = gtk4::Switch::new();
    let on = (item.get)();
    switch.set_active(on);
    switch.set_widget_name(&format!("{}switch:{}", parts::KEEP, item.title));
    switch.update_property(&[gtk4::accessible::Property::Label(item.title), gtk4::accessible::Property::Description(item.subtitle)]);
    let (line, words) = parts::words_and_end(item.title, item.subtitle, Some(switch.upcast_ref()));
    if failed.borrow().contains(item.title) {
        words.append(&problem(if on { "on" } else { "off" }));
    }
    let (item, failed, after) = (item.clone(), failed.clone(), after.clone());
    switch.connect_active_notify(move |switch| {
        let want = switch.is_active();
        if want == (item.get)() { return; }
        switch.set_sensitive(false);
        let (item, failed, switch, words, after) = (item.clone(), failed.clone(), switch.clone(), words.clone(), after.clone());
        glib::spawn_future_local(async move {
            let set = item.set.clone();
            let ok = gio::spawn_blocking(move || set(want)).await.unwrap_or(false);
            // The switch shows what is now set, not what was asked.
            let now = (item.get)();
            // Said under the description, which stays.
            while words.observe_children().n_items() > 2 {
                if let Some(old) = words.last_child() { words.remove(&old); }
            }
            if !ok || now != want {
                failed.borrow_mut().insert(item.title);
                words.append(&problem(if now { "on" } else { "off" }));
            } else {
                failed.borrow_mut().remove(item.title);
            }
            switch.set_active(now);
            switch.set_sensitive(true);
            switch.grab_focus();
            follow(&after);
        });
    });
    parts::custom(line, height)
}

fn group(title: &str, items: &[Switch], failed: &Failed, height: i32, after: &After) -> Option<gtk4::Widget> {
    (!items.is_empty()).then(|| parts::settings(title, items.iter().map(|i| row(i, failed, height, after)).collect()).upcast())
}

/// One of two choices: a round button, its name and, under it, a line that may be empty. A click
/// anywhere on the words chooses it too.
pub(crate) fn radio(title: &'static str, sub: &str, indent: i32, height: i32) -> (parts::Fact, gtk4::CheckButton, gtk4::Label) {
    let (line, words) = parts::words_and_end(title, sub, None);
    line.set_spacing(12);
    line.set_margin_start(indent);
    let check = gtk4::CheckButton::new();
    check.set_valign(gtk4::Align::Center);
    check.add_css_class("pg");
    check.set_widget_name(&format!("{}radio:{title}", parts::KEEP));
    check.update_property(&[gtk4::accessible::Property::Label(title), gtk4::accessible::Property::Description(sub)]);
    if sub.is_empty() {
        words.append(&parts::paragraph("", "pg-sub"));
    }
    let under = words.last_child().and_downcast::<gtk4::Label>().expect("the line under the name");
    under.set_visible(!sub.is_empty());
    line.prepend(&check);
    let click = gtk4::GestureClick::new();
    let chosen = check.downgrade();
    click.connect_released(move |_, _, _, _| {
        if let Some(check) = chosen.upgrade().filter(|c| c.is_sensitive()) {
            check.set_active(true);
        }
    });
    words.add_controller(click);
    (parts::custom(line, height), check, under)
}

const SHOWN: &str = "Always shown";
const HIDDEN: &str = "Hidden while a window fills the screen";
const EDGE: &str = "Push the pointer against the top edge to see it.";
const EDGE_CREST: &str = "Push the pointer against the middle of the top edge to open Crest, which has Show top bar.";
const DOTS_MOVE: &str = " Camera and microphone dots move to the top middle.";
const PLAYING: &str = "Only while something plays";
const ALWAYS: &str = "Always";
const ALWAYS_SUB: &str = "A thin line when nothing plays.";

/// What the bars do when it is neither of the two choices.
fn other(bar: Bar) -> &'static str {
    match bar {
        Bar::Shown | Bar::Hidden => "",
        Bar::AutoHide => "Set to hide in Plasma\u{2019}s panel settings.",
        Bar::GoBelow => "Set to go under windows in Plasma\u{2019}s panel settings.",
        Bar::Differs => "Differs between your screens.",
    }
}

/// The words under "Hidden": what a push at the edge does now, and where the dots go.
fn under_hidden(opens_crest: bool, dots: bool) -> String {
    format!("{}{}", if opens_crest { EDGE_CREST } else { EDGE }, if dots { DOTS_MOVE } else { "" })
}

fn still(now: Option<Bar>) -> &'static str {
    match now { Some(Bar::Shown) => "always shown", Some(Bar::Hidden) => "hidden while a window fills the screen", _ => "as it was" }
}

fn top_bar(state: &TopBar, height: i32, after: &After) -> Option<gtk4::Widget> {
    (state.now)()?;
    let (first, shown, _) = radio(SHOWN, "", 0, height);
    let (second, hidden, under) = radio(HIDDEN, EDGE, 0, height);
    shown.set_group(Some(&hidden));
    let group = parts::settings("Top bar", vec![first, second]);
    let note = parts::paragraph("", "pg-sub");
    group.append(&note);
    let busy = Rc::new(std::cell::Cell::new(false));
    let update = {
        let (state, shown, hidden, under, note, busy) = (state.clone(), shown.clone(), hidden.clone(), under.clone(), note.clone(), busy.clone());
        Rc::new(move || {
            if busy.get() { return; }
            let Some(now) = (state.now)() else { return };
            // Setting a button runs its handler; nothing is being asked for here.
            busy.set(true);
            shown.set_active(now == Bar::Shown);
            hidden.set_active(now == Bar::Hidden);
            busy.set(false);
            let text = under_hidden((state.opens_crest)(), (state.dots)());
            under.set_text(&text);
            hidden.update_property(&[gtk4::accessible::Property::Description(&text)]);
            note.set_text(other(now));
            note.set_visible(!other(now).is_empty());
        })
    };
    update();
    after.borrow_mut().push(update.clone());
    for (button, hide) in [(&shown, false), (&hidden, true)] {
        let (state, busy, update, note, shown, hidden) = (state.clone(), busy.clone(), update.clone(), note.clone(), shown.clone(), hidden.clone());
        button.connect_toggled(move |button| {
            if busy.get() || !button.is_active() { return; }
            busy.set(true);
            shown.set_sensitive(false);
            hidden.set_sensitive(false);
            let screens = screens();
            let (state, busy, update, note, shown, hidden, button) = (state.clone(), busy.clone(), update.clone(), note.clone(), shown.clone(), hidden.clone(), button.clone());
            glib::spawn_future_local(async move {
                let set = state.set.clone();
                let ok = gio::spawn_blocking(move || set(hide, screens)).await.unwrap_or(false);
                busy.set(false);
                shown.set_sensitive(true);
                hidden.set_sensitive(true);
                update();
                if !ok {
                    note.set_text(&format!("Couldn\u{2019}t change this. It is still {}. Try again.", still((state.now)())));
                    note.set_visible(true);
                }
                button.grab_focus();
            });
        });
    }
    if let Some(dir) = &state.watch {
        if let Ok(monitor) = gio::File::for_path(dir).monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
            let update = update.clone();
            monitor.connect_changed(move |_, _, _, _| update());
            // lives as long as the group does
            group.connect_destroy(move |_| { monitor.cancel(); });
        }
    }
    Some(group.upcast())
}

/// The Crest switch and, under it, when Crest is there.
fn crest(state: &Desktop, failed: &Failed, height: i32, after: &After) -> Option<gtk4::Widget> {
    let item = state.crest.as_ref()?;
    let mut rows = vec![row(item, failed, height, after)];
    // Said under the rows when the choice below the switch could not be written.
    let note = parts::paragraph("", "pg-sub");
    note.set_visible(false);
    if let Some(rest) = &state.rest {
        let (first, playing, _) = radio(PLAYING, "", 28, height);
        let (second, always, _) = radio(ALWAYS, ALWAYS_SUB, 28, height);
        playing.set_group(Some(&always));
        let now = (rest.always)();
        always.set_active(now);
        playing.set_active(!now);
        let on = {
            let (item, playing, always) = (item.clone(), playing.clone(), always.clone());
            Rc::new(move || {
                let on = (item.get)();
                playing.set_sensitive(on);
                always.set_sensitive(on);
            })
        };
        on();
        after.borrow_mut().push(on);
        for (button, want) in [(&playing, false), (&always, true)] {
            let (rest, playing, always, note) = (rest.clone(), playing.clone(), always.clone(), note.clone());
            button.connect_toggled(move |button| {
                if !button.is_active() || (rest.always)() == want { return; }
                let written = (rest.set)(want);
                note.set_visible(!written);
                if !written {
                    // back to what the file says
                    let is = (rest.always)();
                    note.set_text(&format!("Couldn\u{2019}t change this. It is still {}. Try again.", if is { "always shown" } else { "only while something plays" }));
                    let (playing, always) = (playing.clone(), always.clone());
                    glib::idle_add_local_once(move || if is { always.set_active(true) } else { playing.set_active(true) });
                }
            });
        }
        rows.push(first);
        rows.push(second);
    }
    let group = parts::settings("Crest", rows);
    group.append(&note);
    Some(group.upcast())
}

/// A key combination never breaks over two lines; where room is short, the name beside it does.
fn keys(list: &[(&str, &str)], width: i32, wide: bool) -> gtk4::Box {
    let list: Vec<_> = list.iter().map(|(k, v)| (*k, v.to_string())).collect();
    let group = parts::facts("", &list, &[], width, wide);
    if let Some(grid) = group.last_child().and_downcast::<gtk4::Grid>() {
        grid.set_column_spacing(8);
        for row in 0..list.len() as i32 {
            if let Some(keys) = grid.child_at(1, row).and_downcast::<gtk4::Label>() {
                keys.set_wrap(false);
                keys.set_valign(gtk4::Align::Start);
            }
        }
    }
    group
}

fn side(change_key: &Rc<dyn Fn()>, width: i32, wide: bool) -> Vec<gtk4::Widget> {
    let windows = gtk4::Box::new(Orientation::Vertical, 8);
    windows.append(&parts::group_title("Keys for windows and desktops"));
    windows.append(&parts::paragraph("Meta is the Windows key. If you changed a key, this list still shows the old one.", "pg-sub"));
    let list = keys(&crate::more::WINDOW_KEYS, width, wide);
    list.set_margin_top(4);
    windows.append(&list);
    let more = gtk4::Box::new(Orientation::Vertical, 8);
    more.append(&parts::group_title("More keys"));
    more.append(&keys(&crate::more::NIZHO_KEYS, width, wide));
    let out = parts::icon("arrow-square-out", 18, "ic");
    let (name, sub) = ("Change a key", "Opens Shortcuts");
    let (line, _) = parts::words_and_end(name, sub, Some(out.upcast_ref()));
    let run = change_key.clone();
    let change = parts::settings("", vec![parts::row_opens(line, if wide { 56 } else { 38 }, "change-key", &format!("{name}, {sub}"), move || run())]);
    // It belongs to the list over it.
    change.set_margin_top(4);
    more.append(&change);
    vec![windows.upcast(), more.upcast()]
}

fn related(wide: bool) -> gtk4::Widget {
    let rows = [("palette", "Wallpaper, colours and the dock", "Appearance", "Appearance"), ("devices", "Screens, keyboards and mice", "Devices", "Devices"),
        ("hand-swipe-right", "Touchpad gestures", "Devices", "Devices/touchpad")];
    parts::links("Related", rows.iter().map(|(icon, name, page, to)| parts::go(icon, name, page, to, wide)).collect()).upcast()
}

pub fn page(state: Desktop) -> Paged {
    let failed = Failed::default();
    Paged::new("Desktop", move |mode| {
        let wide = mode == Mode::Full;
        let height = if wide { 56 } else { 38 };
        let after = After::default();
        let programs = group("Programs", &state.programs, &failed, height, &after);
        let bar = state.top_bar.as_ref().and_then(|b| top_bar(b, height, &after));
        let crest = crest(&state, &failed, height, &after);
        let helpers = group("Window helpers", &state.helpers, &failed, height, &after);
        let mut panel = side(&state.change_key, if wide { 250 } else { 186 }, wide);
        let main = if wide {
            vec![programs.into_iter().chain(helpers).collect(), bar.into_iter().chain(crest).chain([related(wide)]).collect()]
        } else {
            panel.push(related(wide));
            vec![programs.into_iter().chain(bar).chain(crest).chain(helpers).collect()]
        };
        Content { main, panel: vec![panel], full_width: 1080 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    #[ignore = "needs a display"]
    fn a_key_combination_stays_on_one_line() {
        gtk4::init().expect("a display");
        for list in [&crate::more::WINDOW_KEYS[..], &crate::more::NIZHO_KEYS[..]] {
            let grid = keys(list, 186, false).last_child().and_downcast::<gtk4::Grid>().expect("the grid of keys");
            for (row, (name, _)) in list.iter().enumerate() {
                let label = grid.child_at(1, row as i32).and_downcast::<gtk4::Label>().expect("the keys");
                assert!(!label.wraps(), "{name}");
            }
        }
    }

    fn shown(widget: &gtk4::Widget, out: &mut Vec<String>) {
        if let Some(label) = widget.downcast_ref::<gtk4::Label>().filter(|l| l.is_mapped()) {
            out.push(label.text().to_string());
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            shown(&c, out);
            child = c.next_sibling();
        }
    }

    fn switches(widget: &gtk4::Widget, out: &mut Vec<gtk4::Switch>) {
        if let Some(switch) = widget.downcast_ref::<gtk4::Switch>() {
            out.push(switch.clone());
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            switches(&c, out);
            child = c.next_sibling();
        }
    }

    fn settle() {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
        }
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
    fn a_switch_that_did_not_change_keeps_its_description_and_says_the_next_step() {
        libadwaita::init().expect("GTK display for the page test");
        let value = Arc::new(AtomicBool::new(true));
        let read = value.clone();
        let item = Switch { title: "Format wheel", subtitle: "A description.", get: Arc::new(move || read.load(Ordering::SeqCst)), set: Arc::new(|_| false) };
        let paged = page(Desktop { top_bar: None, rest: None, programs: vec![item], crest: None, helpers: vec![], change_key: Rc::new(|| {}) });
        let window = gtk4::Window::builder().default_width(960).default_height(700).child(paged.widget()).build();
        window.present();
        settle();
        let mut found = Vec::new();
        switches(window.upcast_ref(), &mut found);
        found[0].set_active(false);
        settle();
        let mut words = Vec::new();
        shown(window.upcast_ref(), &mut words);
        assert!(found[0].is_active(), "the switch shows what is set");
        assert!(words.iter().any(|w| w == "A description."), "{words:?}");
        assert!(words.iter().any(|w| w == "Couldn\u{2019}t change this. It is still on. Try again."), "{words:?}");
        assert!(!words.iter().any(|w| w == "Crest"), "no Crest, no group");
        window.destroy();
    }

    fn radios(widget: &gtk4::Widget, out: &mut Vec<gtk4::CheckButton>) {
        if let Some(check) = widget.downcast_ref::<gtk4::CheckButton>() {
            out.push(check.clone());
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            radios(&c, out);
            child = c.next_sibling();
        }
    }

    #[test]
    fn the_words_under_hidden_say_what_is_so() {
        // only a maximised or full-screen window hides it, not one on half the screen (scripts/test-hide-bar-live.py --only half)
        assert_eq!(HIDDEN, "Hidden while a window fills the screen");
        assert_eq!(still(Some(Bar::Hidden)), "hidden while a window fills the screen");
        // the dots move whenever the bar hides, with Crest or without
        assert_eq!(under_hidden(false, true), format!("{EDGE}{DOTS_MOVE}"));
        assert_eq!(under_hidden(false, false), EDGE);
        assert_eq!(under_hidden(true, true), format!("{EDGE_CREST}{DOTS_MOVE}"));
        assert!(EDGE_CREST.contains("the middle of the top edge"), "{EDGE_CREST}");
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
    fn the_top_bar_and_crest_choices_show_what_is_in_use_and_ask_for_the_other() {
        libadwaita::init().expect("GTK display for the page test");
        let bar = Arc::new(std::sync::Mutex::new(Bar::Shown));
        let always = Arc::new(AtomicBool::new(false));
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let top = {
            let (read, log) = (bar.clone(), asked.clone());
            // no bar takes the choice up: the set fails and what is in use stays
            TopBar { now: Arc::new(move || Some(*read.lock().unwrap())), set: Arc::new(move |hide, _| { log.lock().unwrap().push(hide); false }), opens_crest: Arc::new(|| true), dots: Arc::new(|| true), watch: None }
        };
        let rest = {
            let (read, write) = (always.clone(), always.clone());
            Rest { always: Arc::new(move || read.load(Ordering::SeqCst)), set: Arc::new(move |v| { write.store(v, Ordering::SeqCst); true }) }
        };
        let crest = Switch { title: "Show Crest", subtitle: "A description.", get: Arc::new(|| true), set: Arc::new(|_| true) };
        let paged = page(Desktop { top_bar: Some(top), rest: Some(rest), programs: vec![], crest: Some(crest), helpers: vec![], change_key: Rc::new(|| {}) });
        let window = gtk4::Window::builder().default_width(960).default_height(700).child(paged.widget()).build();
        window.present();
        settle();
        let mut found = Vec::new();
        radios(window.upcast_ref(), &mut found);
        assert_eq!(found.iter().map(|c| c.is_active()).collect::<Vec<_>>(), [true, false, true, false], "shown, and only while something plays");
        let mut words = Vec::new();
        shown(window.upcast_ref(), &mut words);
        for name in [SHOWN, HIDDEN, PLAYING, ALWAYS] {
            assert!(words.iter().any(|w| w.replace('\u{a0}', " ") == name), "a choice without its name: {name}, {words:?}");
        }
        found[3].set_active(true);
        settle();
        assert!(always.load(Ordering::SeqCst), "Always is written");
        found[1].set_active(true);
        settle();
        assert_eq!(*asked.lock().unwrap(), [true], "asked once, to hide");
        assert!(found[0].is_active(), "the page shows what is in use");
        let mut words = Vec::new();
        shown(window.upcast_ref(), &mut words);
        assert!(words.iter().any(|w| w.contains("It is still always shown. Try again.")), "{words:?}");
        window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
    fn a_crest_choice_that_could_not_be_written_is_said() {
        libadwaita::init().expect("GTK display for the page test");
        let rest = Rest { always: Arc::new(|| false), set: Arc::new(|_| false) };
        let crest = Switch { title: "Show Crest", subtitle: "A description.", get: Arc::new(|| true), set: Arc::new(|_| true) };
        let paged = page(Desktop { top_bar: None, rest: Some(rest), programs: vec![], crest: Some(crest), helpers: vec![], change_key: Rc::new(|| {}) });
        let window = gtk4::Window::builder().default_width(960).default_height(700).child(paged.widget()).build();
        window.present();
        settle();
        let said = || { let mut words = Vec::new(); shown(window.upcast_ref(), &mut words); words.iter().any(|w| w.replace('\u{a0}', " ").contains("It is still only while something plays. Try again.")) };
        assert!(!said());
        let mut found = Vec::new();
        radios(window.upcast_ref(), &mut found);
        found[1].set_active(true);
        settle();
        assert!(said(), "a refusal is not silent");
        assert_eq!(found.iter().map(|c| c.is_active()).collect::<Vec<_>>(), [true, false], "and the choice shows what is so");
        window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
    fn a_setting_made_in_plasma_is_shown_and_neither_choice_is_marked() {
        libadwaita::init().expect("GTK display for the page test");
        let top = TopBar { now: Arc::new(|| Some(Bar::AutoHide)), set: Arc::new(|_, _| panic!("nothing may be asked for")), opens_crest: Arc::new(|| false), dots: Arc::new(|| false), watch: None };
        let paged = page(Desktop { top_bar: Some(top), rest: None, programs: vec![], crest: None, helpers: vec![], change_key: Rc::new(|| {}) });
        let window = gtk4::Window::builder().default_width(960).default_height(700).child(paged.widget()).build();
        window.present();
        settle();
        let mut found = Vec::new();
        radios(window.upcast_ref(), &mut found);
        assert!(found.iter().all(|c| !c.is_active()));
        let mut words = Vec::new();
        shown(window.upcast_ref(), &mut words);
        // the last two words of a line are kept together, with a space that does not break
        let words: Vec<String> = words.iter().map(|w| w.replace('\u{a0}', " ")).collect();
        assert!(words.iter().any(|w| w == "Set to hide in Plasma\u{2019}s panel settings."), "{words:?}");
        assert!(words.iter().any(|w| w == EDGE), "{words:?}");
        window.destroy();
    }
}
