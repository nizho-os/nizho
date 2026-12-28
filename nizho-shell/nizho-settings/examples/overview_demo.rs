//! Preview only, never installed: the Overview page with made-up values.
//! Pictures: NIZHO_SHOT=out.png DEMO_SIZE=1200x800 DEMO_VIEW=good|stale|attention|desktop|unread
//! cargo run -p nizho-settings --example overview_demo

#![allow(dead_code)]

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

use gtk4::prelude::*;
use gtk4::glib;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::sync::Arc;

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
    for (i, (name, icon)) in [("Overview", "house"), ("Wi-Fi", "wifi-high"), ("Bluetooth", "bluetooth"), ("Sound", "speaker-high"), ("Devices", "devices"),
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
        if i == 1 || i == 5 || i == 10 { row.add_css_class("group-start"); }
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
    provider.load_from_string(&app_css());
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    parts::install_css();

    let (w, h): (i32, i32) = std::env::var("DEMO_SIZE").ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1096, 620));
    let view = std::env::var("DEMO_VIEW").unwrap_or_else(|_| "good".into());
    let privacy = Arc::new(fake::Privacy::new(if view == "attention" || view == "stale" { &view } else if view == "unread" { "unavailable" } else { "good" }));
    let health = Arc::new(fake::Health::new(if view == "desktop" || view == "unread" { "unavailable" } else { "good" }));
    let page = overview::Overview::new(privacy, health, Arc::new(fake_machine::Machine::new(&view)));

    let outer = adw::NavigationSplitView::new();
    outer.set_min_sidebar_width(220.0);
    outer.set_max_sidebar_width(220.0);
    outer.set_sidebar(Some(&adw::NavigationPage::new(&sidebar(), "Settings")));
    outer.set_content(Some(&adw::NavigationPage::new(page.widget(), "Overview")));
    outer.set_show_content(true);

    let window = adw::ApplicationWindow::builder()
        .application(app).title("Overview preview").default_width(w).default_height(h).width_request(360).height_request(300)
        .content(&outer).build();
    let fold = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 899px").expect("condition"));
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
