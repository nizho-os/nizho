//! Settings, Backup: what the backup is doing in large type with its one action, why it did not
//! work, the things that can be opened, and how it works. What is saved and left out stands beside.

use std::cell::{OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gtk4::{gio, glib, Align, Orientation};
use libadwaita as adw;

use crate::paged::{Content, Mode, Paged};
use crate::parts::{self, Kind};
use crate::{backup, restore_browser};

const NOT_SET_UP: &str = "Nizho can save your files, encrypted, to an external drive.";
const EXACT: &str = "It can contain names of your files.";

#[derive(Clone, Copy, PartialEq)]
enum Busy {
    SettingUp,
    BackingUp,
    Unlocking,
    Restoring(usize),
}

/// How a restore ended, until something else is done.
struct Note {
    title: &'static str,
    text: String,
}

struct Page {
    window: adw::ApplicationWindow,
    /// The tests and the previews choose this folder without a file window.
    drive: Option<PathBuf>,
    status: RefCell<Option<backup::Status>>,
    /// Something tried here that the tool does not keep, and the state it was tried in.
    kept: RefCell<Option<backup::Kept>>,
    busy: std::cell::Cell<Option<Busy>>,
    note: RefCell<Option<Note>>,
    /// One reading is on its way after a sign that something changed.
    due: std::cell::Cell<bool>,
    /// Kept for as long as the page lives: they tell when a drive comes or goes and when the backup program writes its state.
    watches: RefCell<(Option<gio::VolumeMonitor>, Option<gio::FileMonitor>)>,
    view: OnceCell<Paged>,
}

/// The page. `drive` stands in for the folder chooser.
pub fn page(window: &adw::ApplicationWindow, drive: Option<PathBuf>) -> gtk4::Widget {
    let page = Rc::new(Page {
        window: window.clone(),
        drive,
        status: RefCell::new(None),
        kept: RefCell::new(None),
        busy: Default::default(),
        note: RefCell::new(None),
        due: Default::default(),
        watches: Default::default(),
        view: OnceCell::new(),
    });
    let weak = Rc::downgrade(&page);
    let owner = page.clone();
    let view = Paged::new("Backup", move |mode| owner.content(&weak, mode));
    let widget: gtk4::Widget = view.widget().clone().upcast();
    let _ = page.view.set(view);
    // Read again when the page is shown: a waiting backup may have run since.
    let again = page.clone();
    widget.connect_map(move |_| again.refresh());
    page.watch();
    page.refresh();
    widget
}

impl Page {
    fn redraw(&self) {
        let Some(view) = self.view.get() else { return };
        let focus = parts::focused_name(view.widget());
        view.redraw();
        if let Some(focus) = focus {
            parts::focus_named(view.widget().upcast_ref(), &focus);
        }
    }

    /// Reads again when what the page shows may have changed: the window comes to the front, a drive is plugged in or
    /// taken out, a backup starts or ends. Nothing is asked on a timer: that could keep a backup drive awake.
    fn watch(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let again = move || {
            if let Some(page) = weak.upgrade() {
                page.changed();
            }
        };
        let front = again.clone();
        self.window.connect_is_active_notify(move |window| {
            if window.is_active() {
                front();
            }
        });
        let drives = gio::VolumeMonitor::get();
        let (added, removed, plugged, pulled) = (again.clone(), again.clone(), again.clone(), again.clone());
        drives.connect_volume_added(move |_, _| plugged());
        drives.connect_volume_removed(move |_, _| pulled());
        drives.connect_mount_added(move |_, _| added());
        drives.connect_mount_removed(move |_, _| removed());
        // The folder may not be there before the first set-up, and a folder that comes later is not watched.
        let _ = std::os::unix::fs::DirBuilderExt::mode(std::fs::DirBuilder::new().recursive(true), 0o700).create(backup::state_folder());
        let files = gio::File::for_path(backup::state_folder()).monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE).ok();
        if let Some(files) = &files {
            files.connect_changed(move |_, file, _, _| {
                if file.basename().is_some_and(|name| backup::is_state_file(&name.to_string_lossy())) {
                    again();
                }
            });
        }
        self.watches.replace((Some(drives), files));
    }

    /// Several signs at once (a drive with two partitions, a file written and renamed) make one reading.
    fn changed(self: &Rc<Self>) {
        let shown = self.view.get().is_some_and(|v| v.widget().is_mapped());
        if !shown || self.busy.get().is_some() || self.due.replace(true) {
            return;
        }
        let page = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
            page.due.set(false);
            page.refresh();
        });
    }

    fn refresh(self: &Rc<Self>) {
        let page = self.clone();
        glib::spawn_future_local(async move {
            let status = gio::spawn_blocking(backup::status).await.unwrap_or_else(|_| backup::Status::unknown());
            // Nothing new: the page stays as it is, with its focus and scroll place.
            if page.status.borrow().as_ref() != Some(&status) {
                page.status.replace(Some(status));
                page.redraw();
            }
        });
    }

    /// Something new was asked for: what was said before no longer stands.
    fn start(&self, busy: Busy) {
        self.busy.set(Some(busy));
        self.note.replace(None);
        self.redraw();
    }

    fn finish(self: &Rc<Self>) {
        self.busy.set(None);
        self.redraw();
        self.refresh();
    }

    fn content(&self, weak: &Weak<Page>, mode: Mode) -> Content {
        let wide = mode == Mode::Full;
        let status = self.status.borrow().clone();
        let top = self.top(weak, status.as_ref()).upcast::<gtk4::Widget>();
        let configured = status.as_ref().is_some_and(|s| s.configured);
        let drive = status.as_ref().and_then(|s| backup::drive_line(s, crate::restore_browser::today()));
        let how = how_it_works(configured, drive, wide).upcast::<gtk4::Widget>();
        let waits = parts::facts("When a backup waits or is skipped", &[
            ("Drive not connected", "Starts a few minutes after you connect it. One with its own password: after you open it".to_string()),
            ("Battery at 20% or less", "Waits for the charger".to_string()),
            ("Meeting mode on", "Waits until you turn it off".to_string()),
        ], &[], 176, wide).upcast::<gtk4::Widget>();
        let saved = what_is_saved(wide).upcast::<gtk4::Widget>();
        let related = parts::links("Related", vec![
            parts::go("arrows-clockwise", "Versions of the system", "Updates", "Updates", wide),
            parts::go("battery-high", "Charging and saving", "Battery", "Battery", wide),
            parts::go("headset", "Before a call", "Meeting mode", "Meeting mode", wide),
        ]).upcast::<gtk4::Widget>();
        let main = if wide { vec![vec![top, waits], vec![how]] } else { vec![vec![top, how, waits]] };
        Content { main, panel: vec![vec![saved, related]], full_width: 1080 }
    }

    /// The large line with its action, what went wrong, and what can be opened.
    fn top(&self, weak: &Weak<Page>, status: Option<&backup::Status>) -> gtk4::Box {
        let busy = self.busy.get();
        let kept = self.kept.borrow();
        let trouble = status.and_then(|s| backup::trouble(s, kept.as_ref())).filter(|_| !matches!(busy, Some(Busy::SettingUp | Busy::BackingUp)));
        let note = self.note.borrow();
        let mut notices = match (status, busy) {
            (_, Some(Busy::SettingUp | Busy::BackingUp)) | (None, _) => Vec::new(),
            (Some(s), _) => backup::notices(s, trouble),
        };
        if let Some(note) = note.as_ref() {
            notices.insert(0, backup::Notice { calm: true, icon: "hard-drives", title: note.title.into(), text: note.text.clone() });
        }

        let (mut title, mut sub) = match status {
            None => ("Checking…".to_string(), String::new()),
            Some(s) => backup::headline(s),
        };
        if status.is_some_and(|s| s.readable && !s.configured) {
            sub = NOT_SET_UP.into();
        }
        let old = busy.is_none().then(|| status.and_then(|s| backup::old_headline(s, crate::restore_browser::today()))).flatten();
        let is_old = old.is_some();
        title = old.unwrap_or(title);
        match busy {
            Some(Busy::SettingUp) => sub = "Setting up…".into(),
            Some(Busy::BackingUp) => (title, sub) = ("Backing up…".into(), "Encrypted, on the drive you chose.".into()),
            Some(Busy::Restoring(1)) => sub = "Restoring…".into(),
            Some(Busy::Restoring(n)) => sub = format!("Restoring {n} items…"),
            _ => {}
        }

        let head = gtk4::Box::new(Orientation::Horizontal, 16);
        let icon = parts::icon(if is_old || status.is_some_and(|s| !s.readable) { "warning-circle" } else { "hard-drives" }, 28, if is_old { "ic-warn" } else { "ic-hi" });
        icon.set_valign(Align::Start);
        icon.set_margin_top(4);
        head.append(&icon);
        let words = gtk4::Box::new(Orientation::Vertical, 4);
        words.set_hexpand(true);
        let first = gtk4::Box::new(Orientation::Horizontal, 16);
        let name = parts::heading(&title, "t-name");
        name.set_wrap(true);
        name.set_ellipsize(gtk4::pango::EllipsizeMode::None);
        name.set_hexpand(true);
        first.append(&name);
        if let Some(button) = status.and_then(|s| self.action(weak, s)) {
            first.append(&button);
        }
        words.append(&first);
        if !sub.is_empty() {
            words.append(&parts::paragraph(&sub, "pg-help"));
        }
        head.append(&words);

        let top = gtk4::Box::new(Orientation::Vertical, 0);
        top.append(&head);
        let mut space = 28;
        for notice in notices {
            let strip = parts::strip(notice.icon, &notice.title, &notice.text, &[]);
            if notice.calm {
                if let Some(sign) = strip.first_child() {
                    sign.set_css_classes(&["ic"]);
                }
            }
            strip.set_margin_top(space);
            space = 26;
            top.append(&strip);
        }
        let rows = self.rows(weak, status, trouble);
        if !rows.is_empty() {
            let rows = parts::settings("", rows);
            rows.set_margin_top(space);
            top.append(&rows);
        }
        top
    }

    fn action(&self, weak: &Weak<Page>, s: &backup::Status) -> Option<gtk4::Button> {
        let busy = self.busy.get();
        let (words, kind, key): (&str, Kind, &str) = if !s.readable {
            ("Look again", Kind::Quiet, "k:look")
        } else if !s.configured {
            ("Choose a drive…", Kind::Ink, "k:choose")
        } else if s.connected {
            ("Back up now", Kind::Ink, "k:now")
        } else {
            return None;
        };
        let button = parts::button(words, kind, None);
        button.set_widget_name(key);
        button.set_valign(Align::Center);
        button.set_sensitive(busy.is_none());
        if key == "k:choose" {
            button.set_tooltip_text(Some("Pick a folder on an external drive, not in your home folder."));
        }
        let weak = weak.clone();
        button.connect_clicked(move |_| {
            let Some(page) = weak.upgrade() else { return };
            match key {
                "k:look" => page.refresh(),
                "k:choose" => page.set_up(),
                _ => page.back_up(),
            }
        });
        Some(button)
    }

    fn rows(&self, weak: &Weak<Page>, status: Option<&backup::Status>, trouble: Option<&backup::Trouble>) -> Vec<parts::Fact> {
        let mut rows = Vec::new();
        let Some(s) = status else { return rows };
        let mut add = |key: &str, title: &str, sub: &str, run: Box<dyn Fn(Rc<Page>)>| {
            let chevron = parts::chevron();
            let (line, _) = parts::words_and_end(title, sub, Some(chevron.upcast_ref()));
            let weak = weak.clone();
            rows.push(parts::row_opens(line, 0, key, &format!("{title}, {sub}"), move || {
                if let Some(page) = weak.upgrade() {
                    run(page);
                }
            }));
        };
        if offers_restore(s) {
            add("restore", "Get a file back", "Puts an older copy in a folder you choose. Your current files are not changed.", Box::new(|page| page.get_back()));
        }
        if let Some(detail) = trouble.map(|t| t.detail.clone()).filter(|d| !d.is_empty()) {
            add("exact", "Exact message", EXACT, Box::new(move |page| {
                page.show_text("Exact message", EXACT, detail.clone())
            }));
        }
        if let Some(u) = s.unsaved.as_ref().filter(|u| !u.items.is_empty()) {
            let list = u.list();
            add("unsaved", "What was not saved", &u.short(), Box::new(move |page| {
                page.show_text("What was not saved", "These could not be read during the last backup.", list.clone())
            }));
        }
        if s.lock_left && self.busy.get().is_none() {
            add("lock", "Remove the lock", "Another backup left it on the drive", Box::new(|page| page.unlock()));
        }
        rows
    }

    fn set_up(self: &Rc<Self>) {
        let page = self.clone();
        glib::spawn_future_local(async move {
            let Some(path) = page.choose_folder().await else { return };
            page.kept.replace(None);
            page.start(Busy::SettingUp);
            let dest = backup::place_for(&path);
            let to = dest.clone();
            let (mut res, mut seen) = gtk4::gio::spawn_blocking(move || (backup::setup(&to).map(Some), backup::status())).await
                .unwrap_or_else(|_| (Err(said("The setup did not finish.")), backup::Status::unknown()));
            if res.as_ref().is_err_and(|t| t.code == backup::HOLDS) {
                (res, seen) = open_backup(&page.window, &dest).await;
            }
            match res {
                Ok(None) => {}   // one from before: its key is known already
                Ok(Some(done)) => { recovery_key_dialog(&page.window, &done.key, &done.folder).choose_future().await; }
                Err(trouble) => { page.kept.replace(Some(backup::Kept { trouble, seen: seen.clone() })); }
            }
            page.status.replace(Some(seen));
            page.finish();
        });
    }

    fn back_up(self: &Rc<Self>) {
        let page = self.clone();
        page.kept.replace(None);
        page.start(Busy::BackingUp);
        glib::spawn_future_local(async move {
            let (res, seen) = gtk4::gio::spawn_blocking(|| (backup::backup_now(), backup::status())).await
                .unwrap_or_else(|_| (Err(said("The backup did not finish.")), backup::Status::unknown()));
            // What the tool keeps itself is read from it.
            page.kept.replace(res.err().filter(|_| seen.problem.is_none()).map(|trouble| backup::Kept { trouble, seen: seen.clone() }));
            page.status.replace(Some(seen));
            page.finish();
        });
    }

    fn unlock(self: &Rc<Self>) {
        let page = self.clone();
        glib::spawn_future_local(async move {
            if ask_unlock(&page.window).choose_future().await != "remove" { return }
            page.start(Busy::Unlocking);
            let (res, seen) = gtk4::gio::spawn_blocking(|| (backup::unlock(), backup::status())).await
                .unwrap_or_else(|_| (Err(said("The lock was not removed.")), backup::Status::unknown()));
            page.kept.replace(res.err().map(|trouble| backup::Kept { trouble, seen: seen.clone() }));
            page.status.replace(Some(seen));
            page.finish();
        });
    }

    fn get_back(self: &Rc<Self>) {
        let page = self.clone();
        restore_browser::open(&self.window, move |pick| {
            let page = page.clone();
            glib::spawn_future_local(async move {
                match pick {
                    restore_browser::Pick::Items { paths, snapshot } => page.restore(paths, Some(snapshot)).await,
                    restore_browser::Pick::TypeInstead => {
                        if let Some(path) = page.ask_typed_path().await {
                            page.restore(vec![path], None).await;
                        }
                    }
                }
            });
        });
    }

    /// Asks once for an empty folder, then restores all of `paths` there in one go (from one chosen
    /// backup, or the newest). The tool's message says what could not be brought back.
    async fn restore(self: &Rc<Self>, paths: Vec<String>, snapshot: Option<String>) {
        let title = if paths.len() == 1 { "Choose an empty folder for the older copy" } else { "Choose an empty folder for the older copies" };
        let dlg = gtk4::FileDialog::builder().title(title).build();
        let Ok(folder) = dlg.select_folder_future(Some(&self.window)).await else { return };
        let Some(target) = folder.path() else { return };
        self.start(Busy::Restoring(paths.len()));
        let res = gtk4::gio::spawn_blocking(move || {
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            backup::restore(&refs, &target, snapshot.as_deref())
        })
        .await
        .unwrap_or_else(|_| Err("The restore did not finish.".into()));
        self.note.replace(Some(match res {
            Ok(text) => Note { title: "Restore finished", text },
            Err(text) => Note { title: "The restore did not finish", text },
        }));
        self.finish();
    }

    /// The old way: type the path of the file or folder.
    async fn ask_typed_path(&self) -> Option<String> {
        let entry = gtk4::Entry::new();
        entry.set_placeholder_text(Some("Documents/report.odt"));
        entry.set_activates_default(true);
        let d = adw::MessageDialog::new(
            Some(&self.window),
            Some("Get a file back"),
            Some("Type a file or folder, for example Documents/report.odt. Next you choose where the older copy goes."),
        );
        d.set_extra_child(Some(&entry));
        d.add_response("cancel", "Cancel");
        d.add_response("go", "Choose a folder");
        d.set_response_appearance("go", adw::ResponseAppearance::Suggested);
        d.set_default_response(Some("go"));
        d.set_close_response("cancel");
        if d.choose_future().await != "go" {
            return None;
        }
        let path = entry.text().trim().to_string();
        if !backup::valid_restore_path(&path) {
            let text = "The path starts in your home folder, for example Documents/report.odt.".into();
            self.note.replace(Some(Note { title: "That path cannot be used", text }));
            self.redraw();
            return None;
        }
        Some(path)
    }

    fn show_text(self: Rc<Self>, title: &'static str, body: &'static str, text: String) {
        glib::spawn_future_local(async move {
            if text_dialog(&self.window, title, body, &text).choose_future().await == "copy" {
                gtk4::prelude::WidgetExt::display(&self.window).clipboard().set_text(&text);
            }
        });
    }

    async fn choose_folder(&self) -> Option<PathBuf> {
        if self.drive.is_some() {
            return self.drive.clone();
        }
        let dlg = gtk4::FileDialog::builder().title("Choose the drive or folder for your backup").build();
        dlg.select_folder_future(Some(&self.window)).await.ok()?.path()
    }
}

