//! The pieces the system pages are drawn with: list rows, the 24 px name, lines of
//! facts and switches, buttons and the empty state. Sizes are those of the approved
//! stills (design-sources/system-apps-22dec). Icons are Phosphor (MIT, see
//! icons/PHOSPHOR-LICENSE.txt); colours are the tokens of nizho-shell-common.

use crate::columns::{Columns, Place, Rule};
use gtk4::prelude::*;
use gtk4::{accessible::Property, pango, Align, Orientation};
use std::cell::RefCell;
use std::collections::HashSet;

pub const CSS: &str = "
.t-list-title { font-family: 'Noto Serif', serif; font-size: 20px; font-weight: 500; color: @text_hi; }
.t-name  { font-family: 'Noto Serif', serif; font-size: 24px; font-weight: 500; color: @text_hi; }
.t-head  { font-size: 12px; font-weight: 600; color: @text_lo; }
.t-body  { font-size: 14px; font-weight: 500; color: @text_hi; }
.t-text  { font-size: 14px; color: @text_hi; line-height: 1.45; }
.t-dim   { font-size: 14px; color: @text_lo; }
.t-small { font-size: 12px; color: @text_lo; }
.ic      { color: @text_lo; }
.ic-hi   { color: @text_hi; }
.ic-warn { color: @warn; }
.b-list  { background: @bg_raised; }
.b-rule  { background: @border_ui; min-width: 1px; }
headerbar.tall { min-height: 68px; padding: 0 10px 0 6px; }
list.b-nav { background: transparent; }
list.b-nav > row { border-radius: 8px; padding: 0; background: transparent; margin-bottom: 1px; }
list.b-nav > row:hover { background: @row_hover; }
list.b-nav > row:selected { background: @row_sel; }
.b-list.folded list.b-nav > row:selected { background: transparent; }
list.b-nav > row:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; }
list.lines { background: transparent; border-top: 1px solid @border_ui; border-bottom: 1px solid @border_ui; }
list.lines > row { background: transparent; padding: 0; border-bottom: 1px solid @border_ui; }
list.lines > row:last-child { border-bottom: none; }
list.lines > row.go:hover { background: @row_hover; box-shadow: -8px 0 0 @row_hover, 8px 0 0 @row_hover; }
list.lines > row.go:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; }
.wide list.lines > row { min-height: 48px; }
.wide list.lines > row.sentence { min-height: 40px; }
button.b { min-height: 32px; padding: 0 16px; border-radius: 999px; font-size: 13px; font-weight: 600; }
button.quiet { background: transparent; box-shadow: inset 0 0 0 1px @border_emph; }
button.sq { min-width: 32px; min-height: 32px; padding: 0; border-radius: 8px; }
button.sq:focus-visible { outline: 2px solid @accent_color; outline-offset: 0; }
button.quiet:hover { background: @row_hover; }
button.ink { background: @text_hi; color: @bg_base; }
button.ink:hover { background: alpha(@text_hi, 0.86); }
/* libadwaita draws what is switched off at 50 %: 3.5:1 on white, too faint to read Join and what was typed. */
.b-page button.ink, .b-page preferencesgroup { --disabled-opacity: 60%; }
flowbox.b-buttons > flowboxchild { padding: 0; }
button.b:focus-visible, .b-page switch:focus-visible { outline: 2px solid @accent_color; outline-offset: 2px; }
switch { background: mix(@text_muted, @bg_base, 0.15); }
switch:checked { background: @accent; }
radio:checked { background: @accent; color: @bg_base; }
switch:disabled { filter: none; opacity: 0.45; }
.b-page scale { padding: 4px 0 0 0; min-height: 20px; }
.b-page scale trough { min-height: 4px; background: @border_emph; border-radius: 2px; }
.b-page scale highlight { min-height: 4px; background: @accent; border-radius: 2px; }
.b-page scale slider { min-width: 16px; min-height: 16px; margin: -7px; background: #ffffff; border: 1px solid @text_lo; box-shadow: none; }
.b-page scale:focus-visible slider { outline: 2px solid @accent_color; outline-offset: 2px; }
.t-warn  { color: @warn; }
.t-big   { font-family: 'Noto Serif', serif; font-size: 46px; font-weight: 600; color: @text_hi; }
.key-line { min-width: 16px; min-height: 2px; background: @accent_color; border-radius: 1px; }
.key-band { min-width: 12px; min-height: 12px; background: alpha(@accent_color, 0.14); border-radius: 2px; }
row:not(.entry) > box.header label.title { font-size: 14px; font-weight: 500; }
.wide .flush preferencesgroup > box > box.header { min-height: 0; margin-bottom: 8px; }
.wide .flush row > box.header { margin-left: -2px; margin-right: -2px; }
.wide .flush row.activatable:hover { box-shadow: -8px 0 0 @row_hover, 8px 0 0 @row_hover; }
.t-num   { font-size: 32px; font-weight: 700; letter-spacing: 2px; color: @text_hi; }
.t-lead  { font-size: 17px; font-weight: 700; color: @text_hi; }
menubutton.pick > button { background: none; box-shadow: none; min-height: 32px; padding: 0 8px; margin-right: -8px; border-radius: 8px; font-size: 14px; font-weight: 400; color: @text_hi; }
menubutton.pick.under > button { margin-left: -8px; margin-right: 0; min-height: 28px; font-weight: 500; }
menubutton.pick > button:hover { background: @row_hover; }
menubutton.pick > button:checked { background: @row_sel; }
menubutton.pick > button:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; }
popover.pick > contents { padding: 8px; border-radius: 12px; border: 1px solid @border_emph; box-shadow: 0 2px 6px rgba(0,0,0,0.14); }
popover.pick button { background: none; box-shadow: none; padding: 0 8px; min-height: 32px; border-radius: 8px; font-size: 14px; font-weight: 400; color: @text_hi; }
popover.pick button:hover { background: @row_hover; }
popover.pick button.on { background: @row_sel; font-weight: 500; }
popover.pick button:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; }
popover.pick .rule { background: @border_ui; min-height: 1px; }
.b-page button.b-open { background: none; border: none; box-shadow: none; padding: 6px 4px; border-radius: 8px; font-weight: normal; }
.b-page button.b-open:hover { background: @bg_overlay; }
.b-page button.b-open:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; }
.pg-h     { font-size: 13px; font-weight: 600; color: @text_lo; line-height: 1.349rem; }
.pg-whole .pg-h { margin-bottom: 4px; }
.pg-head-end { margin-bottom: 7px; }
.pg-head-end > button { margin-top: -10px; margin-bottom: -10px; }
.pg-whole .pg-head-end .pg-h { margin-bottom: 0; }
.pg-name  { font-size: 14px; font-weight: 500; color: @text_hi; line-height: 1.5rem; }
.pg-text  { font-size: 14px; color: @text_hi; line-height: 1.5rem; }
.pg-lo    { font-size: 14px; color: @text_lo; line-height: 1.5rem; }
.pg-help  { font-size: 14px; color: @text_lo; line-height: 1.574rem; }
.pg-help link { color: @text_hi; text-decoration-color: @field_edge; }
.pg-sub   { font-size: 13px; color: @text_lo; line-height: 1.349rem; }
.pg-bold  { font-size: 14px; font-weight: 600; color: @text_hi; line-height: 1.5rem; }
.pg-val   { font-size: 14px; color: @text_lo; font-feature-settings: 'tnum'; }
.pg-dot   { min-width: 4px; min-height: 4px; border-radius: 2px; background: @field_edge; }
.pg-strip { background: @bg_raised; border-radius: 10px; padding: 14px 16px; }
.pg-mono { font-family: monospace; font-size: 13px; background: @bg_raised; border-radius: 8px; padding: 12px 16px; }
.pg-panel { background: @bg_raised; }
.pg-up    { margin-top: -4px; }
list.pg-go { background: transparent; }
list.pg-go > row { background: transparent; padding: 0; border-radius: 8px; }
list.pg-go > row:hover { background: @row_hover; }
list.pg-go > row:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; }
.wide list.lines.pg-set > row, list.lines.pg-set > row { min-height: 0; }
checkbutton.pg radio:not(:checked) { box-shadow: inset 0 0 0 2px @field_edge; }
button.b.quiet.pg { box-shadow: inset 0 0 0 1px @field_edge; }
button.b.pg:disabled { opacity: 0.45; }
.b-page scale.pg { padding: 0; }
.b-page scale.pg slider { border-color: @field_edge; min-width: 16px; min-height: 16px; }
.pg-list row .pg-sub, .pg-list .pg-name { font-variant-numeric: normal; }
";

