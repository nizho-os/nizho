//! The Desktop and General pages with made-up values, for pictures: DEMO_VIEW=desktop|general,
//! DEMO_SIZE=WxH, DEMO_ACT=fail (a switch that does not change) or ask (another way to start).
//! cargo run -p nizho-settings --example rules_demo

#[path = "../src/bar.rs"]
mod bar;
#[path = "../src/columns.rs"]
mod columns;
#[path = "../src/desktop.rs"]
mod desktop;
#[path = "../src/desktop_page.rs"]
mod desktop_page;
#[path = "../src/devices.rs"]
mod devices;
#[path = "../src/general.rs"]
mod general;
#[path = "../src/general_page.rs"]
mod general_page;
#[path = "../src/help.rs"]
mod help;
#[path = "../src/more.rs"]
mod more;
#[path = "../src/paged.rs"]
mod paged;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/phone.rs"]
mod phone;
#[path = "../src/projects.rs"]
mod projects;
#[path = "../src/sign_in.rs"]
mod sign_in;
#[path = "../src/split.rs"]
mod split;
#[path = "fake/rules.rs"]
mod rules;
#[path = "fake/side.rs"]
mod side;

use adw::prelude::*;
use libadwaita as adw;

fn env(name: &str, or: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| or.into())
}

fn find(widget: &gtk4::Widget, name: &str) -> Option<gtk4::Widget> {
    if widget.widget_name() == name {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Some(found) = find(&c, name) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

fn build(app: &adw::Application) {
    parts::install_css();
    let extra = gtk4::CssProvider::new();
    extra.load_from_data(&side::app_css());
    gtk4::style_context_add_provider_for_display(&gtk4::gdk::Display::default().expect("display"), &extra, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    nizho_shell_common::theme::follow_look();
    gtk4::IconTheme::for_display(&gtk4::gdk::Display::default().expect("display")).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/icons"));

    let general = env("DEMO_VIEW", "desktop") == "general";
    let page = if general { general_page::page(rules::general()) } else { desktop_page::page(rules::desktop(true)) };
    let size = env("DEMO_SIZE", "1200x840");
    let (w, h) = size.split_once('x').map(|(w, h)| (w.parse().unwrap(), h.parse().unwrap())).expect("WxH");
    let window = adw::ApplicationWindow::builder().application(app).default_width(w).default_height(h).build();
    window.set_content(Some(&side::beside(if general { "General" } else { "Desktop" }, page.widget())));
    let go = gtk4::gio::SimpleAction::new("show-page", Some(gtk4::glib::VariantTy::STRING));
    app.add_action(&go);
    window.present();
    let (act, target) = (env("DEMO_ACT", ""), window.clone());
    gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
        let all = target.clone().upcast::<gtk4::Widget>();
        if act == "fail" {
            let switch = find(&all, "k:switch:Privacy notices").and_downcast::<gtk4::Switch>().expect("switch");
            switch.set_active(false);
        }
        if act == "ask" {
            find(&all, "k:start:false").and_downcast::<gtk4::CheckButton>().expect("choice").set_active(true);
        }
        gtk4::prelude::GtkWindowExt::set_focus(&target, None::<&gtk4::Widget>);
    });
    nizho_shell_common::theme::preview_shot(&window);
}

fn main() {
    let app = adw::Application::builder().application_id("org.nizho.settings.rulespreview").build();
    app.connect_activate(build);
    std::process::exit(app.run().value());
}
