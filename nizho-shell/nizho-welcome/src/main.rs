use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use adw::prelude::*;
use nizho_shell_common::gestures;
use std::path::{Path, PathBuf};

mod tip;

const APP_ID: &str = "org.nizho.welcome";

fn marker_path() -> PathBuf {
    let mut p = glib::user_data_dir();
    p.push("nizho");
    p.push("welcome-shown");
    p
}

/// The argument of the autostart entry that a new account gets from /etc/skel.
const FIRST_LOGIN: &str = "--first-login";

fn mark_shown(p: &Path) {
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(p, "1");
}

/// A start from the menu always opens. The sign-in start opens once per account: it is marked as
/// done as soon as it opens, so closing the window any way at all does not bring it back.
fn should_open(args: &[String], marker: &Path) -> bool {
    if !args.iter().any(|a| a == FIRST_LOGIN) {
        return true;
    }
    if marker.exists() {
        return false;
    }
    mark_shown(marker);
    true
}

/// Is the computer on a network with internet access, from `nmcli -t -f STATE general`?
/// Some("connected (local only)") and the like are not; None (nmcli gave nothing) is not known.
fn online(state: Option<&str>) -> Option<bool> {
    let state = state?.trim();
    (!state.is_empty()).then(|| state == "connected")
}

fn network_state() -> Option<String> {
    // Bounded: a window that opens at sign-in must not wait on a network service that hangs.
    let out = std::process::Command::new("timeout").args(["3", "nmcli", "-t", "-f", "STATE", "general"])
        .env("LC_ALL", "C").output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// One row: icon, title, what it opens, and the program it starts.
type Item = (&'static str, &'static str, &'static str, &'static str);

const WIFI: Item = ("network-wireless-symbolic", "Connect to Wi-Fi", "Choose a network and sign in.", "nizho-wifi");
const WIFI_OFFLINE: &str = "This computer is not online yet. Choose a network and sign in.";

const OTHERS: [Item; 3] = [
    ("applications-internet-symbolic", "Open Firefox", "Runs in a sandbox. Of your files it sees only Downloads, its own folder, and files you have picked in the file dialog.", "firefox"),
    ("system-software-install-symbolic", "Install apps", "Browse and install apps in App Library.", "nizho-capsule"),
    ("security-high-symbolic", "Review privacy settings", "See which privacy settings Nizho has in place right now.", "nizho-dashboard"),
];

/// Wi-Fi comes first unless the computer is already online; then it comes last.
fn rows(online: Option<bool>) -> Vec<Item> {
    let mut items = OTHERS.to_vec();
    match online {
        Some(true) => items.push(WIFI),
        Some(false) => items.insert(0, (WIFI.0, WIFI.1, WIFI_OFFLINE, WIFI.3)),
        None => items.insert(0, WIFI),
    }
    items
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if !should_open(&args, &marker_path()) {
        return;
    }

    let app = adw::Application::builder().application_id(APP_ID).build();
    nizho_shell_common::app::activate_once(&app, build_ui);
    // --first-login is read above; GApplication would refuse it as unknown.
    std::process::exit(app.run_with_args(&args[..1]).value());
}

const CSS: &str = "
.wl-title { font-family: 'Noto Serif', serif; font-size: 36px; font-weight: 500; }
.wl-sub { font-size: 15px; color: alpha(@window_fg_color, 0.75); }
.wl-row { padding: 14px 12px; border-top: 1px solid alpha(@window_fg_color, 0.12); }
.wl-rows { border-bottom: 1px solid alpha(@window_fg_color, 0.12); }
.wl-row-title { font-size: 15px; font-weight: 600; }
.wl-row-sub { font-size: 13px; font-weight: 400; color: alpha(@window_fg_color, 0.75); }
.wl-note { font-size: 13px; color: alpha(@window_fg_color, 0.75); }
button.wl-row-btn { background: none; box-shadow: none; padding: 0; border-radius: 0; }
button.wl-row-btn:hover .wl-row, button.wl-row-btn:focus-visible .wl-row { background-color: alpha(@window_fg_color, 0.04); }
button.wl-done { border-radius: 999px; padding: 10px 26px; font-weight: 600;
                 background-color: @window_fg_color; color: @window_bg_color; }
";

/// Closes the window that is open, as its own button does; the app ends with its last window.
fn close_all(app: &adw::Application) {
    app.windows().iter().for_each(|w| w.close());
}

fn build_ui(app: &adw::Application) {
    // Follow the desktop look (Light/Dark) instead of forcing dark.
    nizho_shell_common::theme::follow_look();
    let provider = gtk4::CssProvider::new();
    provider.load_from_data(&nizho_shell_common::theme::sizes_follow_font(CSS));
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("display"),
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Welcome to Nizho")
        .default_width(620)
        .default_height(660)
        // One size: a bigger window would only be empty. A small screen still makes it smaller.
        .resizable(false)
        .build();

    let col = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    col.set_margin_top(40);
    col.set_margin_start(40);
    col.set_margin_end(40);

    let label = |t: &str, c: &str| {
        let l = gtk4::Label::new(Some(t));
        l.add_css_class(c);
        l.set_xalign(0.0);
        l.set_wrap(true);
        l
    };
    col.append(&label("Welcome to Nizho", "wl-title"));
    let sub = label("A few places to start. You can come back to all of these from the app launcher.", "wl-sub");
    sub.set_margin_top(10);
    col.append(&sub);

    // Shortcuts: one row each, title + what it opens.
    let list = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    list.add_css_class("wl-rows");
    list.set_margin_top(28);
    let online = online(network_state().as_deref());
    // Says so when a row's program could not be started, instead of doing nothing.
    let failed = label("", "wl-note");
    failed.set_visible(false);
    failed.set_margin_top(12);
    let mut offline_row = None;
    for (icon, title, what, cmd) in rows(online) {
        let r = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        r.add_css_class("wl-row");
        let img = gtk4::Image::from_icon_name(icon);
        img.set_pixel_size(20);
        img.set_valign(gtk4::Align::Center);
        let t = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        t.set_hexpand(true);
        t.append(&label(title, "wl-row-title"));
        t.append(&label(what, "wl-row-sub"));
        let go = gtk4::Image::from_icon_name("go-next-symbolic");
        go.set_valign(gtk4::Align::Center);
        r.append(&img);
        r.append(&t);
        r.append(&go);
        let b = gtk4::Button::new();
        b.add_css_class("wl-row-btn");
        b.set_child(Some(&r));
        let failed = failed.clone();
        b.connect_clicked(move |_| {
            if std::process::Command::new(cmd).spawn().is_err() {
                failed.set_label(&format!("Couldn't open this. You can find it in the app launcher. ({cmd})"));
                failed.set_visible(true);
            }
        });
        if cmd == WIFI.3 && online == Some(false) {
            offline_row = Some(b.clone());
        }
        list.append(&b);
    }
    col.append(&list);
    col.append(&failed);

    let note = label(
        "Nizho sets a few privacy settings for you. The Privacy page in Settings lists exactly which ones, \
         and whether each is in place.",
        "wl-note",
    );
    note.set_margin_top(18);
    col.append(&note);

    let done = gtk4::Button::with_label("Done");
    done.add_css_class("wl-done");
    done.set_halign(gtk4::Align::End);
    // Outside the scrolled part: the text scrolls, the button stays whole, 28 px above the edge.
    done.set_margin_top(16);
    done.set_margin_bottom(28);
    done.set_margin_end(40);
    let app_clone = app.clone();
    done.connect_clicked(move |_| close_all(&app_clone));

    let scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&col)
        .build();
    let tb = adw::ToolbarView::new();
    let hb = adw::HeaderBar::new();
    hb.set_show_title(false);
    tb.add_top_bar(&hb);
    tb.set_content(Some(&scroll));
    tb.add_bottom_bar(&done);
    window.set_content(Some(&tb));

    // Closed in any way, the first sign-in goes on with the touchpad tip, where it is true.
    if std::env::args().any(|a| a == FIRST_LOGIN) {
        let app = app.clone();
        window.connect_close_request(move |_| {
            if tip::wanted(&gestures::input_devices(), &tip::kwinrc()) {
                tip::show(&app);
            }
            glib::Propagation::Proceed
        });
    }

    // Esc = dismiss (same as Done)
    let ctl = gtk4::EventControllerKey::new();
    let app2 = app.clone();
    ctl.connect_key_pressed(move |_, key, _, _| {
        if key == gtk4::gdk::Key::Escape {
            close_all(&app2);
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(ctl);

    window.present();
    // Without a network the first thing to do is to get one.
    match offline_row {
        Some(row) => {
            row.grab_focus();
            window.set_focus_visible(true);
        }
        None => {
            done.grab_focus();
        }
    }
    nizho_shell_common::theme::preview_shot(&window);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn the_sign_in_start_opens_once_and_the_menu_every_time() {
        let dir = std::env::temp_dir().join(format!("nizho-welcome-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let marker = dir.join("nizho/welcome-shown");
        assert!(should_open(&args(&["w", FIRST_LOGIN]), &marker));
        assert!(marker.exists());
        assert!(!should_open(&args(&["w", FIRST_LOGIN]), &marker));
        assert!(should_open(&args(&["w"]), &marker));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_a_full_connection_counts_as_online() {
        assert_eq!(online(Some("connected\n")), Some(true));
        for state in ["disconnected", "connecting", "connected (local only)", "connected (site only)", "asleep"] {
            assert_eq!(online(Some(state)), Some(false), "{state}");
        }
        assert_eq!(online(None), None);
        assert_eq!(online(Some("")), None);
    }

    #[test]
    fn wifi_is_first_until_the_computer_is_online() {
        assert_eq!(rows(Some(false))[0].3, "nizho-wifi");
        assert_eq!(rows(Some(false))[0].2, WIFI_OFFLINE);
        assert_eq!(rows(None)[0], WIFI);
        assert_eq!(rows(Some(true)).last(), Some(&WIFI));
        for online in [None, Some(true), Some(false)] {
            assert_eq!(rows(online).len(), 4);
        }
    }

    #[test]
    fn every_program_a_row_starts_is_in_the_image() {
        let image = include_str!("../../../Containerfile");
        for (.., cmd) in rows(None) {
            let path = format!("/usr/bin/{cmd}");
            assert!(image.contains(&path), "{path} is not installed by the Containerfile");
        }
    }
}
