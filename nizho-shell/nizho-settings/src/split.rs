//! The list in the middle and the details on the right, in one window. Narrower,
//! the two become pages with a back arrow. The window's own sidebar is not part
//! of this; libadwaita allows one split view inside another.

use crate::columns::{Columns, Place, Rule, Strip, DETAILS, PAGE, PLAIN};
use crate::parts::{self, Item};
use gtk4::prelude::*;
use gtk4::{accessible::Property, Orientation};
use libadwaita as adw;
use libadwaita::prelude::*;
use nizho_shell_common::side_bar::{self, SideBar};
use std::cell::RefCell;
use std::rc::Rc;

/// The list column of the stills, and how wide it gets on a large screen.
pub const LIST_WIDTH: i32 = 280;
const LIST_WIDEST: i32 = 360;
/// Its share of the window without the sidebar: 360 px at 1920.
const LIST_SHARE: f64 = 0.215;

/// A headed group of rows; the first group usually has no heading.
pub struct Group {
    pub heading: Option<&'static str>,
    pub items: Vec<Item>,
}

struct Inner {
    view: adw::NavigationSplitView,
    groups: gtk4::Box,
    lists: RefCell<Vec<gtk4::ListBox>>,
    selected: RefCell<Option<String>>,
    head: adw::Bin,
    body: Columns,
    details: adw::NavigationPage,
    chosen: RefCell<Option<Box<dyn Fn(&str)>>>,
    button: RefCell<Option<Box<dyn Fn(&str)>>>,
    /// The page rules of 26 December: everything on one line, and a panel where asked.
    plain: bool,
    bars: adw::ToolbarView,
    details_bar: adw::HeaderBar,
    panel: gtk4::Box,
    panel_body: gtk4::Box,
}

/// The panel of facts at the right of a wide page.
pub const PANEL_WIDTH: i32 = 440;

#[derive(Clone)]
pub struct Split {
    inner: Rc<Inner>,
}

impl Split {
    /// `foot` is a note that stays at the bottom of the list.
    pub fn new(title: &str, main_switch: Option<&gtk4::Switch>, foot: Option<&str>) -> Split {
        Split::build(title, main_switch, foot, false)
    }

    /// A page by the page rules of 26 December: it lays its own columns and may have a panel.
    pub fn plain(title: &str) -> Split {
        Split::build(title, None, None, true)
    }

    fn build(title: &str, main_switch: Option<&gtk4::Switch>, foot: Option<&str>, plain: bool) -> Split {
        // The list, under its title and the page's main switch.
        let groups = gtk4::Box::new(Orientation::Vertical, 0);
        let scroll = gtk4::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&groups)
            .build();
        let column = gtk4::Box::new(Orientation::Vertical, 0);
        column.append(&scroll);
        if let Some(foot) = foot {
            let note = parts::paragraph(foot, "t-small");
            note.set_margin_top(8);
            note.set_margin_bottom(14);
            note.set_margin_start(20);
            note.set_margin_end(16);
            column.append(&note);
        }
        let list_title = parts::list_title(title, main_switch);
        // The title, the headings and the rows start on one line.
        list_title.set_margin_start(if plain { 12 } else { 6 });
        let list_bar = bar(&list_title);
        let list_view = adw::ToolbarView::new();
        list_view.add_top_bar(&list_bar);
        list_view.set_content(Some(&column));
        list_view.add_css_class("b-list");