/// Adds the pages' stylesheet; call once, after the app's look is being followed.
pub fn install_css() {
    let Some(display) = gtk4::gdk::Display::default() else { return };
    let provider = gtk4::CssProvider::new();
    provider.load_from_data(&nizho_shell_common::theme::sizes_follow_font(CSS));
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

/// A decorative icon: the words beside it carry the meaning.
pub fn icon(name: &str, size: i32, class: &str) -> gtk4::Image {
    let image = gtk4::Image::builder()
        .icon_name(format!("nizho-{name}-symbolic"))
        .pixel_size(size)
        .valign(Align::Center)
        .accessible_role(gtk4::AccessibleRole::Presentation)
        .build();
    image.add_css_class(class);
    image
}

/// At the end of a row that opens another page of Settings.
pub fn chevron() -> gtk4::Image {
    icon("caret-right", 16, "ic")
}

/// At the end of a row that opens another program's window.
pub fn elsewhere() -> gtk4::Image {
    icon("arrow-square-out", 18, "ic")
}

pub use nizho_shell_common::plain_text as clean;

/// The height of a line that is only a sentence.
const SENTENCE: i32 = 40;

/// One line of text, cut with an ellipsis when there is no room.
pub fn label(text: &str, class: &str) -> gtk4::Label {
    let text = clean(text);
    let label = gtk4::Label::builder().label(&text).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build();
    label.add_css_class(class);
    label
}

/// Text that wraps onto more lines instead of being cut.
pub fn paragraph(text: &str, class: &str) -> gtk4::Label {
    let label = gtk4::Label::builder()
        .label(clean(text))
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .build();
    label.add_css_class(class);
    keep_together(&label);
    label
}

/// Names of buttons, and a number with what it counts: they stand on one line in a sentence.
const WHOLE: [&str; 6] = [
    "Back up now",
    "Search again",
    "7 days",
    "7 daily",
    "4 weekly",
    "6 monthly",
];

/// No line break inside the words of WHOLE, and no single word alone on the last line: no break
/// between the last two, when they are short enough to stand together anywhere.
fn keep_together(label: &gtk4::Label) {
    let text = label.text();
    let mut spans: Vec<(usize, usize)> = WHOLE.iter().flat_map(|name| text.match_indices(name)).map(|(at, name)| (at, at + name.len())).collect();
    let mut spaces = text.trim_end().rmatch_indices(' ').map(|(at, _)| at);
    if let (Some(_), Some(before)) = (spaces.next(), spaces.next()) {
        if text.len() - (before + 1) <= 20 {
            spans.push((before + 1, text.len()));
        }
    }
    let list = pango::AttrList::new();
    for (from, to) in &spans {
        let mut whole = pango::AttrInt::new_allow_breaks(false);
        whole.set_start_index(*from as u32);
        whole.set_end_index(*to as u32);
        list.insert(whole);
    }
    label.set_attributes(Some(&list).filter(|_| !spans.is_empty()));
}

pub fn heading(text: &str, class: &str) -> gtk4::Label {
    let label = gtk4::Label::builder()
        .label(clean(text))
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::End)
        .accessible_role(gtk4::AccessibleRole::Heading)
        .build();
    label.add_css_class(class);
    label
}

/// Lets a label give way to what stands beside it instead of pushing it out.
fn flexible(label: &gtk4::Label) {
    label.set_width_chars(1);
    label.set_max_width_chars(1);
    label.set_hexpand(true);
}

/// With a larger desktop font the list and the header are too narrow for most names: they take more lines instead of losing their end.
fn large_text_wraps(label: &gtk4::Label) {
    if nizho_shell_common::theme::text_scale() > 1.0 {
        label.set_wrap(true);
        label.set_wrap_mode(pango::WrapMode::WordChar);
        label.set_lines(4);
    }
}

fn margins(widget: &impl IsA<gtk4::Widget>, top: i32, end: i32, bottom: i32, start: i32) {
    widget.set_margin_top(top);
    widget.set_margin_end(end);
    widget.set_margin_bottom(bottom);
    widget.set_margin_start(start);
}

// ── the list in the middle ──────────────────────────────────────────────────

/// One row of the list in the middle.
#[derive(Clone, Default, PartialEq)]
pub struct Item {
    /// What the page calls this row; the list reports it back.
    pub key: String,
    /// Phosphor icon name without the "nizho-" prefix.
    pub icon: &'static str,
    pub name: String,
    /// Second line, only when there is something to say.
    pub sub: Option<String>,
    /// A short word at the end ("Saved", "Off").
    pub end: Option<String>,
    /// Icon at the end, with the words a screen reader says for it; "" when the line under the
    /// name says it already.
    pub mark: Option<(&'static str, &'static str)>,
    /// Said for the row's own icon when it carries information (signal strength).
    pub icon_says: Option<&'static str>,
    /// The thing in use now: its icon is drawn in the text colour.
    pub strong: bool,
    /// A button at the end: its words, and what a screen reader says for it.
    pub button: Option<(&'static str, String)>,
}

/// A row whose key starts with this does something and is never the open one.
pub const ACT: &str = "act:";

impl Item {
    pub fn new(key: &str, icon: &'static str, name: &str) -> Self {
        Item { key: key.into(), icon, name: name.into(), ..Item::default() }
    }

    /// Everything the row shows, in the order it is read out.
    pub fn spoken(&self) -> String {
        let parts = [
            Some(self.name.as_str()),
            self.sub.as_deref(),
            self.icon_says,
            self.end.as_deref(),
            self.mark.map(|m| m.1),
        ];
        clean(&parts.into_iter().flatten().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", "))
    }

    pub fn row(&self) -> gtk4::ListBoxRow {
        let line = gtk4::Box::new(Orientation::Horizontal, 12);
        margins(&line, 0, 12, 0, 12);
        let act = self.key.starts_with(ACT);
        line.set_height_request(if self.key == "act:toggle" { 36 } else if act { 56 } else if self.sub.is_some() { 56 } else { 44 });
        // A row without an icon is a plain word ("None found").
        if !self.icon.is_empty() {
            line.append(&icon(self.icon, if act { 18 } else { 20 }, if self.strong { "ic-hi" } else { "ic" }));
        }
        let text = gtk4::Box::new(Orientation::Vertical, 1);
        text.set_valign(Align::Center);
        let name = label(&self.name, if self.key == "act:toggle" { "pg-sub" } else if act { "pg-lo" } else { "t-body" });
        flexible(&name);
        large_text_wraps(&name);
        text.append(&name);
        if let Some(sub) = &self.sub {
            let sub = label(sub, "pg-sub");
            flexible(&sub);
            large_text_wraps(&sub);
            text.append(&sub);
        }
        // The 18 px sign of the row that shows more: its words start under the names.
        if self.key == "act:toggle" {
            text.set_margin_start(2);
        }
        line.append(&text);
        if let Some(end) = &self.end {
            line.append(&label(end, "t-small"));
            // A short word must not be cut to "…" by a long name beside it.
            if let Some(word) = line.last_child().and_downcast::<gtk4::Label>() {
                word.set_ellipsize(pango::EllipsizeMode::None);
            }
        }
        if let Some((words, spoken)) = &self.button {
            let button = button(words, Kind::Quiet, None);
            button.add_css_class("pg");
            button.set_widget_name(&format!("{KEEP}use:{}", self.key));
            button.update_property(&[Property::Label(&clean(spoken))]);
            line.append(&button);
        }
        if let Some((mark, _)) = self.mark {
            line.append(&icon(mark, 16, if mark == "warning-circle" { "ic-warn" } else { "ic" }));
        }
        let row = gtk4::ListBoxRow::new();
        row.set_child(Some(&line));
        row.set_widget_name(&self.key);
        row.set_selectable(!act);
        // "None found" does nothing and is no stop.
        if act && self.key != "act:toggle" {
            row.set_activatable(false);
            row.set_focusable(false);
        }
        row.set_tooltip_text(Some(&clean(&self.name)));
        row.update_property(&[Property::Label(&self.spoken())]);
        row
    }
}

