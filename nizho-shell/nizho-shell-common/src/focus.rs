//! The keyboard ring.

use gtk4::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Keeps the ring on the item that has the keyboard, for as long as it has it. GTK takes the ring away
/// three seconds after the last key, and does not bring it back when the window becomes active again, but
/// Return still presses the item. Call it once, for a window whose buttons do something.
///
/// GTK's own way, `set_focus_visible(true)`, starts a new three-second timer on every call. This follows
/// the item's state instead: nothing runs while nothing changes.
pub fn keep_ring(window: &impl IsA<gtk4::Window>) {
    let window = window.upcast_ref::<gtk4::Window>();
    let followed = Rc::new(RefCell::new(None::<(gtk4::glib::WeakRef<gtk4::Widget>, gtk4::glib::SignalHandlerId)>));
    let follow = move |window: &gtk4::Window| {
        let new = gtk4::prelude::GtkWindowExt::focus(window).map(|item| {
            let id = item.connect_state_flags_changed(|item, _| ring(item));
            ring(&item);
            (item.downgrade(), id)
        });
        // GTK has already told the old item that it lost the keyboard, so its ring is gone.
        if let Some((old, id)) = followed.replace(new) {
            if let Some(old) = old.upgrade() {
                old.disconnect(id);
            }
        }
    };
    follow(window);
    window.connect_focus_widget_notify(follow);
}

/// The ring is there exactly while the item has the keyboard.
fn ring(item: &gtk4::Widget) {
    let flags = item.state_flags();
    match (flags.contains(gtk4::StateFlags::FOCUSED), flags.contains(gtk4::StateFlags::FOCUS_VISIBLE)) {
        (true, false) => item.set_state_flags(gtk4::StateFlags::FOCUS_VISIBLE, false),
        (false, true) => item.unset_state_flags(gtk4::StateFlags::FOCUS_VISIBLE),
        _ => {}
    }
}
