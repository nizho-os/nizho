//! Privacy, App permissions: what each Flatpak app is allowed to use, and the
//! switches for one app. Only grants that were read are named; a read that
//! failed is said to have failed.

use crate::parts::{self, Kind as Button};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{accessible::Property, Align, Orientation};
use nizho_perms::flatpak;
use nizho_perms::permissions::{is_granted, PERMS};
use std::cell::{Cell, RefCell};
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
}

/// An override file with a setting in it, not just section names.
pub fn has_entries(keyfile: &str) -> bool {
    keyfile.lines().map(str::trim).any(|l| !l.starts_with('#') && !l.starts_with('[') && l.contains('='))
}

/// The values of one `[Context]` key that are granted (a leading ! takes away).
fn granted<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let mut context = false;
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            context = line == "[Context]";
            continue;
        }
        let Some((name, values)) = line.split_once('=') else { continue };
        if !context || name.trim() != key {
            continue;
        }
        out.extend(values.split(';').map(str::trim).filter(|v| !v.is_empty() && !v.starts_with('!')));
    }
    out
}

/// Whether what was read lets the app start programs outside its sandbox: the whole session bus,
/// or permission to talk to Flatpak or systemd, which run programs on the host.
fn can_leave_sandbox(text: &str) -> bool {
    if granted(text, "sockets").contains(&"session-bus") {
        return true;
    }
    let mut session = false;
    text.lines().map(str::trim).any(|line| {
        if line.starts_with('[') {
            session = line == "[Session Bus Policy]";
            return false;
        }
        session && line.split_once('=').is_some_and(|(name, policy)| {
            matches!(name.trim(), "org.freedesktop.Flatpak" | "org.freedesktop.systemd1" | "org.freedesktop.*") && matches!(policy.trim(), "talk" | "own")
        })
    })
}

/// The grants worth naming, from what was read.
pub fn summary(permissions: Option<&str>) -> String {
    let Some(text) = permissions else { return "Permissions not read".into() };
    let mut names: Vec<&str> = Vec::new();
    if can_leave_sandbox(text) {
        names.push("can run programs outside its sandbox");
    }
    for path in granted(text, "filesystems") {
        let path = path.split(':').next().unwrap_or("");
        names.push(match path.trim_end_matches('/') {
            "" if path.starts_with('/') => "all files",
            "host" => "all files",
            "/home" | "/var/home" => "all home folders",
            "host-os" | "host-etc" => "system files",
            "home" | "~" => "home folder",
            "xdg-documents" => "Documents folder",
            "xdg-download" => "Downloads folder",
            "xdg-pictures" => "Pictures folder",
            "xdg-music" => "Music folder",
            "xdg-videos" => "Videos folder",
            "xdg-desktop" => "Desktop folder",
            _ => "other files",
        });
    }
    let sockets = granted(text, "sockets");
    if granted(text, "shared").contains(&"network") {
        names.push("internet");
    }
    if sockets.contains(&"pulseaudio") {
        // The audio server's socket carries recording too.
        names.push("sound and microphone");
    }
    for device in granted(text, "devices") {
        names.push(match device {
            "all" => "all devices",
            "dri" => "graphics",
            "input" => "input devices",
            "kvm" => "virtual machines (KVM)",
            "shm" => "shared memory",
            _ => "other devices",
        });
    }
    if sockets.contains(&"system-bus") {
        names.push("system services");
    }
    let mut seen = Vec::new();
    names.retain(|n| !seen.contains(n) && {
        seen.push(n);
        true
    });
    if names.is_empty() {
        return "Nothing this page has a name for".into();
    }
    let joined = names.join(", ");
    let mut chars = joined.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => joined,
    }
}

#[derive(Default)]
struct Known {
    apps: Option<Result<Vec<App>, String>>,
    /// The id of the app whose switches are shown.
    open: Option<String>,
    busy: bool,
    said: Option<String>,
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

    fn change(&self, app: &App, flag: Option<&'static str>) {
        if std::mem::replace(&mut self.inner.known.borrow_mut().busy, true) {
            return;
        }
        self.render();
        let (inner, backend) = (self.inner.clone(), self.inner.backend.clone());
        let (id, name) = (app.id.clone(), app.name.clone());
        glib::spawn_future_local(async move {
            let result = gtk4::gio::spawn_blocking(move || (backend.change(&id, flag), backend.read(&id, &name))).await;
            {
                let mut known = inner.known.borrow_mut();
                known.busy = false;
                match result {
                    Ok((applied, app)) => {
                        known.said = Some(match (applied, &app.permissions) {
                            (_, None) => "Could not check what changed. Open this page again to retry.".into(),
                            (Ok(()), _) => "Saved. Restart the app to apply changes.".into(),
                            (Err(_), _) => "Change failed. The switches show what Flatpak reports now.".into(),
                        });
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
                root.append(&parts::paragraph("No apps from App Library yet. Apps you install appear here, with what each one is allowed to use.", "t-text"));
            }
            Some(Ok(apps)) => match known.open.as_ref().and_then(|id| apps.iter().find(|a| &a.id == id)) {
                Some(app) => self.one(app, known.busy, known.said.as_deref()),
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
        self.inner.root.append(&parts::paragraph("Shows what each app is allowed to use, not what it has done.", "t-small"));
    }

    fn one(&self, app: &App, busy: bool, said: Option<&str>) {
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
                    Permissions { inner }.change(&app, Some(if s.is_active() { perm.allow } else { perm.deny }));
                }
            });
            parts::control(perm.label, Some(perm.desc), &switch)
        }).collect();
        root.append(&parts::section(&app.name, facts));
        // Two apps can give themselves the same name; the identifier tells them apart.
        root.append(&parts::paragraph(&app.id, "t-small"));
        let reset = parts::button("Reset to defaults", Button::Quiet, None);
        reset.set_widget_name("k:reset");
        reset.set_halign(Align::Start);
        reset.set_sensitive(!busy);
        let (weak, app) = (Rc::downgrade(&self.inner), app.clone());
        reset.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Permissions { inner }.change(&app, None);
            }
        });
        root.append(&reset);
        root.append(&parts::paragraph("Changes apply when the app is restarted. Portals and broader grants can provide additional access.", "t-small"));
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