/// "Get a file back" is offered only when the connected drive holds something to get.
fn offers_restore(s: &backup::Status) -> bool {
    s.configured && s.connected && s.has_copies
}

fn said(text: &str) -> backup::Trouble {
    backup::Trouble { text: text.into(), ..Default::default() }
}

/// The recovery key for the clipboard: the text, with the mark KDE's password programs put beside a
/// secret. Plasma's clipboard history and Crest's clipboard line leave out what carries it.
fn secret(text: &str) -> gtk4::gdk::ContentProvider {
    use gtk4::gdk::ContentProvider;
    let mark = ContentProvider::for_bytes("x-kde-passwordManagerHint", &glib::Bytes::from_static(b"secret"));
    ContentProvider::new_union(&[ContentProvider::for_value(&text.to_value()), mark])
}

const KEY_FACT: &str = "Keep a copy away from this computer. Without the key, nobody can open the backup if this computer is lost.";

fn how_it_works(configured: bool, drive: Option<String>, wide: bool) -> gtk4::Box {
    let mut list: Vec<_> = drive.map(|d| ("Backup drive", d)).into_iter().collect();
    list.extend([
        ("Schedule", "Once a day. If the drive was not connected then, a few minutes after you connect it.".to_string()),
        ("Older copies kept", backup::KEEP_TEXT.to_string()),
        ("Recovery key", KEY_FACT.to_string()),
    ]);
    if !configured {
        list.push(("Which drive", "An external one, not inside your home folder. Nizho makes a folder named nizho\u{2011}backup on it.".to_string()));
    }
    list.push(("Fire and theft", "A drive kept next to this computer does not protect against either.".to_string()));
    parts::facts("How it works", &list, &[], 129, wide)
}