        // The details, under the name of what is open.
        let head = adw::Bin::new();
        head.set_margin_start(12);
        let rule_of = if plain { PLAIN } else { DETAILS };
        let body = Columns::new(rule_of);
        body.set_margin_top(if plain { 4 } else { 6 });
        body.set_margin_bottom(if plain { 24 } else { 18 });
        let (details_strip, details_bar) = strip(&head, rule_of, 24);
        let details_scroll = gtk4::ScrolledWindow::builder()
            .vexpand(true)
            .hexpand(true)
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&body)
            .build();
        let details_view = adw::ToolbarView::new();
        details_view.add_top_bar(&details_strip);
        details_view.set_content(Some(&details_scroll));

        // The hairline between the two, drawn on the details so it goes when they are one page.
        let rule = gtk4::Box::new(Orientation::Vertical, 0);
        rule.add_css_class("b-rule");
        let right = gtk4::Box::new(Orientation::Horizontal, 0);
        right.append(&rule);
        right.append(&details_view);

        // The panel runs the whole height, with the window's buttons over it.
        let panel_bar = adw::HeaderBar::new();
        panel_bar.add_css_class("flat");
        panel_bar.add_css_class("tall");
        panel_bar.set_show_title(false);
        panel_bar.set_show_back_button(false);
        let panel_body = gtk4::Box::new(Orientation::Vertical, 26);
        panel_body.set_margin_start(24);
        panel_body.set_margin_end(24);
        panel_body.set_margin_top(4);
        panel_body.set_margin_bottom(24);
        let panel_scroll = gtk4::ScrolledWindow::builder()
            .vexpand(true)
            .hexpand(true)
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&panel_body)
            .build();
        let panel_view = adw::ToolbarView::new();
        panel_view.add_top_bar(&panel_bar);
        panel_view.set_content(Some(&panel_scroll));
        panel_view.set_hexpand(true);
        let panel_rule = gtk4::Box::new(Orientation::Vertical, 0);
        panel_rule.add_css_class("b-rule");
        let panel = gtk4::Box::new(Orientation::Horizontal, 0);
        panel.add_css_class("pg-panel");
        panel.append(&panel_rule);
        panel.append(&panel_view);
        panel.set_size_request(PANEL_WIDTH, -1);
        panel.set_hexpand(false);
        panel.set_visible(false);
        right.append(&panel);

        let list_page = adw::NavigationPage::new(&list_view, title);
        let details = adw::NavigationPage::new(&right, title);
        let view = adw::NavigationSplitView::new();
        view.set_min_sidebar_width(f64::from(LIST_WIDTH));
        view.set_max_sidebar_width(f64::from(LIST_WIDEST));
        view.set_sidebar_width_fraction(LIST_SHARE);
        view.set_sidebar(Some(&list_page));
        view.set_content(Some(&details));
        view.add_css_class("b-page");
        if plain {
            view.add_css_class("pg-list");
        }

        let folded = {
            let (column, rule, bar, head) = (list_view.clone(), rule.clone(), details_bar.clone(), head.clone());
            move |view: &adw::NavigationSplitView| {
                rule.set_visible(!view.is_collapsed());
                // Side by side, the back arrow belongs to the list alone.
                bar.set_show_back_button(view.is_collapsed());
                show_name_icon(&head, !view.is_collapsed());
                if view.is_collapsed() { column.add_css_class("folded") } else { column.remove_css_class("folded") }
            }
        };
        folded(&view);
        view.connect_collapsed_notify(folded);

        Split {
            inner: Rc::new(Inner {
                view,
                groups,
                lists: RefCell::new(Vec::new()),
                selected: RefCell::new(None),
                head,
                body,
                details,
                chosen: RefCell::new(None),
                button: RefCell::new(None),
                plain,
                bars: details_view,
                details_bar,
                panel,
                panel_body,
            }),
        }
    }

    pub fn widget(&self) -> &adw::NavigationSplitView {
        &self.inner.view
    }

    /// Called with the row's key when the person opens a row.
    pub fn on_chosen(&self, call: impl Fn(&str) + 'static) {
        self.inner.chosen.replace(Some(Box::new(call)));
    }

    /// Replaces the rows. The selected row stays selected if it is still there,
    /// and keeps the keyboard focus if it had it.
    /// What a button in a row does; it gets the row's key.
    pub fn on_button(&self, call: impl Fn(&str) + 'static) {
        self.inner.button.replace(Some(Box::new(call)));
    }

    pub fn set_list(&self, groups: Vec<Group>) {
        let inner = &self.inner;
        let focused = inner.lists.borrow().iter().find_map(|list| {
            let child = list.focus_child()?;
            Some(child.widget_name().to_string())
        });
        while let Some(child) = inner.groups.first_child() {
            inner.groups.remove(&child);
        }
        inner.lists.borrow_mut().clear();
        let mut first = true;
        for group in groups {
            let list = gtk4::ListBox::new();
            list.set_selection_mode(gtk4::SelectionMode::Single);
            list.add_css_class("b-nav");
            nizho_shell_common::a11y::one_tab_stop(&list);
            let side = if inner.plain { 12 } else { 8 };
            list.set_margin_start(side);
            list.set_margin_end(side);
            if let Some(heading) = group.heading {
                let head = parts::group_heading(heading);
                if inner.plain {
                    head.set_css_classes(&["pg-h"]);
                    head.set_margin_start(24);
                    head.set_margin_top(if first { 5 } else { 22 });
                    head.set_margin_bottom(8);
                }
                first = false;
                inner.groups.append(&head);
                list.update_property(&[Property::Label(heading)]);
            }
            for item in &group.items {
                let row = item.row();
                if item.button.is_some() {
                    let (weak, key) = (Rc::downgrade(&self.inner), item.key.clone());
                    if let Some(button) = row.child().and_then(|line| line.last_child()).and_downcast::<gtk4::Button>() {
                        button.connect_clicked(move |_| {
                            if let Some(inner) = weak.upgrade() {
                                if let Some(call) = inner.button.borrow().as_ref() {
                                    call(&key);
                                }
                            }
                        });
                    }
                }
                list.append(&row);
            }
            // Weak: the list is owned by the page that this would otherwise keep alive.
            let weak = Rc::downgrade(&self.inner);
            list.connect_row_activated(move |_, row| {
                if let Some(inner) = weak.upgrade() {
                    Split { inner }.open(&row.widget_name());
                }
            });
            // GTK selects whatever the keyboard passes over. The highlight means
            // "this is what is open", so put it back.
            let weak = Rc::downgrade(&self.inner);
            list.connect_row_selected(move |list, row| {
                let (Some(inner), Some(row)) = (weak.upgrade(), row) else { return };
                let open = inner.selected.borrow().clone();
                if let Some(open) = open {
                    if row.widget_name() != open {
                        list.unselect_all();
                        let mut index = 0;
                        while let Some(other) = list.row_at_index(index) {
                            if other.widget_name() == open {
                                list.select_row(Some(&other));
                            }
                            index += 1;
                        }
                    }
                }
            });
            inner.groups.append(&list);
            inner.lists.borrow_mut().push(list);
        }
        let selected = inner.selected.borrow().clone();
        if let Some(key) = selected {
            self.mark(&key);
        }
        if let Some(row) = focused.and_then(|key| self.row(&key)) {
            row.grab_focus();
        }
    }

    fn row(&self, key: &str) -> Option<gtk4::ListBoxRow> {
        self.inner.lists.borrow().iter().find_map(|list| {
            let mut index = 0;
            while let Some(row) = list.row_at_index(index) {
                if row.widget_name() == key {
                    return Some(row);
                }
                index += 1;
            }
            None
        })
    }

    /// Selects a row in whichever group holds it; one row in all the lists.
    pub fn mark(&self, key: &str) {
        self.inner.selected.replace(Some(key.to_string()));
        for list in self.inner.lists.borrow().iter() {
            list.unselect_all();
        }
        if let Some(row) = self.row(key) {
            if let Some(list) = row.parent().and_downcast::<gtk4::ListBox>() {
                list.select_row(Some(&row));
            }
        }
    }

    #[allow(dead_code)] // used by the tests
    pub fn selected(&self) -> Option<String> {
        self.inner.selected.borrow().clone()
    }

    /// What a click or Enter on a row does.
    pub fn open(&self, key: &str) {
        if key.starts_with(parts::ACT) {
            if let Some(call) = self.inner.chosen.borrow().as_ref() {
                call(key);
            }
            return;
        }
        self.mark(key);
        if let Some(call) = self.inner.chosen.borrow().as_ref() {
            call(key);
        }
        self.inner.view.set_show_content(true);
    }

    /// Replaces only the name at the top, leaving the controls below as they are.
    pub fn set_header(&self, name: &str, header: &gtk4::Box) {
        self.inner.details.set_title(&parts::clean(name));
        self.inner.head.set_child(Some(header));
        show_name_icon(&self.inner.head, !self.inner.view.is_collapsed());
    }

    /// Fills the right side. `name` also titles the page for a screen reader.
    /// Each part says which column it belongs in; `Place::Any` goes to the shorter one.
    pub fn set_columns(&self, name: &str, header: &gtk4::Box, body: impl IntoIterator<Item = (gtk4::Widget, Place)>) {
        self.set_header(name, header);
        self.inner.body.clear();
        for (part, place) in body {
            self.inner.body.add(&part, place);
        }
    }
}

