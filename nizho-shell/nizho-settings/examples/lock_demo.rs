//! Preview only, never installed: the Lock screen row with a made-up state.
//! NIZHO_SHOT=out.png DEMO_SIZE=900x260 DEMO_STATUS="desktop|ribbon" NIZHO_WALLPAPERS=dir
//! cargo run -p nizho-settings --example lock_demo

#[path = "../src/lock_row.rs"]
mod lock_row;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

const RIBBON: &str = "ribbon";
const EMERALD: &str = "emerald";
const EMERALD_PICTURE: &str = "Nizho-Dark/contents/images/3840x2160.jpg";

fn nizho_wallpaper(_: &[&str]) -> Option<String> {
    Some(std::env::var("DEMO_STATUS").unwrap_or_else(|_| "desktop|ribbon".into()).replace('|', "\n") + "\n")
}

fn small_picture(path: &str, width: i32) -> Option<(i32, i32, i32, bool, Vec<u8>)> {
    let p = gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(path, width, -1, true).ok()?;
    Some((p.width(), p.height(), p.rowstride(), p.has_alpha(), p.read_pixel_bytes().to_vec()))
}

fn main() {
    let app = adw::Application::builder().application_id("org.nizho.settings.lockdemo").build();
    app.connect_activate(|app| {
        nizho_shell_common::theme::follow_look();
        let display = gtk4::gdk::Display::default().expect("display");
        gtk4::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/icons"));
        let main = include_str!("../src/main.rs");
        let start = main.find("provider.load_from_data(\"").map_or(0, |i| i + 25);
        let css = &main[start..start + main[start..].find("\");").unwrap_or(0)];
        let provider = gtk4::CssProvider::new();
        provider.load_from_data(css);
        gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let (w, h) = std::env::var("DEMO_SIZE").ok()
            .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
            .unwrap_or((900, 260));
        let window = adw::ApplicationWindow::builder().application(app).default_width(w).default_height(h).build();
        let sun = adw::ActionRow::builder().title("Sunrise and sunset").subtitle("From your time zone: Kolkata").build();
        sun.add_prefix(&gtk4::Image::from_icon_name("nizho-sun-horizon-symbolic"));
        let group = adw::PreferencesGroup::new();
        group.set_title("Wallpaper");
        group.add(&sun);
        group.add(&lock_row::row(&window, &sun, || RIBBON.into()));
        group.add(&adw::SwitchRow::builder().title("Animate the wallpaper after a start").active(true).build());
        let page = gtk4::Box::builder().margin_start(24).margin_end(24).margin_top(16).build();
        group.set_hexpand(true);
        page.append(&group);
        window.set_content(Some(&page));
        window.present();
        nizho_shell_common::theme::preview_shot(&window);
    });
    app.run_with_args::<&str>(&[]);
}
