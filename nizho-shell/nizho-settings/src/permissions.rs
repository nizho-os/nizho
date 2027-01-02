//! Privacy, App permissions: what each Flatpak app is allowed to use, and the
//! switches for one app. Only grants that were read are named; a read that
//! failed is said to have failed.

use crate::parts::{self, Kind as Button};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{accessible::Property, Align, Orientation};
use nizho_perms::flatpak;
use nizho_perms::permissions::{is_granted, PERMS};
use nizho_perms::reach;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    /// `flatpak info --show-permissions`; None when it could not be read.
    pub permissions: Option<String>,
    /// Whether the user's own override has anything in it; None when unread.
    pub changed: Option<bool>,
}

pub trait Backend: Send + Sync {
    fn list(&self) -> Result<Vec<App>, String>;
    fn read(&self, id: &str, name: &str) -> App;
    fn change(&self, id: &str, flag: Option<&str>) -> Result<(), String>;
    /// The person's own choices for an app as they are kept; None when there are none or they cannot be read.
    fn kept(&self, id: &str) -> Option<String>;
    /// Puts those back whole.
    fn put_back(&self, id: &str, kept: &str) -> Result<(), String>;
}

pub struct Flatpak;

impl Backend for Flatpak {
    fn list(&self) -> Result<Vec<App>, String> {
        let mut apps: Vec<App> = flatpak::list_apps()?.iter().map(|(id, name)| self.read(id, name)).collect();
        apps.sort_by_key(|a| a.name.to_lowercase());
        Ok(apps)
    }
    fn read(&self, id: &str, name: &str) -> App {
        App {
            id: id.into(),
            name: name.into(),
            permissions: flatpak::permissions_of(id).ok(),
            changed: flatpak::user_override(id).ok().map(|text| has_entries(&text)),
        }
    }
    fn change(&self, id: &str, flag: Option<&str>) -> Result<(), String> {
        flatpak::change(id, flag)
    }
    fn kept(&self, id: &str) -> Option<String> {
        std::fs::read_to_string(own_choices(id)).ok().filter(|text| has_entries(text))
    }
    fn put_back(&self, id: &str, kept: &str) -> Result<(), String> {
        let (file, new) = (own_choices(id), own_choices(&format!(".{id}.new")));
        file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&new, kept)).and_then(|()| std::fs::rename(&new, &file))
            .map_err(|e| e.to_string())
    }
}

/// Where `flatpak override --user` keeps an app's settings.
fn own_choices(id: &str) -> std::path::PathBuf {
    let flatpak = std::env::var_os("FLATPAK_USER_DIR").map_or_else(|| glib::user_data_dir().join("flatpak"), Into::into);
    flatpak.join("overrides").join(id)
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Flag(&'static str),
    Reset,
    Undo,
}

const UNDO: &str = "Undo reset";

/// An override file with a setting in it, not just section names.
pub fn has_entries(keyfile: &str) -> bool {
    keyfile.lines().map(str::trim).any(|l| !l.starts_with('#') && !l.starts_with('[') && l.contains('='))
}

/// The grants worth naming, from what was read.
pub fn summary(permissions: Option<&str>) -> String {
    let Some(text) = permissions else { return reach::UNREAD.into() };
    let sometimes = reach::sometimes(text);
    let words: Vec<String> = reach::names(text).into_iter()
        .map(|word| if sometimes.contains(&word) { format!("{word} {}", reach::SOMETIMES) } else { word.to_string() })
        .collect();
    let joined = words.join(", ");
    let mut chars = joined.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => reach::NOTHING.into(),
    }
}

#[derive(Default)]
struct Known {
    apps: Option<Result<Vec<App>, String>>,
    /// The id of the app whose switches are shown.
    open: Option<String>,
    busy: bool,
    said: Option<String>,
    /// What "Reset to defaults" took away, by app, until its switches are changed again.
    before: HashMap<String, String>,
}

