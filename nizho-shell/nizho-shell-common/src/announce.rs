use gtk4::glib::translate::{from_glib_full, ToGlibPtr};
use gtk4::prelude::*;

/// Tells a screen reader, without moving the focus.
///
/// GTK dies here (4.22.5, a call to address 0) when the session bus gave it no accessibility service: every
/// widget then has GTK's own test stand-in, which has no way to announce. Nobody listens then either.
pub fn announce(from: &impl IsA<gtk4::Widget>, text: &str) {
    let Some(root) = from.root() else { return };
    // SAFETY: the call returns a new reference, or none with GTK_A11Y=none, which the binding does not expect.
    let context: Option<gtk4::ATContext> = unsafe {
        from_glib_full(gtk4::ffi::gtk_accessible_get_at_context(root.upcast_ref::<gtk4::Accessible>().to_glib_none().0))
    };
    if context.is_some_and(|c| c.type_().name() != "GtkTestATContext") {
        root.announce(text, gtk4::AccessibleAnnouncementPriority::Medium);
    }
}