const SAVED: [(&str, &str); 9] = [
    ("Files", "Your home folder, with the settings of your apps"),
    ("Each backup", "All files as they were then. Only changes take new space."),
    ("Left out", "Caches, thumbnails and the trash"),
    ("", "Folders named node_modules (developer packages, can be downloaded again)"),
    ("", "Developer containers and their images, with everything you installed in them"),
    ("", "Other drives opened inside your home folder, and folders elsewhere that a link points to"),
    ("", "The recovery key itself"),
    ("", "The system"),
    ("Databases", "One in a container may not be saved in full. Save it to a file in your home folder first."),
];

fn what_is_saved(wide: bool) -> gtk4::Box {
    parts::facts("What is saved", &SAVED.map(|(name, value)| (name, value.to_string())), &[], 98, wide)
}

fn recovery_key_dialog(window: &adw::ApplicationWindow, key: &str, folder: &str) -> adw::MessageDialog {
    let d = adw::MessageDialog::new(
        Some(window),
        Some("Save your recovery key"),
        Some("Keep a copy away from this computer. Without the key, nobody can open the backup if this computer is lost.\n\nSettings does not show it again. A copy stays here in .config/nizho/backup.key in your home folder."),
    );
    let k = gtk4::Label::new(Some(key));
    k.add_css_class("pg-mono");
    k.set_selectable(true);
    k.set_wrap(true);
    k.set_wrap_mode(gtk4::pango::WrapMode::Char);
    k.set_xalign(0.0);
    // Ctrl+C on the key, or Copy in its menu, would leave the mark out, and the clipboard history would keep it.
    let text = key.to_string();
    k.connect_copy_clipboard(move |k| {
        k.stop_signal_emission_by_name("copy-clipboard");
        let _ = k.clipboard().set_content(Some(&secret(&text)));
    });
    let f = parts::paragraph(&format!("Backup folder: {folder}"), "pg-sub");
    // Settings does not show the key again, so copying it leads. The window stays, and the button says it is done.
    let copy = parts::button("Copy key", Kind::Ink, None);
    copy.set_halign(gtk4::Align::Start);
    let text = key.to_string();
    copy.connect_clicked(move |copy| {
        let words = if copy.clipboard().set_content(Some(&secret(&text))).is_ok() { "Copied" } else { "Couldn\u{2019}t copy. Select the key" };
        if let Some(label) = copy.child().and_then(|line| line.last_child()).and_downcast::<gtk4::Label>() { label.set_text(words); }
        copy.update_property(&[gtk4::accessible::Property::Label(words)]);
        nizho_shell_common::announce(copy, words);
    });
    let col = gtk4::Box::new(Orientation::Vertical, 10);
    col.append(&k);
    col.append(&copy);
    col.append(&f);
    d.set_extra_child(Some(&col));
    d.add_response("done", "I have saved it");
    d.set_close_response("done");
    copy.connect_map(|copy| { copy.grab_focus(); });
    d
}

