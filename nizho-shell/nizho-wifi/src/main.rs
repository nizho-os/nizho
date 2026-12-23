mod nm;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use adw::prelude::*;

use nm::{Enterprise, Listing, Method, Network, Nm, Outcome, Secret, Security};

const APP_ID: &str = "org.nizho.wifi";

const STYLE: &str = "
.signal-on  { font-family: monospace; color: @ok; font-size: 12px; }
.signal-off { font-family: monospace; color: @text_muted; font-size: 12px; }
.connected  { color: @ok; font-size: 11px; font-weight: 700; }
";

fn main() {
    let app = adw::Application::builder().application_id(APP_ID).build();
    nizho_shell_common::app::activate_once(&app, build_ui);
    std::process::exit(app.run().value());
}

struct Ui {
    window: adw::ApplicationWindow,
    list: gtk4::ListBox,
    banner: adw::Banner,
    other: gtk4::Button,
    found: RefCell<Listing>,
    busy: Cell<bool>,
}

fn build_ui(app: &adw::Application) {
    // Follow the desktop look (Light/Dark) instead of forcing dark.
    nizho_shell_common::theme::follow_look();

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Wi-Fi")
        .default_width(420)
        .default_height(520)
        .build();

    let provider = gtk4::CssProvider::new();
    provider.load_from_data(STYLE);
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("display"),
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let hb = adw::HeaderBar::new();
    hb.set_show_title(false);
    let refresh_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
    refresh_btn.set_tooltip_text(Some("Refresh the network list"));
    refresh_btn.update_property(&[gtk4::accessible::Property::Label("Refresh the network list")]);
    hb.pack_end(&refresh_btn);

    let banner = adw::Banner::new("This network needs you to sign in on a web page.");
    banner.set_button_label(Some("Open sign-in page"));

    let list = gtk4::ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::None);
    list.add_css_class("boxed-list");

    let other = gtk4::Button::with_label("Join another network…");

    let scroll = gtk4::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .build();
    let content = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
    content.set_margin_start(24); content.set_margin_end(24);
    content.set_margin_top(12);  content.set_margin_bottom(24);
    content.append(&nizho_shell_common::theme::page_header(
        "Wi-Fi",
        "Choose a network. With Nizho privacy settings in place, each network name gets its own made-up hardware address, unless you chose the real one in Settings.",
    ));
    content.append(&list);
    content.append(&other);
    scroll.set_child(Some(&content));

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&hb);
    toolbar.add_top_bar(&banner);
    toolbar.set_content(Some(&scroll));
    window.set_content(Some(&toolbar));

    let ui = Rc::new(Ui { window: window.clone(), list, banner, other, found: RefCell::default(), busy: Cell::new(false) });

    let u = ui.clone();
    ui.list.connect_row_activated(move |_, row| {
        let Ok(at) = row.widget_name().parse::<usize>() else { return };
        let Some(network) = u.found.borrow().networks.get(at).cloned() else { return };
        u.choose(network);
    });
    let u = ui.clone();
    ui.other.connect_clicked(move |_| u.ask(None, None));
    let u = ui.clone();
    ui.banner.connect_button_clicked(move |_| u.open_sign_in());
    let u = ui.clone();
    refresh_btn.connect_clicked(move |_| u.scan());

    // Esc closes
    let ctl = gtk4::EventControllerKey::new();
    let w = window.clone();
    ctl.connect_key_pressed(move |_, key, _, _| {
        if key == gtk4::gdk::Key::Escape { w.close(); gtk4::glib::Propagation::Stop }
        else { gtk4::glib::Propagation::Proceed }
    });
    window.add_controller(ctl);

    ui.scan();

    window.present();
    nizho_shell_common::theme::preview_shot(&window);
}

