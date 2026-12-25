//! What GTK leaves to the app for people who use a screen reader or only a keyboard.

use gtk4::prelude::*;

/// A list of pages is one stop for the Tab key: the arrows move inside it and Tab goes on to the page.
/// GTK's default is a stop on every row, and in a list that opens the row it lands on, Tab then walked
/// through all the pages and could only ever reach the controls of the last one.
/// Needs GTK 4.18; an older one keeps the default.
pub fn one_tab_stop(list: &gtk4::ListBox) {
    let item = list
        .find_property("tab-behavior")
        .and_then(|p| gtk4::glib::EnumClass::with_type(p.value_type()))
        .and_then(|kinds| kinds.to_value_by_nick("item"));
    if let Some(item) = item {
        list.set_property_from_value("tab-behavior", &item);
    }
}

/// The name a screen reader says for a control that shows none itself: a field with only a placeholder,
/// or a button made of a picture and several texts.
pub fn name(w: &impl IsA<gtk4::Accessible>, text: &str) {
    w.update_property(&[gtk4::accessible::Property::Label(text)]);
}

/// Names a drop-down. GTK names it after the chosen value and ignores a label, so a screen reader says
/// only "Greek", and not what it is for. The value is still read after the name.
pub fn name_drop_down(drop: &gtk4::DropDown, what: &str) {
    drop.reset_relation(gtk4::AccessibleRelation::LabelledBy);
    name(drop, what);
}

/// Keeps a secret that is on screen, such as a recovery key, from a screen reader and out of [`words`].
/// Call it before the widget is shown. The role is what does it: GTK 4.22 still hands over the text of a
/// label whose state is "hidden" (measured).
pub fn keep_silent(w: &(impl IsA<gtk4::Accessible> + IsA<gtk4::Widget>)) {
    w.set_accessible_role(gtk4::AccessibleRole::Presentation);
    w.add_css_class(SILENT);
}

const SILENT: &str = "a11y-silent";

/// All the text on screen in `w`, top to bottom, one sentence after the other, without what is kept silent.
pub fn words(w: &impl IsA<gtk4::Widget>) -> String {
    fn collect(w: &gtk4::Widget, out: &mut String) {
        if !w.is_visible() || w.has_css_class(SILENT) {
            return;
        }
        if let Some(l) = w.downcast_ref::<gtk4::Label>() {
            let text = l.text();
            let text = text.trim();
            if !text.is_empty() {
                if !out.is_empty() {
                    out.push_str(if out.ends_with(['.', '?', '!', ':']) { " " } else { ". " });
                }
                out.push_str(text);
            }
            return;
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            collect(&c, out);
            child = c.next_sibling();
        }
    }
    let mut out = String::new();
    collect(w.upcast_ref(), &mut out);
    out
}
