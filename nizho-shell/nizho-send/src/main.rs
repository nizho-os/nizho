//! "Send to phone": the window that sends one file to a phone nearby.
//!
//! `nizho-send [FILE]`. Without a file it asks for one.

mod preview;
mod test;
mod ui;

use adw::prelude::*;
use gtk4::{gio, glib};
use libadwaita as adw;
use nizho_send::net::{Network, Nmcli};
use nizho_send::screen::SECONDS;
use nizho_send::session;
use std::path::PathBuf;
use std::sync::Arc;

const APP_ID: &str = "org.nizho.send";

fn setup() -> ui::Setup {
    let network: Arc<dyn Network> = Arc::new(Nmcli);
    let setup = ui::Setup {
        network,
        helper: session::helper_command(),
        page: session::page_command(None),
        quick: session::quick_command(None),
        seconds: SECONDS,
        helper_wait: session::HELPER_WAIT,
    };
    // Debug builds only: the tests stand in for the helper, the page program's path and the network.
    #[cfg(debug_assertions)]
    let setup = test::overrides(setup);
    setup
}

fn main() {
    let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    app.connect_command_line(|app, command| {
        let args = command.arguments();
        match args.get(1) {
            // One file in this version; several come later.
            Some(_) if args.len() > 2 => {
                eprintln!("nizho-send: one file at a time");
                return 2;
            }
            Some(name) => {
                let mut path = PathBuf::from(name);
                if path.is_relative() {
                    path = command.cwd().unwrap_or_default().join(path);
                }
                ui::open(app, setup, path);
                test::started();
            }
            None => ask(app),
        }
        0
    });
    std::process::exit(app.run().value());
}

fn ask(app: &adw::Application) {
    // A closed window that is still ending does not count: this launch asks again.
    if ui::present() || ui::asking() {
        return;
    }
    ui::set_asking(true);
    test::asking();
    let hold = app.hold();
    let dialog = gtk4::FileDialog::builder().title(nizho_send::view::TITLE).build();
    dialog.open(
        gtk4::Window::NONE,
        gio::Cancellable::NONE,
        glib::clone!(#[strong] app, move |chosen| {
            if let Some(path) = chosen.ok().and_then(|f| f.path()) {
                ui::open(&app, setup, path);
                test::started();
            }
            // After `open`, so that a closed window is not ended between the two.
            ui::set_asking(false);
            drop(hold);
        }),
    );
}