impl Ui {
    fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        self.list.set_sensitive(!busy);
        self.other.set_sensitive(!busy);
    }

    fn scan(self: &Rc<Self>) {
        if self.busy.get() { return; }
        self.set_busy(true);
        if self.list.first_child().is_none() { self.note("Looking for networks…"); }
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let read = gtk4::gio::spawn_blocking(|| Nm::system().list()).await;
            ui.set_busy(false);
            match read {
                Ok(Ok(Some(found))) => ui.show(found),
                Ok(Ok(None)) => ui.fail("No Wi-Fi adapter found."),
                _ => ui.fail("Wi-Fi scan unavailable. Check your adapter and retry."),
            }
        });
    }

    fn clear(&self) {
        while let Some(child) = self.list.first_child() { self.list.remove(&child); }
    }

    fn note(&self, text: &str) {
        self.clear();
        let row = gtk4::ListBoxRow::new();
        let lbl = gtk4::Label::new(Some(text));
        lbl.set_wrap(true);
        lbl.set_margin_top(20); lbl.set_margin_bottom(20);
        row.set_child(Some(&lbl));
        row.set_activatable(false);
        self.list.append(&row);
    }

    fn fail(&self, text: &str) {
        *self.found.borrow_mut() = Listing::default();
        self.banner.set_revealed(false);
        self.other.set_visible(false);
        self.note(text);
    }

    fn show(self: &Rc<Self>, found: Listing) {
        *self.found.borrow_mut() = found.clone();
        self.banner.set_revealed(found.portal);
        self.other.set_visible(!found.wifi_off);
        if found.wifi_off { return self.note("Wi-Fi is off. Turn it on in quick settings."); }
        if found.networks.is_empty() { return self.note("No Wi-Fi networks found"); }
        self.clear();
        for (at, n) in found.networks.iter().enumerate() {
            self.list.append(&self.row(at, n));
        }
    }

    fn row(self: &Rc<Self>, at: usize, n: &Network) -> gtk4::ListBoxRow {
        let row = gtk4::ListBoxRow::new();
        row.set_widget_name(&at.to_string());
        row.set_activatable(!n.in_use);

        let hbox = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        hbox.set_margin_start(14); hbox.set_margin_end(14);
        hbox.set_margin_top(12);  hbox.set_margin_bottom(12);

        let bars = gtk4::Label::new(Some(nm::signal_bars(n.signal)));
        bars.add_css_class(if n.signal > 40 { "signal-on" } else { "signal-off" });
        bars.update_property(&[gtk4::accessible::Property::Label(nm::signal_words(n.signal))]);
        bars.set_tooltip_text(Some(nm::signal_words(n.signal)));
        hbox.append(&bars);

        let vbox = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        vbox.set_hexpand(true);
        let name = gtk4::Label::new(Some(&n.name));
        name.set_halign(gtk4::Align::Start);
        name.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        name.set_css_classes(&["title-4"]);
        let kind = match n.security {
            Security::Open | Security::Owe => "Open",
            Security::Enterprise => "Secured, needs a user name",
            _ => "Secured",
        };
        let sub = if n.in_use { "Connected".to_string() } else if n.saved.is_some() { format!("Saved. {kind}") } else { kind.to_string() };
        let sub = gtk4::Label::new(Some(&sub));
        sub.set_halign(gtk4::Align::Start);
        sub.set_wrap(true);
        sub.set_xalign(0.0);
        sub.set_css_classes(if n.in_use { &["connected"] } else { &["caption"] });
        vbox.append(&name); vbox.append(&sub);
        hbox.append(&vbox);

        if n.in_use {
            let off = gtk4::Button::with_label("Disconnect");
            off.set_valign(gtk4::Align::Center);
            off.update_property(&[gtk4::accessible::Property::Label(&format!("Disconnect from {}", n.name))]);
            let ui = self.clone();
            off.connect_clicked(move |_| ui.disconnect());
            hbox.append(&off);
        }
        if let Some(profile) = &n.saved {
            let menu = gtk4::MenuButton::new();
            menu.set_icon_name("view-more-symbolic");
            menu.set_valign(gtk4::Align::Center);
            let more = format!("More actions for {}", n.name);
            menu.set_tooltip_text(Some(&more));
            menu.update_property(&[gtk4::accessible::Property::Label(&more)]);
            let popover = gtk4::Popover::new();
            let forget = gtk4::Button::with_label("Forget Network");
            forget.add_css_class("destructive-action");
            popover.set_child(Some(&forget));
            menu.set_popover(Some(&popover));
            let (ui, profile, name, pop) = (self.clone(), profile.clone(), n.name.clone(), popover.clone());
            forget.connect_clicked(move |_| { pop.popdown(); ui.ask_forget(&name, profile.clone()); });
            hbox.append(&menu);
        } else if !n.in_use {
            let arrow = gtk4::Image::from_icon_name("go-next-symbolic");
            arrow.set_pixel_size(14);
            arrow.set_valign(gtk4::Align::Center);
            hbox.append(&arrow);
        }

        row.set_child(Some(&hbox));
        row
    }

    fn choose(self: &Rc<Self>, n: Network) {
        if n.in_use || self.busy.get() { return; }
        if let Some(profile) = n.saved.clone() {
            self.work(n, move |nm| nm.connect_saved(&profile));
            return;
        }
        match n.security {
            Security::Open | Security::Owe => self.join(n, Secret::None, false),
            _ => self.ask(Some(n), None),
        }
    }

    fn join(self: &Rc<Self>, n: Network, secret: Secret, hidden: bool) {
        let target = n.clone();
        self.work(n, move |nm| nm.join(&target.ssid, target.security, &secret, hidden, target.saved.as_deref()));
    }

    /// Runs one connection attempt and says how it ended.
    fn work(self: &Rc<Self>, network: Network, job: impl FnOnce(Nm) -> Outcome + Send + 'static) {
        if self.busy.get() { return; }
        self.set_busy(true);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let outcome = gtk4::gio::spawn_blocking(move || job(Nm::system())).await.unwrap_or(Outcome::Failed);
            ui.set_busy(false);
            let why = nm::explain(outcome, network.security);
            match outcome {
                Outcome::Connected => ui.window.close(),
                Outcome::SignIn => ui.offer_sign_in(why),
                // A saved password that stopped working: ask for the new one.
                Outcome::NotAccepted if network.saved.is_some() && !matches!(network.security, Security::Open | Security::Owe) => {
                    ui.scan();
                    ui.ask(Some(network), Some(why));
                }
                _ => { ui.tell("Couldn't connect", why); ui.scan(); }
            }
        });
    }

    fn disconnect(self: &Rc<Self>) {
        if self.busy.get() { return; }
        self.set_busy(true);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let done = gtk4::gio::spawn_blocking(|| Nm::system().disconnect()).await;
            ui.set_busy(false);
            if let Ok(Err(why)) = done { ui.tell("Couldn't disconnect", why); }
            ui.scan();
        });
    }

    fn ask_forget(self: &Rc<Self>, name: &str, profile: String) {
        let body = format!("This computer will delete the saved password for {name} and stop joining it by itself.");
        let d = adw::MessageDialog::new(Some(&self.window), Some("Forget this network?"), Some(&body));
        d.add_response("cancel", "Cancel");
        d.add_response("forget", "Forget");
        d.set_response_appearance("forget", adw::ResponseAppearance::Destructive);
        d.set_default_response(Some("cancel"));
        d.set_close_response("cancel");
        let ui = self.clone();
        d.connect_response(None, move |_, response| {
            if response != "forget" { return; }
            let (ui, profile) = (ui.clone(), profile.clone());
            glib::spawn_future_local(async move {
                if let Ok(Err(why)) = gtk4::gio::spawn_blocking(move || Nm::system().forget(&profile)).await {
                    ui.tell("Couldn't forget the network", why);
                }
                ui.scan();
            });
        });
        d.present();
    }

    fn tell(&self, heading: &str, body: &str) {
        let d = adw::MessageDialog::new(Some(&self.window), Some(heading), Some(body));
        d.add_response("ok", "OK");
        d.set_default_response(Some("ok"));
        d.set_close_response("ok");
        d.present();
    }

    fn offer_sign_in(self: &Rc<Self>, why: &str) {
        let d = adw::MessageDialog::new(Some(&self.window), Some("Sign in to the network"), Some(why));
        d.add_response("later", "Later");
        d.add_response("open", "Open sign-in page");
        d.set_response_appearance("open", adw::ResponseAppearance::Suggested);
        d.set_default_response(Some("open"));
        d.set_close_response("later");
        let ui = self.clone();
        d.connect_response(None, move |_, response| {
            if response == "open" { ui.open_sign_in(); }
            ui.scan();
        });
        d.present();
    }

    fn open_sign_in(self: &Rc<Self>) {
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let page = gtk4::gio::spawn_blocking(|| Nm::system().sign_in_page()).await.ok().flatten();
            let opened = page.is_some_and(|p| std::process::Command::new("xdg-open").arg(p).spawn()
                .map(|mut child| { std::thread::spawn(move || child.wait()); }).is_ok());
            if !opened {
                ui.tell("Couldn't open the sign-in page", "Open your web browser and visit any web page.");
            }
        });
    }

    /// Asks for what joining needs. `network` is None for a network that is not in the list.
    fn ask(self: &Rc<Self>, network: Option<Network>, problem: Option<&str>) {
        let form = Rc::new(Form::new(network.clone(), self.window.clone().upcast()));
        let title = match &network {
            Some(n) => format!("Connect to {}", n.name),
            None => "Join another network".to_string(),
        };
        let d = adw::MessageDialog::new(Some(&self.window), Some(&title), problem);
        d.set_default_size(420, -1);
        d.set_extra_child(Some(&form.root));
        d.add_response("cancel", "Cancel");
        d.add_response("connect", "Connect");
        d.set_response_appearance("connect", adw::ResponseAppearance::Suggested);
        d.set_default_response(Some("connect"));
        d.set_close_response("cancel");

        let (f, dialog) = (Rc::downgrade(&form), d.downgrade());
        let check: Rc<dyn Fn()> = Rc::new(move || {
            let (Some(f), Some(d)) = (f.upgrade(), dialog.upgrade()) else { return };
            f.arrange();
            d.set_response_enabled("connect", f.ready());
        });
        form.watch(&check, &d);
        check();

        let ui = self.clone();
        let keep = form.clone();
        d.connect_response(None, move |_, response| {
            if response != "connect" || !keep.ready() { return; }
            let (network, secret, hidden) = keep.result();
            ui.join(network, secret, hidden);
        });
        d.present();
        form.focus();
    }
}

