//! The Settings window's own side bar and styles, for the previews.

use crate::split;
use gtk4::prelude::*;
use libadwaita as adw;
use nizho_shell_common::side_bar::{End, Item, SideBar};

/// The page names, their icons, and whether a line stands above.
const PAGES: [(&str, &str, bool); 15] = [
    ("Overview", "house", false), ("Wi-Fi", "wifi-high", true), ("Bluetooth", "bluetooth", false), ("Sound", "speaker-high", false),
    ("Devices", "devices", false), ("Appearance", "palette", true), ("Desktop", "squares-four", false), ("Privacy", "shield-check", false),
    ("Backup", "hard-drives", false), ("Meeting mode", "headset", false), ("Updates", "arrows-clockwise", true), ("Battery", "battery-high", false),
    ("General", "gear-six", false), ("Developer tools", "code", false), ("Advanced", "sliders-horizontal", false),
];

/// The rest of the window's stylesheet, out of main.rs.
pub fn app_css() -> String {
    const CALL: &str = "sizes_follow_font(\"";
    let main = include_str!("../../src/main.rs");
    let start = main.find(CALL).map(|i| i + CALL.len()).expect("main.rs has a stylesheet");
    let end = main[start..].find("\"));").map(|i| start + i).expect("the stylesheet ends");
    nizho_shell_common::theme::sizes_follow_font(&main[start..end])
}

/// The side bar with `open` as its page, beside `page`. DEMO_ATTENTION=N marks the Overview;
/// DEMO_SIDE=list shows the bar first in a narrow window; DEMO_HOVER=PAGE and DEMO_RING=PAGE put the
/// pointer's look or the keyboard on a row.
pub fn beside(open: &str, page: &impl IsA<gtk4::Widget>) -> adw::NavigationSplitView {
    let icons: Vec<String> = PAGES.iter().map(|p| format!("nizho-{}-symbolic", p.1)).collect();
    let items: Vec<Item> = PAGES.iter().zip(&icons).map(|(p, icon)| Item { name: p.0, icon, line: p.2 }).collect();
    let bar = SideBar::new("Settings", "Search settings", &items);
    bar.set_end("Overview", End::Attention(std::env::var("DEMO_ATTENTION").ok().and_then(|n| n.parse().ok()).unwrap_or(0)));
    bar.set_end("Battery", End::Value("72%".into()));
    bar.set_foot("Nizho 44.20261222.0");
    let at = PAGES.iter().position(|p| p.0 == open).expect("a page of the list");
    bar.list().select_row(bar.list().row_at_index(at as i32).as_ref());
    let outer = split::beside(&bar, "Settings");
    outer.set_content(Some(&adw::NavigationPage::new(page, open)));
    let row = |name: &str| PAGES.iter().position(|p| p.0 == name).and_then(|i| bar.list().row_at_index(i as i32));
    if let Some(row) = std::env::var("DEMO_HOVER").ok().and_then(|name| row(&name)) {
        row.set_state_flags(gtk4::StateFlags::PRELIGHT, false);
    }
    if let Some(row) = std::env::var("DEMO_RING").ok().and_then(|name| row(&name)) {
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || {
            if let Some(window) = row.root().and_downcast::<gtk4::Window>() { window.set_focus_visible(true); }
            row.grab_focus();
        });
    }
    outer.set_show_content(std::env::var("DEMO_SIDE").as_deref() != Ok("list"));
    outer
}
