//! "Restart now", from the Updates window and from Settings: ask first, then say so
//! when the computer refuses.

use gtk4::gio;
use gtk4::glib;
use libadwaita as adw;
use libadwaita::prelude::*;

pub const HEADING: &str = "Restart now?";
pub const BODY: &str = "Apps will close, and work you have not saved is lost.";
pub const REFUSED: &str = "This computer did not restart. Another person may be signed in, or a program is holding the restart.";

/// Asks, and restarts only on "Restart now". Enter and Escape mean "Not now".
pub fn ask(parent: Option<gtk4::Window>, refused: impl Fn(&'static str) + 'static) {
    let dialog = adw::MessageDialog::new(parent.as_ref(), Some(HEADING), Some(BODY));
    dialog.add_response("no", "Not now");
    dialog.add_response("yes", "Restart now");
    dialog.set_response_appearance("yes", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("no"));
    dialog.set_close_response("no");
    let refused = std::rc::Rc::new(refused);
    dialog.connect_response(None, move |_, response| {
        if response != "yes" {
            return;
        }
        let refused = refused.clone();
        glib::spawn_future_local(async move {
            let flags = gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE;
            let argv = [std::ffi::OsStr::new("systemctl"), std::ffi::OsStr::new("reboot")];
            let done = match gio::Subprocess::newv(&argv, flags) {
                Ok(child) => child.wait_check_future().await.is_ok(),
                Err(_) => false,
            };
            if !done {
                refused(REFUSED);
            }
        });
    });
    dialog.present();
    // The keyboard starts on the choice that loses nothing.
    dialog.set_focus_visible(true);
}
