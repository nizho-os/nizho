//! A page of settings with the facts and links beside them: Desktop, General and Backup. Under 900 px of
//! page the panel's parts follow the settings; on a whole screen the settings take a fixed width
//! and the panel the rest.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gtk4::Orientation;
use libadwaita as adw;

use crate::parts;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// One column, the panel's parts under the settings.
    Below,
    Beside,
    Full,
}

/// The page's width from which the panel stands beside, and from which it is a whole screen.
pub const BESIDE_FROM: i32 = 900;
pub const FULL_FROM: i32 = 1520;
const PANEL: i32 = 372;
const BETWEEN: i32 = 48;

/// What a page holds in one mode: the settings in one or two columns, the panel in one or two.
pub struct Content {
    pub main: Vec<Vec<gtk4::Widget>>,
    pub panel: Vec<Vec<gtk4::Widget>>,
    /// How wide the settings are on a whole screen, their margins included.
    pub full_width: i32,
}

struct Inner {
    title: String,
    main_bar: adw::HeaderBar,
    main: gtk4::Grid,
    main_view: adw::ToolbarView,
    panel: gtk4::Box,
    panel_body: gtk4::Grid,
    mode: Cell<Mode>,
    build: Box<dyn Fn(Mode) -> Content>,
}

#[derive(Clone)]
pub struct Paged {
    bin: adw::BreakpointBin,
    inner: Rc<Inner>,
}

fn tall_bar() -> adw::HeaderBar {
    let bar = adw::HeaderBar::new();
    bar.add_css_class("flat");
    bar.add_css_class("tall");
    bar.set_show_title(false);
    bar
}

fn scroller(child: &gtk4::Grid) -> gtk4::ScrolledWindow {
    // It starts 4 px higher than its place, or it would cut the top of the button beside "This computer".
    gtk4::ScrolledWindow::builder()
        .css_classes(["pg-up"])
        .vexpand(true)
        .hexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(child)
        .build()
}

fn margins(widget: &gtk4::Grid, side: i32) {
    widget.set_margin_start(side);
    widget.set_margin_end(side);
    widget.set_margin_top(8);
    widget.set_margin_bottom(24);
}

/// The parts side by side in equal columns, or all in one.
fn columns(into: &gtk4::Grid, list: Vec<Vec<gtk4::Widget>>, whole: bool) {
    into.remove_row(0);    // all columns stand in it
    if whole { into.add_css_class(parts::WHOLE_SCREEN) } else { into.remove_css_class(parts::WHOLE_SCREEN) }
    for (at, parts) in list.into_iter().enumerate() {
        let column = gtk4::Box::new(Orientation::Vertical, parts::group_gap(whole));
        column.set_hexpand(true);
        for part in parts {
            column.append(&part);
        }
        into.attach(&column, at as i32, 0, 1, 1);
    }
}

impl Paged {
    pub fn new(title: &str, build: impl Fn(Mode) -> Content + 'static) -> Paged {
        let heading = parts::list_title(title, None);
        heading.set_margin_start(12);
        // The stills' strip is 80 px: this and the header bar's own 6 px above and below.
        heading.set_height_request(68);
        let main_bar = tall_bar();
        main_bar.pack_start(&heading);
        let main = parts::side_by_side(BETWEEN);
        margins(&main, 24);
        let main_view = adw::ToolbarView::new();
        main_view.add_top_bar(&main_bar);
        main_view.set_content(Some(&scroller(&main)));

        let panel_bar = tall_bar();
        panel_bar.set_show_back_button(false);
        let room = gtk4::Box::new(Orientation::Horizontal, 0);
        room.set_height_request(68);
        panel_bar.pack_start(&room);
        let panel_body = parts::side_by_side(BETWEEN);
        let panel_view = adw::ToolbarView::new();
        panel_view.add_top_bar(&panel_bar);
        panel_view.set_content(Some(&scroller(&panel_body)));
        panel_view.set_hexpand(true);
        let rule = gtk4::Box::new(Orientation::Vertical, 0);
        rule.add_css_class("b-rule");
        let panel = gtk4::Box::new(Orientation::Horizontal, 0);
        panel.add_css_class("pg-panel");
        panel.append(&rule);
        panel.append(&panel_view);

        let both = gtk4::Box::new(Orientation::Horizontal, 0);
        both.append(&main_view);
        both.append(&panel);
        let bin = adw::BreakpointBin::new();
        bin.set_size_request(360, 200);
        bin.set_child(Some(&both));
        bin.add_css_class("b-page");

        let paged = Paged {
            bin,
            inner: Rc::new(Inner {
                title: title.into(), main_bar, main, main_view, panel, panel_body,
                mode: Cell::new(Mode::Beside), build: Box::new(build),
            }),
        };
        for (condition, mode) in [(format!("max-width: {}px", BESIDE_FROM - 1), Mode::Below), (format!("min-width: {FULL_FROM}px"), Mode::Full)] {
            let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::parse(&condition).expect("condition"));
            for (entering, to) in [(true, mode), (false, Mode::Beside)] {
                let weak = Rc::downgrade(&paged.inner);
                let change = move |_: &adw::Breakpoint| {
                    let Some(inner) = weak.upgrade() else { return };
                    // Leaving one of the two for the other: the one entered has the say.
                    if entering || inner.mode.get() == mode {
                        inner.mode.set(to);
                        render(&inner);
                    }
                };
                if entering { breakpoint.connect_apply(change); } else { breakpoint.connect_unapply(change); }
            }
            paged.bin.add_breakpoint(breakpoint);
        }
        render(&paged.inner);
        // What the switches show is read again whenever the page is shown.
        let inner = paged.inner.clone();
        paged.bin.connect_map(move |_| render(&inner));
        paged
    }

    /// Builds the page again from what is known now.
    pub fn redraw(&self) {
        render(&self.inner);
    }

    pub fn widget(&self) -> &adw::BreakpointBin {
        &self.bin
    }
}