/// The title above the list, with the page's main switch where it has one.
pub fn list_title(title: &str, main_switch: Option<&gtk4::Switch>) -> gtk4::Box {
    let line = gtk4::Box::new(Orientation::Horizontal, 14);
    line.append(&heading(title, "t-list-title"));
    if let Some(switch) = main_switch {
        line.append(switch);
    }
    line
}

/// A heading above a group of rows in the list.
pub fn group_heading(text: &str) -> gtk4::Label {
    let label = heading(text, "t-head");
    margins(&label, 12, 16, 4, 20);
    label
}

// ── the details on the right ────────────────────────────────────────────────

/// What is open: its icon, its name set large, and one line about it.
pub fn name_header(icon_name: &str, name: &str, sub: &str, icon_class: &str) -> gtk4::Box {
    let line = gtk4::Box::new(Orientation::Horizontal, 14);
    line.set_hexpand(true);
    line.append(&icon(icon_name, 32, icon_class));
    let text = gtk4::Box::new(Orientation::Vertical, 0);
    text.set_valign(Align::Center);
    text.set_hexpand(true);
    // Room above and below when the name takes two lines.
    text.set_margin_top(8);
    text.set_margin_bottom(8);
    // Not `flexible`: the header bar gives this its natural width, cut only when the window is narrow.
    let title = heading(name, "t-name");
    title.set_tooltip_text(Some(&title.text()));
    // A long name takes a second line rather than losing its end.
    title.set_wrap(true);
    title.set_wrap_mode(pango::WrapMode::WordChar);
    title.set_lines(2);
    large_text_wraps(&title);
    let under = label(sub, "t-small");
    large_text_wraps(&under);
    under.set_tooltip_text(Some(&under.text()));
    text.append(&title);
    if !sub.is_empty() {
        text.append(&under);
    }
    line.append(&text);
    line
}

/// A switch that says what it switches. GTK reports its on or off state itself.
pub fn switch(name: &str, on: bool) -> gtk4::Switch {
    let switch = gtk4::Switch::builder().active(on).valign(Align::Center).build();
    switch.update_property(&[Property::Label(name)]);
    switch
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Outlined: the usual button.
    Quiet,
    /// Filled: the one main action of a page.
    Ink,
}

pub fn button(text: &str, kind: Kind, icon_name: Option<&str>) -> gtk4::Button {
    let line = gtk4::Box::new(Orientation::Horizontal, 8);
    line.set_halign(Align::Center);
    if let Some(name) = icon_name {
        line.append(&icon(name, 16, "btn-icon"));
    }
    line.append(&gtk4::Label::new(Some(text)));
    let button = gtk4::Button::builder().child(&line).valign(Align::Center).build();
    button.add_css_class("b");
    button.add_css_class(if kind == Kind::Ink { "ink" } else { "quiet" });
    button.update_property(&[Property::Label(text)]);
    button
}

/// A small button that is only an icon; `name` is what it does.
pub fn icon_button(icon_name: &str, name: &str) -> gtk4::Button {
    let button = gtk4::Button::builder().child(&icon(icon_name, 18, "ic")).valign(Align::Center).build();
    button.add_css_class("flat");
    button.add_css_class("sq");
    button.set_tooltip_text(Some(name));
    button.update_property(&[Property::Label(name)]);
    button
}

/// Buttons side by side; they wrap to a new line when the window is narrow.
pub fn buttons(list: &[&gtk4::Button]) -> gtk4::Widget {
    let flow = gtk4::FlowBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .column_spacing(8)
        .row_spacing(8)
        .max_children_per_line(list.len().max(1) as u32)
        .halign(Align::Start)
        .focusable(false)
        .build();
    flow.add_css_class("b-buttons");
    for b in list {
        flow.append(*b);
        // The holder GTK puts around each button is not a second stop for Tab.
        if let Some(holder) = b.parent() {
            holder.set_focusable(false);
        }
    }
    flow.upcast()
}

/// One line of a section: what it is on the left, its value or control on the right.
pub struct Fact {
    line: gtk4::Box,
    height: i32,
    /// A line that opens another page: its address, and what is read out for it.
    to: Option<(String, String)>,
    /// A line that does something else when it is chosen, such as opening another program.
    run: Option<Box<dyn Fn()>>,
    /// A line that opens in place.
    fold: Option<Fold>,
}

/// A line the page lays out itself (a slider under its name).
pub fn custom(line: gtk4::Box, height: i32) -> Fact {
    Fact { line, height, to: None, run: None, fold: None }
}

/// A line that does something when it is chosen, such as opening another program; `key` names it
/// for the keyboard and `spoken` is read out for it.
pub fn row_opens(line: gtk4::Box, height: i32, key: &str, spoken: &str, run: impl Fn() + 'static) -> Fact {
    Fact { line, height, to: Some((key.to_string(), clean(spoken))), run: Some(Box::new(run)), fold: None }
}

/// A setting of the page rules: its name, one line about it, and what stands at its right edge.
/// Returns the line and the words, so that something can be said under them.
pub fn words_and_end(title: &str, sub: &str, end: Option<&gtk4::Widget>) -> (gtk4::Box, gtk4::Box) {
    let line = gtk4::Box::new(Orientation::Horizontal, 24);
    margins(&line, 9, 0, 9, 0);
    let words = stack(0);
    words.set_hexpand(true);
    words.set_valign(Align::Center);
    words.append(&paragraph(title, "pg-name"));
    if !sub.is_empty() {
        words.append(&paragraph(sub, "pg-sub"));
    }
    line.append(&words);
    if let Some(end) = end {
        end.set_valign(Align::Center);
        line.append(end);
    }
    (line, words)
}

/// Where a value stands at the end of a row: one line, cut at the end when there is no room; the whole of it is in
/// the tooltip. The place comes on screen with the row, also while the label in it has nothing to say.
pub fn value_place() -> (gtk4::Box, gtk4::Label) {
    let label = label("", "pg-lo");
    label.set_visible(false);
    let place = gtk4::Box::new(Orientation::Horizontal, 0);
    place.set_valign(Align::Center);
    place.append(&label);
    (place, label)
}

pub fn show_value(label: &gtk4::Label, row: &str, value: Option<String>) {
    let value = value.unwrap_or_default();
    label.set_visible(!value.is_empty());
    label.set_text(&value);
    label.set_tooltip_text(Some(value.as_str()).filter(|v| !v.is_empty()));
    let line = label.ancestor(gtk4::ListBoxRow::static_type());
    if let Some(line) = line {
        if line.is::<libadwaita::ActionRow>() {
            // Its name is its title, and what describes it a label.
            line.update_relation(&[gtk4::accessible::Relation::DescribedBy(&[label.upcast_ref()])]);
        } else {
            line.update_property(&[Property::Label(&if value.is_empty() { row.to_string() } else { format!("{row}, {value}") })]);
        }
    }
}

/// A line with a value that can only be read.
pub fn fact(key: &str, value: &str) -> Fact {
    valued(key, value, 20, false)
}

/// The same for commands, paths and names, which read badly in two lines; for the wider
/// columns of the ordinary pages.
pub fn long_fact(key: &str, value: &str) -> Fact {
    valued(key, value, 34, false)
}

/// The same for a short sentence, on one line wherever the column has the room.
pub fn roomy_fact(key: &str, value: &str) -> Fact {
    valued(key, value, 20, true)
}

