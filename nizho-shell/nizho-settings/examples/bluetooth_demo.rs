//! The Bluetooth page with made-up devices, for pictures. Nothing here asks BlueZ anything.
//! DEMO_VIEW=drawn|drawn-new|drawn-off|drawn-none|drawn-silent|no-adapter|unreadable,
//! DEMO_SIZE=WxH, DEMO_ACT= steps with ";" between them: row:NAME, pair:NAME, press:WIDGET,
//! ask:confirm|show|pin|passkey, fail:connect|disconnect|pair, type:TEXT, done (the search ends).
//! cargo run -p nizho-settings --example bluetooth_demo

#![allow(dead_code)]

#[path = "../src/bluetooth.rs"]
mod bluetooth;
#[path = "../src/columns.rs"]
mod columns;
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
#[path = "../src/split.rs"]
mod split;
#[path = "../src/wifi.rs"]
mod wifi;
#[path = "fake/net.rs"]
mod net;
#[path = "fake/side.rs"]
mod side;

use adw::prelude::*;
use libadwaita as adw;
use nizho_bluetooth::bluez::Ask;
use std::sync::Arc;
use std::time::Duration;

fn env(name: &str, or: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| or.into())
}

fn all(widget: &gtk4::Widget, out: &mut Vec<gtk4::Widget>) {
    out.push(widget.clone());
    let mut child = widget.first_child();
    while let Some(c) = child {
        all(&c, out);
        child = c.next_sibling();
    }
}

fn labelled(widget: &gtk4::Widget, words: &str) -> bool {
    let mut inside = Vec::new();
    all(widget, &mut inside);
    inside.iter().any(|w| w.downcast_ref::<gtk4::Label>().is_some_and(|l| l.text() == words))
}

fn step(window: &adw::ApplicationWindow, page: &bluetooth::Bluetooth, backend: &net::Bluetooth, what: &str) {
    let (verb, rest) = what.split_once(':').unwrap_or((what, ""));
    let mut widgets = Vec::new();
    all(window.upcast_ref(), &mut widgets);
    let row = || widgets.iter().filter(|w| w.is_mapped() && w.widget_name().starts_with("k:row:"))
        .find(|w| labelled(w, rest)).and_then(|w| w.clone().downcast::<gtk4::ListBoxRow>().ok()).expect("row");
    let button = |name: &str| widgets.iter().filter(|w| w.is_mapped() && w.widget_name() == name)
        .find_map(|w| w.clone().downcast::<gtk4::Button>().ok()).unwrap_or_else(|| panic!("no {name}"));
    match verb {
        "row" => {
            let row = row();
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
        }
        "pair" => button(&format!("k:pair:{}", &row().widget_name()[6..])).emit_clicked(),
        "press" => button(rest).emit_clicked(),
        "ask" => *backend.question.lock().unwrap() = Some(match rest {
            "confirm" => Ask::Confirm("482913".into()),
            "show" => Ask::Show { code: "482913".into(), typed: 2 },
            "pin" => Ask::Pin,
            _ => Ask::Passkey,
        }),
        "fail" => *backend.fail.lock().unwrap() = Some(match rest {
            "connect" => "Could not connect. Check that the device is on, close by and not in use elsewhere.",
            "disconnect" => "Could not disconnect this device. Try again.",
            _ => "The device did not answer. Put it in pairing mode, keep it close and try again.",
        }),
        "type" => widgets.iter().filter(|w| w.is_mapped() && w.widget_name() == "k:code").find_map(|w| w.clone().downcast::<gtk4::Entry>().ok()).expect("field").set_text(rest),
        "done" => page.stop_search(),
        _ => panic!("unknown step {what}"),
    }
}

fn build(app: &adw::Application) {
    nizho_shell_common::theme::follow_look();
    let display = gtk4::gdk::Display::default().expect("display");
    gtk4::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/icons"));
    let extra = gtk4::CssProvider::new();
    extra.load_from_data(&side::app_css());
    gtk4::style_context_add_provider_for_display(&display, &extra, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    parts::install_css();

    let backend = Arc::new(net::Bluetooth::new(&env("DEMO_VIEW", "drawn")));
    let page = bluetooth::Bluetooth::new(Arc::new(net::Shared(backend.clone())));
    let size = env("DEMO_SIZE", "1200x840");
    let (w, h) = size.split_once('x').map(|(w, h)| (w.parse().unwrap(), h.parse().unwrap())).expect("WxH");
    let window = adw::ApplicationWindow::builder().application(app).default_width(w).default_height(h).build();
    window.set_content(Some(&side::beside("Bluetooth", page.widget())));
    window.add_breakpoint(columns::wide_breakpoint(&window));
    app.add_action(&gtk4::gio::SimpleAction::new("show-page", Some(gtk4::glib::VariantTy::STRING)));
    window.present();
    let steps: Vec<String> = env("DEMO_ACT", "").split(';').filter(|s| !s.is_empty()).map(Into::into).collect();
    let (target, backend) = (window.clone(), backend.clone());
    let mut at = 0;
    gtk4::glib::timeout_add_local(Duration::from_millis(600), move || {
        if at >= 1 && at <= steps.len() {
            step(&target, &page, &backend, &steps[at - 1]);
        }
        at += 1;
        if at <= steps.len() + 1 {
            return gtk4::glib::ControlFlow::Continue;
        }
        // A question that is open is its own window.
        let dialog = gtk4::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<adw::MessageDialog>().ok()).find(|d| d.is_mapped());
        match dialog {
            Some(dialog) => nizho_shell_common::theme::preview_shot(&dialog),
            None => nizho_shell_common::theme::preview_shot(&target),
        }
        gtk4::glib::ControlFlow::Break
    });
}

fn main() {
    let app = adw::Application::builder().application_id("org.nizho.settings.bluetoothpreview").build();
    app.connect_activate(build);
    std::process::exit(app.run().value());
}
