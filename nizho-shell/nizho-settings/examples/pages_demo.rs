//! Preview only, never installed: the Sound and Privacy pages with made-up
//! devices and states. Pictures: NIZHO_SHOT=out.png DEMO_SIZE=1096x620
//! DEMO_PAGE=sound|privacy|health|share|touchpad (DEMO_VIEW: fingers, 0 to 5) DEMO_APP=in.example.lipi DEMO_VIEW=estimate|open|refused|devices|long|none|unreadable|good|attention|paused|stale|unavailable
//! DEMO_OPEN=overview|dns|…|activity|permissions|list DEMO_FOCUS=N (Tab presses)
//! cargo run -p nizho-settings --example pages_demo

#![allow(dead_code)]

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

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::sync::Arc;

/// The Settings window's own sidebar styles, so the pictures show them as they are.
fn app_css() -> &'static str {
    let main = include_str!("../src/main.rs");
    let start = main.find("provider.load_from_data(\"").map(|i| i + 25).unwrap_or(0);
    let end = main[start..].find("\");").map(|i| start + i).unwrap_or(start);
    &main[start..end]
}

/// A stand-in for the Settings sidebar, at the width of the stills.
fn sidebar(selected: i32) -> gtk4::Box {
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
    list.select_row(list.row_at_index(selected).as_ref());
    column.append(&gtk4::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).child(&list).build());
    column
}

fn build(app: &adw::Application) {
    nizho_shell_common::theme::follow_look();
    let display = gtk4::gdk::Display::default().expect("display");
    gtk4::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/icons"));
    let provider = gtk4::CssProvider::new();
    // The stills' sidebar rows are 32 px so that fourteen fit; the window itself changes in its own step.
    provider.load_from_data(&format!("{} list.nizho-nav > row {{ min-height: 32px; }} list.nizho-nav > row.group-start {{ margin-top: 12px; }}", app_css()));
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    parts::install_css();

    let env = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.into());
    let (w, h): (i32, i32) = std::env::var("DEMO_SIZE").ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1096, 620));
    let open = env("DEMO_OPEN", "");

    let (name, row, page, split): (&str, i32, gtk4::Widget, Option<adw::NavigationSplitView>) = if env("DEMO_PAGE", "sound") == "privacy" {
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
        ("Privacy", 6, split.clone().upcast(), Some(split))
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
        ("Wi-Fi", 0, widget.clone().upcast(), Some(widget))
    } else if env("DEMO_PAGE", "sound") == "health" {
        let page = health::Health::new(Arc::new(fake::Health::new(&env("DEMO_VIEW", "good"))), Vec::new());
        let widget = page.widget().clone();
        std::mem::forget(page);
        ("General", 11, widget.upcast(), None)
    } else if env("DEMO_PAGE", "sound") == "touchpad" {
        let page = touchpad::Page::new(Arc::new(fake::Touchpad::new(env("DEMO_VIEW", "5").parse().unwrap_or(5).min(5))));
        let widget = page.widget().clone();
        std::mem::forget(page);
        ("Devices", 3, widget.upcast(), None)
    } else {
        let page = sound::Sound::new(Arc::new(fake::Sound::new(&env("DEMO_VIEW", "devices"))));
        let (widget, split) = (page.widget().clone(), page.split().widget().clone());
        std::mem::forget(page);
        ("Sound", 2, widget.upcast(), Some(split))
    };

    let outer = adw::NavigationSplitView::new();
    outer.set_min_sidebar_width(220.0);
    outer.set_max_sidebar_width(220.0);
    outer.set_sidebar(Some(&adw::NavigationPage::new(&sidebar(row), "Settings")));
    outer.set_content(Some(&adw::NavigationPage::new(&page, name)));
    outer.set_show_content(true);

    let window = adw::ApplicationWindow::builder()
        .application(app).title("Page preview").default_width(w).default_height(h).width_request(360).height_request(300)
        .content(&outer).build();
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 899px").expect("condition"));
    narrow.add_setter(&outer, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(narrow);
    window.add_breakpoint(columns::wide_breakpoint(&window));
    let narrowest = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 599px").expect("condition"));
    narrowest.add_setter(&outer, "collapsed", Some(&true.to_value()));
    if let Some(split) = &split {
        narrowest.add_setter(split, "collapsed", Some(&true.to_value()));
    }
    window.add_breakpoint(narrowest);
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
