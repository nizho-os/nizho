//! Preview only, never installed: the Wi-Fi page with made-up networks. Nothing
//! here reads or changes anything on the computer.
//! Pictures: NIZHO_SHOT=out.png DEMO_SIZE=1096x620 NIZHO_LOOK=light|dark
//! DEMO_VIEW=wifi|dead|long|off|none|no-adapter|unreadable|reading|portal
//! DEMO_STEPS="row:NAME;info:NAME;type:TEXT;join:refused|wait|ok;answer:...;press:TOOLTIP;tab:N;where;wait"
//! cargo run -p nizho-settings --example wifi_demo

#![allow(dead_code)]

#[path = "../src/home.rs"]
mod home;
#[path = "../src/netlist.rs"]
mod netlist;
#[path = "../src/ondemand.rs"]
mod ondemand;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/phone.rs"]
mod phone;
#[path = "../src/wifi.rs"]
mod wifi;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use nizho_dashboard::state::{DashboardState, StateUpdate};
use nizho_shell_common::{BrowserSandbox, DnsStatus, SandboxStatus};
use nizho_wifi::nm::{Link, Listing, Network, Outcome, Secret, Security};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The networks of the approved stills; every name is invented.
struct Made {
    view: String,
    /// How the next attempt ends; None leaves it unanswered.
    outcome: Mutex<Option<Outcome>>,
}

impl Made {
    fn answer(&self) -> Outcome {
        let outcome = *self.outcome.lock().unwrap();
        match outcome {
            Some(outcome) => outcome,
            None => {
                std::thread::sleep(Duration::from_secs(60));
                Outcome::NoAnswer
            }
        }
    }
}

impl wifi::Backend for Made {
    fn read(&self) -> Result<wifi::Read, ()> {
        match self.view.as_str() {
            "unreadable" => return Err(()),
            "reading" => std::thread::sleep(Duration::from_secs(60)),
            _ => {}
        }
        let off = self.view == "off";
        let net = |name: &str, signal: u8, security: Security, in_use: bool, saved: Option<&str>| Network {
            ssid: name.as_bytes().to_vec(), name: name.into(), signal, security, in_use, saved: saved.map(Into::into),
        };
        let mut networks = if off || self.view == "none" { Vec::new() } else { vec![
            net("Kaveri-5G", 82, Security::Psk, true, Some("/p/1")),
            net("Banyan-5G", 74, Security::Psk, false, Some("/p/2")),
            net("Filter Kaapi Guest", 68, Security::Open, false, None),
            net("Hostel Block C", 52, Security::Psk, false, None),
            net("Nila-2G", 50, Security::Sae, false, None),
            net("Lotus Lane", 46, Security::Psk, false, Some("/p/3")),
            net("Print room", 44, Security::Enterprise, false, None),
            net("Corner Bakery", 30, Security::Psk, false, None),
            net("Reading Room", 24, Security::Psk, false, None),
            net("Terrace Garden", 18, Security::Sae, false, None),
        ] };
        if self.view == "long" {
            // The longest name there can be: 32 of the widest letters.
            networks[0] = net(&"W".repeat(32), 82, Security::Psk, true, Some("/p/1"));
        }
        let saved = |uuid: &str, name: &str, wired: bool, home: bool, active: bool, address: home::Address| wifi::Saved {
            uuid: uuid.into(), name: name.into(), wired, home, active, may: home::May::Yes, counts: None, address: Some(address), profile: Some(format!("/p/{uuid}")),
        };
        use home::Address::{MadeUp, Real};
        Ok(wifi::Read {
            link: (!off).then(|| Link {
                frequency: Some(5220), bitrate: Some(433300), used_address: Some("6E:41:0B:9C:52:D7".into()),
                card_address: Some("00:00:5E:00:53:01".into()), interface: Some("wlan0".into()), ipv4: Some("192.0.2.24".into()), router: Some("192.0.2.1".into()),
            }),
            listing: (self.view != "no-adapter").then(|| Listing { networks, wifi_off: off, portal: self.view == "portal", no_internet: self.view == "dead" }),
            saved: Some(vec![
                saved("2", "Banyan-5G", false, false, false, MadeUp),
                saved("5", "Beach House", false, true, false, MadeUp),
                saved("1", "Kaveri-5G", false, true, !off, MadeUp),
                saved("3", "Lotus Lane", false, false, false, MadeUp),
                saved("4", "Old Library", false, false, false, Real),
                saved("6", "Wired connection 1", true, false, false, MadeUp),
            ]),
            ids: HashMap::from([("/p/1".into(), "1".into()), ("/p/2".into(), "2".into()), ("/p/3".into(), "3".into())]),
        })
    }
    fn set_wireless(&self, _: bool) -> Result<(), String> { Ok(()) }
    fn join(&self, _: &Network, _: &Secret, _: bool) -> Outcome { self.answer() }
    fn connect_saved(&self, _: &str) -> Outcome { self.answer() }
    fn look(&self) -> Result<wifi::Read, ()> { Ok(wifi::Read { saved: None, ..self.read()? }) }
    fn settled(&self) {}
    fn wants_sign_in(&self) -> Option<bool> { Some(false) }
    fn changes(&self, _: std::sync::mpsc::Sender<()>) -> Option<Box<dyn Send>> { None }
    fn disconnect(&self) -> Result<(), String> { Ok(()) }
    fn forget(&self, _: &str) -> Result<(), String> { Ok(()) }
    fn set_home(&self, _: &str, _: bool) -> Result<home::Marked, String> { Ok(home::Marked::Now) }
    fn set_real_address(&self, _: &str, _: bool, _: bool) -> Result<(), String> { Ok(()) }
    fn open_sign_in(&self) -> bool { false }
    fn watch(&self, to: std::sync::mpsc::Sender<StateUpdate>) {
        // A privacy service that just found everything in place.
        let _ = to.send(StateUpdate::Full(Box::new(DashboardState {
            available: true, dns_status: DnsStatus::Encrypted, mac_randomization: true, hostname_privacy: true,
            ipv6_privacy: true, firewall: true, sandbox_status: SandboxStatus::Active, browser_sandbox: BrowserSandbox::Persistent,
            last_check: nizho_dashboard::checks::now_secs().saturating_sub(12), phone_link_at_home: true, ..Default::default()
        })));
    }
}

