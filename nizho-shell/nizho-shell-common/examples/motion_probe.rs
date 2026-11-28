//! Prints GTK's `gtk-enable-animations` as `motion::follow()` leaves it, then rewrites kdeglobals
//! (the way KDE does: temp file, rename) with the opposite setting and prints again, to show the
//! live update. Run under a fake XDG_CONFIG_HOME and an off-screen display:
//!   xvfb-run -a env GDK_BACKEND=x11 XDG_CONFIG_HOME=$(mktemp -d) cargo run -p nizho-shell-common \
//!     --features adw --example motion_probe
use gtk4::prelude::*;
use libadwaita as adw;
use nizho_shell_common::{motion, theme};

fn show(tag: &str) {
    let on = gtk4::Settings::default().map(|s| s.is_gtk_enable_animations());
    println!("{tag}: reduced_now={} gtk-enable-animations={on:?} animations_enabled={}", motion::reduced_now(), motion::animations_enabled());
}

fn main() {
    let app = adw::Application::builder().application_id("org.nizho.motionprobe").build();
    app.connect_activate(|app| {
        motion::follow();
        show("start");
        let path = theme::kdeglobals_path().expect("config path");
        let reduced_at_start = motion::reduced_now();
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
            let flipped = if reduced_at_start { "[KDE]\nAnimationDurationFactor=1\n" } else { "[KDE]\nAnimationDurationFactor=0\n" };
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, flipped).unwrap();
            std::fs::rename(&tmp, &path).unwrap();
        });
        let app2 = app.clone();
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
            show("after the file was replaced");
            app2.quit();
        });
        let w = adw::ApplicationWindow::builder().application(app).build();
        w.present();
    });
    app.run_with_args::<&str>(&[]);
}