/// Text to read or copy, such as the exact words of a failed backup.
fn text_dialog(window: &adw::ApplicationWindow, title: &str, body: &str, text: &str) -> adw::MessageDialog {
    let d = adw::MessageDialog::new(Some(window), Some(title), Some(body));
    let words = gtk4::Label::new(Some(text));
    words.set_selectable(true);
    words.set_wrap(true);
    words.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    words.set_xalign(0.0);
    let scroll = gtk4::ScrolledWindow::builder().hscrollbar_policy(gtk4::PolicyType::Never).propagate_natural_height(true)
        .max_content_height(280).child(&words).build();
    scroll.add_css_class("pg-mono");
    d.set_extra_child(Some(&scroll));
    d.add_response("close", "Close");
    d.add_response("copy", "Copy");
    d.set_response_appearance("copy", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("close"));
    d.set_close_response("close");
    d
}

/// The chosen drive already holds a backup: asks for its recovery key until it fits or the person cancels.
async fn open_backup(window: &adw::ApplicationWindow, dest: &std::path::Path) -> (Result<Option<backup::SetupDone>, backup::Trouble>, backup::Status) {
    let mut key = String::new();   // first the key that may still be on this computer
    loop {
        let to = dest.to_path_buf();
        let (res, seen) = gtk4::gio::spawn_blocking(move || (backup::open(&to, &key), backup::status())).await
            .unwrap_or_else(|_| (Err(said("The setup did not finish.")), backup::Status::unknown()));
        match res {
            Err(t) if t.code == backup::NEED_KEY => {
                let Some(typed) = ask_backup_key(window, t.text.starts_with("That key")).await else {
                    return (Err(said("The backup on that drive was not changed.")), seen);
                };
                key = typed;
            }
            other => return (other.map(|_| None), seen),
        }
    }
}