fn valued(key: &str, value: &str, whole: usize, roomy: bool) -> Fact {
    let shown = label(value, "t-dim");
    shown.set_xalign(1.0);
    // A short value stays on one line; a long one wraps without squeezing the name.
    shown.set_width_chars((value.chars().count() + 2).min(whole) as i32);
    if roomy {
        // GTK's own word for it: the text asks for its whole length and wraps only when it must.
        let one_line = shown.find_property("natural-wrap-mode").and_then(|p| gtk4::glib::EnumClass::with_type(p.value_type())?.to_value_by_nick("none"));
        if let Some(v) = one_line { shown.set_property_from_value("natural-wrap-mode", &v); }
    } else {
        shown.set_max_width_chars(36);
    }
    shown.set_wrap(true);
    shown.set_wrap_mode(pango::WrapMode::WordChar);
    shown.set_ellipsize(pango::EllipsizeMode::None);
    shown.set_justify(gtk4::Justification::Right);
    control(key, None, &shown)
}

/// A line that is only a sentence.
pub fn sentence(text: &str) -> Fact {
    let line = gtk4::Box::new(Orientation::Horizontal, 0);
    let text = paragraph(text, "t-text");
    text.set_hexpand(true);
    margins(&text, 8, 0, 8, 0);
    line.append(&text);
    Fact { line, height: SENTENCE, to: None, run: None, fold: None }
}

/// A line with something on the right: a switch, a level, a button.
pub fn control(key: &str, sub: Option<&str>, widget: &impl IsA<gtk4::Widget>) -> Fact {
    control_saying(key, sub, None, widget)
}

/// The same while a choice is saved: `now` stands in the place of `sub`, and nothing moves.
pub fn control_saying(key: &str, sub: Option<&str>, now: Option<&str>, widget: &impl IsA<gtk4::Widget>) -> Fact {
    let widget: &gtk4::Widget = widget.upcast_ref();
    let line = gtk4::Box::new(Orientation::Horizontal, 16);
    line.set_height_request(if sub.is_some() { 56 } else { 44 });
    let text = gtk4::Box::new(Orientation::Vertical, 1);
    text.set_valign(Align::Center);
    text.set_hexpand(true);
    text.append(&paragraph(key, "t-body"));
    if let Some(sub) = sub {
        margins(&text, 6, 0, 6, 0);
        let words = paragraph(sub, "t-small");
        widget.update_property(&[Property::Description(now.unwrap_or(sub))]);
        match now {
            // As high as the taller of the two.
            Some(now) => {
                let either = gtk4::Stack::new();
                either.add_child(&words);
                let now = paragraph(now, "t-small");
                now.set_valign(Align::Start);
                either.add_child(&now);
                either.set_visible_child(&now);
                text.append(&either);
            }
            None => text.append(&words),
        }
    } else if let Some(now) = now {
        text.append(&paragraph(now, "t-small"));
        widget.update_property(&[Property::Description(now)]);
    }
    line.append(&text);
    widget.set_valign(Align::Center);
    line.append(widget);
    Fact { line, height: if sub.is_some() { 56 } else { 44 }, to: None, run: None, fold: None }
}

/// A line with an icon and two lines of text: "Cable, Wired connection 1".
pub fn entry(icon_name: &str, name: &str, sub: Option<&str>, end: Option<&gtk4::Widget>) -> Fact {
    let line = gtk4::Box::new(Orientation::Horizontal, 12);
    line.set_height_request(if sub.is_some() { 56 } else { 44 });
    line.append(&icon(icon_name, 20, "ic"));
    let text = gtk4::Box::new(Orientation::Vertical, 1);
    text.set_valign(Align::Center);
    text.set_hexpand(true);
    text.append(&paragraph(name, "t-body"));
    if let Some(sub) = sub {
        margins(&text, 6, 0, 6, 0);
        text.append(&paragraph(sub, "t-small"));
    }
    line.append(&text);
    if let Some(end) = end {
        line.append(end);
    }
    Fact { line, height: if sub.is_some() { 56 } else { 44 }, to: None, run: None, fold: None }
}

/// The page this computer does not have: Battery, without one.
static LEFT_OUT: std::sync::OnceLock<&str> = std::sync::OnceLock::new();

/// Called before the pages are made: no link leads there.
pub fn leave_out(page: &'static str) {
    let _ = LEFT_OUT.set(page);
}

/// Whether a link to this address (address.rs) opens a page.
pub fn leads_somewhere(to: &str) -> bool {
    LEFT_OUT.get().is_none_or(|page| to.split('/').next() != Some(page))
}

/// A line that opens another page of Settings (`to`, see address.rs), with what that page
/// would say first at its end. `sub` is the caller's own label, so that it can be kept current.
pub fn link(icon_name: Option<&str>, name: &str, sub: Option<&gtk4::Label>, value: &str, to: &str) -> Fact {
    link_with(icon_name, name, sub, value, to, &chevron())
}

fn link_with(icon_name: Option<&str>, name: &str, sub: Option<&gtk4::Label>, value: &str, to: &str, sign: &gtk4::Image) -> Fact {
    let end = gtk4::Box::new(Orientation::Horizontal, 12);
    end.set_valign(Align::Center);
    if !value.is_empty() {
        let value = label(value, "t-dim");
        value.set_ellipsize(pango::EllipsizeMode::None);
        end.append(&value);
    }
    end.append(sign);
    let line = gtk4::Box::new(Orientation::Horizontal, if icon_name.is_some() { 16 } else { 12 });
    if let Some(name) = icon_name {
        line.append(&icon(name, 20, "ic"));
    }
    let text = gtk4::Box::new(Orientation::Vertical, 1);
    text.set_valign(Align::Center);
    text.set_hexpand(true);
    text.append(&paragraph(name, "t-body"));
    if let Some(sub) = sub {
        margins(&text, 6, 0, 6, 0);
        text.append(sub);
    }
    line.append(&text);
    line.append(&end);
    let spoken = if value.is_empty() { clean(name) } else { clean(&format!("{name}, {value}")) };
    Fact { line, height: if sub.is_some() { 56 } else { 44 }, to: Some((to.into(), spoken)), run: None, fold: None }
}

/// The same line for something outside Settings: `run` opens it, `value` says what that is.
pub fn opens(name: &str, value: &str, run: impl Fn() + 'static) -> Fact {
    Fact { run: Some(Box::new(run)), ..link_with(None, name, None, value, name, &elsewhere()) }
}

/// A line that opens another program's window; `sub` says what is there and that it opens.
pub fn opens_window(name: &str, sub: &str, run: impl Fn() + 'static) -> Fact {
    let fact = control(name, Some(sub), &icon("arrow-square-out", 18, "ic"));
    Fact { to: Some((name.into(), clean(&format!("{name}, {sub}")))), run: Some(Box::new(run)), ..fact }
}

/// A name over its value, with a control at the end (the Share page).
pub fn entry_line(key: &str, value: &gtk4::Label, end: &gtk4::Button) -> Fact {
    let line = gtk4::Box::new(Orientation::Horizontal, 12);
    let text = gtk4::Box::new(Orientation::Vertical, 0);
    text.set_hexpand(true);
    text.set_valign(Align::Center);
    text.append(&label(key, "t-small"));
    text.append(value);
    line.append(&text);
    end.set_valign(Align::Center);
    line.append(end);
    custom(line, 56)
}

pub fn entry_words(key: &str, value: &str, end: &gtk4::Button) -> Fact {
    let value = label(value, "t-body");
    value.set_tooltip_text(Some(&value.text()));
    entry_line(key, &value, end)
}

// ── a line that opens in place ──────────────────────────────────────────────

thread_local! {
    /// The lines that are open, by page and title. A page that draws itself again, as the privacy pages do after
    /// each check, keeps them open; all are closed when Settings starts.
    static UNFOLDED: RefCell<HashSet<String>> = RefCell::default();
}