fn render(inner: &Rc<Inner>) {
    let mode = inner.mode.get();
    let Content { mut main, panel, full_width } = (inner.build)(mode);
    let beside = mode != Mode::Below;
    let panel = if beside {
        panel
    } else {
        if let Some(last) = main.last_mut() {
            last.extend(panel.into_iter().flatten());
        }
        Vec::new()
    };
    inner.panel.set_visible(beside);
    inner.main_bar.set_show_end_title_buttons(!beside);
    inner.main_view.set_hexpand(mode != Mode::Full);
    inner.main_view.set_size_request(if mode == Mode::Full { full_width } else { -1 }, -1);
    inner.panel.set_size_request(if mode == Mode::Beside { PANEL } else { -1 }, -1);
    inner.panel.set_hexpand(mode == Mode::Full);
    margins(&inner.panel_body, if mode == Mode::Full { 40 } else { 28 });
    columns(&inner.main, main, mode == Mode::Full);
    columns(&inner.panel_body, panel, mode == Mode::Full);
    inner.main_view.update_property(&[gtk4::accessible::Property::Label(&inner.title)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn all(widget: &gtk4::Widget, out: &mut Vec<gtk4::Widget>) {
        out.push(widget.clone());
        let mut child = widget.first_child();
        while let Some(c) = child {
            all(&c, out);
            child = c.next_sibling();
        }
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_page_has_the_drawn_spaces_and_scrolls_only_when_it_is_full() {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        gtk4::glib::log_set_writer_func(move |_, fields| {
            if fields.iter().any(|f| f.value_str().is_some_and(|v| v.contains("measure"))) {
                seen.fetch_add(1, Ordering::SeqCst);
            }
            gtk4::glib::LogWriterOutput::Handled
        });
        libadwaita::init().expect("GTK display");
        parts::install_css();
        let text = "Folders which developer tools can download again, and other drives that are opened inside your home folder.";
        for (width, mode, under, between) in [(1000, Mode::Beside, 8.0, 26.0), (1670, Mode::Full, 12.0, 44.0)] {
            let page = Paged::new("Page", move |mode| {
                let wide = mode == Mode::Full;
                let group = |title: &str, name: &str| parts::facts(title, &[(name, text.to_string()), ("More", text.to_string())], &[], 98, wide).upcast::<gtk4::Widget>();
                Content { main: vec![vec![group("One", "First"), group("Two", "Second")]], panel: vec![vec![group("Three", "Third"), group("Four", "Fourth")]], full_width: 1080 }
            });
            page.widget().set_size_request(width, 800);
            let window = gtk4::Window::builder().child(page.widget()).build();
            window.present();
            for _ in 0..300 {
                gtk4::glib::MainContext::default().iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert_eq!(page.inner.mode.get(), mode);
            let mut widgets = Vec::new();
            all(page.widget().upcast_ref(), &mut widgets);
            let place = |words: &str| {
                let label = widgets.iter().find(|w| w.is_mapped() && w.downcast_ref::<gtk4::Label>().is_some_and(|l| l.text() == words)).expect("label");
                label.compute_bounds(page.widget()).expect("bounds")
            };
            let end = |words: &str| place(words).y() + place(words).height();
            for (title, name) in [("One", "First"), ("Two", "Second"), ("Three", "Third"), ("Four", "Fourth")] {
                assert_eq!(place(name).y() - end(title), under, "under {title} at {width}");
            }
            for (title, column) in [("Two", "One"), ("Four", "Three")] {
                let group = widgets.iter().find(|w| w.is_mapped() && w.downcast_ref::<gtk4::Label>().is_some_and(|l| l.text() == column)).and_then(|w| w.parent()).expect("group");
                let group = group.compute_bounds(page.widget()).expect("bounds");
                assert_eq!(place(title).y() - group.y() - group.height(), between, "over {title} at {width}");
            }
            for scroll in widgets.iter().filter_map(|w| w.downcast_ref::<gtk4::ScrolledWindow>()) {
                let at = scroll.vadjustment();
                assert_eq!(at.upper(), at.page_size(), "a page that fits scrolls at {width}");
            }
            assert_eq!(count.load(Ordering::SeqCst), 0, "GTK warned of a size at {width}");
            window.destroy();
        }
    }
}
