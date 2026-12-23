mod bluez;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use adw::prelude::*;

use bluez::{Ask, Bluez, Device, Paired, Request, Snapshot, Step};

const APP_ID: &str = "org.nizho.bluetooth";
/// How long one search runs. Searching can break up sound on headphones, so it does not run for ever.
const SEARCH_FOR: Duration = Duration::from_secs(60);

fn main() {
    let app = adw::Application::builder().application_id(APP_ID).build();
    nizho_shell_common::app::activate_once(&app, build_ui);
    std::process::exit(app.run().value());
}

struct Row {
    row: adw::ActionRow,
    button: gtk4::Button,
    paired: bool,
}

struct Ui {
    window: adw::ApplicationWindow,
    power: gtk4::Switch,
    search: gtk4::Button,
    spinner: gtk4::Spinner,
    mine: adw::PreferencesGroup,
    nearby: adw::PreferencesGroup,
    mine_empty: adw::ActionRow,
    nearby_empty: adw::ActionRow,
    bluez: RefCell<Option<Bluez>>,
    snapshot: RefCell<Snapshot>,
    rows: RefCell<HashMap<String, Row>>,
    /// Device paths with a request running, and the word to show meanwhile.
    busy: RefCell<HashMap<String, &'static str>>,
    pairing: RefCell<Option<String>>,
    cancelled: Cell<bool>,
    dialog: RefCell<Option<adw::MessageDialog>>,
    search_until: Cell<Option<Instant>>,
    searched: Cell<bool>,
    reading: Cell<bool>,
    /// Set while the switch is moved to match BlueZ, so that is not sent back as a request.
    syncing: Cell<bool>,
}

fn build_ui(app: &adw::Application) {
    // Follow the desktop look (Light/Dark) instead of forcing dark.
    nizho_shell_common::theme::follow_look();

    let provider = gtk4::CssProvider::new();
    provider.load_from_data("
    .pair-code        { font-family: monospace; font-size: 32px; font-weight: 700; }
    ");
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("display"),
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Bluetooth")
        .default_width(420)
        .default_height(500)
        .resizable(false)
        .build();

    let hb = adw::HeaderBar::new();
    hb.set_show_title(false);

    let power = gtk4::Switch::new();
    power.set_valign(gtk4::Align::Center);
    power.set_tooltip_text(Some("Bluetooth on or off"));
    power.update_property(&[gtk4::accessible::Property::Label("Bluetooth")]);
    hb.pack_end(&power);

    let search = gtk4::Button::from_icon_name("view-refresh-symbolic");
    search.set_tooltip_text(Some("Search for devices"));
    search.update_property(&[gtk4::accessible::Property::Label("Search for devices")]);
    hb.pack_start(&search);
    let spinner = gtk4::Spinner::new();
    spinner.set_tooltip_text(Some("Searching"));
    hb.pack_start(&spinner);

    let scroll = gtk4::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .build();

    let content = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
    content.set_margin_start(24);
    content.set_margin_end(24);
    content.set_margin_top(12);
    content.set_margin_bottom(24);
    content.append(&nizho_shell_common::theme::page_header(
        "Bluetooth",
        "Pair headphones, keyboards and other devices. Use the switch at the top to turn Bluetooth off.",
    ));

    let mine = adw::PreferencesGroup::new();
    mine.set_title("My Devices");
    let mine_empty = adw::ActionRow::new();
    mine_empty.set_title("No paired devices");
    mine.add(&mine_empty);

    let nearby = adw::PreferencesGroup::new();
    nearby.set_title("Nearby Devices");
    let nearby_empty = adw::ActionRow::new();
    nearby_empty.set_title("No new devices found");
    nearby_empty.set_subtitle("Put the device in pairing mode");
    nearby.add(&nearby_empty);

    content.append(&mine);
    content.append(&nearby);
    scroll.set_child(Some(&content));

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&hb);
    toolbar.set_content(Some(&scroll));
    window.set_content(Some(&toolbar));

    // Nothing is usable until BlueZ has answered.
    power.set_sensitive(false);
    search.set_sensitive(false);
    nearby.set_visible(false);

    let ui = Rc::new(Ui {
        window: window.clone(), power, search, spinner, mine, nearby, mine_empty, nearby_empty,
        bluez: RefCell::default(), snapshot: RefCell::default(), rows: RefCell::default(),
        busy: RefCell::default(), pairing: RefCell::default(), cancelled: Cell::new(false),
        dialog: RefCell::default(), search_until: Cell::new(None), searched: Cell::new(false),
        reading: Cell::new(false), syncing: Cell::new(false),
    });

    let u = ui.clone();
    ui.power.connect_active_notify(move |sw| {
        if u.syncing.get() { return; }
        let on = sw.is_active();
        let Some(path) = u.snapshot.borrow().adapter.as_ref().map(|a| a.path.clone()) else { return };
        u.searched.set(false);
        if !on { u.search_until.set(None); }
        let u2 = u.clone();
        u.run(move |b| b.set_powered(&path, on).map_err(|f| bluez::explain(Step::Power, &f)), move |result| {
            if let Err(why) = result { u2.tell("Couldn't switch Bluetooth", why); }
        });
    });

    let u = ui.clone();
    ui.search.connect_clicked(move |_| u.start_search());

    // Esc closes
    let ctl = gtk4::EventControllerKey::new();
    let w = window.clone();
    ctl.connect_key_pressed(move |_, key, _, _| {
        if key == gtk4::gdk::Key::Escape { w.close(); glib::Propagation::Stop }
        else { glib::Propagation::Proceed }
    });
    window.add_controller(ctl);

    // Leaving the bus ends our search; a pairing in progress has to be ended by name.
    let u = ui.clone();
    window.connect_close_request(move |_| {
        if let (Some(b), Some(device)) = (u.bluez.borrow().as_ref(), u.pairing.borrow().as_ref()) {
            b.cancel_pairing(device);
        }
        glib::Propagation::Proceed
    });

    let (tx, rx) = async_channel::unbounded::<Request>();
    let u = ui.clone();
    glib::spawn_future_local(async move {
        while let Ok(request) = rx.recv().await { u.answer(request); }
    });

    let u = ui.clone();
    glib::spawn_future_local(async move {
        match gtk4::gio::spawn_blocking(move || Bluez::start(tx)).await {
            Ok(Ok(b)) => {
                *u.bluez.borrow_mut() = Some(b);
                u.refresh();
                let u2 = u.clone();
                glib::timeout_add_local(Duration::from_secs(1), move || { u2.refresh(); glib::ControlFlow::Continue });
            }
            _ => u.unavailable("Bluetooth isn't running on this computer."),
        }
    });

    window.present();
    nizho_shell_common::theme::preview_shot(&window);
}

