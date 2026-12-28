//! What joining a network asks: the password, or a user name and certificate for company
//! networks, and the name and kind of a hidden one.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use adw::prelude::*;

use crate::nm::{self, Enterprise, Method, Network, Secret, Security};

/// What joining asks. Rows that do not apply are hidden, not removed.
pub struct Form {
    network: Option<Network>,
    parent: gtk4::Window,
    pub root: gtk4::Box,
    name: adw::EntryRow,
    kind: adw::ComboRow,
    method: adw::ComboRow,
    identity: adw::EntryRow,
    password: adw::PasswordEntryRow,
    domain: adw::EntryRow,
    authority: adw::ComboRow,
    ca: FileRow,
    cert: FileRow,
    key: FileRow,
    key_password: adw::PasswordEntryRow,
    hint: gtk4::Label,
    warning: gtk4::Box,
    warning_text: gtk4::Label,
    anyway: gtk4::CheckButton,
}

const KINDS: [(&str, Security); 4] = [
    ("WPA2/WPA3 password", Security::Psk),
    ("WPA3 password", Security::Sae),
    ("User name and password", Security::Enterprise),
    ("No password", Security::Open),
];

struct FileRow {
    row: adw::ActionRow,
    button: gtk4::Button,
    path: Rc<RefCell<Option<String>>>,
}

impl FileRow {
    fn new(title: &str) -> Self {
        let row = adw::ActionRow::new();
        row.set_title(title);
        row.set_subtitle("No file chosen");
        let button = gtk4::Button::with_label("Choose…");
        button.set_valign(gtk4::Align::Center);
        button.update_property(&[gtk4::accessible::Property::Label(&format!("Choose: {title}"))]);
        row.add_suffix(&button);
        row.set_activatable_widget(Some(&button));
        FileRow { row, button, path: Rc::default() }
    }

    fn watch(&self, parent: &gtk4::Window, changed: &Rc<dyn Fn()>) {
        let (parent, path, row, changed) = (parent.clone(), self.path.clone(), self.row.clone(), changed.clone());
        self.button.connect_clicked(move |_| {
            let (path, row, changed) = (path.clone(), row.clone(), changed.clone());
            gtk4::FileDialog::new().open(Some(&parent), gtk4::gio::Cancellable::NONE, move |picked| {
                let Some(file) = picked.ok().and_then(|f| f.path()).and_then(|p| p.to_str().map(str::to_owned)) else { return };
                row.set_subtitle(&glib::markup_escape_text(&file));
                *path.borrow_mut() = Some(file);
                changed();
            });
        });
    }
}

fn choice(title: &str, items: &[&str]) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    row.set_title(title);
    row.set_model(Some(&gtk4::StringList::new(items)));
    row
}

fn entry(title: &str) -> adw::EntryRow {
    let row = adw::EntryRow::new();
    row.set_title(title);
    row
}

fn secret_entry(title: &str) -> adw::PasswordEntryRow {
    let row = adw::PasswordEntryRow::new();
    row.set_title(title);
    row
}

impl Form {
    pub fn new(network: Option<Network>, parent: gtk4::Window) -> Self {
        let group = adw::PreferencesGroup::new();
        let name = entry("Network name");
        let labels: Vec<&str> = KINDS.iter().map(|k| k.0).collect();
        let kind = choice("Security", &labels);
        let method = choice("Method", &["PEAP (usual)", "TTLS", "TLS (own certificate)"]);
        let identity = entry("User name");
        let password = secret_entry("Password");
        let domain = entry("Server name (domain)");
        let authority = choice("Certificate", &["Public authorities", "From a file"]);
        let ca = FileRow::new("Certificate file");
        let cert = FileRow::new("Your certificate");
        let key = FileRow::new("Your private key");
        let key_password = secret_entry("Private key password, if it has one");
        group.add(&name);
        group.add(&kind);
        group.add(&method);
        group.add(&identity);
        group.add(&password);
        group.add(&cert.row);
        group.add(&key.row);
        group.add(&key_password);
        group.add(&domain);
        group.add(&authority);
        group.add(&ca.row);

        let hint = gtk4::Label::new(None);
        hint.set_wrap(true);
        hint.add_css_class("caption");
        let warning = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let warning_text = gtk4::Label::new(None);
        warning_text.set_wrap(true);
        warning_text.set_xalign(0.0);
        warning_text.add_css_class("error");
        let anyway = gtk4::CheckButton::with_label("Connect anyway");
        warning.append(&warning_text);
        warning.append(&anyway);

        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        root.append(&group);
        root.append(&warning);
        root.append(&hint);
        name.set_visible(network.is_none());
        kind.set_visible(network.is_none());

        Form { network, parent, root, name, kind, method, identity, password, domain, authority, ca, cert, key,
               key_password, hint, warning, warning_text, anyway }
    }