struct Inner {
    backend: Arc<dyn Backend>,
    root: gtk4::Box,
    known: RefCell<Known>,
    reading: Cell<bool>,
}

#[derive(Clone)]
pub struct Permissions {
    inner: Rc<Inner>,
}

impl Permissions {
    pub fn new(backend: Arc<dyn Backend>) -> Permissions {
        let root = gtk4::Box::new(Orientation::Vertical, 22);
        let page = Permissions { inner: Rc::new(Inner { backend, root, known: Default::default(), reading: Cell::new(false) }) };
        page.render();
        // Read again each time the page comes on screen, never in the background.
        let weak = Rc::downgrade(&page.inner);
        page.inner.root.connect_map(move |_| {
            if let Some(inner) = weak.upgrade() {
                Permissions { inner }.load();
            }
        });
        page
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.inner.root
    }

    fn load(&self) {
        let inner = self.inner.clone();
        if inner.reading.replace(true) {
            return;
        }
        let backend = inner.backend.clone();
        glib::spawn_future_local(async move {
            let apps = gtk4::gio::spawn_blocking(move || backend.list()).await.unwrap_or_else(|_| Err("stopped".into()));
            inner.reading.set(false);
            inner.known.borrow_mut().apps = Some(apps);
            Permissions { inner }.render();
        });
    }

    /// Shows one app's switches, or the list again.
    pub fn open(&self, id: Option<&str>) {
        {
            let mut known = self.inner.known.borrow_mut();
            known.open = id.map(Into::into);
            known.said = None;
        }
        self.render();
        // The keyboard goes where the person is now looking.
        parts::focus_named(self.inner.root.upcast_ref(), if id.is_some() { "k:back" } else { "k:app:0" });
    }

    fn change(&self, app: &App, what: Change) {
        if std::mem::replace(&mut self.inner.known.borrow_mut().busy, true) {
            return;
        }
        self.render();
        let (inner, backend) = (self.inner.clone(), self.inner.backend.clone());
        let (id, name) = (app.id.clone(), app.name.clone());
        let before = inner.known.borrow().before.get(&id).cloned();
        glib::spawn_future_local(async move {
            let result = gtk4::gio::spawn_blocking(move || {
                let (applied, before) = match what {
                    Change::Flag(flag) => (backend.change(&id, Some(flag)), None),
                    Change::Reset => {
                        let kept = backend.kept(&id);
                        (backend.change(&id, None), kept)
                    }
                    Change::Undo => (before.as_ref().map_or(Err("nothing kept".into()), |kept| backend.put_back(&id, kept)), before),
                };
                (applied, before, backend.read(&id, &name))
            }).await;
            {
                let mut known = inner.known.borrow_mut();
                known.busy = false;
                match result {
                    Ok((applied, before, app)) => {
                        known.said = Some(match (&applied, &app.permissions, what) {
                            (_, None, _) => "Could not check what changed. Open this page again to retry.".into(),
                            (Ok(()), _, Change::Flag(_)) => "Saved. Restart the app to apply it.".into(),
                            (Ok(()), _, Change::Reset) => "Your choices for this app are gone. Restart the app to apply it.".into(),
                            (Ok(()), _, Change::Undo) => "Your choices are back. Restart the app to apply them.".into(),
                            (Err(_), _, _) => "Change failed. The switches show what Flatpak reports now.".into(),
                        });
                        // Kept while there is something to undo: after a reset, and after an undo that failed.
                        match before.filter(|_| (what == Change::Reset) == applied.is_ok()) {
                            Some(before) => known.before.insert(app.id.clone(), before),
                            None if applied.is_ok() => known.before.remove(&app.id),
                            None => None,
                        };
                        if let Some(Ok(apps)) = &mut known.apps {
                            if let Some(slot) = apps.iter_mut().find(|a| a.id == app.id) {
                                *slot = app;
                            }
                        }
                    }
                    Err(_) => known.said = Some("The change did not finish.".into()),
                }
            }
            Permissions { inner }.render();
        });
    }