impl Ui {
    /// Runs one BlueZ request off the screen thread, then `done` back on it.
    fn run<T: Send + 'static>(
        self: &Rc<Self>,
        job: impl FnOnce(Bluez) -> T + Send + 'static,
        done: impl FnOnce(T) + 'static,
    ) {
        let Some(b) = self.bluez.borrow().clone() else { return };
        let ui = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(result) = gtk4::gio::spawn_blocking(move || job(b)).await {
                done(result);
                ui.refresh();
            }
        });
    }

    fn refresh(self: &Rc<Self>) {
        let Some(b) = self.bluez.borrow().clone() else { return };
        if self.reading.replace(true) { return; }
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let read = gtk4::gio::spawn_blocking(move || b.snapshot()).await;
            ui.reading.set(false);
            match read {
                Ok(Ok(snapshot)) => ui.show(snapshot),
                Ok(Err(f)) => ui.unavailable(bluez::explain(Step::Search, &f)),
                Err(_) => {}
            }
        });
    }

    fn unavailable(self: &Rc<Self>, why: &str) {
        self.show(Snapshot::default());
        self.mine_empty.set_title(why);
        self.mine_empty.set_subtitle("");
    }

    fn start_search(self: &Rc<Self>) {
        let Some(adapter) = self.snapshot.borrow().adapter.clone() else { return };
        if !adapter.powered || self.pairing.borrow().is_some() { return; }
        self.search_until.set(Some(Instant::now() + SEARCH_FOR));
        if adapter.discovering { return; }
        let ui = self.clone();
        self.run(move |b| b.start_discovery(&adapter.path).map_err(|f| bluez::explain(Step::Search, &f)), move |result| {
            if let Err(why) = result {
                ui.search_until.set(None);
                ui.tell("Couldn't search", why);
            }
        });
    }

    fn stop_search(self: &Rc<Self>) {
        if self.search_until.take().is_none() { return; }
        let Some(adapter) = self.snapshot.borrow().adapter.as_ref().map(|a| a.path.clone()) else { return };
        self.run(move |b| b.stop_discovery(&adapter), |_| {});
    }

    fn show(self: &Rc<Self>, snapshot: Snapshot) {
        let adapter = snapshot.adapter.clone();
        let powered = adapter.as_ref().is_some_and(|a| a.powered);
        *self.snapshot.borrow_mut() = snapshot.clone();

        self.syncing.set(true);
        self.power.set_active(powered);
        self.syncing.set(false);
        self.power.set_sensitive(adapter.is_some());

        // Search once when the window opens (or Bluetooth comes on); after that, on request.
        if powered && !self.searched.replace(true) { self.start_search(); }
        if self.search_until.get().is_some_and(|t| Instant::now() >= t) { self.stop_search(); }
        let searching = powered && self.search_until.get().is_some();
        self.spinner.set_spinning(searching);
        self.spinner.set_visible(searching);
        self.search.set_sensitive(powered && !searching && self.pairing.borrow().is_none());

        match &adapter {
            None => { self.mine_empty.set_title("No Bluetooth adapter found"); self.mine_empty.set_subtitle(""); }
            Some(a) if !a.powered => { self.mine_empty.set_title("Bluetooth is off"); self.mine_empty.set_subtitle("Use the switch at the top to turn it on"); }
            Some(_) => { self.mine_empty.set_title("No paired devices"); self.mine_empty.set_subtitle(""); }
        }

        let visible: Vec<Device> = if powered { snapshot.devices } else { Vec::new() };

        // Rows are changed in place, so keyboard focus and a screen reader's place stay put.
        let gone: Vec<String> = self.rows.borrow().iter()
            .filter(|(path, row)| !visible.iter().any(|d| &d.path == *path && d.paired == row.paired))
            .map(|(path, _)| path.clone())
            .collect();
        for path in gone {
            if let Some(r) = self.rows.borrow_mut().remove(&path) {
                if r.paired { self.mine.remove(&r.row) } else { self.nearby.remove(&r.row) }
            }
        }
        for device in &visible {
            if !self.rows.borrow().contains_key(&device.path) {
                let row = self.make_row(device);
                if device.paired { self.mine.add(&row.row) } else { self.nearby.add(&row.row) }
                self.rows.borrow_mut().insert(device.path.clone(), row);
            }
            self.update_row(device);
        }

        self.mine_empty.set_visible(!visible.iter().any(|d| d.paired));
        self.nearby.set_visible(powered);
        self.nearby_empty.set_visible(!visible.iter().any(|d| !d.paired));
        self.nearby_empty.set_title(if searching { "Searching for devices…" } else { "No new devices found" });
    }

    fn make_row(self: &Rc<Self>, device: &Device) -> Row {
        let row = adw::ActionRow::new();
        // Tells two devices of the same name apart, without taking a line in every row.
        row.set_tooltip_text(Some(&device.address));

        let theme = gtk4::IconTheme::for_display(&self.window.upcast_ref::<gtk4::Widget>().display());
        let wanted = format!("{}-symbolic", device.icon);
        let icon = if !device.icon.is_empty() && theme.has_icon(&wanted) { wanted } else { "bluetooth-symbolic".into() };
        row.add_prefix(&gtk4::Image::from_icon_name(&icon));

        let button = gtk4::Button::new();
        button.set_valign(gtk4::Align::Center);
        button.add_css_class("pill");
        row.add_suffix(&button);
        let (ui, path) = (self.clone(), device.path.clone());
        button.connect_clicked(move |_| ui.press(&path));

        if device.paired {
            let menu = gtk4::MenuButton::new();
            menu.set_icon_name("view-more-symbolic");
            menu.set_valign(gtk4::Align::Center);
            let more = format!("More actions for {}", device.name);
            menu.set_tooltip_text(Some(&more));
            menu.update_property(&[gtk4::accessible::Property::Label(&more)]);
            let popover = gtk4::Popover::new();
            let forget = gtk4::Button::with_label("Forget Device");
            forget.add_css_class("destructive-action");
            popover.set_child(Some(&forget));
            menu.set_popover(Some(&popover));
            row.add_suffix(&menu);
            let (ui, path, pop) = (self.clone(), device.path.clone(), popover.clone());
            forget.connect_clicked(move |_| { pop.popdown(); ui.ask_forget(&path); });
        }

        Row { row, button, paired: device.paired }
    }

    fn update_row(&self, device: &Device) {
        let rows = self.rows.borrow();
        let Some(r) = rows.get(&device.path) else { return };
        r.row.set_title(&glib::markup_escape_text(&device.name));

        let pairing = self.pairing.borrow();
        let this_pairing = pairing.as_deref() == Some(device.path.as_str());
        let busy = self.busy.borrow().get(&device.path).copied();

        let status = busy.unwrap_or(if device.connected { "Connected" } else if device.paired { "Paired" } else { "Available" });
        r.row.set_subtitle(status);

        let (label, class) = if this_pairing { ("Cancel", "") }
            else if device.connected { ("Disconnect", "destructive-action") }
            else if device.paired { ("Connect", "suggested-action") }
            else { ("Pair", "suggested-action") };
        r.button.set_label(label);
        r.button.remove_css_class("destructive-action");
        r.button.remove_css_class("suggested-action");
        if !class.is_empty() { r.button.add_css_class(class); }
        r.button.set_sensitive(this_pairing || (busy.is_none() && (device.paired || pairing.is_none())));
        r.button.update_property(&[gtk4::accessible::Property::Label(&format!("{label} {}", device.name))]);
    }

    fn device(&self, path: &str) -> Option<Device> {
        self.snapshot.borrow().devices.iter().find(|d| d.path == path).cloned()
    }

    fn press(self: &Rc<Self>, path: &str) {
        let Some(device) = self.device(path) else { return };
        let path = path.to_owned();
        if self.pairing.borrow().as_deref() == Some(path.as_str()) {
            self.cancel_pairing();
            return;
        }
        if !device.paired { self.pair(device); return; }

        self.busy.borrow_mut().insert(path.clone(), if device.connected { "Disconnecting…" } else { "Connecting…" });
        self.update_row(&device);
        let (ui, p, connected) = (self.clone(), path.clone(), device.connected);
        self.run(
            move |b| if connected { b.disconnect(&path) } else { b.connect(&path) },
            move |result| {
                ui.busy.borrow_mut().remove(&p);
                if let Some(d) = ui.device(&p) { ui.update_row(&d); }
                if let Err(why) = result {
                    ui.tell(if connected { "Couldn't disconnect" } else { "Couldn't connect" }, why);
                }
            },
        );
    }

    fn pair(self: &Rc<Self>, device: Device) {
        if self.pairing.borrow().is_some() { return; }
        // Searching and pairing get in each other's way on many adapters.
        self.stop_search();
        *self.pairing.borrow_mut() = Some(device.path.clone());
        self.cancelled.set(false);
        self.busy.borrow_mut().insert(device.path.clone(), "Pairing…");
        self.update_row(&device);
        let (ui, path) = (self.clone(), device.path.clone());
        let name = device.name.clone();
        self.run(move |b| b.pair(&device.path), move |result| {
            ui.pairing.borrow_mut().take();
            ui.busy.borrow_mut().remove(&path);
            ui.close_dialog();
            if let Some(d) = ui.device(&path) { ui.update_row(&d); }
            match result {
                _ if ui.cancelled.get() => {}
                Ok(Paired::Connected) => {}
                Ok(Paired::NotConnected(why)) => ui.tell(&format!("{name} is paired but not connected"), why),
                Err(why) => ui.tell(&format!("Couldn't pair {name}"), why),
            }
        });
    }

    fn cancel_pairing(self: &Rc<Self>) {
        let Some(path) = self.pairing.borrow().clone() else { return };
        self.cancelled.set(true);
        self.close_dialog();
        self.run(move |b| b.cancel_pairing(&path), |()| {});
    }

    fn ask_forget(self: &Rc<Self>, path: &str) {
        let Some(device) = self.device(path) else { return };
        let body = format!("This computer will no longer connect to {}. To use it again, pair it again.", device.name);
        let d = adw::MessageDialog::new(Some(&self.window), Some("Forget this device?"), Some(&body));
        d.add_response("cancel", "Cancel");
        d.add_response("forget", "Forget");
        d.set_response_appearance("forget", adw::ResponseAppearance::Destructive);
        d.set_default_response(Some("cancel"));
        d.set_close_response("cancel");
        let ui = self.clone();
        d.connect_response(None, move |_, response| {
            if response != "forget" { return; }
            let Some(adapter) = ui.snapshot.borrow().adapter.as_ref().map(|a| a.path.clone()) else { return };
            let (ui2, device) = (ui.clone(), device.path.clone());
            ui.run(move |b| b.forget(&adapter, &device), move |result| {
                if let Err(why) = result { ui2.tell("Couldn't forget the device", why); }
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

    /// Closing a prompt drops its reply, which BlueZ gets as a refusal.
    fn close_dialog(&self) {
        let open = self.dialog.borrow_mut().take();
        if let Some(d) = open { d.destroy(); }
    }

    /// Shows what BlueZ asks during a pairing.
    fn answer(self: &Rc<Self>, request: Request) {
        let name = self.pairing.borrow().as_deref().and_then(|p| self.device(p)).map(|d| d.name)
            .unwrap_or_else(|| "the device".into());
        // A keyboard reports each key pressed; update the open dialog, not a new one per key.
        if let Ask::Show { code, typed } = &request.ask {
            if let Some(d) = self.dialog.borrow().as_ref().filter(|d| d.widget_name() == code.as_str()) {
                d.set_body(&show_body(&name, code, *typed));
                return;
            }
        }
        self.close_dialog();
        let (heading, body, confirm) = match &request.ask {
            Ask::Cancelled => return,
            Ask::Confirm(code) => ("Do the codes match?", format!("Pair only if {name} shows {code}."), Some("They match")),
            Ask::Pin => ("Enter the PIN", format!("Type the PIN for {name}. Its manual gives it; many devices use 0000."), Some("Pair")),
            Ask::Passkey => ("Enter the code", format!("Type the six-digit code that {name} shows."), Some("Pair")),
            Ask::Show { code, typed } => ("Type this code on the device", show_body(&name, code, *typed), None),
        };
        let d = adw::MessageDialog::new(Some(&self.window), Some(heading), Some(&body));
        d.add_response("cancel", "Cancel pairing");
        d.set_close_response("cancel");
        if let Some(label) = confirm {
            d.add_response("ok", label);
            d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
        }

        let entry = matches!(request.ask, Ask::Pin | Ask::Passkey).then(|| {
            let entry = gtk4::Entry::new();
            entry.set_activates_default(true);
            let passkey = matches!(request.ask, Ask::Passkey);
            let label = if passkey { "Code" } else { "PIN" };
            entry.set_placeholder_text(Some(label));
            entry.update_property(&[gtk4::accessible::Property::Label(label)]);
            if passkey { entry.set_input_purpose(gtk4::InputPurpose::Digits); }
            d.set_extra_child(Some(&entry));
            d.set_response_enabled("ok", false);
            d.set_default_response(Some("ok"));
            let dialog = d.downgrade();
            entry.connect_changed(move |e| {
                let text = e.text();
                let good = if passkey { bluez::valid_passkey(&text).is_some() } else { bluez::valid_pin(&text) };
                if let Some(d) = dialog.upgrade() { d.set_response_enabled("ok", good); }
            });
            entry
        });
        if let Ask::Confirm(code) | Ask::Show { code, .. } = &request.ask {
            let big = gtk4::Label::new(Some(code));
            big.add_css_class("pair-code");
            d.set_extra_child(Some(&big));
        }
        if let Ask::Show { code, .. } = &request.ask { d.set_widget_name(code); }
        // A stray Enter must not accept a code nobody compared.
        if matches!(request.ask, Ask::Confirm(_)) { d.set_default_response(Some("cancel")); }

        let ui = self.clone();
        let reply = request.reply;
        let focus = entry.clone();
        d.connect_response(None, move |_, response| {
            ui.dialog.borrow_mut().take();
            let answer = (response == "ok").then(|| entry.as_ref().map(|e| e.text().to_string()).unwrap_or_default());
            let refused = answer.is_none();
            if let Some(reply) = &reply { let _ = reply.try_send(answer); }
            if refused { ui.cancel_pairing(); }
        });
        *self.dialog.borrow_mut() = Some(d.clone());
        d.present();
        if let Some(e) = focus { e.grab_focus(); }
    }
}

fn show_body(name: &str, code: &str, typed: u16) -> String {
    let mut s = format!("Type {code} on {name}, then press Enter.");
    if typed > 0 { s.push_str(&format!(" Keys typed: {typed}.")); }
    s
}
