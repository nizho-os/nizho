//! Preview only, never installed: the Sound and Privacy pages with made-up
//! devices and states. Pictures: NIZHO_SHOT=out.png DEMO_SIZE=1096x620
//! DEMO_PAGE=sound|privacy|health|share|touchpad (DEMO_VIEW: fingers, 0 to 5) DEMO_APP=in.example.lipi DEMO_VIEW=estimate|open|refused|devices|long|none|unreadable|good|attention|paused|stale|unavailable
//! DEMO_OPEN=overview|dns|…|activity|permissions|list DEMO_FOCUS=N (Tab presses)
//! cargo run -p nizho-settings --example pages_demo

#![allow(dead_code)]

// Only the tests of the files below use this one.
#[cfg(test)]
#[path = "../src/address.rs"]
mod address;
#[path = "../src/activity.rs"]
mod activity;
#[path = "../src/columns.rs"]
mod columns;
#[path = "../src/health.rs"]
mod health;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/permissions.rs"]
mod permissions;
#[path = "../src/privacy.rs"]
mod privacy;
#[path = "../src/share.rs"]
mod share;
#[path = "../src/sound.rs"]
mod sound;
#[path = "../src/split.rs"]
mod split;
#[path = "../src/devices.rs"]
mod devices;
#[path = "../src/touchpad.rs"]
mod touchpad;
mod fake;
#[path = "fake/side.rs"]
mod side;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::sync::Arc;

fn named(within: &gtk4::Widget, name: &str) -> Option<gtk4::Widget> {
    if within.widget_name() == name {
        return Some(within.clone());
    }
    let mut child = within.first_child();
    while let Some(widget) = child {
        if let Some(found) = named(&widget, name) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

fn build(app: &adw::Application) {
    nizho_shell_common::theme::follow_look();
    let display = gtk4::gdk::Display::default().expect("display");
    gtk4::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/icons"));
    let provider = gtk4::CssProvider::new();
    provider.load_from_data(&side::app_css());
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    parts::install_css();

    let env = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.into());
    let (w, h): (i32, i32) = std::env::var("DEMO_SIZE").ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1200, 840));
    let open = env("DEMO_OPEN", "");

    let (name, page, split): (&str, gtk4::Widget, Option<adw::NavigationSplitView>) = if env("DEMO_PAGE", "sound") == "privacy" {
        let page = privacy::Privacy::new(Arc::new(fake::Privacy::new(&env("DEMO_VIEW", "good"))));
        if !open.is_empty() && open != "list" {
            page.go(&open);
        }
        let split = page.widget().clone();
        let app = env("DEMO_APP", "");
        if !app.is_empty() {
            let page = page.clone();
            gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || page.show_app(&app));
        }
        // The widget holds only weak links; the preview keeps the page alive.
        std::mem::forget(page);
        ("Privacy", split.clone().upcast(), Some(split))
    } else if env("DEMO_PAGE", "sound") == "share" {
        let view = env("DEMO_VIEW", "wpa");
        let network = fake::Share::network(&view);
        let split = split::Split::new("Wi-Fi", Some(&parts::switch("Wi-Fi", true)), None);
        let mut here = parts::Item::new("here", "wifi-high", &network.name);
        here.sub = Some("Connected".into());
        here.mark = (network.security != share::Security::Open).then_some(("lock-simple", "has a password"));
        split.set_list(vec![split::Group { heading: None, items: vec![here] }]);
        split.mark("here");
        let share = share::Share::new(Arc::new(fake::Share));
        let title = format!("Share {}", network.name);
        split.set_columns(&title, &parts::name_header("qr-code", &title, "Connected.", "ic-hi"), [(share.widget().clone().upcast(), columns::Place::Any)]);
        share.open(network);
        std::mem::forget(share);
        let widget = split.widget().clone();
        std::mem::forget(split);
        ("Wi-Fi", widget.clone().upcast(), Some(widget))
    } else if env("DEMO_PAGE", "sound") == "health" {
        let page = health::Health::new(Arc::new(fake::Health::new(&env("DEMO_VIEW", "good"))), Vec::new());
        let widget = page.widget().clone();
        std::mem::forget(page);
        ("General", widget.upcast(), None)
    } else if env("DEMO_PAGE", "sound") == "touchpad" {
        let page = touchpad::Page::new(Arc::new(fake::Touchpad::new(env("DEMO_VIEW", "5").parse().unwrap_or(5).min(5))));
        let widget = page.widget().clone();
        std::mem::forget(page);
        ("Devices", widget.upcast(), None)
    } else {
        let page = sound::Sound::new(Arc::new(fake::Sound::new(&env("DEMO_VIEW", "devices"))));
        let (widget, split) = (page.widget().clone(), page.split().widget().clone());
        // DEMO_OPEN is a row of the list ("out:alsa.hdmi1", "act:toggle"), DEMO_ACT a control to press.
        let (rows, open, act) = (page.split().clone(), open.clone(), env("DEMO_ACT", ""));
        let body = widget.clone();
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || {
            for row in open.split(',').filter(|r| !r.is_empty()) {
                rows.open(row);
            }
            gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
                if let Some(at) = named(body.upcast_ref(), &act) {
                    if let Some(switch) = at.downcast_ref::<gtk4::Switch>() {
                        switch.set_active(!switch.is_active());
                    } else if let Some(button) = at.downcast_ref::<gtk4::Button>() {
                        button.emit_clicked();
                    }
                }
            });
        });
        std::mem::forget(page);
        ("Sound", widget.upcast(), Some(split))
    };

    let outer = side::beside(name, &page);

    let window = adw::ApplicationWindow::builder()
        .application(app).title("Page preview").default_width(w).default_height(h).width_request(360).height_request(300)
        .content(&outer).build();
    let narrow = split::fold();
    narrow.add_setter(&outer, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(narrow);
    window.add_breakpoint(columns::wide_breakpoint(&window));
    let narrowest = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 599px").expect("condition"));
    narrowest.add_setter(&outer, "collapsed", Some(&true.to_value()));
    if let Some(split) = &split {
        narrowest.add_setter(split, "collapsed", Some(&true.to_value()));
    }
    window.add_breakpoint(narrowest);
    // The links are live only where the application answers.
    let go = gtk4::gio::SimpleAction::new("show-page", Some(gtk4::glib::VariantTy::STRING));
    app.add_action(&go);
    window.present();

    // At the narrowest width the list is the first view; anything opened shows the details.
    if let Some(split) = split.filter(|_| open != "list" && (!open.is_empty() || env("DEMO_PAGE", "") == "share")) {
        split.set_show_content(true);
    }
    let tabs: usize = env("DEMO_FOCUS", "0").parse().unwrap_or(0);
    let target = window.clone();
    gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
        target.set_focus_visible(tabs > 0);
        gtk4::prelude::GtkWindowExt::set_focus(&target, None::<&gtk4::Widget>);
        for step in 1..=tabs {
            target.child_focus(gtk4::DirectionType::TabForward);
            if let Some(at) = gtk4::prelude::GtkWindowExt::focus(&target) {
                println!("tab {step}: {} {}", at.type_().name(), at.widget_name());
            }
        }
    });
    nizho_shell_common::theme::preview_shot(&window);
}

fn main() {
    let app = adw::Application::builder().application_id("org.nizho.settings.pagespreview").build();
    app.connect_activate(build);
    std::process::exit(app.run().value());
}
