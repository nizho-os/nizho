//! The General page: language, accounts, how the computer starts, and screen and power; this
//! computer and help beside them.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Orientation;

use crate::paged::{Content, Mode, Paged};
use crate::parts::{self, Kind};
use nizho_shell_common::left_out::{self, Part};

/// A row that opens one of the system's own pages.
#[derive(Clone)]
pub struct Open {
    pub title: &'static str,
    /// Under the title, or empty.
    pub sub: &'static str,
    /// What is set now, shown at the end.
    pub now: Option<Rc<dyn Fn() -> gtk4::Box>>,
    pub run: Rc<dyn Fn()>,
}

pub struct General {
    pub language: Vec<Open>,
    pub accounts: Vec<Open>,
    pub screen: Vec<Open>,
    /// The group "When this computer starts", built when the page is.
    pub starts: Rc<dyn Fn() -> gtk4::Widget>,
    /// When the sign-in password is still asked, where that can surprise; opens under Help.
    pub still_asks: Option<&'static str>,
    /// What is known of this computer; a value that cannot be read has no line. The name is first.
    pub facts: Vec<(&'static str, String)>,
    pub guides: Rc<dyn Fn()>,
    pub report: Rc<dyn Fn()>,
}

/// What "Copy details" puts on the clipboard: every line except the name.
pub fn details(facts: &[(&str, String)]) -> String {
    facts.iter().filter(|(k, _)| *k != "Name").map(|(k, v)| format!("{k}: {v}\n")).collect()
}

fn group(title: &str, rows: &[Open], wide: bool) -> Option<gtk4::Widget> {
    let rows: Vec<_> = rows.iter().map(|open| {
        let end = gtk4::Box::new(Orientation::Horizontal, 12);
        if let Some(now) = &open.now {
            end.append(&now());
        }
        end.append(&parts::icon("arrow-square-out", 18, "ic"));
        let (line, _) = parts::words_and_end(open.title, open.sub, Some(end.upcast_ref()));
        let run = open.run.clone();
        parts::row_opens(line, if wide { 30 } else { 26 }, open.title, &format!("{}, {}", open.title, open.sub).trim_end_matches(", "), move || run())
    }).collect();
    (!rows.is_empty()).then(|| parts::settings(title, rows).upcast())
}

/// The parts this version had to be built without. No group when there are none.
fn not_in_this_version(parts: &[Part], height: i32) -> Option<gtk4::Widget> {
    if parts.is_empty() {
        return None;
    }
    let rows = parts.iter().map(|part| parts::custom(parts::words_and_end(&part.name, &part.instead, None).0, height)).collect();
    let group = parts::settings("Not in this version", rows);
    group.insert_child_after(&parts::paragraph(left_out::WORDS, "pg-sub"), group.first_child().as_ref());
    Some(group.upcast())
}

fn computer(facts: &[(&'static str, String)], wide: bool) -> gtk4::Widget {
    let group = gtk4::Box::new(Orientation::Vertical, 8);
    let head = gtk4::Box::new(Orientation::Horizontal, 12);
    let title = parts::group_title("This computer");
    title.set_hexpand(true);
    head.append(&title);
    // The button is taller than the heading and reaches past the strip, so the words stay on one line with the
    // heading beside them, also with larger text.
    head.add_css_class("pg-head-end");
    let copy = parts::button("Copy details", Kind::Quiet, None);
    copy.add_css_class("pg");
    copy.set_widget_name(&format!("{}copy", parts::KEEP));
    let text = details(facts);
    copy.connect_clicked(move |copy| {
        copy.clipboard().set_text(&text);
        if let Some(label) = copy.child().and_then(|line| line.last_child()).and_downcast::<gtk4::Label>() {
            label.set_text("Copied");
        }
        copy.update_property(&[gtk4::accessible::Property::Label("Copied")]);
    });
    head.append(&copy);
    group.append(&head);
    group.append(&parts::paragraph("Without the computer name.", "pg-sub"));
    let list = parts::facts("", facts, &[], 98, wide);
    list.set_margin_top(2);
    group.append(&list);
    let health = parts::go("heartbeat", "Health", "Processor, memory and temperature", "General/health", wide);
    let health = parts::links("", vec![health]);
    health.set_margin_top(4);
    group.append(&health);
    group.upcast()
}

/// Help: two that open something outside Settings, and one that opens in place.
fn help(guides: &Rc<dyn Fn()>, report: &Rc<dyn Fn()>, still_asks: Option<&str>, wide: bool) -> gtk4::Widget {
    let rows = [("book-open", crate::help::HELP_TITLE, crate::help::HELP_SUBTITLE, guides), ("chat-circle", crate::help::REPORT_TITLE, crate::help::REPORT_SUBTITLE, report)];
    let mut facts: Vec<_> = rows.into_iter().map(|(icon, name, sub, run)| {
        let line = gtk4::Box::new(Orientation::Horizontal, 12);
        let space = if wide { 14 } else { 8 };
        line.set_margin_top(space);
        line.set_margin_bottom(space);
        let first = parts::icon(icon, 18, "ic");
        first.set_valign(gtk4::Align::Start);
        first.set_margin_top(1);
        line.append(&first);
        let words = gtk4::Box::new(Orientation::Vertical, 1);
        words.set_hexpand(true);
        words.append(&parts::paragraph(name, "pg-text"));
        words.append(&parts::paragraph(sub, "pg-sub"));
        line.append(&words);
        let out = parts::icon("arrow-square-out", 16, "ic");
        out.set_valign(gtk4::Align::Start);
        line.append(&out);
        let run = run.clone();
        parts::row_opens(line, 0, name, &format!("{name}, {sub}"), move || run())
    }).collect();
    facts.extend(still_asks.map(|text| parts::folded_plain("general", "lock-simple", "When your password is still asked", &[text], wide)));
    parts::settings_plain("Help", facts).upcast()
}

pub fn page(state: General) -> Paged {
    Paged::new("General", move |mode| {
        let wide = mode == Mode::Full;
        let height = if wide { 56 } else { 38 };
        let mut main: Vec<gtk4::Widget> = group("Language and time", &state.language, wide).into_iter().collect();
        main.extend(group("Accounts and apps", &state.accounts, wide));
        main.push((state.starts)());
        main.extend(group("Screen and power", &state.screen, wide));
        main.extend(not_in_this_version(&left_out::list(), height));
        let computer = computer(&state.facts, wide);
        let help = help(&state.guides, &state.report, state.still_asks, wide);
        let panel = if wide { vec![vec![computer], vec![help]] } else { vec![vec![computer, help]] };
        Content { main: vec![main], panel, full_width: 768 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_details_leave_the_name_out() {
        let text = details(&[("Name", "kurinji".to_string()), ("Model", "Example Book 14".to_string()), ("Kernel", "7.1".to_string())]);
        assert_eq!(text, "Model: Example Book 14\nKernel: 7.1\n");
    }

    fn top_of(within: &gtk4::Widget, words: &str) -> Option<f32> {
        fn label(widget: &gtk4::Widget, words: &str) -> Option<gtk4::Label> {
            if let Some(found) = widget.downcast_ref::<gtk4::Label>().filter(|l| l.is_mapped() && l.text() == words) {
                return Some(found.clone());
            }
            let mut child = widget.first_child();
            while let Some(c) = child {
                if let Some(found) = label(&c, words) {
                    return Some(found);
                }
                child = c.next_sibling();
            }
            None
        }
        // Where the words are drawn: a label taller than its line draws it in the middle.
        let label = label(within, words)?;
        label.compute_point(within, &gtk4::graphene::Point::zero()).map(|p| p.y() + label.layout_offsets().1 as f32)
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_two_first_headings_stand_on_one_line() {
        libadwaita::init().expect("GTK display");
        parts::install_css();
        let open = Open { title: "Language and region", sub: "", now: None, run: Rc::new(|| {}) };
        let state = General {
            still_asks: None,
            language: vec![open], accounts: vec![], screen: vec![],
            starts: Rc::new(|| gtk4::Box::new(Orientation::Vertical, 0).upcast()),
            facts: vec![("Name", "kurinji".to_string())],
            guides: Rc::new(|| {}), report: Rc::new(|| {}),
        };
        let page = page(state);
        let window = gtk4::Window::builder().default_width(1200).default_height(840).child(page.widget()).build();
        window.present();
        let context = gtk4::glib::MainContext::default();
        let root: gtk4::Widget = page.widget().clone().upcast();
        for font in ["Inter 10", "Inter 12", "Inter 15"] {
            gtk4::Settings::default().unwrap().set_gtk_font_name(Some(font));
            for _ in 0..300 {
                context.iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert_eq!(top_of(&root, "This computer"), top_of(&root, "Language and time"), "{font}");
        }
        window.destroy();
    }
}