/// What is folded away in a line, and how it is told whether that is open.
struct Fold {
    key: String,
    text: String,
    under: gtk4::Revealer,
    caret: gtk4::Image,
}

impl Fold {
    /// `list` runs it when the line is chosen: a click, Enter or Space.
    fn into_row(self, row: &gtk4::ListBoxRow) -> Box<dyn Fn()> {
        self.show(row, UNFOLDED.with_borrow(|all| all.contains(&self.key)));
        let weak = row.downgrade();
        self.under.connect_child_revealed_notify(move |under| {
            if let Some(row) = weak.upgrade().filter(|_| under.is_child_revealed()) {
                bring_into_view(row.upcast_ref());
            }
        });
        let weak = row.downgrade();
        Box::new(move || {
            let Some(row) = weak.upgrade() else { return };
            let open = !self.under.reveals_child();
            UNFOLDED.with_borrow_mut(|all| if open { all.insert(self.key.clone()) } else { all.remove(&self.key) });
            self.show(&row, open);
            if open {
                // A screen reader says "expanded" by itself; the text has no stop of its own to be read at.
                nizho_shell_common::announce(&row, &self.text);
            }
        })
    }

    fn show(&self, row: &gtk4::ListBoxRow, open: bool) {
        self.caret.set_icon_name(Some(if open { "nizho-caret-up-symbolic" } else { "nizho-caret-down-symbolic" }));
        row.update_state(&[gtk4::accessible::State::Expanded(Some(open))]);
        if open {
            row.update_property(&[Property::Description(&self.text)]);
        } else {
            row.reset_property(gtk4::AccessibleProperty::Description);
        }
        // GTK leaves the movement out when animations are off ("Reduce motion").
        self.under.set_reveal_child(open);
    }
}

/// Scrolls just as far as needed to show all of `widget`, or its top when it is taller than the page.
fn bring_into_view(widget: &gtk4::Widget) {
    let Some(scroller) = widget.ancestor(gtk4::ScrolledWindow::static_type()).and_downcast::<gtk4::ScrolledWindow>() else { return };
    let place = scroller.vadjustment();
    if let Some(at) = widget.compute_bounds(&scroller) {
        let top = place.value() + f64::from(at.y());
        place.clamp_page(top, top + f64::from(at.height()));
    }
}

/// `head` with the arrow at its end, and `texts` under it, `start` px in.
fn folds(page: &str, title: &str, head: gtk4::Box, height: i32, texts: Vec<gtk4::Label>, start: i32) -> Fact {
    let caret = icon("caret-down", 16, "ic");
    head.append(&caret);
    let under = stack(6);
    margins(&under, 0, 24, 14, start);
    let said: Vec<String> = texts.iter().map(|t| t.text().to_string()).collect();
    for text in texts {
        // Several facts have a dot each, as in the page's help; what ends with ":" leads them in.
        if said.len() > 1 && !text.text().ends_with(':') {
            under.append(&dotted(&text));
        } else {
            under.append(&text);
        }
    }
    let revealer = gtk4::Revealer::builder()
        .transition_type(gtk4::RevealerTransitionType::SlideDown)
        .transition_duration(nizho_shell_common::motion::BASE)
        .child(&under)
        .build();
    let line = stack(0);
    line.append(&head);
    line.append(&revealer);
    let key = format!("{page}/{title}");
    let fold = Fold { key: key.clone(), text: said.join(" "), under: revealer, caret };
    Fact { line, height, to: Some((format!("fold:{key}"), clean(title))), run: None, fold: Some(fold) }
}

/// A line of a group that opens in place and shows `texts`. `page` tells lines of the same name apart.
pub fn folded(page: &str, title: &str, texts: &[&str]) -> Fact {
    let head = gtk4::Box::new(Orientation::Horizontal, 16);
    head.set_height_request(44);
    let name = paragraph(title, "t-body");
    name.set_hexpand(true);
    head.append(&name);
    folds(page, title, head, 44, texts.iter().map(|t| under_a_line(t, "t-text")).collect(), 0)
}

/// The same among links: an icon, no lines.
pub fn folded_plain(page: &str, icon_name: &str, title: &str, texts: &[&str], wide: bool) -> Fact {
    let head = gtk4::Box::new(Orientation::Horizontal, 12);
    let space = if wide { 14 } else { 8 };
    margins(&head, space, 0, space, 0);
    let first = icon(icon_name, 18, "ic");
    first.set_valign(Align::Start);
    first.set_margin_top(1);
    head.append(&first);
    let name = paragraph(title, "pg-text");
    name.set_hexpand(true);
    head.append(&name);
    folds(page, title, head, 0, texts.iter().map(|t| under_a_line(t, "pg-help")).collect(), 30)
}

/// The last text a line opens to, for one that names a page: that name can be a link.
pub fn last_folded(fact: &Fact) -> Option<gtk4::Label> {
    let under = fact.fold.as_ref()?.under.child()?;
    let last = under.last_child()?;
    last.clone().downcast().ok().or_else(|| last.last_child().and_downcast())
}

fn under_a_line(text: &str, class: &str) -> gtk4::Label {
    let label = paragraph(text, class);
    label.set_hexpand(true);
    label
}

/// A headed group of lines. The lines themselves are not stops for Tab, except those
/// that open another page; the switches and buttons in them are.
pub fn section(title: &str, facts: Vec<Fact>) -> gtk4::Box {
    explained(title, None, facts)
}

/// The same with a sentence under the heading.
pub fn explained(title: &str, text: Option<&str>, facts: Vec<Fact>) -> gtk4::Box {
    let group = gtk4::Box::new(Orientation::Vertical, 8);
    if !title.is_empty() {
        group.append(&heading(title, "t-head"));
    }
    if let Some(text) = text {
        group.append(&paragraph(text, "t-dim"));
    }
    let list = gtk4::ListBox::builder().selection_mode(gtk4::SelectionMode::None).build();
    list.add_css_class("lines");
    if !title.is_empty() {
        list.update_property(&[Property::Label(title)]);
    }
    let mut runs = Vec::new();
    for (index, fact) in facts.into_iter().enumerate() {
        fact.line.set_height_request(fact.height);
        let row = gtk4::ListBoxRow::builder().activatable(false).selectable(false).focusable(false).child(&fact.line).build();
        if fact.height == SENTENCE {
            row.add_css_class("sentence");
        }
        if let Some((to, spoken)) = fact.to {
            row.set_activatable(true);
            row.set_focusable(true);
            row.add_css_class("go");
            if let Some(fold) = fact.fold {
                runs.push((index as i32, fold.into_row(&row)));
            } else if let Some(run) = fact.run {
                runs.push((index as i32, run));
            } else {
                row.set_action_name(Some("app.show-page"));
                row.set_action_target_value(Some(&to.to_variant()));
            }
            row.update_property(&[Property::Label(&spoken)]);
            row.set_widget_name(&format!("{KEEP}{to}"));
        }
        list.append(&row);
    }
    if !runs.is_empty() {
        list.connect_row_activated(move |_, row| {
            if let Some((_, run)) = runs.iter().find(|r| r.0 == row.index()) {
                run();
            }
        });
    }
    group.append(&list);
    group
}

/// Nothing to list (off, no card, nothing found): a large icon, what is so, and
/// what can be done. The page puts its buttons and lines after this.
pub fn empty(icon_name: &str, title: &str, text: &str) -> gtk4::Box {
    let line = gtk4::Box::new(Orientation::Horizontal, 18);
    line.append(&icon(icon_name, 44, "ic-hi"));
    let words = gtk4::Box::new(Orientation::Vertical, 1);
    words.set_valign(Align::Center);
    words.set_hexpand(true);
    let title = heading(title, "t-name");
    title.set_wrap(true);
    title.set_ellipsize(pango::EllipsizeMode::None);
    words.append(&title);
    words.append(&paragraph(text, "t-dim"));
    line.append(&words);
    line
}

// ── the page rules of 26 December ───────────────────────────────────────────
// What each thing on a page looks like: a setting has lines, a fact a grey name, help is grey
// text with dots, a link has an arrow and no lines, a problem has a sign.