impl Split {
    /// The whole page at once, for a plain split. `header` goes in the bar over `body`; with a
    /// `panel` there is no bar there, the body holds the header itself and the window's
    /// buttons stand over the panel.
    pub fn set_page(&self, name: &str, header: Option<&gtk4::Box>, body: &impl IsA<gtk4::Widget>, panel: &[gtk4::Widget]) {
        let inner = &self.inner;
        let beside = !panel.is_empty();
        let bar = header.cloned().unwrap_or_else(|| gtk4::Box::new(Orientation::Horizontal, 0));
        bar.set_hexpand(true);
        self.set_header(name, &bar);
        inner.body.clear();
        inner.body.add(body, Place::First);
        while let Some(child) = inner.panel_body.first_child() {
            inner.panel_body.remove(&child);
        }
        for part in panel {
            inner.panel_body.append(part);
        }
        inner.panel.set_visible(beside);
        inner.bars.set_reveal_top_bars(header.is_some() || !beside);
        inner.details_bar.set_show_end_title_buttons(!beside);
    }

    /// The list is 320 px beside a panel, as drawn for a whole screen.
    pub fn set_list_width(&self, wide: bool) {
        let view = &self.inner.view;
        let (least, most) = if wide { (320, 320) } else { (LIST_WIDTH, LIST_WIDEST) };
        view.set_min_sidebar_width(0.0);
        view.set_max_sidebar_width(f64::from(most));
        view.set_min_sidebar_width(f64::from(least));
    }
}