fn all(widget: &gtk4::Widget, out: &mut Vec<gtk4::Widget>) {
    out.push(widget.clone());
    let mut child = widget.first_child();
    while let Some(c) = child {
        all(&c, out);
        child = c.next_sibling();
    }
}

fn widgets(window: &adw::ApplicationWindow) -> Vec<gtk4::Widget> {
    let mut out = Vec::new();
    all(window.upcast_ref(), &mut out);
    out
}

fn row(window: &adw::ApplicationWindow, name: &str) -> gtk4::ListBoxRow {
    widgets(window).into_iter().filter_map(|w| w.downcast::<gtk4::ListBoxRow>().ok())
        .find(|r| r.tooltip_text().is_some_and(|t| t == name))
        .unwrap_or_else(|| panic!("no row {name}"))
}

fn step(window: &adw::ApplicationWindow, made: &Made, what: &str) {
    let (verb, rest) = what.split_once(':').unwrap_or((what, ""));
    match verb {
        "row" => {
            let row = row(window, rest);
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
        }
        "info" => {
            let mut inside = Vec::new();
            all(row(window, rest).upcast_ref(), &mut inside);
            inside.into_iter().find_map(|w| w.downcast::<gtk4::Button>().ok()).expect("info button").emit_clicked();
        }
        "type" => {
            let field = widgets(window).into_iter().filter(|w| w.is_mapped())
                .find_map(|w| w.downcast::<adw::PasswordEntryRow>().ok()).expect("password field");
            field.set_text(rest);
            field.set_position(-1);
        }
        "join" => {
            made.outcome.lock().unwrap().clone_from(&match rest {
                "refused" => Some(Outcome::NotAccepted),
                "ok" => Some(Outcome::Connected),
                _ => None,
            });
            widgets(window).into_iter().filter(|w| w.widget_name() == "k:join")
                .find_map(|w| w.downcast::<gtk4::Button>().ok()).expect("Join").emit_clicked();
        }
        "answer" => made.outcome.lock().unwrap().clone_from(&match rest {
            "refused" => Some(Outcome::NotAccepted),
            "ok" => Some(Outcome::Connected),
            _ => None,
        }),
        "tab" => {
            window.set_focus_visible(true);
            for n in 1..=rest.parse().unwrap_or(0) {
                window.child_focus(gtk4::DirectionType::TabForward);
                if let Some(at) = gtk4::prelude::GtkWindowExt::focus(window) {
                    println!("tab {n}: {} {}", at.type_().name(), at.widget_name());
                }
            }
        }
        "wait" => {}
        "press" => widgets(window).into_iter().filter(|w| w.tooltip_text().is_some_and(|t| t == rest))
            .find_map(|w| w.downcast::<gtk4::Button>().ok()).expect("button").emit_clicked(),
        "where" => println!("focus: {:?} ring={}", gtk4::prelude::GtkWindowExt::focus(window).map(|f| (f.type_().name().to_string(), f.widget_name().to_string(), f.state_flags())), gtk4::prelude::GtkWindowExt::gets_focus_visible(window)),
        _ => panic!("unknown step {what}"),
    }
}

/// The Settings window's own sidebar styles, so the pictures show them as they are.
fn app_css() -> String {
    const CALL: &str = "sizes_follow_font(\"";
    let main = include_str!("../src/main.rs");
    let start = main.find(CALL).map(|i| i + CALL.len()).unwrap_or(0);
    let end = main[start..].find("\"));").map(|i| start + i).unwrap_or(start);
    nizho_shell_common::theme::sizes_follow_font(&main[start..end])
}