/// A short heading over a group.
pub fn group_title(text: &str) -> gtk4::Label {
    let label = paragraph(text, "pg-h");
    label.set_accessible_role(gtk4::AccessibleRole::Heading);
    label
}

/// Equal columns side by side. A grid, because a box measures its columns wrongly here: it takes the
/// height one needs at its narrowest, so the page scrolls into empty space, or asks for the width
/// of another at a height it does not fit in. GTK warns of both.
pub fn side_by_side(between: i32) -> gtk4::Grid {
    gtk4::Grid::builder().column_homogeneous(true).column_spacing(between).build()
}

/// The space between two groups of a page, and the class a page on a whole screen carries: a heading
/// stands a little further from its group there.
pub fn group_gap(whole: bool) -> i32 {
    if whole { 44 } else { 26 }
}
pub const WHOLE_SCREEN: &str = "pg-whole";

fn stack(spacing: i32) -> gtk4::Box {
    gtk4::Box::new(Orientation::Vertical, spacing)
}

fn headed(title: &str, spacing: i32) -> gtk4::Box {
    let group = stack(spacing);
    if !title.is_empty() {
        group.append(&group_title(title));
    }
    group
}

/// One setting: an icon, what it is, and what belongs to it. `height` is the row without its line.
pub fn setting(icon_name: &str, height: i32, content: &impl IsA<gtk4::Widget>) -> Fact {
    let line = gtk4::Box::new(Orientation::Horizontal, 24);
    line.append(&icon(icon_name, 20, "ic"));
    content.set_hexpand(true);
    content.set_valign(Align::Center);
    line.append(content);
    custom(line, height)
}

/// A setting whose words are only its name, with a control or a value at the right edge.
pub fn named(icon_name: &str, height: i32, name: &str, end: &impl IsA<gtk4::Widget>) -> Fact {
    let content = gtk4::Box::new(Orientation::Horizontal, 16);
    let name = paragraph(name, "pg-name");
    name.set_hexpand(true);
    content.append(&name);
    end.set_valign(Align::Center);
    content.append(end);
    setting(icon_name, height, &content)
}

/// Rows that open something, under one heading, without lines: the look of `links`.
pub fn settings_plain(title: &str, rows: Vec<Fact>) -> gtk4::Box {
    let group = settings(title, rows);
    if let Some(list) = group.last_child() {
        list.set_css_classes(&["pg-go"]);
    }
    group
}

/// Settings under one heading, with lines above and below each.
pub fn settings(title: &str, rows: Vec<Fact>) -> gtk4::Box {
    let group = section(title, rows);
    if let Some(head) = group.first_child().and_downcast::<gtk4::Label>().filter(|_| !title.is_empty()) {
        head.set_css_classes(&["pg-h"]);
        head.set_ellipsize(pango::EllipsizeMode::None);
        head.set_wrap(true);
    }
    if let Some(list) = group.last_child() {
        list.add_css_class("pg-set");
    }
    group
}

/// Facts that can only be read: a grey name and its value beside it, `name_width` px in. A long
/// value stands under its name and takes the whole width.
pub fn facts(title: &str, list: &[(&str, String)], long: &[(&str, String)], name_width: i32, wide: bool) -> gtk4::Box {
    let group = headed(title, 8);
    let gap = if wide { 18 } else { 8 };
    let grid = gtk4::Grid::builder().column_spacing(10).row_spacing(gap).build();
    for (row, (name, value)) in list.iter().enumerate() {
        let name = paragraph(name, "pg-lo");
        name.set_size_request(name_width, -1);
        name.set_valign(Align::Start);
        let value = paragraph(value, "pg-text");
        value.set_hexpand(true);
        grid.attach(&name, 0, row as i32, 1, 1);
        grid.attach(&value, 1, row as i32, 1, 1);
    }
    if !list.is_empty() {
        group.append(&grid);
    }
    for (name, value) in long {
        let pair = stack(0);
        pair.set_margin_top(if wide { 8 } else { 0 });
        pair.append(&paragraph(name, "pg-lo"));
        pair.append(&paragraph(value, "pg-text"));
        group.append(&pair);
    }
    group
}

/// About 62 letters on a line at most, broken where a line is full and not to even the lines out.
fn readable(label: &gtk4::Label) {
    label.set_max_width_chars(62);
    label.set_natural_wrap_mode(gtk4::NaturalWrapMode::None);
    label.set_hexpand(true);
}

fn dotted(words: &gtk4::Label) -> gtk4::Box {
    let line = gtk4::Box::new(Orientation::Horizontal, 9);
    let dot = gtk4::Box::new(Orientation::Vertical, 0);
    dot.add_css_class("pg-dot");
    dot.set_valign(Align::Start);
    dot.set_margin_top(9);
    dot.set_margin_start(1);
    line.append(&dot);
    line.append(words);
    line
}

/// Grey text without lines: a heading, then sentences with a dot each.
pub fn help(title: &str, lines: &[&str]) -> gtk4::Box {
    let group = headed(title, 8);
    let list = stack(6);
    for text in lines {
        let words = paragraph(text, "pg-help");
        readable(&words);
        list.append(&dotted(&words));
    }
    group.append(&list);
    group
}

/// A heading and one paragraph of help.
pub fn note(title: &str, text: &str) -> gtk4::Box {
    let group = headed(title, 8);
    let words = paragraph(text, "pg-help");
    readable(&words);
    group.append(&words);
    group
}

/// A link to another page: icon, name, the page's name under it, an arrow. No lines.
pub fn go(icon_name: &str, name: &str, page: &str, to: &str, wide: bool) -> (gtk4::Box, String, String) {
    let line = gtk4::Box::new(Orientation::Horizontal, 12);
    let space = if wide { 14 } else { 8 };
    margins(&line, space, 0, space, 0);
    let first = icon(icon_name, 18, "ic");
    first.set_valign(Align::Start);
    first.set_margin_top(1);
    line.append(&first);
    let text = stack(1);
    text.set_hexpand(true);
    text.append(&paragraph(name, "pg-text"));
    text.append(&paragraph(page, "pg-sub"));
    line.append(&text);
    let arrow = icon("caret-right", 16, "ic");
    arrow.set_valign(Align::Start);
    arrow.set_margin_top(2);
    line.append(&arrow);
    (line, to.to_string(), clean(&format!("{name}, {page}")))
}

/// Links under one heading; each opens its page.
pub fn links(title: &str, rows: Vec<(gtk4::Box, String, String)>) -> gtk4::Box {
    let group = headed(title, 8);
    let list = gtk4::ListBox::builder().selection_mode(gtk4::SelectionMode::None).build();
    list.add_css_class("pg-go");
    list.update_property(&[Property::Label(title)]);
    for (line, to, spoken) in rows.into_iter().filter(|(_, to, _)| leads_somewhere(to)) {
        let row = gtk4::ListBoxRow::builder().selectable(false).child(&line).build();
        row.set_action_name(Some("app.show-page"));
        row.set_action_target_value(Some(&to.to_variant()));
        row.update_property(&[Property::Label(&spoken)]);
        row.set_widget_name(&format!("{KEEP}{to}"));
        list.append(&row);
    }
    group.append(&list);
    group
}

/// Two columns of text, `at_least` px together; narrower, one under the other.
pub fn pair(left: &impl IsA<gtk4::Widget>, right: &impl IsA<gtk4::Widget>, at_least: i32) -> Columns {
    let scale = nizho_shell_common::theme::text_scale();
    let columns = Columns::new(Rule::pair((f64::from(at_least) * scale) as i32));
    columns.add(left, Place::First);
    columns.add(right, Place::Second);
    columns
}

fn sign(icon_name: &str) -> gtk4::Image {
    let sign = icon(icon_name, 20, "ic-warn");
    sign.set_valign(Align::Start);
    sign
}