    fn render(&self) {
        let root = &self.inner.root;
        let focus = parts::focused_name(root);
        while let Some(child) = root.first_child() {
            root.remove(&child);
        }
        let known = self.inner.known.borrow();
        match &known.apps {
            None => root.append(&parts::paragraph("Reading the installed apps.", "t-text")),
            Some(Err(_)) => root.append(&parts::paragraph("Could not read installed apps. Check that Flatpak is available.", "t-warn")),
            Some(Ok(apps)) if apps.is_empty() => {
                root.append(&parts::paragraph("No apps from App Library yet.", "t-text"));
            }
            Some(Ok(apps)) => match known.open.as_ref().and_then(|id| apps.iter().find(|a| &a.id == id)) {
                Some(app) => self.one(app, known.busy, known.said.as_deref(), known.before.contains_key(&app.id)),
                None => self.all(apps),
            },
        }
        drop(known);
        if let Some(name) = focus {
            parts::focus_named(root.upcast_ref(), &name);
        }
    }

    fn all(&self, apps: &[App]) {
        let facts = apps.iter().enumerate().map(|(index, app)| {
            let button = gtk4::Button::new();
            button.add_css_class("b-open");
            button.set_widget_name(&format!("k:app:{index}"));
            let line = gtk4::Box::new(Orientation::Horizontal, 12);
            let text = gtk4::Box::new(Orientation::Vertical, 0);
            text.set_hexpand(true);
            text.set_valign(Align::Center);
            text.append(&parts::label(&app.name, "t-body"));
            let what = summary(app.permissions.as_deref());
            let under = parts::label(&what, "t-small");
            under.set_tooltip_text(Some(&parts::clean(&what)));
            text.append(&under);
            line.append(&text);
            let changed = app.changed == Some(true);
            if changed {
                let mark = parts::label("Changed by you", "t-small");
                mark.set_ellipsize(gtk4::pango::EllipsizeMode::None);
                line.append(&mark);
            }
            line.append(&parts::icon("caret-right", 16, "ic"));
            button.set_child(Some(&line));
            let spoken = format!("{}, {what}{}", app.name, if changed { ", changed by you" } else { "" });
            button.update_property(&[Property::Label(&parts::clean(&spoken))]);
            let (weak, id) = (Rc::downgrade(&self.inner), app.id.clone());
            button.connect_clicked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    Permissions { inner }.open(Some(&id));
                }
            });
            let holder = gtk4::Box::new(Orientation::Horizontal, 0);
            button.set_hexpand(true);
            holder.append(&button);
            parts::custom(holder, 56)
        }).collect();
        self.inner.root.append(&parts::section("Apps", facts));
        self.inner.root.append(&parts::paragraph("What each app is allowed to use, not what it has done.", "t-small"));
    }

    fn one(&self, app: &App, busy: bool, said: Option<&str>, undo: bool) {
        let root = &self.inner.root;
        let back = parts::button("All apps", Button::Quiet, Some("caret-left"));
        back.set_widget_name("k:back");
        back.set_halign(Align::Start);
        let weak = Rc::downgrade(&self.inner);
        back.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Permissions { inner }.open(None);
            }
        });
        root.append(&back);
        if let Some(said) = said {
            root.append(&parts::paragraph(said, "t-text"));
        }
        let Some(text) = &app.permissions else {
            root.append(&parts::paragraph(&format!("Permissions of {} could not be read. No settings were changed.", app.name), "t-warn"));
            return;
        };
        // Some grants have no switch here; this names what was read.
        root.append(&parts::paragraph(&format!("Allowed now: {}.", summary(Some(text))), "t-text"));
        let facts = PERMS.iter().enumerate().map(|(index, perm)| {
            let switch = parts::switch(perm.label, is_granted(perm, text));
            switch.set_widget_name(&format!("k:perm:{index}"));
            switch.set_sensitive(!busy);
            let (weak, app) = (Rc::downgrade(&self.inner), app.clone());
            switch.connect_active_notify(move |s| {
                if let Some(inner) = weak.upgrade() {
                    Permissions { inner }.change(&app, Change::Flag(if s.is_active() { perm.allow } else { perm.deny }));
                }
            });
            parts::control(perm.label, Some(perm.desc), &switch)
        }).collect();
        root.append(&parts::section(&app.name, facts));
        // Two apps can give themselves the same name; the identifier tells them apart.
        root.append(&parts::paragraph(&app.id, "t-small"));
        // One button in one place: after a reset it takes the reset back.
        let reset = parts::button(if undo { UNDO } else { "Reset to defaults" }, Button::Quiet, None);
        reset.set_widget_name("k:reset");
        reset.set_halign(Align::Start);
        reset.set_sensitive(!busy);
        let (weak, app) = (Rc::downgrade(&self.inner), app.clone());
        reset.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Permissions { inner }.change(&app, if undo { Change::Undo } else { Change::Reset });
            }
        });
        root.append(&reset);
        root.append(&parts::paragraph("Changes apply when the app restarts. Portals and broader grants can give an app more.", "t-small"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_names_only_what_was_granted_and_read() {
        assert_eq!(summary(None), "Permissions not read");
        assert_eq!(summary(Some("[Context]\nshared=network;ipc;\nfilesystems=xdg-pictures:ro;")), "Pictures folder, internet");
        assert_eq!(summary(Some("[Context]\nfilesystems=host;!home;/mnt/x;\nsockets=pulseaudio;session-bus;\ndevices=all;")),
                   "Can run programs outside its sandbox, all files, other files, sound and microphone, all devices");
        // Denied, or in another section, is not a grant.
        assert_eq!(summary(Some("[Context]\nshared=!network;\n[Session Bus Policy]\nfilesystems=home")),
                   "Nothing this page has a name for");
    }

    #[test]
    fn choices_are_put_back_as_they_were() {
        let dir = std::env::temp_dir().join(format!("nizho-perms-undo-{}", std::process::id()));
        std::env::set_var("FLATPAK_USER_DIR", &dir);
        assert_eq!(Flatpak.kept("org.example.Pad"), None);
        let kept = "[Context]\nshared=!network;\n\n[Environment]\nA=1\n";
        Flatpak.put_back("org.example.Pad", kept).unwrap();
        assert_eq!(Flatpak.kept("org.example.Pad").as_deref(), Some(kept));
        assert_eq!(std::fs::read_dir(dir.join("overrides")).unwrap().count(), 1, "nothing is left beside it");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_reset_can_be_undone() {
        use std::sync::Mutex;
        libadwaita::init().expect("a display");
        /// The person's choices for the one app there is, and whether a write works.
        struct Fake(Mutex<(Option<String>, bool)>);
        impl Backend for Fake {
            fn list(&self) -> Result<Vec<App>, String> { Ok(vec![self.read("org.example.Pad", "Pad")]) }
            fn read(&self, id: &str, name: &str) -> App {
                let own = self.0.lock().unwrap().0.clone();
                App { id: id.into(), name: name.into(), permissions: Some(own.clone().unwrap_or("[Context]\nshared=network;\n".into())), changed: Some(own.is_some()) }
            }
            fn change(&self, _: &str, flag: Option<&str>) -> Result<(), String> {
                self.0.lock().unwrap().0 = flag.map(|f| format!("[Context]\nx={f};\n"));
                Ok(())
            }
            fn kept(&self, _: &str) -> Option<String> { self.0.lock().unwrap().0.clone() }
            fn put_back(&self, _: &str, kept: &str) -> Result<(), String> {
                let mut now = self.0.lock().unwrap();
                if now.1 { return Err("no".into()); }
                now.0 = Some(kept.into());
                Ok(())
            }
        }
        let mine = Some("[Context]\nshared=!network;\n".to_string());
        let fake = Arc::new(Fake(Mutex::new((mine.clone(), false))));
        let page = Permissions::new(fake.clone());
        let window = gtk4::Window::builder().default_width(700).default_height(700).child(page.widget()).build();
        window.present();
        let settle = || for _ in 0..100 { glib::MainContext::default().iteration(false); std::thread::sleep(std::time::Duration::from_millis(2)); };
        settle();
        page.open(Some("org.example.Pad"));
        settle();
        let button = || {
            let mut child = page.widget().first_child();
            while let Some(c) = child {
                if c.widget_name() == "k:reset" { return c.downcast::<gtk4::Button>().unwrap(); }
                child = c.next_sibling();
            }
            panic!("no button")
        };
        let words = |b: &gtk4::Button| b.child().and_then(|l| l.last_child()).and_downcast::<gtk4::Label>().map(|l| l.text().to_string());
        assert_eq!(words(&button()).as_deref(), Some("Reset to defaults"));
        button().emit_clicked();
        settle();
        assert_eq!(fake.0.lock().unwrap().0, None);
        assert_eq!(words(&button()).as_deref(), Some(UNDO));
        // still offered after a look at the list, and after an undo that failed
        page.open(None);
        page.open(Some("org.example.Pad"));
        fake.0.lock().unwrap().1 = true;
        button().emit_clicked();
        settle();
        assert_eq!(words(&button()).as_deref(), Some(UNDO));
        fake.0.lock().unwrap().1 = false;
        button().emit_clicked();
        settle();
        assert_eq!(fake.0.lock().unwrap().0, mine, "every choice is back");
        assert_eq!(words(&button()).as_deref(), Some("Reset to defaults"));
        window.destroy();
    }

    #[test]
    fn changed_by_you_needs_a_setting_in_the_users_own_override() {
        assert!(!has_entries(""));
        assert!(!has_entries("[Context]\n\n"));
        assert!(has_entries("[Context]\nshared=!network;\n"));
    }

    #[test]
    fn graphics_and_other_devices_are_named_and_nothing_is_denied_wrongly() {
        assert_eq!(summary(Some("[Context]\nsockets=wayland;\ndevices=dri;")), "Graphics");
        assert_eq!(summary(Some("[Context]\ndevices=input;kvm;shm;")), "Input devices, virtual machines (KVM), shared memory");
        assert_eq!(summary(Some("[Context]\ndevices=something-new;")), "Other devices");
        assert_eq!(summary(Some("[Context]\nsockets=wayland;")), "Nothing this page has a name for");
        assert_eq!(summary(Some("[Context]\nfilesystems=/;")), "All files");
        assert_eq!(summary(Some("[Context]\nfilesystems=/home;/var/home:ro;")), "All home folders");
    }

    #[test]
    fn an_app_that_can_leave_its_sandbox_says_so() {
        for text in ["[Session Bus Policy]\norg.freedesktop.Flatpak=talk\n", "[Session Bus Policy]\norg.freedesktop.*=own\n",
                     "[Context]\nsockets=session-bus;\n"] {
            assert!(summary(Some(text)).starts_with("Can run programs outside its sandbox"), "{text}: {}", summary(Some(text)));
        }
        let harmless = "[Session Bus Policy]\norg.freedesktop.Notifications=talk\norg.freedesktop.Flatpak=see\n";
        assert!(!summary(Some(harmless)).contains("outside"), "{}", summary(Some(harmless)));
    }

    #[test]
    fn talking_to_the_service_manager_also_leaves_the_sandbox() {
        let text = "[Session Bus Policy]\norg.freedesktop.systemd1=talk\n";
        assert!(summary(Some(text)).starts_with("Can run programs outside its sandbox"), "{}", summary(Some(text)));
    }
}