fn show_name_icon(head: &adw::Bin, shown: bool) {
    if let Some(icon) = head.child().and_then(|line| line.first_child()) {
        icon.set_visible(shown);
    }
}

/// The 68 px strip over a column. What it holds is packed at the start: as the
/// bar's title it would be centred between the window buttons.
fn bar(content: &impl IsA<gtk4::Widget>) -> adw::HeaderBar {
    let bar = empty_bar(content);
    bar.pack_start(content);
    bar
}

fn empty_bar(content: &impl IsA<gtk4::Widget>) -> adw::HeaderBar {
    let bar = adw::HeaderBar::new();
    bar.add_css_class("flat");
    bar.add_css_class("tall");
    bar.set_show_title(false);
    // The stills' strip is 80 px: this and the header bar's own 6 px above and below.
    content.set_height_request(68);
    bar
}

/// The same over a page that may be two columns: what it holds starts where the page
/// does. `own` is how far from the edge the bar puts it by itself.
fn strip(content: &impl IsA<gtk4::Widget>, rule: Rule, own: i32) -> (Strip, adw::HeaderBar) {
    let bar = empty_bar(content);
    (Strip::new(&bar, content, rule, own), bar)
}

/// The least width of a page beside the side bar. Overview needs the most, and with larger text it
/// needs as much more as the bar does.
const PAGE_LEAST: i32 = 687;

/// A window narrower than this shows the side bar or the page, not both.
pub fn folds_below() -> i32 {
    let bar = side_bar::width(side_bar::text_size());
    bar + PAGE_LEAST + bar - side_bar::WIDTH
}

/// Applies in such a window.
pub fn fold() -> adw::Breakpoint {
    adw::Breakpoint::new(adw::BreakpointCondition::parse(&format!("max-width: {}px", folds_below() - 1)).expect("condition"))
}

/// The window's side bar and the page beside it; folded, one of the two at a time.
pub fn beside(bar: &SideBar, title: &str) -> adw::NavigationSplitView {
    let nav = adw::NavigationSplitView::new();
    nav.set_sidebar_width_unit(adw::LengthUnit::Px);
    nav.set_sidebar(Some(&adw::NavigationPage::new(bar.widget(), title)));
    let of = nav.downgrade();
    bar.on_width(move |width| {
        let Some(nav) = of.upgrade() else { return };
        // The least may never be over the most, also in between.
        nav.set_min_sidebar_width(0.0);
        nav.set_max_sidebar_width(f64::from(width));
        nav.set_min_sidebar_width(f64::from(width));
    });
    let folding = bar.clone();
    nav.connect_collapsed_notify(move |nav| folding.set_folded(nav.is_collapsed()));
    nav
}