/// A stand-in for the Settings sidebar, at the width of the stills.
fn sidebar() -> gtk4::Box {
    let column = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    column.add_css_class("nizho-sidebar");
    let title = gtk4::Label::builder().label("Settings").xalign(0.0).margin_top(14).margin_start(20).height_request(28).build();
    title.add_css_class("nizho-side-title");
    column.append(&title);
    let search = gtk4::Entry::builder().placeholder_text("Search settings").margin_top(8).margin_bottom(14).margin_start(12).margin_end(12).build();
    search.add_css_class("nizho-search");
    search.set_primary_icon_name(Some("nizho-magnifying-glass-symbolic"));
    column.append(&search);
    let list = gtk4::ListBox::new();
    list.add_css_class("nizho-nav");
    list.set_margin_start(12);
    list.set_margin_end(12);
    for (i, (name, icon)) in [("Wi-Fi", "wifi-high"), ("Bluetooth", "bluetooth"), ("Sound", "speaker-high"), ("Devices", "devices"),
                              ("Appearance", "palette"), ("Desktop", "squares-four"), ("Privacy", "shield-check"), ("Backup", "hard-drives"),
                              ("Meeting mode", "headset"), ("Updates", "arrows-clockwise"), ("Battery", "battery-high"), ("General", "gear-six"),
                              ("Developer tools", "code"), ("Advanced", "sliders-horizontal")].iter().enumerate() {
        let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        line.set_margin_start(10);
        line.append(&parts::icon(icon, 18, "side-icon"));
        let label = gtk4::Label::new(Some(name));
        label.add_css_class("side-label");
        line.append(&label);
        let overlay = gtk4::Overlay::builder().child(&line).build();
        let bar = gtk4::Box::builder().halign(gtk4::Align::Start).valign(gtk4::Align::Center).build();
        bar.add_css_class("side-bar");
        overlay.add_overlay(&bar);
        let row = gtk4::ListBoxRow::builder().child(&overlay).build();
        if i == 4 || i == 9 { row.add_css_class("group-start"); }
        list.append(&row);
    }
    list.select_row(list.row_at_index(0).as_ref());
    column.append(&gtk4::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).child(&list).build());
    column
}

fn build(app: &adw::Application) {
    nizho_shell_common::theme::follow_look();
    let display = gtk4::gdk::Display::default().expect("display");
    gtk4::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/icons"));
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(&format!("{} list.nizho-nav > row {{ min-height: 32px; }} list.nizho-nav > row.group-start {{ margin-top: 12px; }}", app_css()));
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    parts::install_css();

    let env = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.into());
    let (w, h): (i32, i32) = std::env::var("DEMO_SIZE").ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1096, 620));
    let made = Arc::new(Made { view: env("DEMO_VIEW", "wifi"), outcome: Mutex::new(Some(Outcome::Connected)) });
    let page = wifi::Wifi::new(made.clone());

    let outer = adw::NavigationSplitView::new();
    outer.set_min_sidebar_width(220.0);
    outer.set_max_sidebar_width(220.0);
    outer.set_sidebar(Some(&adw::NavigationPage::new(&sidebar(), "Settings")));
    outer.set_content(Some(&adw::NavigationPage::new(page.widget(), "Wi-Fi")));
    outer.set_show_content(true);

    let window = adw::ApplicationWindow::builder()
        .application(app).title("Wi-Fi preview").default_width(w).default_height(h).width_request(360).height_request(300)
        .content(&outer).build();
    // The same two thresholds as the Settings window (main.rs).
    for condition in ["max-width: 899px", "max-width: 599px"] {
        let fold = adw::Breakpoint::new(adw::BreakpointCondition::parse(condition).expect("condition"));
        fold.add_setter(&outer, "collapsed", Some(&true.to_value()));
        fold.add_setter(page.panel_view(), "collapsed", Some(&true.to_value()));
        window.add_breakpoint(fold);
    }
    // The panel's buttons that open other pages are live only with this action.
    app.add_action(&gtk4::gio::SimpleAction::new("show-page", Some(glib::VariantTy::STRING)));
    // The widgets hold only weak links; the preview keeps the page alive.
    std::mem::forget(page);
    window.present();
    let _ = gtk4::prelude::GtkWindowExt::set_focus(&window, None::<&gtk4::Widget>);

    let steps: Vec<String> = env("DEMO_STEPS", "").split(';').filter(|s| !s.is_empty()).map(Into::into).collect();
    let target = window.clone();
    for (n, what) in steps.into_iter().enumerate() {
        let (target, made) = (target.clone(), made.clone());
        glib::timeout_add_local_once(Duration::from_millis(600 + 500 * n as u64), move || step(&target, &made, &what));
    }
    nizho_shell_common::theme::preview_shot(&window);
}

fn main() {
    let app = adw::Application::builder().application_id("org.nizho.settings.wifipreview").build();
    app.connect_activate(build);
    std::process::exit(app.run().value());
}