async fn ask_backup_key(window: &adw::ApplicationWindow, wrong: bool) -> Option<String> {
    let entry = gtk4::Entry::new();
    entry.set_placeholder_text(Some("Recovery key"));
    entry.set_activates_default(true);
    entry.set_input_hints(gtk4::InputHints::PRIVATE | gtk4::InputHints::NO_SPELLCHECK);
    let d = adw::MessageDialog::new(
        Some(window),
        Some("This drive already holds a backup"),
        Some(if wrong {
            "That key does not open this backup. Check it and try again."
        } else {
            "Type its recovery key to open it. New backups are then added to it.\n\nNo key? Cancel, make a new folder on the drive and choose that one."
        }),
    );
    d.set_extra_child(Some(&entry));
    d.add_response("cancel", "Cancel");
    d.add_response("open", "Open backup");
    d.set_response_appearance("open", adw::ResponseAppearance::Suggested);
    d.set_response_enabled("open", false);
    entry.connect_changed({
        let d = d.downgrade();
        move |e| if let Some(d) = d.upgrade() { d.set_response_enabled("open", !e.text().trim().is_empty()) }
    });
    d.set_default_response(Some("open"));
    d.set_close_response("cancel");
    (d.choose_future().await == "open").then(|| entry.text().to_string())
}

