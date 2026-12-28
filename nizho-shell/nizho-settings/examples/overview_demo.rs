//! Preview only, never installed: the Overview page with made-up values.
//! Pictures: NIZHO_SHOT=out.png DEMO_SIZE=1200x800 DEMO_VIEW=good|stale|attention|desktop|no-sensor|unread
//! cargo run -p nizho-settings --example overview_demo

#![allow(dead_code)]

// Only the tests of the files below use this one.
#[cfg(test)]
#[path = "../src/address.rs"]
mod address;
#[path = "../src/activity.rs"]
mod activity;
#[path = "../src/columns.rs"]
mod columns;
#[path = "../src/devices.rs"]
mod devices;
#[path = "../src/touchpad.rs"]
mod touchpad;
#[path = "../src/app_update.rs"]
mod app_update;
#[path = "../src/battery.rs"]
mod battery;
#[path = "../src/health.rs"]
mod health;
#[path = "../src/more.rs"]
mod more;
#[path = "../src/overview.rs"]
mod overview;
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
mod fake;
#[path = "fake/machine.rs"]
mod fake_machine;
#[path = "fake/side.rs"]
mod side;

use gtk4::prelude::*;
use gtk4::glib;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::sync::Arc;

fn build(app: &adw::Application) {
    nizho_shell_common::theme::follow_look();
    let display = gtk4::gdk::Display::default().expect("display");
    gtk4::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/icons"));
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(&side::app_css());
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    parts::install_css();

    let (w, h): (i32, i32) = std::env::var("DEMO_SIZE").ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1200, 840));
    let view = std::env::var("DEMO_VIEW").unwrap_or_else(|_| "good".into());
    let privacy = Arc::new(fake::Privacy::new(if view == "attention" || view == "stale" { &view } else if view == "unread" { "unavailable" } else { "good" }));
    let health = Arc::new(fake::Health::new(if view == "desktop" || view == "unread" { "unavailable" } else if view == "no-sensor" { &view } else { "good" }));
    let page = overview::Overview::new(privacy, health, Arc::new(fake_machine::Machine::new(&view)));

    let outer = side::beside("Overview", page.widget());

    let window = adw::ApplicationWindow::builder()
        .application(app).title("Overview preview").default_width(w).default_height(h).width_request(360).height_request(300)
        .content(&outer).build();
    let fold = split::fold();
    fold.add_setter(&outer, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(fold);
    // Says where a row would have gone.
    let go = gtk4::gio::SimpleAction::new("show-page", Some(glib::VariantTy::STRING));
    go.connect_activate(|_, to| println!("opens: {}", to.and_then(|t| t.get::<String>()).unwrap_or_default()));
    app.add_action(&go);
    // The widgets hold only weak links; the preview keeps the page alive.
    std::mem::forget(page);
    // Says where the keyboard is, for the keyboard check.
    window.connect_focus_widget_notify(|w| {
        fn first(w: &gtk4::Widget) -> Option<String> {
            if let Some(l) = w.downcast_ref::<gtk4::Label>() { return Some(l.text().to_string()); }
            let mut child = w.first_child();
            while let Some(c) = child {
                if let Some(t) = first(&c) { return Some(t); }
                child = c.next_sibling();
            }
            None
        }
        if let Some(f) = gtk4::prelude::GtkWindowExt::focus(w) {
            println!("focus: {} {:?}", f.type_().name(), first(&f).unwrap_or_default());
        }
    });
    window.present();
    let _ = gtk4::prelude::GtkWindowExt::set_focus(&window, None::<&gtk4::Widget>);
    nizho_shell_common::theme::preview_shot(&window);
}

fn main() {
    let app = adw::Application::builder().application_id("org.nizho.settings.overviewpreview").build();
    app.connect_activate(build);
    std::process::exit(app.run().value());
}
