//! Preview only, never installed: the list-and-details layout with the Wi-Fi
//! example of the approved stills. Every name and value here is made up and
//! nothing is read from or changed on the computer. Pictures:
//! NIZHO_SHOT=out.png DEMO_SIZE=1096x620 DEMO_VIEW=wifi|list|details|off|long
//! DEMO_FOCUS=row|switch cargo run -p nizho-settings --example split_demo

#![allow(dead_code)]

#[path = "../src/columns.rs"]
mod columns;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/split.rs"]
mod split;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use parts::{Item, Kind};
use split::{Group, Split};

/// The Settings window's own sidebar styles, so the pictures show them as they are.
fn app_css() -> &'static str {
    let main = include_str!("../src/main.rs");
    let start = main.find("provider.load_from_data(\"").map(|i| i + 25).unwrap_or(0);
    let end = main[start..].find("\");").map(|i| start + i).unwrap_or(start);
    &main[start..end]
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

fn network(key: &str, icon: &'static str, says: &'static str, name: &str, end: Option<&str>, locked: bool) -> Item {
    let mut item = Item::new(key, icon, name);
    item.icon_says = Some(says);
    item.end = end.map(Into::into);
    item.mark = locked.then_some(("lock-simple", "has a password"));
    item
}

fn groups(connected: &str) -> Vec<Group> {
    let mut here = network("here", "wifi-high", "strong signal", connected, None, true);
    here.sub = Some("Connected".into());
    here.strong = true;
    let long = connected != "Kaveri-5G";
    let nearby = vec![
        network("banyan", "wifi-high", "strong signal", if long { "Sri Lakshmi Vilas Residency Guest 1st" } else { "Banyan-5G" }, Some("Saved"), true),
        network("kaapi", "wifi-high", "strong signal", if long { "காவேரி விருந்தினர் இல்லம்" } else { "Filter Kaapi Guest" }, Some("Open"), false),
        network("hostel", "wifi-medium", "medium signal", "Hostel Block C", None, true),
        network("nila", "wifi-medium", "medium signal", "Nila-2G", None, true),
        network("print", "wifi-low", "weak signal", "Print room", None, true),
    ];
    let mut hotspot = Item::new("hotspot", "broadcast", "Hotspot");
    hotspot.end = Some("Off".into());
    vec![
        Group { heading: None, items: vec![here] },
        Group { heading: Some("Nearby"), items: nearby },
        Group { heading: Some("More"), items: vec![hotspot, Item::new("other", "plus", "Join another network")] },
    ]
}

fn wifi(name: &str) -> Split {
    let split = Split::new("Wi-Fi", Some(&parts::switch("Wi-Fi", true)), None);
    split.set_list(groups(name));
    split.mark("here");
    let share = parts::button("Share", Kind::Ink, Some("qr-code"));
    let disconnect = parts::button("Disconnect", Kind::Quiet, None);
    let forget = parts::button("Forget this network", Kind::Quiet, None);
    forget.set_halign(gtk4::Align::Start);
    let body: Vec<gtk4::Widget> = vec![
        parts::buttons(&[&share, &disconnect]),
        parts::section("On this network", vec![
            parts::fact("Hardware address", "Made up for this network"),
            parts::fact("Name lookups", "Encrypted"),
            parts::control("Home network", Some("Allows phone linking and remote login here, if they are on."), &parts::switch("Home network", true)),
        ]).upcast(),
        parts::section("Connection", vec![
            parts::control("Join automatically", None, &parts::switch("Join automatically", true)),
            parts::fact("Security", "WPA2"),
            parts::fact("Band and link speed", "5 GHz, 433 Mbit/s"),
        ]).upcast(),
        forget.upcast(),
    ];
    split.set_columns(name, &parts::name_header("wifi-high", name, "Connected. Strong signal.", "ic-hi"), body.into_iter().map(|part| (part, columns::Place::Any)));
    split
}

fn off() -> adw::ToolbarView {
    let on = parts::button("Turn on Wi-Fi", Kind::Ink, None);
    on.set_halign(gtk4::Align::Start);
    let more = parts::icon_button("dots-three", "Choices for Kaveri-5G");
    let body: Vec<gtk4::Widget> = vec![
        parts::empty("wifi-slash", "Wi-Fi is off", "This computer doesn't look for networks, and the hotspot can't be used.").upcast(),
        on.upcast(),
        parts::section("Online now by", vec![parts::entry("computer-tower", "Cable", Some("Wired connection 1"), Some(parts::label("Connected", "t-small").upcast_ref()))]).upcast(),
        parts::section("Saved networks", vec![parts::entry("wifi-high", "Kaveri-5G", None, Some(more.upcast_ref()))]).upcast(),
    ];
    split::whole_page("Wi-Fi", Some(&parts::switch("Wi-Fi", false)), &body)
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

    let view = std::env::var("DEMO_VIEW").unwrap_or_else(|_| "wifi".into());
    let (w, h): (i32, i32) = std::env::var("DEMO_SIZE").ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1096, 620));

    let split = (view != "off").then(|| wifi(if view == "long" { "மலர் இல்லம் மாடி வீடு 5G" } else { "Kaveri-5G" }));
    let page: gtk4::Widget = match &split {
        Some(split) => split.widget().clone().upcast(),
        None => off().upcast(),
    };
    let outer = adw::NavigationSplitView::new();
    outer.set_min_sidebar_width(220.0);
    outer.set_max_sidebar_width(220.0);
    outer.set_sidebar(Some(&adw::NavigationPage::new(&sidebar(), "Settings")));
    outer.set_content(Some(&adw::NavigationPage::new(&page, "Wi-Fi")));
    outer.set_show_content(true);

    let window = adw::ApplicationWindow::builder()
        .application(app).title("Layout preview").default_width(w).default_height(h).width_request(360).height_request(300)
        .content(&outer).build();
    // Where the columns fold. When both apply, libadwaita uses the last one added.
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 899px").expect("condition"));
    narrow.add_setter(&outer, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(narrow);
    let narrowest = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 599px").expect("condition"));
    narrowest.add_setter(&outer, "collapsed", Some(&true.to_value()));
    if let Some(split) = &split {
        narrowest.add_setter(split.widget(), "collapsed", Some(&true.to_value()));
    }
    window.add_breakpoint(narrowest);
    window.present();

    if let Some(split) = split.clone() {
        if view == "details" { split.widget().set_show_content(true); }
    }
    let focus = std::env::var("DEMO_FOCUS").ok();
    let target = window.clone();
    // Keyboard focus for the pictures: the first row, then Tab until a switch has it.
    gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
        target.set_focus_visible(focus.is_some());
        match focus.as_deref() {
            None => gtk4::prelude::GtkWindowExt::set_focus(&target, None::<&gtk4::Widget>),
            Some(kind) => {
                for step in 1..40 {
                    target.child_focus(gtk4::DirectionType::TabForward);
                    let Some(at) = gtk4::prelude::GtkWindowExt::focus(&target) else { continue };
                    println!("tab {step}: {} {}", at.type_().name(), at.widget_name());
                    let row = at.clone().downcast::<gtk4::ListBoxRow>().is_ok_and(|r| r.widget_name() == "hostel");
                    if (kind == "row" && row) || (kind == "switch" && at.is::<gtk4::Switch>() && step > 6) { break; }
                }
            }
        }
    });
    nizho_shell_common::theme::preview_shot(&window);
}

fn main() {
    let app = adw::Application::builder().application_id("org.nizho.settings.layoutpreview").build();
    app.connect_activate(build);
    std::process::exit(app.run().value());
}