fn ask_unlock(window: &adw::ApplicationWindow) -> adw::MessageDialog {
    let d = adw::MessageDialog::new(
        Some(window),
        Some("Is another computer using this drive now?"),
        Some("If one is making a backup, cancel and wait until it is finished: without its lock that backup could be damaged.\n\nIf none is, remove the lock. No saved files are removed."),
    );
    d.add_response("cancel", "Cancel");
    d.add_response("remove", "Remove the lock");
    d.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
    d.set_default_response(Some("cancel"));
    d.set_close_response("cancel");
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copied_key_is_marked_as_a_secret() {
        let formats = secret("abcd-efgh").formats();
        assert!(formats.contain_mime_type("x-kde-passwordManagerHint"), "{formats}");
        assert!(formats.contains_type(glib::Type::STRING), "{formats}");
    }

    #[test]
    fn a_file_is_offered_back_only_when_the_drive_holds_a_copy() {
        let waiting = r#""connected": true, "text": "Waiting for the charger. Battery is at 20 % or less.""#;
        let none = backup::parse_status(&format!(r#"{{"configured": true, "has_copies": false, {waiting}}}"#));
        assert!(!offers_restore(&none));
        let earlier = backup::parse_status(&format!(r#"{{"configured": true, "has_copies": true, {waiting}}}"#));
        assert!(offers_restore(&earlier));
        assert!(!offers_restore(&backup::Status { connected: false, ..earlier }));
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_key_window_says_where_a_copy_stays() {
        adw::init().expect("GTK display");
        let window = adw::ApplicationWindow::builder().build();
        let dialog = recovery_key_dialog(&window, "abcd-efgh", "/drive/nizho-backup");
        let shown = dialog.extra_child().and_then(|c| c.first_child()).and_downcast::<gtk4::Label>().expect("the key");
        shown.select_region(0, -1);
        shown.emit_copy_clipboard();
        let copied = shown.clipboard().formats();
        assert!(copied.contain_mime_type("x-kde-passwordManagerHint"), "the clipboard history would keep it: {copied}");
        // the button copies, says so and leaves the window open
        let _ = shown.clipboard().set_text("something else");
        let closed = Rc::new(std::cell::Cell::new(false));
        dialog.connect_response(None, { let closed = closed.clone(); move |_, _| closed.set(true) });
        let copy = shown.next_sibling().and_downcast::<gtk4::Button>().expect("the button");
        copy.emit_clicked();
        assert!(shown.clipboard().formats().contain_mime_type("x-kde-passwordManagerHint"));
        assert_eq!(copy.child().and_then(|l| l.last_child()).and_downcast::<gtk4::Label>().unwrap().text(), "Copied");
        assert!(!closed.get(), "it stays until the person has saved the key");
        let body = dialog.body();
        assert!(!body.contains("only now"), "{body}");
        assert!(body.contains("A copy stays here in .config/nizho/backup.key in your home folder."), "{body}");
        window.destroy();
    }

    #[test]
    fn containers_are_said_to_be_left_out_as_the_program_does() {
        let tool = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../backup/nizho-backup")).unwrap();
        let podman = tool.lines().find(|l| l.starts_with("PODMAN = ")).expect("the program leaves containers out");
        assert!(podman.contains(".local/share/containers/storage/overlay*"), "{podman}");
        assert!(!podman.contains("volumes") && !podman.contains("containers/storage\""), "volumes are saved: {podman}");
        assert!(tool.lines().any(|l| l.starts_with("EXCLUDES = ") && l.ends_with("+ PODMAN")));
        let said = |text: &str| SAVED.iter().any(|(_, value)| value.contains(text));
        assert!(said("Developer containers and their images, with everything you installed in them"));
    }

    #[test]
    fn what_the_daily_backup_does_not_do_is_said() {
        // nizho-priority starts the unit when the drive comes after the timer; a link is saved as a link.
        let facts = include_str!("backup_page.rs");
        assert!(facts.contains("(\"Schedule\", \"Once a day. If the drive was not connected then, a few minutes after you connect it.\""));
        assert!(SAVED.iter().any(|(_, value)| value.contains("folders elsewhere that a link points to")));
    }

    #[test]
    fn the_key_is_not_said_to_be_shown_only_once() {
        assert!(!KEY_FACT.contains("Shown once"));
        assert!(KEY_FACT.starts_with("Keep a copy away from this computer."));
    }
}
