//! Preview only, never installed: the Wi-Fi page with made-up networks. Nothing
//! here reads or changes anything on the computer.
//! Pictures: NIZHO_SHOT=out.png DEMO_SIZE=1096x620 NIZHO_LOOK=light|dark
//! DEMO_VIEW=wifi|dead|long|off|none|no-adapter|unreadable|reading|portal
//! DEMO_STEPS="row:NAME;info:NAME;type:TEXT;join:refused|wait|ok;answer:...;press:TOOLTIP;tab:N;where;wait"
//! cargo run -p nizho-settings --example wifi_demo

#![allow(dead_code)]

// Only the tests of the files below use these three.
#[cfg(test)]
#[path = "../src/backup.rs"]
mod backup;
#[cfg(test)]
#[path = "../src/bluetooth.rs"]
mod bluetooth;
#[cfg(test)]
#[path = "fake/net.rs"]
mod fake_net;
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
#[path = "../src/columns.rs"]
mod columns;
#[path = "../src/split.rs"]
mod split;
#[path = "../src/wifi.rs"]
mod wifi;
#[path = "fake/side.rs"]
mod side;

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

fn build(app: &adw::Application) {
    nizho_shell_common::theme::follow_look();
    let display = gtk4::gdk::Display::default().expect("display");
    gtk4::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/icons"));
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(&side::app_css());
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    parts::install_css();

    let env = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.into());
    let (w, h): (i32, i32) = std::env::var("DEMO_SIZE").ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1200, 840));
    let made = Arc::new(Made { view: env("DEMO_VIEW", "wifi"), outcome: Mutex::new(Some(Outcome::Connected)) });
    let page = wifi::Wifi::new(made.clone());

    let outer = side::beside("Wi-Fi", page.widget());

    let window = adw::ApplicationWindow::builder()
        .application(app).title("Wi-Fi preview").default_width(w).default_height(h).width_request(360).height_request(300)
        .content(&outer).build();
    // The same two thresholds as the Settings window (main.rs).
    let narrowest = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 599px").expect("condition"));
    for fold in [split::fold(), narrowest] {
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