fn said(title: &str, text: Option<&str>) -> gtk4::Box {
    let words = stack(2);
    words.set_hexpand(true);
    words.set_valign(Align::Center);
    words.append(&paragraph(title, "pg-bold"));
    if let Some(text) = text {
        let text = paragraph(text, "pg-lo");
        readable(&text);
        words.append(&text);
    }
    words
}

/// Something that did not work, over the settings it concerns: a sign, what, and one next step.
pub fn problem(title: &str, text: Option<&str>) -> gtk4::Box {
    let line = gtk4::Box::new(Orientation::Horizontal, 10);
    line.append(&sign("warning-circle"));
    line.append(&said(title, text));
    line
}

/// A state of the whole page: one strip with its buttons, and the page stays under it.
pub fn strip(icon_name: &str, title: &str, text: &str, buttons: &[&gtk4::Button]) -> gtk4::Box {
    let strip = gtk4::Box::new(Orientation::Horizontal, 12);
    strip.add_css_class("pg-strip");
    strip.append(&sign(icon_name));
    strip.append(&said(title, Some(text).filter(|t| !t.is_empty())));
    for button in buttons {
        button.set_valign(Align::Center);
        strip.append(*button);
    }
    strip
}

// ── focus across a rebuild ──────────────────────────────────────────────────

/// Widgets a page may rebuild under the keyboard carry a name starting with this.
pub const KEEP: &str = "k:";

/// The name of the rebuildable control that has the keyboard, if one inside `within` has it.
pub fn focused_name(within: &impl IsA<gtk4::Widget>) -> Option<String> {
    let mut at = within.as_ref().root()?.focus()?;
    if !at.is_ancestor(within) {
        return None;
    }
    loop {
        if at.widget_name().starts_with(KEEP) {
            return Some(at.widget_name().to_string());
        }
        at = at.parent()?;
    }
}

/// Gives the keyboard back to the control of that name.
pub fn focus_named(within: &gtk4::Widget, name: &str) -> bool {
    if within.widget_name() == name {
        return within.grab_focus();
    }
    let mut child = within.first_child();
    while let Some(widget) = child {
        if focus_named(&widget, name) {
            return true;
        }
        child = widget.next_sibling();
    }
    false
}

/// What went wrong when Settings tried to open another app, if anything did. An app that cannot start,
/// or one that fails within `QUICK_FAIL` of starting, counts; one that runs longer and fails later is
/// that app's own business. (The Privacy row looked dead on a laptop: the app it opened closed at once
/// and Settings showed nothing, 13 Dec.)
pub const QUICK_FAIL: std::time::Duration = std::time::Duration::from_secs(3);

pub fn open_failure(spawned: Result<(), String>, exit_ok: bool, ran_for: std::time::Duration) -> Option<String> {
    match spawned {
        Err(e) => Some(format!("It could not be started: {e}")),
        Ok(()) if !exit_ok && ran_for < QUICK_FAIL => Some("It closed as soon as it started.".into()),
        Ok(()) => None,
    }
}

/// Open another app (`argv[0]` plus its arguments) from a row. If it does not start, or closes with an
/// error at once, say so in a dialog instead of doing nothing. `name` is what the row calls the app.
pub fn open_app(from: &impl gtk4::prelude::IsA<gtk4::Widget>, name: &'static str, argv: &[&str]) {
    open_app_then(from, name, argv, || {});
}

thread_local! {
    /// Pages of Plasma's settings that were started a moment ago: their window is not there yet.
    static STARTING: std::cell::RefCell<std::collections::HashSet<&'static str>> = Default::default();
}

/// Opens one page of Plasma's settings, without the rest of them, in its own window. Every start of kcmshell6 makes
/// another window, so a page that is open comes to the front instead. `name` is what the row calls the page.
pub fn open_page(from: &impl gtk4::prelude::IsA<gtk4::Widget>, name: &'static str, module: &'static str) {
    if !STARTING.with_borrow_mut(|s| s.insert(module)) {
        return; // the second half of a double click
    }
    let anchor: gtk4::Widget = from.clone().upcast();
    gtk4::glib::spawn_future_local(async move {
        if !bring_forward(module).await {
            open_app_then(&anchor, name, &["kcmshell6", module], move || STARTING.with_borrow_mut(|s| { s.remove(module); }));
            gtk4::glib::timeout_future(QUICK_FAIL).await;
        }
        STARTING.with_borrow_mut(|s| s.remove(module));
    });
}

/// Asks KWin for the window of a page and shows it. KDE's search uses the same two calls, and like that search KWin
/// also finds windows that only have the words in their title, such as a browser tab about the page. So KWin is
/// asked for the app of each one. False when none is the page, or when nobody answers.
async fn bring_forward(module: &str) -> bool {
    use gtk4::gio;
    let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else { return false };
    let call = |path: &'static str, interface: &'static str, member: &'static str, args: gtk4::glib::Variant|
        bus.call_future(Some("org.kde.KWin"), path, interface, member, Some(&args), None, gio::DBusCallFlags::NO_AUTO_START, 1000);
    let search = |member, args| call("/WindowsRunner", "org.kde.krunner1", member, args);
    let Ok(found) = search("Match", (module,).to_variant()).await else { return false };
    for id in windows_found(&found) {
        let Ok(info) = call("/KWin", "org.kde.KWin", "getWindowInfo", (&id[2..],).to_variant()).await else { continue };
        if is_page(&info, module) { return search("Run", (id, "").to_variant()).await.is_ok(); }
    }
    false
}

/// The windows among what KWin found. An id is what to do, a line and the window: 0 is "show it".
fn windows_found(found: &gtk4::glib::Variant) -> Vec<String> {
    let list = (found.is_container() && found.n_children() > 0).then(|| found.child_value(0)).filter(|l| l.type_().is_array());
    list.iter().flat_map(|l| l.iter()).filter(|m| m.is_container() && m.n_children() > 0)
        .filter_map(|m| m.child_value(0).get::<String>()).filter(|id| id.starts_with("0_")).collect()
}

/// Whether what KWin says about a window is that page: kcmshell6 gives its window the page as its app. The title does
/// not count.
fn is_page(info: &gtk4::glib::Variant, module: &str) -> bool {
    use gtk4::glib::{Variant, VariantDict, VariantTy};
    let info = (info.is_container() && info.n_children() > 0).then(|| info.child_value(0)).filter(|i| i.is_type(VariantTy::VARDICT));
    let info = VariantDict::new(info.as_ref());
    ["desktopFile", "resourceClass"].iter().any(|key| info.lookup_value(key, None).and_then(|v: Variant| v.get::<String>()).is_some_and(|app| app == module))
}