    /// The kind of network it was made for, or the kind chosen in it.
    pub fn security(&self) -> Security {
        match &self.network {
            Some(n) => n.security,
            None => KINDS.get(self.kind.selected() as usize).map(|k| k.1).unwrap_or(Security::Psk),
        }
    }

    fn method(&self) -> Method {
        match self.method.selected() { 1 => Method::Ttls, 2 => Method::Tls, _ => Method::Peap }
    }

    fn secret(&self) -> Secret {
        match self.security() {
            Security::Open | Security::Owe => Secret::None,
            Security::Enterprise => {
                let method = self.method();
                let tls = method == Method::Tls;
                Secret::Enterprise(Enterprise {
                    method,
                    identity: self.identity.text().to_string(),
                    password: if tls { String::new() } else { self.password.text().to_string() },
                    domain: self.domain.text().trim().to_string(),
                    ca_file: (self.authority.selected() == 1).then(|| self.ca.path.borrow().clone()).flatten(),
                    client_cert: tls.then(|| self.cert.path.borrow().clone()).flatten(),
                    client_key: tls.then(|| self.key.path.borrow().clone()).flatten(),
                    key_password: if tls { self.key_password.text().to_string() } else { String::new() },
                })
            }
            _ => Secret::Password(self.password.text().to_string()),
        }
    }

    fn ssid(&self) -> Vec<u8> {
        match &self.network {
            Some(n) => n.ssid.clone(),
            None => self.name.text().as_bytes().to_vec(),
        }
    }

    /// Shows the rows and the warning that fit what is chosen.
    fn arrange(&self) {
        let security = self.security();
        let enterprise = security == Security::Enterprise;
        let tls = enterprise && self.method() == Method::Tls;
        self.method.set_visible(enterprise);
        self.identity.set_visible(enterprise);
        self.password.set_visible(!matches!(security, Security::Open | Security::Owe) && !tls);
        for row in [&self.cert.row, &self.key.row] { row.set_visible(tls); }
        self.key_password.set_visible(tls);
        self.domain.set_visible(enterprise);
        self.authority.set_visible(enterprise);
        self.ca.row.set_visible(enterprise && self.authority.selected() == 1);
        let unverified = matches!(self.secret(), Secret::Enterprise(e) if e.unverified());
        self.warning.set_visible(unverified);
        self.warning_text.set_label(if tls { nm::WARN_CERTIFICATE } else { nm::WARN_PASSWORD });
        if !unverified { self.anyway.set_active(false); }
    }

    pub fn ready(&self) -> bool {
        let secret = self.secret();
        let missing = nm::missing(&self.ssid(), self.security(), &secret);
        self.hint.set_label(missing.unwrap_or(""));
        self.hint.set_visible(missing.is_some());
        let unverified = matches!(&secret, Secret::Enterprise(e) if e.unverified());
        missing.is_none() && (!unverified || self.anyway.is_active())
    }

    /// Keeps the rows in step with what is typed; `check` runs after each change and Enter
    /// in a text row calls `submit` when the form is ready.
    pub fn watch(self: &Rc<Self>, check: impl Fn(bool) + 'static, submit: impl Fn() + 'static) {
        let weak = Rc::downgrade(self);
        let check: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(form) = weak.upgrade() {
                form.arrange();
                check(form.ready());
            }
        });
        let weak = Rc::downgrade(self);
        let submit: Rc<dyn Fn()> = Rc::new(move || {
            if weak.upgrade().is_some_and(|form| form.ready()) {
                submit();
            }
        });
        for row in [&self.name, &self.identity, &self.domain] {
            let c = check.clone();
            row.connect_changed(move |_| c());
            let s = submit.clone();
            row.connect_entry_activated(move |_| s());
        }
        for row in [&self.password, &self.key_password] {
            let c = check.clone();
            row.connect_changed(move |_| c());
            let s = submit.clone();
            row.connect_entry_activated(move |_| s());
        }
        for row in [&self.kind, &self.method, &self.authority] {
            let c = check.clone();
            row.connect_selected_notify(move |_| c());
        }
        let c = check.clone();
        self.anyway.connect_toggled(move |_| c());
        for file in [&self.ca, &self.cert, &self.key] { file.watch(&self.parent, &check); }
        check();
    }

    pub fn focus(&self) {
        if self.network.is_none() { self.name.grab_focus(); }
        else if self.security() == Security::Enterprise { self.identity.grab_focus(); }
        else { self.password.grab_focus(); }
    }

    /// What to join, with what, and whether it hides its name.
    pub fn result(&self) -> (Network, Secret, bool) {
        let hidden = self.network.is_none();
        let network = self.network.clone().unwrap_or_else(|| Network {
            ssid: self.ssid(),
            name: self.name.text().to_string(),
            signal: 0,
            security: self.security(),
            in_use: false,
            saved: None,
        });
        (network, self.secret(), hidden)
    }
}
