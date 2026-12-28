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
#[path = "fake/side.rs"]
mod side;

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
    let long = connected != "Home-5G";
    let nearby = vec![
        network("banyan", "wifi-high", "strong signal", if long { "Sri Lakshmi Vilas Residency Guest 1st" } else { "Banyan-5G" }, Some("Saved"), true),
        network("kaapi", "wifi-high", "strong signal", if long { "பூங்கா விருந்தினர் இல்லம்" } else { "Filter Kaapi Guest" }, Some("Open"), false),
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
    let more = parts::icon_button("dots-three", "Choices for Home-5G");
    let body: Vec<gtk4::Widget> = vec![
        parts::empty("wifi-slash", "Wi-Fi is off", "This computer doesn't look for networks, and the hotspot can't be used.").upcast(),
        on.upcast(),
        parts::section("Online now by", vec![parts::entry("computer-tower", "Cable", Some("Wired connection 1"), Some(parts::label("Connected", "t-small").upcast_ref()))]).upcast(),
        parts::section("Saved networks", vec![parts::entry("wifi-high", "Home-5G", None, Some(more.upcast_ref()))]).upcast(),
    ];
    split::whole_page("Wi-Fi", Some(&parts::switch("Wi-Fi", false)), &body)
}

fn build(app: &adw::Application) {
    nizho_shell_common::theme::follow_look();
    let display = gtk4::gdk::Display::default().expect("display");
    gtk4::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/icons"));
    let provider = gtk4::CssProvider::new();
    provider.load_from_data(&side::app_css());
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    parts::install_css();

    let view = std::env::var("DEMO_VIEW").unwrap_or_else(|_| "wifi".into());
    let (w, h): (i32, i32) = std::env::var("DEMO_SIZE").ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1200, 840));

    let split = (view != "off").then(|| wifi(if view == "long" { "மலர் இல்லம் மாடி வீடு 5G" } else { "Home-5G" }));
    let page: gtk4::Widget = match &split {
        Some(split) => split.widget().clone().upcast(),
        None => off().upcast(),
    };
    let outer = side::beside("Wi-Fi", &page);

    let window = adw::ApplicationWindow::builder()
        .application(app).title("Layout preview").default_width(w).default_height(h).width_request(360).height_request(300)
        .content(&outer).build();
    // Where the columns fold. When both apply, libadwaita uses the last one added.
    let narrow = split::fold();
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
