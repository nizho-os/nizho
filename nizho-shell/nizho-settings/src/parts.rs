//! The pieces the system pages are drawn with: list rows, the 24 px name, lines of
//! facts and switches, buttons and the empty state. Sizes are those of the approved
//! stills (design-sources/system-apps-22dec). Icons are Phosphor (MIT, see
//! icons/PHOSPHOR-LICENSE.txt); colours are the tokens of nizho-shell-common.

use gtk4::prelude::*;
use gtk4::{accessible::Property, pango, Align, Orientation};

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

/// At the end of a row that opens something.
pub fn chevron() -> gtk4::Image {
    icon("caret-right", 16, "ic")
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
    label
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
}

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
        line.set_height_request(if self.sub.is_some() { 56 } else { 44 });
        line.append(&icon(self.icon, 20, if self.strong { "ic-hi" } else { "ic" }));
        let text = gtk4::Box::new(Orientation::Vertical, 1);
        text.set_valign(Align::Center);
        let name = label(&self.name, "t-body");
        flexible(&name);
        large_text_wraps(&name);
        text.append(&name);
        if let Some(sub) = &self.sub {
            let sub = label(sub, "t-small");
            flexible(&sub);
            large_text_wraps(&sub);
            text.append(&sub);
        }
        line.append(&text);
        if let Some(end) = &self.end {
            line.append(&label(end, "t-small"));
            // A short word must not be cut to "…" by a long name beside it.
            if let Some(word) = line.last_child().and_downcast::<gtk4::Label>() {
                word.set_ellipsize(pango::EllipsizeMode::None);
            }
        }
        if let Some((mark, _)) = self.mark {
            line.append(&icon(mark, 16, if mark == "warning-circle" { "ic-warn" } else { "ic" }));
        }
        let row = gtk4::ListBoxRow::new();
        row.set_child(Some(&line));
        row.set_widget_name(&self.key);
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
    text.append(&under);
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
}

impl Fact {
    /// The same line with an icon before it, in step with the lines `link` makes.
    pub fn with_icon(self, name: &str) -> Fact {
        self.line.set_spacing(16);
        self.line.prepend(&icon(name, 20, "ic"));
        self
    }
}

/// A line the page lays out itself (a slider under its name).
pub fn custom(line: gtk4::Box, height: i32) -> Fact {
    Fact { line, height, to: None, run: None }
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
    Fact { line, height: SENTENCE, to: None, run: None }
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
    Fact { line, height: if sub.is_some() { 56 } else { 44 }, to: None, run: None }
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
    Fact { line, height: if sub.is_some() { 56 } else { 44 }, to: None, run: None }
}

/// A line that opens another page of Settings (`to`, see address.rs), with what that page
/// would say first at its end. `sub` is the caller's own label, so that it can be kept current.
pub fn link(icon_name: Option<&str>, name: &str, sub: Option<&gtk4::Label>, value: &str, to: &str) -> Fact {
    let end = gtk4::Box::new(Orientation::Horizontal, 12);
    end.set_valign(Align::Center);
    if !value.is_empty() {
        let value = label(value, "t-dim");
        value.set_ellipsize(pango::EllipsizeMode::None);
        end.append(&value);
    }
    end.append(&chevron());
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
    Fact { line, height: if sub.is_some() { 56 } else { 44 }, to: Some((to.into(), spoken)), run: None }
}

/// The same line for something outside Settings: `run` opens it, `value` says what that is.
pub fn opens(name: &str, value: &str, run: impl Fn() + 'static) -> Fact {
    Fact { run: Some(Box::new(run)), ..link(None, name, None, value, name) }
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
            if let Some(run) = fact.run {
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
    fn every_icon_these_pages_name_is_shipped() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/hicolor/scalable/actions");
        for n in ["wifi-high", "wifi-medium", "wifi-low", "lock-simple", "broadcast", "plus", "qr-code", "check", "caret-right",
                  "dots-three", "wifi-slash", "wifi-x", "computer-tower", "device-mobile", "warning-circle", "bluetooth",
                  "speaker-high", "arrows-clockwise", "speaker-x", "globe-hemisphere-west", "laptop", "clock-counter-clockwise",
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