/// What the join dialog asks. Rows that do not apply are hidden, not removed.
struct Form {
    network: Option<Network>,
    parent: gtk4::Window,
    root: gtk4::Box,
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
    fn new(network: Option<Network>, parent: gtk4::Window) -> Self {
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

    fn security(&self) -> Security {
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

    fn ready(&self) -> bool {
        let secret = self.secret();
        let missing = nm::missing(&self.ssid(), self.security(), &secret);
        self.hint.set_label(missing.unwrap_or(""));
        self.hint.set_visible(missing.is_some());
        let unverified = matches!(&secret, Secret::Enterprise(e) if e.unverified());
        missing.is_none() && (!unverified || self.anyway.is_active())
    }

    fn watch(&self, check: &Rc<dyn Fn()>, dialog: &adw::MessageDialog) {
        for row in [&self.name, &self.identity, &self.domain] {
            let c = check.clone();
            row.connect_changed(move |_| c());
            enter_connects(row, dialog);
        }
        for row in [&self.password, &self.key_password] {
            let c = check.clone();
            row.connect_changed(move |_| c());
            enter_connects(row.upcast_ref(), dialog);
        }
        for row in [&self.kind, &self.method, &self.authority] {
            let c = check.clone();
            row.connect_selected_notify(move |_| c());
        }
        let c = check.clone();
        self.anyway.connect_toggled(move |_| c());
        for file in [&self.ca, &self.cert, &self.key] { file.watch(&self.parent, check); }
    }

    fn focus(&self) {
        if self.network.is_none() { self.name.grab_focus(); }
        else if self.security() == Security::Enterprise { self.identity.grab_focus(); }
        else { self.password.grab_focus(); }
    }

    /// What to join, with what, and whether it hides its name.
    fn result(&self) -> (Network, Secret, bool) {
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

/// Enter in a text row presses Connect, when it can be pressed.
fn enter_connects(row: &adw::EntryRow, dialog: &adw::MessageDialog) {
    let dialog = dialog.downgrade();
    row.connect_entry_activated(move |_| {
        if let Some(d) = dialog.upgrade() {
            if d.is_response_enabled("connect") {
                d.response("connect");
                d.close();
            }
        }
    });
}