/// The same, and `closed` runs once the program is gone or did not start.
pub fn open_app_then(from: &impl gtk4::prelude::IsA<gtk4::Widget>, name: &'static str, argv: &[&str], closed: impl FnOnce() + 'static) {
    use libadwaita as adw;
    use adw::prelude::*;
    let program = argv[0].to_string();
    let anchor: gtk4::Widget = from.clone().upcast();
    let os: Vec<&std::ffi::OsStr> = argv.iter().map(std::ffi::OsStr::new).collect();
    let started = std::time::Instant::now();
    let report = move |anchor: &gtk4::Widget, why: String| {
        let win = anchor.root().and_downcast::<gtk4::Window>();
        let d = adw::MessageDialog::new(win.as_ref(), Some(&format!("Couldn't open {name}")), Some(&why));
        d.add_response("ok", "OK");
        d.present();
    };
    match gtk4::gio::Subprocess::newv(&os, gtk4::gio::SubprocessFlags::NONE) {
        Err(e) => {
            if let Some(why) = open_failure(Err(e.message().to_string()), false, started.elapsed()) {
                report(&anchor, why);
            }
            closed();
        }
        Ok(child) => {
            // Waiting also reaps the child, so no zombie is left behind while Settings stays open.
            child.wait_check_async(None::<&gtk4::gio::Cancellable>, move |res| {
                if let Some(why) = open_failure(Ok(()), res.is_ok(), started.elapsed()) {
                    report(&anchor, format!("{why} The system log may say more: journalctl --user -b _COMM={program}"));
                }
                closed();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_read_out_with_everything_it_shows() {
        let mut item = Item::new("k", "wifi-high", "Banyan-5G");
        assert_eq!(item.spoken(), "Banyan-5G");
        item.sub = Some("Connected".into());
        item.icon_says = Some("strong signal");
        item.end = Some("Saved".into());
        item.mark = Some(("lock-simple", "has a password"));
        assert_eq!(item.spoken(), "Banyan-5G, Connected, strong signal, Saved, has a password");
    }

    #[test]
    fn no_link_leads_to_a_page_that_is_not_there() {
        // a name of its own: the others of this program have a battery
        leave_out("Nowhere");
        assert!(!leads_somewhere("Nowhere") && !leads_somewhere("Nowhere/part") && leads_somewhere("Battery"));
    }

    /// Join before there is a password, and the form while it connects.
    #[test]
    fn what_is_switched_off_can_still_be_read() {
        use nizho_shell_common::theme::{contrast, parse_hex, PALETTE_DARK, PALETTE_LIGHT};
        let at: f64 = CSS.split_once("--disabled-opacity: ").and_then(|(_, r)| r.split_once('%'))
            .map_or(0.5, |(n, _)| n.parse::<f64>().expect("a number") / 100.0);
        for palette in [PALETTE_DARK, PALETTE_LIGHT] {
            let colour = |name: &str| {
                let line = palette.lines().find(|l| l.split_whitespace().nth(1) == Some(name)).expect(name);
                parse_hex(line.split_whitespace().nth(2).expect(name).trim_end_matches(';')).expect(name)
            };
            let (ink, ground) = (colour("text_hi"), colour("bg_base"));
            let mix = |a: u8, b: u8| (a as f64 * at + b as f64 * (1.0 - at)).round() as u8;
            let faded = (mix(ink.0, ground.0), mix(ink.1, ground.1), mix(ink.2, ground.2));
            assert!(contrast(faded, ground) >= 4.5, "{:.2}", contrast(faded, ground));
        }
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_space_of_a_line_grows_with_the_text() {
        gtk4::init().expect("a display");
        install_css();
        let settings = gtk4::Settings::default().unwrap();
        let line = |class: &str| {
            let label = gtk4::Label::new(Some("Ag\nAg\nAg\nAg"));
            label.add_css_class(class);
            let window = gtk4::Window::builder().child(&label).build();
            window.present();
            for _ in 0..30 { gtk4::glib::MainContext::default().iteration(false); std::thread::sleep(std::time::Duration::from_millis(2)); }
            let height = label.layout().pixel_size().1;
            window.destroy();
            f64::from(height) / 4.0
        };
        for (class, px) in [("pg-h", 18.0), ("pg-sub", 18.0), ("pg-name", 20.0), ("pg-text", 20.0), ("pg-lo", 20.0), ("pg-bold", 20.0), ("pg-help", 21.0)] {
            settings.set_gtk_font_name(Some("Inter 10"));
            assert_eq!(line(class), px, "{class} at the standard size");
            settings.set_gtk_font_name(Some("Inter 15"));
            let large = line(class);
            assert!((large - px * 1.5).abs() <= 1.0, "{class} at 15 pt: {large}");
        }
    }

    #[test]
    fn only_a_window_is_brought_forward() {
        use gtk4::glib::{variant::ToVariant, VariantDict};
        let found = |ids: &[&str]| (ids.iter().map(|id| (id.to_string(), "Mouse", "", 100u32, 0.8f64, VariantDict::new(None).end())).collect::<Vec<_>>(),).to_variant();
        let none: [&str; 0] = [];
        assert_eq!(windows_found(&found(&["0_{1b2c}"])), ["0_{1b2c}"]);
        assert_eq!(windows_found(&found(&["8_{desk}", "0_{1b2c}", "0_{2}"])), ["0_{1b2c}", "0_{2}"], "8 switches to a desktop");
        assert_eq!(windows_found(&found(&["1_{1b2c}"])), none, "1 closes it");
        for other in [found(&[]), ().to_variant(), "text".to_variant(), ("text",).to_variant(), (vec![7i32],).to_variant()] {
            assert_eq!(windows_found(&other), none, "{other}");
            assert!(!is_page(&other, "kcm_mouse"), "{other}");
        }
    }

    #[test]
    fn a_window_with_the_page_in_its_title_is_not_the_page() {
        use gtk4::glib::{variant::ToVariant, VariantDict};
        let window = |app: &str, class: &str, title: &str| {
            let d = VariantDict::new(None);
            for (key, value) in [("desktopFile", app), ("resourceClass", class), ("resourceName", "kcmshell6"), ("caption", title)] { d.insert(key, value); }
            gtk4::glib::Variant::tuple_from_iter([d.end()])
        };
        assert!(is_page(&window("kcm_mouse", "kcmshell6", "Mouse"), "kcm_mouse"));
        assert!(is_page(&window("", "kcm_mouse", "Mouse"), "kcm_mouse"));
        assert!(!is_page(&window("org.mozilla.firefox", "firefox", "kcm_mouse does not open"), "kcm_mouse"));
        assert!(!is_page(&window("kcm_touchpad", "kcmshell6", "kcm_mouse"), "kcm_mouse"), "another page");
        assert!(!is_page(&gtk4::glib::Variant::tuple_from_iter([VariantDict::new(None).end()]), "kcm_mouse"), "a window that is gone");
        assert!(!is_page(&(7i32,).to_variant(), "kcm_mouse"));
    }

    /// Every row with a stand-in for kcmshell6 that writes down what it was given.
    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_row_starts_kcmshell6_with_its_one_page_and_once_for_a_double_click() {
        use std::os::unix::fs::PermissionsExt;
        gtk4::init().expect("a display");
        let dir = std::env::temp_dir().join(format!("nizho-open-page-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tool, given) = (dir.join("kcmshell6"), dir.join("given"));
        std::fs::write(&tool, format!("#!/bin/sh\necho \"$*\" >> '{}'\nsleep 5\n", given.display())).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("PATH", format!("{}:/usr/bin", dir.display()));
        let window = gtk4::Window::new();
        window.present();
        for module in ["kcm_kscreen", "kcm_kscreen", "kcm_fonts"] {
            open_page(&window, "Display", module);
        }
        let until = std::time::Instant::now() + std::time::Duration::from_millis(2000);
        while std::time::Instant::now() < until {
            gtk4::glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let text = std::fs::read_to_string(&given).unwrap_or_default();
        let mut given: Vec<_> = text.lines().collect();
        given.sort();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(given, ["kcm_fonts", "kcm_kscreen"]);
    }

    #[test]
    fn every_icon_these_pages_name_is_shipped() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/hicolor/scalable/actions");
        for n in ["wifi-high", "wifi-medium", "wifi-low", "lock-simple", "broadcast", "plus", "qr-code", "check", "caret-right",
                  "dots-three", "wifi-slash", "wifi-x", "computer-tower", "device-mobile", "warning-circle", "bluetooth",
                  "speaker-high", "music-note", "arrow-square-out", "person-simple-circle", "book-open", "chat-circle", "heartbeat", "palette", "devices", "hand-swipe-right", "arrows-clockwise", "speaker-x", "caret-up", "microphone-slash", "globe-hemisphere-west", "laptop", "clock-counter-clockwise",
                  "browser", "wall", "app-window", "caret-left", "keyboard", "copy", "eye", "eye-slash", "headphones", "headset", "microphone", "monitor", "shield-check", "caret-down", "hand-swipe-right"] {
            assert!(dir.join(format!("nizho-{n}-symbolic.svg")).is_file(), "{n}");
        }
    }

    #[test]
    fn a_row_read_out_carries_no_control_or_reordering_characters() {
        let mut item = Item::new("k", "wifi-high", "Cafe\n\u{202e}gpj");
        item.sub = Some("a\u{1b}b".into());
        assert_eq!(item.spoken(), "Cafegpj, ab");
    }
}