/// The strip at the top of an ordinary page, the same as the list pages', and its title.
pub fn title_bar(title: &str) -> (Strip, gtk4::Label) {
    let heading = parts::list_title(title, None);
    heading.set_margin_start(6);
    let label = heading.first_child().and_downcast::<gtk4::Label>().expect("the title");
    (strip(&heading, PAGE, 18).0, label)
}

/// The page when there is nothing to list: the list and the details become one,
/// so that nothing is left empty beside it.
pub fn whole_page(title: &str, main_switch: Option<&gtk4::Switch>, body: &[gtk4::Widget]) -> adw::ToolbarView {
    let heading = parts::list_title(title, main_switch);
    heading.set_margin_start(6);
    let body: Vec<_> = body.iter().map(|part| (part.clone(), Place::Any)).collect();
    page_under(&strip(&heading, PAGE, 18).0, &body)
}

/// A page inside another one: its one back arrow stands in the header.
pub fn sub_page(title: &str, back: &gtk4::Button, body: &[(gtk4::Widget, Place)]) -> adw::ToolbarView {
    let heading = parts::list_title(title, None);
    heading.prepend(back);
    let (strip, bar) = strip(&heading, PAGE, 12);
    // The window's own arrow for folded columns would be a second one.
    bar.set_show_back_button(false);
    page_under(&strip, body)
}

/// The same for a page that fills itself; `end` stands beside the window buttons.
pub fn own_page(title: &str, back: &gtk4::Button, end: &impl IsA<gtk4::Widget>) -> (adw::ToolbarView, Columns) {
    let heading = parts::list_title(title, None);
    heading.prepend(back);
    let (strip, bar) = strip(&heading, PAGE, 12);
    bar.set_show_back_button(false);
    end.set_margin_end(12);
    bar.pack_end(end);
    let column = Columns::new(PAGE);
    (page_around(&strip, &column), column)
}

fn page_under(bar: &Strip, body: &[(gtk4::Widget, Place)]) -> adw::ToolbarView {
    let column = Columns::new(PAGE);
    for (widget, place) in body {
        column.add(widget, *place);
    }
    page_around(bar, &column)
}

fn page_around(bar: &Strip, column: &Columns) -> adw::ToolbarView {
    column.set_margin_top(14);
    column.set_margin_bottom(24);
    let scroll = gtk4::ScrolledWindow::builder()
        .vexpand(true)
        .hexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(column)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(bar);
    view.set_content(Some(&scroll));
    view.add_css_class("b-page");
    view
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups() -> Vec<Group> {
        vec![
            Group { heading: None, items: vec![Item::new("a", "wifi-high", "One")] },
            Group { heading: Some("Nearby"), items: vec![Item::new("b", "wifi-low", "Two")] },
        ]
    }

    fn selected_rows(split: &Split) -> Vec<String> {
        split.inner.lists.borrow().iter().flat_map(|l| l.selected_rows()).map(|r| r.widget_name().to_string()).collect()
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run: GTK allows one test thread"]
    fn one_row_is_selected_across_the_groups_and_survives_a_refresh() {
        adw::init().expect("GTK display for the list test");
        let split = Split::new("Wi-Fi", None, None);
        let opened = Rc::new(RefCell::new(Vec::new()));
        let seen = opened.clone();
        split.on_chosen(move |key| seen.borrow_mut().push(key.to_string()));
        split.set_list(groups());
        split.widget().set_collapsed(true);

        split.open("a");
        assert_eq!(selected_rows(&split), ["a"]);
        // A row of another group: the first one is let go, and the details are shown.
        split.widget().set_show_content(false);
        split.row("b").unwrap().emit_by_name::<()>("activate", &[]);
        assert_eq!(selected_rows(&split), ["b"]);
        assert!(split.widget().shows_content());
        assert!(opened.borrow().contains(&"b".to_string()));

        split.set_list(groups());
        assert_eq!(selected_rows(&split), ["b"]);
        assert_eq!(split.selected().as_deref(), Some("b"));
    }
}
