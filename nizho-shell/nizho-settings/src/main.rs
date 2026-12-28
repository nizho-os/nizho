use gtk4::glib;
use gtk4::prelude::*;
use nizho_shell_common::gestures;
use nizho_update::status::{next_step, NextStep};
use libadwaita as adw;
use adw::prelude::*;
use std::process::Command;
use wallpaper_now::Now;

mod activity;
mod address;
mod app_update;
mod backup;
mod bluetooth;
mod chart;
mod columns;
mod battery;
mod desktop;
mod battery_saver;
mod devices;
mod devtools;
mod dock;
mod general;
mod health;
mod help;
mod home;
mod lock_row;
mod meeting;
mod more;
mod netlist;
mod ondemand;
mod parts;
mod permissions;
mod phone;
mod privacy;
mod restore_browser;
mod screen_rate;
mod share;
mod shell;
mod sign_in;
mod sound;
mod split;
mod sun_place;
mod touchpad;
mod typing;
mod wallpaper_now;
mod wifi;
#[cfg(test)]
#[path = "../examples/fake/mod.rs"]
mod fake;
#[cfg(test)]
#[path = "../examples/fake/net.rs"]
mod fake_net;

const APP_ID: &str = "org.nizho.settings";

/// One sidebar row: its page name, Phosphor icon (installed as nizho-*-symbolic), search keywords and
/// whether it opens a new group (a 14 px gap above it). Groups: network and devices; look, privacy,
/// backup; the rest.
struct Page {
    name: &'static str,
    icon: &'static str,
    keywords: &'static str,
    group_start: bool,
}

const PAGES: &[Page] = &[
    Page { name: "Wi-Fi", icon: "nizho-wifi-high-symbolic", keywords: "wifi wi-fi wireless network internet vpn ethernet connection cable lan share qr code home address hidden password", group_start: false },
    Page { name: "Bluetooth", icon: "nizho-bluetooth-symbolic", keywords: "bluetooth pair pairing headphones headset earbuds speaker controller", group_start: false },
    Page { name: "Sound", icon: "nizho-speaker-high-symbolic", keywords: "sound audio volume speaker speakers headphones headset microphone mic mute output input music loud test", group_start: false },
    Page { name: "Devices", icon: "nizho-devices-symbolic", keywords: "display screen monitor keyboard typing layout language tamil hindi indian தமிழ் हिन्दी हिंदी input resolution scale refresh gestures swipe fingers printer printers mouse touchpad pointer scroll scrolling natural speed tap tapping click phone kde connect link", group_start: false },
    Page { name: "Appearance", icon: "nizho-palette-symbolic", keywords: "look light dark accent colour color wallpaper theme motion night background picture photo ribbon animations evening warm dock", group_start: true },
    Page { name: "Desktop", icon: "nizho-squares-four-symbolic", keywords: "camera microphone dots tray wheel format helpers show stuck browsers top bar convert edit programs notices crest playing", group_start: false },
    Page { name: "Privacy", icon: "nizho-shield-check-symbolic", keywords: "dashboard permissions apps security tracking dns lookups firewall mac hostname ipv6 sandbox activity log browser firefox hardware flatpak", group_start: false },
    Page { name: "Backup", icon: "nizho-hard-drives-symbolic", keywords: "restore files recovery copy drive external usb key schedule", group_start: false },
    Page { name: "Meeting mode", icon: meeting::ICON, keywords: "meeting call focus do not disturb dnd notifications presentation screen sleep idle quiet", group_start: false },
    Page { name: "Updates", icon: "nizho-arrows-clockwise-symbolic", keywords: "update upgrade version rollback automatic restart previous", group_start: true },
    Page { name: "Battery", icon: "nizho-battery-high-symbolic", keywords: "charge charging limit laptop power saver charger", group_start: false },
    Page { name: "General", icon: "nizho-gear-six-symbolic", keywords: "login lock screen computer name about sign-in time zone date clock language region format user users account password default apps browser sleep lid power suspend help report problem bug issue support docs health memory temperature processor cpu", group_start: false },
    Page { name: "Developer tools", icon: "nizho-code-symbolic", keywords: "terminal git vara code commit developer vscode vs python node java rust go containers toolbox hub email", group_start: false },
    Page { name: "Advanced", icon: "nizho-sliders-horizontal-symbolic", keywords: "ssh remote login keys system image bootc logs tpm troubleshooting", group_start: false },
];

/// Does a (lower-case, trimmed) search match this page? Every word of it has to be in the page's name
/// or in one of its keywords, so "time zone" and "default apps" find their page. One or two letters
/// count only at the start of a keyword, or "wi" would find "swipe". Empty matches all.
fn page_matches(page: &Page, query: &str) -> bool {
    let name = page.name.to_lowercase();
    name.contains(query)
        || query.split_whitespace().all(|w| name.contains(w) || page.keywords.split_whitespace().any(|k| k.starts_with(w) || (w.chars().count() > 2 && k.contains(w))))
}

/// The line shown under the search box when no page matches.
fn nothing_found() -> gtk4::Label {
    let label = gtk4::Label::builder().label("Nothing found").xalign(0.0).margin_start(22).margin_end(12).visible(false)
        .accessible_role(gtk4::AccessibleRole::Status).build();
    label.add_css_class("nizho-sub");
    label
}

fn say_nothing_found(label: &gtk4::Label, pages: &[&Page], query: &str) {
    label.set_visible(!pages.iter().any(|p| page_matches(p, query)));
}

/// The stack the pages live in. Each page keeps its own height: with GTK's default every page is as
/// tall as the tallest one, and a short page could be scrolled down into nothing.
fn page_stack() -> gtk4::Stack {
    let stack = gtk4::Stack::new();
    stack.set_vhomogeneous(false);
    stack
}

/// Shows one page from its top and names it for a screen reader. All pages share one scroller: the
/// place reached on the last page used to stay, so a shorter page opened on its empty lower part.
fn show_page_from_top(stack: &gtk4::Stack, scroll: &gtk4::ScrolledWindow, title: &gtk4::Label, name: &str) {
    stack.set_visible_child_name(name);
    title.set_text(name);
    scroll.vadjustment().set_value(0.0);
    scroll.update_property(&[gtk4::accessible::Property::Label(name)]);
}

/// The address asked for at launch: `--page NAME` (or `--page=NAME`), else NIZHO_SETTINGS_PAGE, else
/// what the name the program was started by stands for.
fn requested_page(args: &[String], env: Option<String>) -> Option<String> {
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        if a == "--page" { return it.next().cloned(); }
        if let Some(v) = a.strip_prefix("--page=") { return Some(v.to_string()); }
    }
    env.filter(|v| !v.is_empty())
        .or_else(|| args.first().and_then(|a| address::of_old_name(a)).map(str::to_string))
}

static START_PAGE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let want = requested_page(&args, std::env::var("NIZHO_SETTINGS_PAGE").ok());
    let app = adw::Application::builder().application_id(APP_ID).build();
    // Settings may already be open: the page is then handed to that copy as the "show-page" action,
    // because only the launching process sees our arguments and environment (the quick settings'
    // Internet link did nothing while Settings was open).
    if let Some(page) = &want {
        if app.register(None::<&gtk4::gio::Cancellable>).is_ok() && app.is_remote() {
            app.activate_action("show-page", Some(&page.to_variant()));
            app.activate();
            // We leave at once, so make sure both messages are out first.
            if let Some(bus) = app.dbus_connection() { let _ = bus.flush_sync(None::<&gtk4::gio::Cancellable>); }
            return;
        }
    }
    let _ = START_PAGE.set(want);
    nizho_shell_common::app::activate_once(&app, build_ui);
    // Our own options are read above; GApplication would refuse `--page` as unknown.
    std::process::exit(app.run_with_args(&args[..1]).value());
}

fn build_ui(app: &adw::Application) {
    // Follow the desktop look (Light/Dark) instead of forcing dark.
    nizho_shell_common::theme::follow_look();

    // Preview only: NIZHO_ICON_PATH is an extra icon search path, NIZHO_SETTINGS_SIZE=WxH the window size.
    if let (Ok(p), Some(display)) = (std::env::var("NIZHO_ICON_PATH"), gtk4::gdk::Display::default()) {
        gtk4::IconTheme::for_display(&display).add_search_path(p);
    }
    let (w, h) = std::env::var("NIZHO_SETTINGS_SIZE").ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1096, 620));
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Settings")
        .default_width(w)
        .default_height(h)
        // Breakpoints need a smallest size to fold down to.
        .width_request(360)
        .height_request(300)
        .build();

    let provider = gtk4::CssProvider::new();
    provider.load_from_data(&nizho_shell_common::theme::sizes_follow_font("
    .section-title { font-size: 13px; font-weight: 700; color: @text_lo; }
    .status-ok     { color: @ok; font-size: 12px; font-weight: 600; }
    .status-warn   { color: @warn; font-size: 12px; font-weight: 600; }
    /* Full accent ring on these two: libadwaita's half strength one was 2.0:1 on the grey button in Light. */
    #nizho-typing > button:focus-visible, #nizho-screen-rate:focus-visible { outline-color: @accent_color; }
    .kbd           { font-family: 'JetBrains Mono', monospace; font-size: 11px; color: @text_lo; }
    /* Row captions at 4.5:1 or better: Adwaita's dimmed subtitles measured 4.17:1 on white. */
    row .subtitle { opacity: 0.8; }
    /* Segmented choices (Light/Dark, accent): the selected one is a raised neutral surface with a hairline,
       on a sunken track. The accent is kept for small marks, not for fills like this. */
    .linked > button { background-color: @bg_sunken; color: @text_lo; border: 1px solid @border_ui; box-shadow: none; }
    .linked > button:checked { background-color: @seg_on; color: @text_hi; border-color: @border_emph; }
    /* Wallpaper pictures: a hairline ring on hover, a firmer one on the chosen one. */
    .wp-tile { padding: 4px; background: none; box-shadow: none; font-weight: normal; }
    .wp-tile .wp-frame { border-radius: 8px; padding: 2px; border: 2px solid transparent; }
    .wp-tile:hover .wp-frame { border-color: @border_ui; }
    .wp-tile.chosen .wp-frame { border-color: @border_emph; }
    .wp-pic { border-radius: 6px; background: @bg_sunken; }
    /* Sidebar (Quiet): its own surface, small neutral rows; the accent appears only as a 3x16 bar on the selected row. */
    .nizho-sidebar { background-color: @bg_side; border-right: 1px solid @border_sub; }
    .nizho-side-title { font-size: 13px; font-weight: 600; color: @text_hi; }
    entry.nizho-search { background-color: @bg_field; background-image: none; border: none; box-shadow: none; border-radius: 9px;
        min-height: 34px; padding: 0 10px; color: @text_hi; font-size: 13.5px; }
    entry.nizho-search > image { color: @text_muted; -gtk-icon-size: 16px; margin-right: 8px; }
    entry.nizho-search > text > placeholder { color: @text_muted; opacity: 1; }
    list.nizho-nav { background: transparent; }
    list.nizho-nav > row { min-height: 32px; padding: 0; margin: 0; border-radius: 8px; background: transparent; }
    list.nizho-nav > row.group-start { margin-top: 12px; }
    list.nizho-nav.searching > row.group-start { margin-top: 0; }
    list.nizho-nav > row:hover { background-color: @row_hover; }
    list.nizho-nav > row:selected { background-color: @row_sel; }
    list.nizho-nav > row:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; }
    list.nizho-nav .side-label { font-size: 14px; color: @text_hi; opacity: 0.92; }
    list.nizho-nav > row:selected .side-label { opacity: 1; font-weight: 500; }
    list.nizho-nav .side-icon { color: @text_lo; }
    list.nizho-nav > row:selected .side-icon { color: @text_hi; }
    list.nizho-nav .side-bar { min-width: 3px; min-height: 16px; border-radius: 2px; background: transparent; }
    list.nizho-nav > row:selected .side-bar { background-color: @accent; }
    list.nizho-nav .side-dot { min-width: 8px; min-height: 8px; border-radius: 4px; background: @warn; }
    .backup-status { padding: 20px 24px; border-radius: 16px; }
    .backup-status-title { font-size: 20px; font-weight: 600; }
    .backup-status-icon { padding: 12px; border-radius: 12px; background-color: @bg_sunken; color: @text_lo; }
    "));
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("display"),
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    parts::install_css();

    // The content side keeps a quiet header: window buttons only. "Settings" and the search live in the sidebar.
    let (hb, page_title) = split::title_bar("Settings");

    // Sidebar navigation
    let nav = adw::NavigationSplitView::new();
    nav.set_min_sidebar_width(220.0);
    nav.set_max_sidebar_width(240.0);
    // 220 px up to a 1466 px window, 240 px from 1600.
    nav.set_sidebar_width_fraction(0.15);

    let sidebar_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    sidebar_box.add_css_class("nizho-sidebar");
    sidebar_box.set_margin_top(0);

    let side_title = gtk4::Label::new(Some("Settings"));
    side_title.add_css_class("nizho-side-title");
    side_title.set_xalign(0.0);
    side_title.set_margin_top(14);
    side_title.set_height_request(28);   // the title row is 28 px tall, text centred
    side_title.set_valign(gtk4::Align::Center);
    side_title.set_margin_start(20);
    side_title.set_margin_end(12);
    let title_handle = gtk4::WindowHandle::new();   // the sidebar has no header bar to drag the window by
    // Folded, the sidebar is the whole window, so it carries the window buttons then.
    let title_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    side_title.set_hexpand(true);
    title_row.append(&side_title);
    let controls = gtk4::WindowControls::new(gtk4::PackType::End);
    controls.set_margin_top(8);
    controls.set_margin_end(8);
    controls.set_visible(false);
    nav.bind_property("collapsed", &controls, "visible").sync_create().build();
    title_row.append(&controls);
    title_handle.set_child(Some(&title_row));
    sidebar_box.append(&title_handle);

    let search = gtk4::Entry::new();
    search.add_css_class("nizho-search");
    search.set_placeholder_text(Some("Search settings"));
    search.set_primary_icon_name(Some("nizho-magnifying-glass-symbolic"));
    search.set_primary_icon_activatable(false);
    search.set_primary_icon_sensitive(false);
    search.set_margin_top(10);
    search.set_margin_bottom(16);
    search.set_margin_start(12);
    search.set_margin_end(12);
    sidebar_box.append(&search);
    let nothing = nothing_found();
    sidebar_box.append(&nothing);

    let sidebar_list = gtk4::ListBox::new();
    sidebar_list.set_selection_mode(gtk4::SelectionMode::Single);
    sidebar_list.add_css_class("nizho-nav");
    nizho_shell_common::a11y::one_tab_stop(&sidebar_list);
    sidebar_list.set_margin_start(12);
    sidebar_list.set_margin_end(12);

    // The Battery page is listed only when UPower reports a laptop battery.
    // Listed from sysfs so the window opens at once even when UPower is not running.
    let battery = battery::sysfs_has_battery(std::path::Path::new("/sys/class/power_supply"));
    let pages: std::rc::Rc<Vec<&'static Page>> = std::rc::Rc::new(
        PAGES.iter().filter(|p| p.name != "Battery" || battery).collect());
    let privacy_dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    privacy_dot.add_css_class("side-dot");
    privacy_dot.set_visible(false);
    let mut privacy_row = None;
    for page in pages.iter() {
        let row = gtk4::ListBoxRow::new();
        row.add_css_class("nizho-nav-row");
        if page.group_start { row.add_css_class("group-start"); }
        let overlay = gtk4::Overlay::new();
        let inner = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        inner.set_margin_start(10);
        inner.set_margin_end(10);
        let img = gtk4::Image::from_icon_name(page.icon);
        img.add_css_class("side-icon");
        img.set_pixel_size(18);
        let lbl = gtk4::Label::new(Some(page.name));
        lbl.add_css_class("side-label");
        lbl.set_halign(gtk4::Align::Start);
        inner.append(&img);
        inner.append(&lbl);
        overlay.set_child(Some(&inner));
        // The one place the accent shows in the sidebar: a small bar on the selected row.
        let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        bar.add_css_class("side-bar");
        bar.set_halign(gtk4::Align::Start);
        bar.set_valign(gtk4::Align::Center);
        bar.set_can_target(false);
        overlay.add_overlay(&bar);
        if page.name == "Privacy" {
            // Shown while a privacy setting needs attention.
            privacy_dot.set_halign(gtk4::Align::End);
            privacy_dot.set_valign(gtk4::Align::Center);
            privacy_dot.set_margin_end(10);
            privacy_dot.set_can_target(false);
            overlay.add_overlay(&privacy_dot);
            privacy_row = Some(row.clone());
        }
        row.set_child(Some(&overlay));
        sidebar_list.append(&row);
    }

    // Search: filter the rows by name and keywords.
    let query = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    {
        let (query, pages) = (query.clone(), pages.clone());
        sidebar_list.set_filter_func(move |row| page_matches(pages[row.index() as usize], &query.borrow()));
    }
    {
        let (query, list, pages, nothing) = (query.clone(), sidebar_list.clone(), pages.clone(), nothing.clone());
        search.connect_changed(move |e| {
            *query.borrow_mut() = e.text().trim().to_lowercase();
            if query.borrow().is_empty() { list.remove_css_class("searching") } else { list.add_css_class("searching") }
            list.invalidate_filter();
            say_nothing_found(&nothing, &pages, &query.borrow());
        });
    }
    {
        // Escape clears the search; Enter opens the row when exactly one is left.
        let key = gtk4::EventControllerKey::new();
        let e = search.clone();
        key.connect_key_pressed(move |_, k, _, _| {
            if k == gtk4::gdk::Key::Escape && !e.text().is_empty() { e.set_text(""); glib::Propagation::Stop }
            else { glib::Propagation::Proceed }
        });
        search.add_controller(key);
        let (query, list, pages) = (query.clone(), sidebar_list.clone(), pages.clone());
        search.connect_activate(move |_| {
            let hits: Vec<usize> = (0..pages.len()).filter(|i| page_matches(pages[*i], &query.borrow())).collect();
            if let [only] = hits[..] { list.select_row(list.row_at_index(only as i32).as_ref()); }
        });
    }
    let sidebar_scroll = gtk4::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&sidebar_list)
        .build();
    sidebar_box.append(&sidebar_scroll);

    let stack = page_stack();
    if battery { stack.add_named(&page_battery(), Some("Battery")); }
    stack.add_named(&page_general(),         Some("General"));
    stack.add_named(&page_appearance(&window), Some("Appearance"));
    stack.add_named(&page_desktop(),    Some("Desktop"));
    stack.add_named(&page_devices(&window), Some("Devices"));
    stack.add_named(&page_updates(),    Some("Updates"));
    stack.add_named(&page_backup(&window), Some("Backup"));
    stack.add_named(&meeting::page(),   Some("Meeting mode"));
    stack.add_named(&page_developer(),  Some("Developer tools"));
    stack.add_named(&page_advanced(&window), Some("Advanced"));

    let content_scroll = gtk4::ScrolledWindow::builder()
        .vexpand(true)
        .hexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&stack)
        .build();

    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_top_bar(&hb);
    content_toolbar.set_content(Some(&content_scroll));

    // Health and Share have no sidebar row: their back buttons select the page they stand in.
    let back = {
        let app = app.downgrade();
        move |page: &str| {
            if let Some(app) = app.upgrade() {
                app.activate_action("show-page", Some(&page.to_variant()));
            }
        }
    };
    let shell = shell::Shell::new(&content_toolbar, shell::Backends::system(), back);
    let to_bluetooth = app.downgrade();
    shell.sound.on_open_bluetooth(move || {
        if let Some(app) = to_bluetooth.upgrade() {
            app.activate_action("show-page", Some(&"Bluetooth".to_variant()));
        }
    });

    let sidebar_page = adw::NavigationPage::new(&sidebar_box, "Settings");
    let content_page = adw::NavigationPage::new(shell.widget(), "Settings");
    nav.set_sidebar(Some(&sidebar_page));
    nav.set_content(Some(&content_page));
    window.set_content(Some(&nav));

    // Below 900 px the sidebar and the page are one column each; below 600 px the pages with a list
    // of their own fold too.
    let folded = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 899px").expect("condition"));
    folded.add_setter(&nav, "collapsed", Some(&true.to_value()));
    // The Wi-Fi panel is a page of its own as soon as the sidebar folds.
    folded.add_setter(shell.wifi.panel_view(), "collapsed", Some(&true.to_value()));
    window.add_breakpoint(folded);
    let narrowest = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 599px").expect("condition"));
    narrowest.add_setter(&nav, "collapsed", Some(&true.to_value()));
    // Pages that lay out their lines in another way there look for this.
    for narrow in [true, false] {
        let window = window.downgrade();
        let mark = move |_: &adw::Breakpoint| if let Some(w) = window.upgrade() { if narrow { w.add_css_class("narrow") } else { w.remove_css_class("narrow") } };
        if narrow { narrowest.connect_apply(mark); } else { narrowest.connect_unapply(mark); }
    }
    narrowest.add_setter(shell.wifi.panel_view(), "collapsed", Some(&true.to_value()));
    narrowest.add_setter(shell.bluetooth.split().widget(), "collapsed", Some(&true.to_value()));
    narrowest.add_setter(shell.sound.split().widget(), "collapsed", Some(&true.to_value()));
    narrowest.add_setter(shell.privacy.widget(), "collapsed", Some(&true.to_value()));
    if let Some(card) = backup_card(stack.upcast_ref()) {
        narrowest.add_setter(&card, "orientation", Some(&gtk4::Orientation::Vertical.to_value()));
    }
    window.add_breakpoint(narrowest);
    window.add_breakpoint(columns::wide_breakpoint(&window));

    // Shows one sidebar page on the right.
    let show = {
        let (stack, scroll, shell, window) = (stack.clone(), content_scroll.clone(), shell.clone(), window.clone());
        std::rc::Rc::new(move |name: &str, row: &gtk4::ListBoxRow| {
            // A control on the page that is about to go (a page opened from the quick settings while
            // another was in use) would take the keyboard focus with it: put it on the page's row.
            let leaving = if shell::WHOLE.contains(&name) {
                shell.widget().visible_child_name().is_some_and(|shown| shown != name)
            } else {
                shell.widget().visible_child_name().is_some_and(|shown| shown != "page")
                    || stack.visible_child_name().is_some_and(|shown| shown != name)
            };
            if leaving && gtk4::prelude::GtkWindowExt::focus(&window).is_some_and(|f| f.is_ancestor(shell.widget())) {
                row.grab_focus();
            }
            if !shell::WHOLE.contains(&name) {
                show_page_from_top(&stack, &scroll, &page_title, name);
            }
            shell.show(name);
        })
    };

    // Wire sidebar selection → page
    let (pages_sel, show_sel) = (pages.clone(), show.clone());
    sidebar_list.connect_row_selected(move |_, row| {
        if let Some(row) = row {
            let name = pages_sel.get(row.index() as usize).map(|p| p.name).unwrap_or("General");
            show_sel(name, row);
        }
    });
    // A click or Enter also moves there when folded, and goes back from Health or Share.
    let (pages_sel, show_sel, nav_sel) = (pages.clone(), show.clone(), nav.clone());
    sidebar_list.connect_row_activated(move |_, row| {
        let name = pages_sel.get(row.index() as usize).map(|p| p.name).unwrap_or("General");
        show_sel(name, row);
        nav_sel.set_show_content(true);
    });

    // Opens an address (see address.rs); false when this computer has no such page.
    let open_address = {
        let (list, pages, search, shell, nav) = (sidebar_list.clone(), pages.clone(), search.clone(), shell.clone(), nav.clone());
        std::rc::Rc::new(move |want: &str| {
            let (page, part) = address::resolve(want);
            let Some(i) = pages.iter().position(|p| p.name == page) else { return false };
            // A search hides rows; clear it so the row exists to be selected.
            search.set_text("");
            let Some(row) = list.row_at_index(i as i32) else { return false };
            list.select_row(Some(&row));
            show(page, &row);
            shell.open(part);
            nav.set_show_content(true);
            true
        })
    };

    // Open on the address asked for (--page, NIZHO_SETTINGS_PAGE or an old program name), else the
    // first row. A later launch that names one reaches this window through "show-page".
    let asked = START_PAGE.get().cloned().flatten();
    if !asked.as_deref().is_some_and(|want| open_address(want)) {
        sidebar_list.select_row(sidebar_list.row_at_index(0).as_ref());
    }
    let start = sidebar_list.selected_row().map_or(0, |r| r.index() as usize);
    let show_page = gtk4::gio::SimpleAction::new("show-page", Some(glib::VariantTy::STRING));
    {
        let (open_address, window) = (open_address.clone(), window.clone());
        show_page.connect_activate(move |_, param| {
            let Some(want) = param.and_then(|p| p.get::<String>()) else { return };
            if open_address(&want) {
                window.present();
            }
        });
    }
    app.add_action(&show_page);

    // The dot on Privacy reads the service itself, so it is right before the page is opened.
    if let Some(row) = privacy_row {
        watch_privacy(&privacy_dot, &row);
    }

    // Start on the list, not in the search box (a focused entry would show its ring on every open).
    sidebar_list.grab_focus();

    // Preview hooks for design review (like the setup's): a typed search, a focused row, a window size.
    if let Ok(q) = std::env::var("NIZHO_SETTINGS_SEARCH") { search.set_text(&q); }
    if std::env::var("NIZHO_SETTINGS_FOCUS").is_ok() {
        let (w, list) = (window.clone(), sidebar_list.clone());
        glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
            w.set_focus_visible(true);
            if let Some(r) = list.row_at_index(start as i32 + 1) { r.grab_focus(); }
        });
    }

    // Esc closes
    let ctl = gtk4::EventControllerKey::new();
    let w = window.clone();
    ctl.connect_key_pressed(move |_, key, _, _| {
        // Esc in a text box belongs to the box, not to the window.
        let typing = gtk4::prelude::GtkWindowExt::focus(&w)
            .map(|f| f.dynamic_cast_ref::<gtk4::Editable>().is_some())
            .unwrap_or(false);
        if key == gtk4::gdk::Key::Escape && !typing { w.close(); glib::Propagation::Stop }
        else { glib::Propagation::Proceed }
    });
    window.add_controller(ctl);

    window.present();
    if std::env::var("NIZHO_REPORT_PREVIEW").is_ok() {
        report_window(Some(window.upcast_ref()));
    } else if std::env::var("NIZHO_RESTORE_PREVIEW").is_ok() {
        // Preview only: open the "Get a file back" window; it takes the shot and the probe itself.
        restore_browser::open(&window, |_| {});
    } else {
        nizho_shell_common::theme::preview_shot(&window);
        nizho_shell_common::theme::layout_probe(&window);
    }
}

// ── Pages ───────────────────────────────────────────────────────────────────

/// The status card on the Backup page.
fn backup_card(within: &gtk4::Widget) -> Option<gtk4::Widget> {
    if within.has_css_class("backup-status") {
        return Some(within.clone());
    }
    let mut child = within.first_child();
    while let Some(c) = child {
        if let Some(found) = backup_card(&c) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

/// Marks the Privacy row while a privacy setting needs attention.
fn watch_privacy(dot: &gtk4::Box, row: &gtk4::ListBoxRow) {
    let (to, from) = std::sync::mpsc::channel();
    privacy::Backend::watch(&privacy::System, to);
    let (dot, row) = (dot.clone(), row.clone());
    let mut known = privacy::Known::default();
    glib::timeout_add_seconds_local(1, move || {
        while let Ok(update) = from.try_recv() {
            if let nizho_dashboard::state::StateUpdate::Full(state) = update {
                known.state = Some(*state);
            }
        }
        let attention = privacy::attention(&known, nizho_dashboard::checks::now_secs());
        dot.set_visible(attention);
        let name = if attention { "Privacy, needs attention" } else { "Privacy" };
        row.update_property(&[gtk4::accessible::Property::Label(name)]);
        glib::ControlFlow::Continue
    });
}

fn page_general() -> gtk4::Widget {
    let b = page_box("Language, accounts, power, signing in, help and this computer.");

    let group = adw::PreferencesGroup::new();
    group.set_title("Login");

    let al_row = adw::ActionRow::new();
    al_row.set_title("Login screen");
    al_row.set_subtitle("Opens Plasma's login screen settings. Changing them asks for an administrator password.");
    al_row.set_activatable(true);
    al_row.add_suffix(&parts::chevron());
    al_row.connect_activated(|r| open_app(r, "login screen settings", &["systemsettings", "kcm_sddm"]));
    group.add(&al_row);
    let lock_row = adw::ActionRow::new();
    lock_row.set_title("Screen locking");
    lock_row.set_subtitle("Opens Plasma's screen locking settings");
    lock_row.set_activatable(true);
    lock_row.add_suffix(&parts::chevron());
    lock_row.connect_activated(|r| open_app(r, "screen locking settings", &["systemsettings", "kcm_screenlocker"]));
    group.add(&lock_row);

    let about_group = adw::PreferencesGroup::new();
    about_group.set_title("About");

    let health_row = adw::ActionRow::new();
    health_row.set_title("Health");
    health_row.set_subtitle("Processor, memory and temperature, as the health service last sampled them.");
    health_row.set_activatable(true);
    health_row.add_suffix(&parts::chevron());
    health_row.set_action_name(Some("app.show-page"));
    health_row.set_action_target_value(Some(&"General/health".to_variant()));
    about_group.add(&health_row);

    let ver = std::fs::read_to_string("/usr/lib/nizho-release")
        .unwrap_or_else(|_| "0.1".into());
    // The release name, and the image build the dashboard and Updates show, so the two never seem to disagree.
    let build = nizho_update::status::read_published().ok().and_then(|s| s.installed.version);
    let version = match build {
        Some(b) => format!("{} · build {}", ver.trim(), b.trim()),
        None => ver.trim().to_string(),
    };
    let hostname = Command::new("hostname").output()
        .ok().and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_else(|| "nizho".into());
    about_group.add(&fact_row("Nizho version", &version));
    about_group.add(&fact_row("Computer name", hostname.trim()));
    for (name, value) in more::hardware() {
        about_group.add(&fact_row(name, &value));
    }

    let dirs = devices::plugin_dirs(std::env::var("QT_PLUGIN_PATH").ok().as_deref());
    let language = plasma_group("Language and time", general::LANGUAGE_AND_TIME, &dirs);
    b.append(&language);
    b.append(&plasma_group("Accounts and apps", general::ACCOUNTS_AND_APPS, &dirs));
    b.append(&sign_in::group());
    b.append(&plasma_group("Power", general::POWER, &dirs));
    b.append(&group);
    b.append(&help_group());
    b.append(&about_group);
    b.upcast()
}

/// A short fact among other rows: the name left, the value right, as `parts::fact` has it.
fn fact_row(name: &str, value: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(name);
    let end = parts::paragraph(value, "t-dim");
    end.set_xalign(1.0);
    end.set_justify(gtk4::Justification::Right);
    // Kept whole up to a length, so that the name beside it does not squeeze it into two lines.
    let whole = (value.chars().count() as i32 + 2).min(34);
    end.set_width_chars(whole);
    end.set_max_width_chars(whole);
    row.add_suffix(&end);
    row
}

/// A row that opens one Plasma settings page.
fn plasma_row(d: &'static devices::Device) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(d.title);
    row.set_subtitle(d.subtitle);
    if !d.icon.is_empty() {
        row.add_prefix(&parts::icon(d.icon, 20, "ic"));
    }
    row.add_suffix(&parts::chevron());
    row.set_activatable(true);
    let module = d.module;
    row.connect_activated(move |_| { let _ = Command::new("systemsettings").arg(module).spawn(); });
    row
}

/// A titled group of those rows, only the ones whose Plasma page is installed.
fn plasma_group(title: &str, rows: &'static [devices::Device], dirs: &[std::path::PathBuf]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title(title);
    for d in devices::available(rows, |m| devices::module_installed(m, dirs)) {
        group.add(&plasma_row(d));
    }
    group
}

/// Help and "Report a problem".
fn help_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title("Help");
    let docs = adw::ActionRow::new();
    docs.set_title(help::HELP_TITLE);
    docs.set_subtitle(help::HELP_SUBTITLE);
    docs.add_suffix(&parts::chevron());
    docs.set_activatable(true);
    docs.connect_activated(|r| {
        if Command::new("xdg-open").arg(help::HELP_URL).spawn().is_err() {
            r.set_subtitle(help::HELP_URL);
        }
    });
    group.add(&docs);
    let report = adw::ActionRow::new();
    report.set_title(help::REPORT_TITLE);
    report.set_subtitle(help::REPORT_SUBTITLE);
    report.add_suffix(&parts::chevron());
    report.set_activatable(true);
    report.connect_activated(|r| report_window(r.root().and_downcast::<gtk4::Window>().as_ref()));
    group.add(&report);
    group
}

/// The whole text of a report, then "Open in browser". Nothing is sent from here.
fn report_window(parent: Option<&gtk4::Window>) {
    let win = adw::Window::builder().title(help::REPORT_TITLE).modal(true)
        .default_width(560).default_height(560).build();
    win.set_transient_for(parent);
    let build = nizho_update::status::read_published().ok().and_then(|s| s.installed.version);
    let details = std::rc::Rc::new(help::details(std::path::Path::new("/"), build));

    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    for set in [gtk4::Box::set_margin_top, gtk4::Box::set_margin_bottom] { set(&body, 12); }
    body.set_margin_start(16);
    body.set_margin_end(16);
    let intro = gtk4::Label::new(Some(help::REPORT_INTRO));
    intro.set_wrap(true);
    intro.set_xalign(0.0);
    body.append(&intro);
    let include = gtk4::CheckButton::with_label(help::REPORT_INCLUDE);
    include.set_active(true);
    body.append(&include);
    let text = gtk4::TextView::new();
    text.set_editable(false);
    text.set_cursor_visible(false);
    text.set_monospace(true);
    text.set_wrap_mode(gtk4::WrapMode::WordChar);
    text.set_left_margin(12);
    text.set_right_margin(12);
    text.set_top_margin(10);
    text.set_bottom_margin(10);
    // Tab moves on to the buttons instead of staying in the text.
    text.set_accepts_tab(false);
    text.update_property(&[gtk4::accessible::Property::Label("Text of the report")]);
    text.buffer().set_text(&help::body(Some(&details)));
    let scroll = gtk4::ScrolledWindow::builder().child(&text).vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never).build();
    scroll.add_css_class("card");
    scroll.set_overflow(gtk4::Overflow::Hidden);
    body.append(&scroll);
    let note = gtk4::Label::new(None);
    note.set_wrap(true);
    note.set_xalign(0.0);
    note.set_selectable(true);
    note.set_visible(false);
    body.append(&note);
    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label("Cancel");
    let copy = gtk4::Button::with_label("Copy text");
    let open = gtk4::Button::with_label("Open in browser");
    open.add_css_class("suggested-action");
    for b in [&cancel, &copy, &open] { buttons.append(b); }
    body.append(&buttons);

    let current = {
        let (include, details) = (include.clone(), details.clone());
        move || help::body(include.is_active().then_some(&*details))
    };
    {
        let (buffer, current) = (text.buffer(), current.clone());
        include.connect_toggled(move |_| buffer.set_text(&current()));
    }
    {
        let current = current.clone();
        copy.connect_clicked(move |b| {
            b.clipboard().set_text(&current());
            b.set_label("Copied");
        });
    }
    open.connect_clicked(move |_| {
        if Command::new("xdg-open").arg(help::issue_url(&current())).spawn().is_err() {
            note.set_text(&format!("{}{}", help::OPEN_FAILED, help::ISSUES_URL));
            note.set_visible(true);
        }
    });
    {
        let win = win.clone();
        cancel.connect_clicked(move |_| win.close());
    }
    let esc = gtk4::EventControllerKey::new();
    {
        let win = win.clone();
        esc.connect_key_pressed(move |_, key, _, _| {
            if key == gtk4::gdk::Key::Escape { win.close(); glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
    }
    win.add_controller(esc);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&body));
    win.set_content(Some(&view));
    win.present();
    open.grab_focus();
    // Preview only: draw this window instead of the main one.
    if std::env::var("NIZHO_REPORT_PREVIEW").is_ok() { nizho_shell_common::theme::preview_shot(&win); }
}

fn current_look() -> &'static str {
    let p = gtk4::glib::user_config_dir().join("nizho-look");
    if std::fs::read_to_string(p).map(|s| s.trim() == "light").unwrap_or(false) { "light" } else { "dark" }
}

/// The accent name for the text of a kdeglobals file: the listed preset whose colour matches
/// `[General] AccentColor` ("r,g,b", or "r,g,b,a": the alpha is ignored), "custom" for any other
/// valid colour, and the green default when the key is missing or unreadable.
fn accent_name_from_kdeglobals(text: &str) -> &'static str {
    let mut section = "";
    let mut value = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix('[') {
            section = rest.strip_suffix(']').unwrap_or("");
        } else if section == "General" {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "AccentColor" { value = Some(v.trim()); }
            }
        }
    }
    let nums: Option<Vec<u8>> = value.and_then(|v| v.split(',').map(|p| p.trim().parse::<u8>().ok()).collect());
    let rgb = match nums.as_deref() {
        Some([r, g, b]) | Some([r, g, b, _]) => (*r, *g, *b),
        _ => return "green",
    };
    nizho_shell_common::theme::listed_accents()
        .into_iter()
        .find(|(_, c)| *c == rgb)
        .map(|(n, _)| n)
        .unwrap_or("custom")
}

/// The accent in use: a preset name from the shared list, or "custom". nizho-apply-look keeps it
/// in kdeglobals.
fn current_accent() -> &'static str {
    let p = gtk4::glib::user_config_dir().join("kdeglobals");
    accent_name_from_kdeglobals(&std::fs::read_to_string(p).unwrap_or_default())
}

/// The default Nizho wallpaper for a look: the Plasma wallpaper package folder (Nizho-Light /
/// Nizho-Dark), from which Plasma picks the image for each screen. It is the same for every
/// accent, as in nizho-apply-look; the old -blue pictures stay installed but are not used.
fn default_wallpaper(look: &str) -> String {
    if look == "light" {
        "/usr/share/wallpapers/Nizho-Light".to_string()
    } else {
        "/usr/share/wallpapers/Nizho-Dark".to_string()
    }
}

/// True for a stored wallpaper path that is one of Nizho's own defaults (old single PNGs or the
/// wallpaper packages), which follow the look, as opposed to a picture the user chose.
fn is_default_wallpaper(p: &str) -> bool {
    let p = p.trim();
    // Not the Ribbon moods (Nizho-Ribbon-*): picking one of those is a choice, kept across look changes.
    p.starts_with("/usr/share/nizho/wallpapers/default")
        || p.starts_with("/usr/share/wallpapers/Nizho-Light")
        || p.starts_with("/usr/share/wallpapers/Nizho-Dark")
}

/// The wallpaper picked here: a file, RIBBON, or empty for the Nizho one that follows the look.
fn recorded_wallpaper() -> String {
    let p = gtk4::glib::user_config_dir().join("nizho").join("wallpaper");
    let r = std::fs::read_to_string(p).unwrap_or_default();
    let r = r.trim();
    if is_default_wallpaper(r) { String::new() } else { r.to_string() }
}

/// What is recorded when the Ribbon that changes through the day is picked by hand: no file name,
/// so nizho-apply-look and nizho-wallpaper leave the choice alone when the look changes.
const RIBBON: &str = "ribbon";
const RIBBON_LABEL: &str = "Nizho Ribbon, lit for the time of day";

/// What Settings shows for the Nizho wallpaper: the dynamic Ribbon when the plugin is installed,
/// otherwise the package path as before.
fn default_wallpaper_label(look: &str) -> String {
    if std::path::Path::new("/usr/share/plasma/wallpapers/com.github.zzag.dynamic").is_dir() {
        RIBBON_LABEL.to_string()
    } else {
        default_wallpaper(look)
    }
}

/// The wallpaper on the desktop. What Settings recorded counts only while it is newer than Plasma's own file.
fn wallpaper_now() -> Now {
    let file = gtk4::glib::user_config_dir().join("nizho").join("wallpaper");
    let recorded = match recorded_wallpaper() {
        r if r.is_empty() => None,
        r if r == RIBBON => Some(Now::Ribbon),
        r => Some(Now::Picture(r)),
    };
    let since = std::fs::metadata(file).and_then(|m| m.modified()).ok();
    wallpaper_now::now(since.zip(recorded))
}

/// True when the desktop has Nizho's own wallpaper and nobody picked one: it changes with the look.
fn wallpaper_follows_look() -> bool {
    recorded_wallpaper().is_empty() && match wallpaper_now() {
        Now::Ribbon => true,
        Now::Picture(p) => is_default_wallpaper(&p),
        Now::Other | Now::Unknown => false,
    }
}

fn wallpaper_now_label() -> String {
    match wallpaper_now() {
        Now::Ribbon => RIBBON_LABEL.to_string(),
        Now::Picture(p) => wallpaper_label(&p),
        Now::Other => "Another kind of wallpaper, set in Plasma's own settings".to_string(),
        Now::Unknown => "Couldn't be read from the desktop".to_string(),
    }
}

/// After the desktop got the wallpaper that goes with `look`.
fn set_default_wallpaper(row: &adw::ActionRow, look: &str) {
    let label = default_wallpaper_label(look);
    wallpaper_now::set_here(if label == RIBBON_LABEL { Now::Ribbon } else { Now::Picture(label.clone()) });
    row.set_subtitle(&label);
}

fn page_appearance(window: &adw::ApplicationWindow) -> gtk4::Widget {
    let b = page_box("Light or dark, an accent colour, and your wallpaper. Everything here stays yours to change.");

    let group = adw::PreferencesGroup::new();
    group.set_title("Wallpaper");

    let wp_row = adw::ActionRow::new();
    wp_row.set_use_markup(false); // the subtitle is a file path, which may contain & or <
    wp_row.set_title("On the desktop now");
    wp_row.set_subtitle(&wallpaper_now_label());
    // Plasma writes this file some seconds after a wallpaper is picked in its own page.
    let watch = gtk4::gio::File::for_path(wallpaper_now::plasma_file())
        .monitor_file(gtk4::gio::FileMonitorFlags::WATCH_MOVES, None::<&gtk4::gio::Cancellable>).ok();
    if let Some(watch) = &watch {
        let row = wp_row.downgrade();
        watch.connect_changed(move |_, _, _, _| if let Some(row) = row.upgrade() { row.set_subtitle(&wallpaper_now_label()); });
    }
    // The row keeps the watch for as long as it lives.
    wp_row.connect_map(move |row| {
        let _ = &watch;
        row.set_subtitle(&wallpaper_now_label());
    });
    let wp_img = parts::icon("image", 20, "ic");
    wp_row.add_prefix(&wp_img);
    group.add(&wp_row);

    let custom_row = adw::ActionRow::new();
    custom_row.set_title("Use your own picture");
    custom_row.set_subtitle("Pick any image from your files.");
    let choose_btn = gtk4::Button::with_label("Browse…");
    choose_btn.add_css_class("suggested-action");
    choose_btn.add_css_class("pill");
    choose_btn.set_valign(gtk4::Align::Center);
    custom_row.add_suffix(&choose_btn);
    group.add(&custom_row);

    let reset_row = adw::ActionRow::new();
    reset_row.set_title("Use the Nizho wallpaper");
    reset_row.set_subtitle("The Ribbon that changes through the day, the same for Light and Dark.");
    let reset_btn = gtk4::Button::with_label("Reset");
    reset_btn.add_css_class("pill");
    reset_btn.set_valign(gtk4::Align::Center);
    reset_row.add_suffix(&reset_btn);
    group.add(&reset_row);

    // Where the changing Ribbon takes its sunrise and sunset from (only with the plugin that plays it).
    if std::path::Path::new("/usr/share/plasma/wallpapers/com.github.zzag.dynamic").is_dir() || std::env::var_os("NIZHO_CITIES").is_some() {
        let sun_row = adw::ActionRow::new();
        sun_row.set_use_markup(false); // place names may contain & or <
        sun_row.set_title(sun_place::TITLE);
        sun_row.add_prefix(&parts::icon("sun-horizon", 20, "ic"));
        let change = gtk4::Button::with_label("Change…");
        change.add_css_class("pill");
        change.set_valign(gtk4::Align::Center);
        sun_row.add_suffix(&change);
        sun_row.set_activatable_widget(Some(&change));
        group.add(&sun_row);
        refresh_sun_row(sun_row.clone());
        let (win, row) = (window.clone(), sun_row.clone());
        change.connect_clicked(move |_| sun_place_dialog(&win, row.clone()));
    }
    // Both work with the plugin of the changing Ribbon, so only with it.
    if std::path::Path::new("/usr/share/plasma/wallpapers/com.github.zzag.dynamic").is_dir() {
        group.add(&lock_row::row(window, &wp_row, || match recorded_wallpaper().as_str() {
            "" | RIBBON => RIBBON.to_string(),
            file => gtk4::gio::File::for_path(file).uri().to_string(),
        }));
        group.add(&reveal_row());
    }
    let gallery = wallpaper_gallery(&wp_row);

    let theme_group = adw::PreferencesGroup::new();
    theme_group.set_title("Look");
    theme_group.set_description(Some(
        "Applies to the desktop and Nizho apps. The Ribbon dock has its own Light setting in its \
         menu. The login screen is shared by everyone on this \
         computer and keeps its look until an administrator changes it.",
    ));
    let look_row = adw::ActionRow::new();
    look_row.set_title("Light or dark");
    let look_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    look_box.add_css_class("linked");
    look_box.set_valign(gtk4::Align::Center);
    let light_btn = gtk4::ToggleButton::with_label("Light");
    let dark_btn = gtk4::ToggleButton::with_label("Dark");
    dark_btn.set_group(Some(&light_btn));
    if current_look() == "light" { light_btn.set_active(true) } else { dark_btn.set_active(true) }
    look_box.append(&light_btn);
    look_box.append(&dark_btn);
    look_row.add_suffix(&look_box);
    theme_group.add(&look_row);

    // Accent: the eight presets as round swatches. The same script applies it (colours, wallpaper);
    // the boot splash is drawn before sign-in and stays green.
    let accent_row = adw::ActionRow::new();
    accent_row.set_title("Accent colour");
    const ACCENT_NOTE: &str = "The boot screen stays green.";
    const CUSTOM_NOTE: &str = "A custom accent is set. The boot screen stays green.";
    accent_row.set_subtitle(if current_accent() == "custom" { CUSTOM_NOTE } else { ACCENT_NOTE });
    let swatch_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    swatch_box.set_valign(gtk4::Align::Center);
    let presets = nizho_shell_common::theme::listed_accents();
    let mut css = String::from(
        ".accent-swatch { min-width: 22px; min-height: 22px; padding: 0; border-radius: 999px; border: none; }\n\
         .accent-swatch:checked { box-shadow: 0 0 0 2px @window_bg_color, 0 0 0 4px @window_fg_color; }\n\
         .accent-swatch:focus-visible { outline: 2px solid @window_fg_color; outline-offset: 2px; }\n\
         .accent-swatch:checked:focus-visible { outline-offset: 5px; }\n",
    );
    for (name, rgb) in &presets {
        css.push_str(&format!(".accent-swatch-{name} {{ background: {}; }}\n", nizho_shell_common::theme::hex(*rgb)));
    }
    let provider = gtk4::CssProvider::new();
    provider.load_from_data(&css);
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }

    let mut swatches: Vec<(&'static str, gtk4::ToggleButton)> = Vec::new();
    for (name, _) in &presets {
        let btn = gtk4::ToggleButton::new();
        btn.add_css_class("accent-swatch");
        btn.add_css_class(&format!("accent-swatch-{name}"));
        let label = {
            let mut c = name.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        };
        btn.set_tooltip_text(Some(&label));
        btn.update_property(&[gtk4::accessible::Property::Label(&label)]);
        if let Some((_, first)) = swatches.first() { btn.set_group(Some(first)); }
        swatch_box.append(&btn);
        swatches.push((*name, btn));
    }
    let select_current = {
        let swatches = swatches.clone();
        move || {
            let now = current_accent();
            for (n, b) in &swatches { b.set_active(*n == now); }
        }
    };
    select_current();
    accent_row.add_suffix(&swatch_box);
    theme_group.add(&accent_row);
    for (name, btn) in &swatches {
        let name: &'static str = name;
        let wp = wp_row.clone();
        let note = accent_row.clone();
        let reselect = select_current.clone();
        btn.connect_toggled(move |b| {
            if !b.is_active() || current_accent() == name { return; }
            let wp = wp.clone();
            let note = note.clone();
            let reselect = reselect.clone();
            glib::spawn_future_local(async move {
                let (look, follows) = (current_look(), wallpaper_follows_look());
                let ok = gtk4::gio::spawn_blocking(move || {
                    Command::new("/usr/libexec/nizho-apply-look").arg(look).arg(name).status().map(|s| s.success()).unwrap_or(false)
                }).await.unwrap_or(false);
                if !ok {
                    wp.set_subtitle("Couldn't switch the accent. Try System Settings > Colors & Themes.");
                    // Show the accent that is still in use, not the one that was asked for.
                    reselect();
                    return;
                }
                note.set_subtitle(ACCENT_NOTE);
                if follows {
                    set_default_wallpaper(&wp, look);
                }
            });
        });
    }
    for (btn, look) in [(&light_btn, "light"), (&dark_btn, "dark")] {
        let wp = wp_row.clone();
        let (lb, db) = (light_btn.clone(), dark_btn.clone());
        btn.connect_toggled(move |b| {
            if !b.is_active() || current_look() == look { return; }
            let wp = wp.clone();
            let (lb, db) = (lb.clone(), db.clone());
            glib::spawn_future_local(async move {
                let follows = wallpaper_follows_look();
                let ok = gtk4::gio::spawn_blocking(move || {
                    Command::new("/usr/libexec/nizho-apply-look").arg(look).status().map(|s| s.success()).unwrap_or(false)
                }).await.unwrap_or(false);
                if !ok {
                    wp.set_subtitle("Couldn't switch the look. Try System Settings > Colors & Themes.");
                    // Show the look that is still in use, not the one that was asked for.
                    if current_look() == "light" { lb.set_active(true) } else { db.set_active(true) }
                    return;
                }
                // Show the wallpaper that is now in use (unless the user picked their own).
                if follows {
                    set_default_wallpaper(&wp, look);
                }
            });
        });
    }

    // Wire up Browse button
    let wp_row_ref = wp_row.clone();
    let window_weak = window.downgrade();
    choose_btn.connect_clicked(move |_| {
        let dialog = gtk4::FileDialog::new();
        dialog.set_title("Choose Wallpaper");
        let filter = gtk4::FileFilter::new();
        filter.set_name(Some("Images"));
        filter.add_mime_type("image/png");
        filter.add_mime_type("image/jpeg");
        filter.add_mime_type("image/webp");
        filter.add_mime_type("image/gif");
        let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        let wp_row2 = wp_row_ref.clone();
        let parent: Option<gtk4::Window> = window_weak.upgrade().map(|w| w.upcast());
        dialog.open(parent.as_ref(), None::<&gtk4::gio::Cancellable>, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    let path_str = path.to_string_lossy().to_string();
                    apply_wallpaper(path_str, wp_row2.clone());
                }
            }
        });
    });

    // Wire up Reset button
    let wp_row_ref2 = wp_row.clone();
    reset_btn.connect_clicked(move |_| {
        reset_wallpaper(wp_row_ref2.clone());
    });

    // Motion: KDE's own animation setting, which windows, menus and the shell
    // all follow. 0 turns the animations off; unset means normal speed.
    let motion_group = adw::PreferencesGroup::new();
    motion_group.set_title("Motion");
    let motion_row = adw::SwitchRow::new();
    motion_row.set_title("Reduce motion");
    motion_row.set_subtitle("Turns off most window, menu and desktop animations.");
    motion_row.set_active(motion_reduced());
    motion_row.connect_active_notify(|row| {
        let want = row.is_active();
        if want == motion_reduced() {
            return; // the change made below, shown back to the switch
        }
        let row = row.clone();
        row.set_sensitive(false);
        glib::spawn_future_local(async move {
            let ok = gtk4::gio::spawn_blocking(move || set_motion_reduced(want)).await.unwrap_or(false);
            // The switch shows what is now set, not what was asked.
            row.set_active(motion_reduced());
            row.set_sensitive(true);
            row.set_subtitle(if ok {
                "Turns off most window, menu and desktop animations."
            } else {
                "Couldn't change this. Try System Settings > Animations."
            });
        });
    });
    motion_group.add(&motion_row);

    // Night light: warmer colours in the evening. KDE's schedule defaults to
    // finding your location, so this sets fixed times and asks for no location.
    let night_group = adw::PreferencesGroup::new();
    night_group.set_title("Night light");
    let night_row = adw::SwitchRow::new();
    night_row.set_title("Warmer colours in the evening");
    night_row.set_subtitle(NIGHT_SUBTITLE);
    night_row.set_active(night_light_on());
    night_row.connect_active_notify(|row| {
        let want = row.is_active();
        if want == night_light_on() {
            return; // the change made below, shown back to the switch
        }
        let row = row.clone();
        row.set_sensitive(false);
        glib::spawn_future_local(async move {
            let ok = gtk4::gio::spawn_blocking(move || set_night_light(want)).await.unwrap_or(false);
            row.set_active(night_light_on());
            row.set_sensitive(true);
            row.set_subtitle(if ok { NIGHT_SUBTITLE } else { "Couldn't change this. Try System Settings > Night Light." });
        });
    });
    night_group.add(&night_row);

    let dock_group = dock::group();

    b.append(&theme_group);
    b.append(&gallery);
    b.append(&group);
    b.append(&motion_group);
    b.append(&night_group);
    b.append(&dock_group);
    add_all(&b, more::appearance());
    b.upcast()
}

const NIGHT_SUBTITLE: &str =
    "From 8 pm to 6 am the screen turns warmer and easier on the eyes. Uses no location.";

fn kread(file: &str, group: &str, key: &str) -> String {
    Command::new("kreadconfig6")
        .args(["--file", file, "--group", group, "--key", key])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn night_light_on() -> bool {
    kread("kwinrc", "NightColor", "Active") == "true"
}

fn set_night_light(on: bool) -> bool {
    let kw = |file: &str, group: &str, key: &str, value: &str| {
        // --notify tells KWin and the schedule service; without it they keep the old values.
        run_ok("kwriteconfig6", &["--notify", "--file", file, "--group", group, "--key", key, value])
    };
    let mut ok = true;
    if on {
        // KDE's schedule defaults to GeoClue; fixed times need no location.
        ok &= kw("knighttimerc", "General", "Source", "Times");
        ok &= kw("knighttimerc", "Times", "SunsetStart", "20:00:00");
        ok &= kw("knighttimerc", "Times", "SunriseStart", "06:00:00");
        ok &= kw("kwinrc", "NightColor", "Mode", "DarkLight");
    }
    ok &= kw("kwinrc", "NightColor", "Active", if on { "true" } else { "false" });
    ok && run_ok("dbus-send", &["--session", "--type=method_call", "--dest=org.kde.KWin", "/KWin", "org.kde.KWin.reconfigure"])
}

/// KDE's animation speed factor: 0 means no animations.
fn motion_reduced() -> bool {
    Command::new("kreadconfig6")
        .args(["--file", "kdeglobals", "--group", "KDE", "--key", "AnimationDurationFactor"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().map(|v| v == 0.0).unwrap_or(false))
        .unwrap_or(false)
}

fn set_motion_reduced(on: bool) -> bool {
    // --notify tells KWin and the shell; without it they keep the old speed.
    let mut args = vec!["--notify", "--file", "kdeglobals", "--group", "KDE", "--key", "AnimationDurationFactor"];
    if on {
        args.push("0");
    } else {
        args.push("--delete");
    }
    if !run_ok("kwriteconfig6", &args) {
        return false;
    }
    // Windows and the shell pick the new value up when KWin is told to reread its settings.
    run_ok("dbus-send", &["--session", "--type=method_call", "--dest=org.kde.KWin", "/KWin", "org.kde.KWin.reconfigure"])
}

fn page_desktop() -> gtk4::Widget {
    let b = page_box("Nizho's own desktop programs and helpers. Each switch changes only the one thing it names.");

    let programs = adw::PreferencesGroup::new();
    programs.set_title("Programs");
    for (i, a) in desktop::AUTOSTARTS.iter().enumerate() {
        let row = adw::SwitchRow::new();
        row.set_title(a.title);
        row.set_subtitle(a.subtitle);
        row.set_active(desktop::is_on(a));
        row.connect_active_notify(move |row| {
            let want = row.is_active();
            if want == desktop::is_on(&desktop::AUTOSTARTS[i]) { return; }
            let row = row.clone();
            row.set_sensitive(false);
            glib::spawn_future_local(async move {
                let ok = gtk4::gio::spawn_blocking(move || desktop::set(&desktop::AUTOSTARTS[i], want)).await.unwrap_or(false);
                // The switch shows what is now set, not what was asked.
                row.set_active(desktop::is_on(&desktop::AUTOSTARTS[i]));
                row.set_sensitive(true);
                row.set_subtitle(if ok { desktop::AUTOSTARTS[i].subtitle } else { "Couldn't change this." });
            });
        });
        programs.add(&row);
    }
    // Crest: a user service, switched through its own script. No row where there is no Crest.
    if desktop::crest_state() != desktop::Crest::Unavailable {
        let row = adw::SwitchRow::new();
        row.set_title(desktop::CREST_TITLE);
        row.set_subtitle(desktop::CREST_SUBTITLE);
        row.set_active(desktop::crest_state() == desktop::Crest::On);
        row.connect_active_notify(move |row| {
            let want = row.is_active();
            if want == (desktop::crest_state() == desktop::Crest::On) { return; }
            let row = row.clone();
            row.set_sensitive(false);
            glib::spawn_future_local(async move {
                let ok = gtk4::gio::spawn_blocking(move || desktop::crest_set(want)).await.unwrap_or(false);
                // The switch shows what is now set, not what was asked.
                row.set_active(desktop::crest_state() == desktop::Crest::On);
                row.set_sensitive(true);
                row.set_subtitle(if ok { desktop::CREST_SUBTITLE } else { "Couldn't change this." });
            });
        });
        programs.add(&row);
    }
    b.append(&programs);

    let helpers_now = desktop::scripts_now();
    if !helpers_now.is_empty() {
        let helpers = adw::PreferencesGroup::new();
        helpers.set_title("Window helpers");
        for (script, on) in helpers_now {
            let id = script.id;
            let row = adw::SwitchRow::new();
            row.set_title(script.title);
            row.set_subtitle(script.subtitle);
            row.set_active(on);
            row.connect_active_notify(move |row| {
                let s = desktop::SCRIPTS.iter().find(|s| s.id == id).expect("known script");
                let want = row.is_active();
                if want == desktop::script_state(s) { return; }
                let row = row.clone();
                row.set_sensitive(false);
                glib::spawn_future_local(async move {
                    let s = desktop::SCRIPTS.iter().find(|s| s.id == id).expect("known script");
                    let ok = gtk4::gio::spawn_blocking(move || desktop::set_script(s, want)).await.unwrap_or(false);
                    row.set_active(desktop::script_state(s));
                    row.set_sensitive(true);
                    row.set_subtitle(if ok { s.subtitle } else { "Couldn't change this." });
                });
            });
            helpers.add(&row);
        }
        b.append(&helpers);
    }
    add_all(&b, more::desktop());
    b.upcast()
}

fn page_battery() -> gtk4::Widget {
    use columns::Place;
    let b = page_with("Charging limit, battery saver and this battery's own readings.", columns::PAGE.shared(680, 832, 56));
    // Its lines stand among the ones of parts.rs, so they look the same.
    b.add_css_class("b-page");
    let now = battery_now(&b);
    let group = adw::PreferencesGroup::new();
    group.set_title("Charging and saving");
    let row = adw::SwitchRow::new();
    row.set_title(battery::TITLE);
    row.set_visible(false);
    group.add(&row);
    let note_row = adw::ActionRow::new();
    note_row.set_visible(false);
    group.add(&note_row);
    add_saver(&group);
    b.add(&group, Place::First);

    // The batteries that can limit charging, as of the last read.
    let targets: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
    // True while the code, not the user, moves the switch (or a call is in flight).
    let busy = std::rc::Rc::new(std::cell::Cell::new(false));

    // One UPower read decides everything: the switch, or the plain note. The switch never shows a
    // state that was not read back, and UPower is only asked here, off the main thread.
    let refresh: std::rc::Rc<dyn Fn(Option<String>)> = {
        let (row, note_row, targets, busy) = (row.clone(), note_row.clone(), targets.clone(), busy.clone());
        std::rc::Rc::new(move |note: Option<String>| {
            let (row, note_row, targets, busy) = (row.clone(), note_row.clone(), targets.clone(), busy.clone());
            glib::spawn_future_local(async move {
                let found = gtk4::gio::spawn_blocking(|| {
                    battery::find_batteries().into_iter()
                        .filter_map(|p| battery::read(&p).map(|l| (p, l)))
                        .collect::<Vec<_>>()
                }).await.unwrap_or_default();
                busy.set(true);
                if found.is_empty() {
                    note_row.set_visible(false);
                    row.set_visible(true);
                    row.set_sensitive(false);
                    row.set_subtitle(battery::UNREADABLE_TEXT);
                } else {
                    let limits: Vec<_> = found.iter().map(|(_, l)| *l).collect();
                    *targets.borrow_mut() = found.iter().filter(|(_, l)| l.supported).map(|(p, _)| p.clone()).collect();
                    match battery::view_many(&limits) {
                        battery::View::Switch { active, subtitle } => {
                            note_row.set_visible(false);
                            row.set_visible(true);
                            row.set_sensitive(true);
                            row.set_active(active);
                            row.set_subtitle(&note.unwrap_or(subtitle));
                        }
                        battery::View::Unsupported => {
                            row.set_visible(false);
                            note_row.set_title(battery::UNSUPPORTED_TEXT);
                            note_row.set_visible(true);
                        }
                    }
                }
                busy.set(false);
            });
        })
    };

    {
        let (refresh, targets, busy) = (refresh.clone(), targets.clone(), busy.clone());
        row.connect_active_notify(move |row| {
            if busy.get() { return; }
            let want = row.is_active();
            busy.set(true);   // until the answer is read back
            row.set_sensitive(false);
            let (refresh, paths) = (refresh.clone(), targets.borrow().clone());
            glib::spawn_future_local(async move {
                let res = gtk4::gio::spawn_blocking(move || battery::set_all(&paths, want)).await
                    .unwrap_or_else(|_| Err(battery::DENIED_TEXT.to_string()));
                // Read again either way: on error the switch flips back to what UPower reports.
                refresh(res.err());
            });
        });
    }
    screen_rate::add(&b);
    b.add(&now.readings, Place::First);
    b.add(&now.about, Place::First);
    b.add(now.charge.widget(), Place::Second);
    b.add(now.power.widget(), Place::Second);
    let sub = |text: &str| parts::paragraph(text, "t-small");
    b.add(&parts::section("Related", vec![
        parts::link(Some("moon"), general::POWER[0].title, Some(&sub(general::POWER[0].subtitle)), "General", "General"),
        parts::link(Some("headset"), "Meeting mode", None, "", "Meeting mode"),
        parts::link(Some("gear-six"), "Health", Some(&sub("Processor, memory and temperature.")), "", "General/health"),
    ]), Place::Second);

    // Read when the page is shown, so a change made elsewhere is not stale.
    let out = b.upcast::<gtk4::Widget>();
    {
        let (refresh, busy) = (refresh.clone(), busy.clone());
        out.connect_map(move |_| { if !busy.get() { refresh(None); } });
    }
    out
}

/// The part of the Battery page that is only read: the charge now, what the battery reports, the charts.
struct BatteryNow {
    about: gtk4::Box,
    readings: gtk4::Box,
    charge: chart::Chart,
    power: chart::Chart,
}

/// Adds the charge at the top of the page; the rest is given back for the page to place. Read when
/// the page is shown, and every half minute while it is.
fn battery_now(page: &columns::Columns) -> std::rc::Rc<BatteryNow> {
    let top = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    let percent = parts::label("", "t-big");
    percent.set_xalign(0.0);
    let sentence = parts::paragraph("", "t-dim");
    top.append(&percent);
    top.append(&sentence);
    top.set_visible(false);
    page.add(&top, columns::Place::First);
    let now = std::rc::Rc::new(BatteryNow {
        readings: gtk4::Box::new(gtk4::Orientation::Vertical, 28),
        about: gtk4::Box::new(gtk4::Orientation::Vertical, 0),
        charge: chart::Chart::new(chart::Plot::Charge, "Charge, last 24 hours", 296),
        power: chart::Chart::new(chart::Plot::Power, "Power used while on battery, last 24 hours", 216),
    });
    now.readings.set_visible(false);
    now.about.set_visible(false);
    now.charge.widget().set_visible(false);
    now.power.widget().set_visible(false);

    let shown: std::rc::Rc<std::cell::RefCell<Vec<battery::Reading>>> = Default::default();
    let told: std::rc::Rc<std::cell::Cell<Option<(bool, bool)>>> = Default::default();
    let look = {
        let now = now.clone();
        move || {
            let (now, shown, told) = (now.clone(), shown.clone(), told.clone());
            let (top, percent, sentence) = (top.clone(), percent.clone(), sentence.clone());
            glib::spawn_future_local(async move {
                let (all, limited, charge, rate) = gtk4::gio::spawn_blocking(|| {
                    let found: Vec<(String, battery::Reading)> = battery::find_batteries().into_iter().filter_map(|p| Some((p.clone(), battery::reading(&p)?))).collect();
                    let limited = found.iter().any(|(p, _)| battery::read(p).is_some_and(|l| l.supported && l.enabled));
                    let past = |kind| found.first().and_then(|(p, _)| battery::history(p, kind, chart::SPAN));
                    let (charge, rate) = (past("charge"), past("rate"));
                    (found.into_iter().map(|(_, r)| r).collect::<Vec<_>>(), limited, charge, rate)
                }).await.unwrap_or_default();
                let headline = battery::headline(&all, limited);
                if let Some((number, words)) = &headline {
                    percent.set_text(number);
                    sentence.set_text(words);
                }
                top.set_visible(headline.is_some());
                let known = (!all.is_empty(), charge.is_some() || rate.is_some());
                if told.replace(Some(known)) != Some(known) {
                    while let Some(child) = now.about.first_child() { now.about.remove(&child); }
                    let lines = battery::about(known.0, known.1).into_iter().map(parts::sentence).collect();
                    now.about.append(&parts::section("About these readings", lines));
                    now.about.set_visible(true);
                }
                let at = glib::DateTime::now_utc().map_or(0, |t| t.to_unix());
                // The history of the first battery, with what it says now at its end.
                let first = all.first().cloned().unwrap_or_default();
                for (chart, plot, past, value) in [(&now.charge, chart::Plot::Charge, charge, first.percent), (&now.power, chart::Plot::Power, rate, first.rate)] {
                    chart.widget().set_visible(past.is_some());
                    let last = value.map(|value| battery::Point { time: at, value, state: first.state });
                    let points: Vec<_> = past.into_iter().flatten().chain(last).collect();
                    chart.set(chart::drawing(plot, &points, at));
                }
                if *shown.borrow() != all {
                    while let Some(child) = now.readings.first_child() { now.readings.remove(&child); }
                    for (i, r) in all.iter().enumerate() {
                        let facts: Vec<_> = battery::facts(r).iter().map(|(k, v)| parts::fact(k, v)).collect();
                        if facts.is_empty() { continue; }
                        let title = if all.len() > 1 { format!("Battery {}, as the laptop reports it", i + 1) } else { "This battery, as the laptop reports it".into() };
                        now.readings.append(&parts::section(&title, facts));
                    }
                    now.readings.set_visible(now.readings.first_child().is_some());
                    shown.replace(all);
                }
            });
        }
    };
    while_shown(page, 30, look);
    now
}

/// Calls `look` when the widget is shown, and again every so many seconds while it is. There is
/// one timer, and it ends when the widget is left: coming back soon does not leave two running.
fn while_shown(widget: &impl IsA<gtk4::Widget>, seconds: u32, look: impl Fn() + Clone + 'static) {
    let timer: std::rc::Rc<std::cell::RefCell<Option<glib::SourceId>>> = Default::default();
    let running = timer.clone();
    widget.connect_map(move |_| {
        look();
        let look = look.clone();
        let next = glib::timeout_add_seconds_local(seconds, move || { look(); glib::ControlFlow::Continue });
        if let Some(old) = running.replace(Some(next)) { old.remove(); }
    });
    widget.connect_unmap(move |_| if let Some(old) = timer.take() { old.remove(); });
}

/// The "Battery saver" row. Hidden while org.nizho.Priority is neither on the session bus nor startable.
fn add_saver(group: &adw::PreferencesGroup) {
    use gtk4::gio;
    const NAME: &str = "org.nizho.Priority";
    const IFACE: &str = "org.nizho.Priority";
    let row = adw::SwitchRow::new();
    row.set_title(battery_saver::ROW_TITLE);
    row.set_visible(false);
    group.add(&row);

    let on_battery = std::rc::Rc::new(std::cell::Cell::new(true)); // unknown counts as battery
    let busy = std::rc::Rc::new(std::cell::Cell::new(false)); // the code, not the user, moves the switch
    let note: std::rc::Rc<std::cell::RefCell<Option<&'static str>>> = Default::default();
    let svc: std::rc::Rc<std::cell::RefCell<Option<gio::DBusProxy>>> = Default::default();

    let refresh = {
        let (row, on_battery, busy, note, svc) = (row.clone(), on_battery.clone(), busy.clone(), note.clone(), svc.clone());
        std::rc::Rc::new(move || {
            let Some(p) = svc.borrow().clone() else { return };
            let flag = |n: &str| p.cached_property(n).and_then(|v| v.get::<bool>()).unwrap_or(false);
            let v = battery_saver::view(on_battery.get(), flag("Active"), flag("BatterySaver"));
            busy.set(true);
            row.set_active(v.active);
            row.set_sensitive(v.sensitive);
            row.set_subtitle(note.borrow_mut().take().unwrap_or(v.subtitle));
            busy.set(false);
        })
    };

    // The service: load it (this starts it through D-Bus activation when it is not running).
    {
        let (row, svc, refresh) = (row.clone(), svc.clone(), refresh.clone());
        glib::spawn_future_local(async move {
            let Ok(p) = gio::DBusProxy::for_bus_future(
                gio::BusType::Session, gio::DBusProxyFlags::NONE, None, NAME, "/org/nizho/Priority", IFACE,
            ).await else { return };
            if p.name_owner().is_none() { return; }
            let r = refresh.clone();
            p.connect_local("g-properties-changed", false, move |_| { r(); None });
            *svc.borrow_mut() = Some(p);
            row.set_visible(true);
            refresh();
        });
    }
    // UPower: OnBattery.
    {
        let (on_battery, refresh) = (on_battery.clone(), refresh.clone());
        glib::spawn_future_local(async move {
            let Ok(u) = gio::DBusProxy::for_bus_future(
                gio::BusType::System, gio::DBusProxyFlags::DO_NOT_AUTO_START, None,
                "org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower",
            ).await else { return };
            let read = {
                let (u, on_battery) = (u.clone(), on_battery.clone());
                move || if let Some(v) = u.cached_property("OnBattery").and_then(|v| v.get::<bool>()) { on_battery.set(v) }
            };
            read();
            let (r2, read2) = (refresh.clone(), read.clone());
            u.connect_local("g-properties-changed", false, move |_| { read2(); r2(); None });
            refresh();
        });
    }
    // The user flips the switch.
    {
        let (busy, svc, refresh, note) = (busy.clone(), svc.clone(), refresh.clone(), note.clone());
        row.connect_active_notify(move |row| {
            if busy.get() { return; }
            let Some(p) = svc.borrow().clone() else { return };
            let want = row.is_active();
            let (refresh, note) = (refresh.clone(), note.clone());
            glib::spawn_future_local(async move {
                let args = (IFACE, "BatterySaver", glib::Variant::from(want).to_variant()).to_variant();
                let res = p.call_future(
                    "org.freedesktop.DBus.Properties.Set", Some(&args), gio::DBusCallFlags::NONE, 3000,
                ).await;
                if res.is_err() { *note.borrow_mut() = Some(battery_saver::ERROR_TEXT); }
                // Show what the service reports, not what was asked for.
                refresh();
            });
        });
    }
}

fn page_devices(window: &adw::ApplicationWindow) -> gtk4::Widget {
    let pads = !gestures::touchpads(&gestures::input_devices()).is_empty();
    let b = page_box(devices::intro(pads));

    let group = adw::PreferencesGroup::new();
    let dirs = devices::plugin_dirs(std::env::var("QT_PLUGIN_PATH").ok().as_deref());
    let rows = devices::available(devices::DEVICES, |m| devices::module_installed(m, &dirs));
    if rows.is_empty() {
        let row = adw::ActionRow::new();
        row.set_title("No device settings found");
        row.set_subtitle("Plasma's settings for screens, keyboards, mice and printers are not installed.");
        group.add(&row);
    }
    // The touchpad stands before the printers, whichever of the others are there.
    let mut touchpad = pads.then(touchpad_row);
    for d in rows {
        if d.module == "kcm_printer_manager" {
            touchpad.take().inspect(|row| group.add(row));
        }
        group.add(&plasma_row(d));
        if d.module == "kcm_keyboard" { group.add(&typing::row()); }
    }
    touchpad.inspect(|row| group.add(row));

    b.append(&group);
    b.append(&phone_group(window));
    add_all(&b, more::devices());
    b.upcast()
}

/// The row that opens the Touchpad page.
fn touchpad_row() -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title("Touchpad");
    row.set_subtitle("Gestures, scrolling and tapping.");
    row.add_prefix(&parts::icon("hand-swipe-right", 20, "ic"));
    row.add_suffix(&parts::chevron());
    row.set_activatable(true);
    row.set_action_name(Some("app.show-page"));
    row.set_action_target_value(Some(&"Devices/touchpad".to_variant()));
    row
}

/// Linking a phone (KDE Connect), on the Devices page.
fn phone_group(window: &adw::ApplicationWindow) -> adw::PreferencesGroup {
    // Phone link: KDE Connect is off in a new Nizho account, because while it
    // runs it makes this computer visible to other devices on the network.
    let phone_group = adw::PreferencesGroup::new();
    phone_group.set_title("Phone and other devices");
    let phone_row = adw::SwitchRow::new();
    phone_row.set_title("Link with your phone (KDE Connect)");
    show_phone(&phone_row, None);
    let win = window.clone();
    phone_row.connect_active_notify(move |row| {
        let want = row.is_active();
        if want == phone::switch_on(kdeconnect_running(), phone::rule_open()) {
            return; // the result of a change made below, shown back to the switch
        }
        let (row, win) = (row.clone(), win.clone());
        row.set_sensitive(false);
        glib::spawn_future_local(async move {
            let mut mark: Option<String> = None;
            if want {
                // The plan's warning, and the offer to mark the network this computer is on as home.
                let nets = gtk4::gio::spawn_blocking(home::networks).await.ok().flatten().unwrap_or_default();
                let current = (!home::any_home(&nets)).then(|| home::current_not_home(&nets).cloned()).flatten();
                let body = match &current {
                    Some(n) => format!("{} Phones can only connect to this computer on a network marked as home. Mark \u{201c}{}\u{201d} as home?", phone::WARNING, parts::clean(&n.name)),
                    None => phone::WARNING.to_string(),
                };
                let d = adw::MessageDialog::new(Some(&win), Some("Link with your phone?"), Some(&body));
                d.add_response("cancel", "Cancel");
                if current.is_some() { d.add_response("on", "Turn on only"); }
                d.add_response("go", if current.is_some() { "Turn on and mark as home" } else { "Turn on" });
                d.set_response_appearance("go", adw::ResponseAppearance::Suggested);
                d.set_default_response(Some("go"));
                d.set_close_response("cancel");
                match d.choose_future().await.as_str() {
                    "go" => mark = current.map(|n| n.uuid),
                    "on" => {}
                    _ => { show_phone(&row, None); row.set_sensitive(true); return; }
                }
            }
            // Turning on asks for the administrator password first; turning off stops the daemon first.
            let msg = gtk4::gio::spawn_blocking(move || {
                let msg = phone::apply(want, phone::run_helper, set_kdeconnect);
                match (mark, &msg) {
                    (Some(uuid), None) => match home::set_home(&uuid, true) {
                        phone::Outcome::Failed(e) => Some(format!("Phone linking is on, but the network could not be marked as home: {e}")),
                        _ => None,
                    },
                    _ => msg,
                }
            })
                .await
                .unwrap_or_else(|_| Some("Couldn't change this. Open the KDE Connect app instead.".into()));
            // The switch shows what is running and what the state file says now, not what was asked.
            show_phone(&row, msg);
            row.set_sensitive(true);
        });
    });
    phone_group.add(&phone_row);
    // A network can be marked as home on the Wi-Fi page: read it again each time this is shown.
    phone_group.connect_map(move |_| show_phone(&phone_row, None));
    phone_group
}

/// The phone switch and its words from what is running and what the state file says now.
fn show_phone(row: &adw::SwitchRow, msg: Option<String>) {
    let (d, r) = (kdeconnect_running(), phone::rule_open());
    row.set_active(phone::switch_on(d, r));
    let no_home = d && r && !home::networks().is_some_and(|n| home::any_home(&n));
    row.set_subtitle(&msg.unwrap_or_else(|| if no_home { phone::ON_NO_HOME } else { phone::subtitle(d, r) }.to_string()));
}

fn kdeconnect_running() -> bool {
    run_ok("pgrep", &["-x", "kdeconnectd"])
}

fn kdeconnect_autostart() -> std::path::PathBuf {
    gtk4::glib::user_config_dir().join("autostart").join("org.kde.kdeconnect.daemon.desktop")
}

/// On: start it now and at every login (this account's own autostart entry
/// overrides the system one, which hides it). Off: stop it and remove that entry.
fn set_kdeconnect(on: bool) -> bool {
    let entry = kdeconnect_autostart();
    if on {
        let text = "[Desktop Entry]\nType=Application\nName=KDE Connect\nExec=/usr/bin/kdeconnectd\n\
                    StartupNotify=false\nX-KDE-autostart-phase=1\nNoDisplay=true\nHidden=false\n";
        if let Some(dir) = entry.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::write(&entry, text).is_err() {
            return false;
        }
        use std::process::Stdio;
        let spawned = Command::new("setsid")
            .args(["-f", "/usr/bin/kdeconnectd"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        spawned && wait_for_kdeconnect(true)
    } else {
        let _ = std::fs::remove_file(&entry);
        let _ = Command::new("pkill").args(["-x", "kdeconnectd"]).status();
        wait_for_kdeconnect(false)
    }
}

/// Wait up to 5 seconds for the daemon to be running (or gone), so the switch
/// reads the state after the change, not before it.
fn wait_for_kdeconnect(running: bool) -> bool {
    for _ in 0..50 {
        if kdeconnect_running() == running {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

fn page_updates() -> gtk4::Widget {
    let b = page_box(
        "New versions download next to the one you're using and take over only when you restart. \
         The previous version is kept so you can go back.",
    );
    let group = adw::PreferencesGroup::new();
    // Named, so that its rows stand level with those of Apps beside it.
    group.set_title("System");
    let ver = std::fs::read_to_string("/usr/lib/nizho-release").unwrap_or_default();
    let cur_row = adw::ActionRow::new();
    cur_row.set_title("Nizho version");
    cur_row.set_subtitle(if ver.trim().is_empty() { "Shown in the Updates app" } else { ver.trim() });
    group.add(&cur_row);
    let open_row = adw::ActionRow::new();
    open_row.set_title("Check, download, or go back");
    open_row.set_subtitle("Opens the Updates app.");
    open_row.set_activatable(true);
    // The next useful step, as the Updates app shows it. Only a restart happens from here.
    let next = gtk4::Button::new();
    next.add_css_class("suggested-action");
    next.set_valign(gtk4::Align::Center);
    let row = open_row.clone();
    next.connect_clicked(move |b| {
        if b.label().is_some_and(|l| l == NextStep::Restart.words()) {
            let row = row.clone();
            let parent = b.root().and_downcast::<gtk4::Window>();
            nizho_update::restart::ask(parent, move |why| row.set_subtitle(why));
        } else {
            open_app(&row, "Updates", &["nizho-update"]);
        }
    });
    open_row.add_suffix(&next);
    open_row.connect_activated(|r| open_app(r, "Updates", &["nizho-update"]));
    group.add(&open_row);
    b.append(&group);

    // Apps: a daily background job (nizho-app-update.timer) updates the user's Flatpak apps.
    let apps_group = adw::PreferencesGroup::new();
    apps_group.set_title("Apps");
    let auto_row = adw::SwitchRow::new();
    auto_row.set_title(app_update::ROW_TITLE);
    auto_row.set_subtitle(app_update::ROW_SUBTITLE);
    auto_row.set_active(app_update::enabled());
    auto_row.connect_active_notify(|row| {
        let want = row.is_active();
        if want == app_update::enabled() {
            return; // the change made below, shown back to the switch
        }
        let ok = app_update::set_enabled(want);
        // The switch shows what is now set, not what was asked.
        row.set_active(app_update::enabled());
        row.set_subtitle(if ok { app_update::ROW_SUBTITLE } else { app_update::ERROR_TEXT });
    });
    apps_group.add(&auto_row);
    let last_row = adw::ActionRow::new();
    last_row.set_title("Last check");
    last_row.set_subtitle(&match app_update::read_record() {
        Some(r) => {
            let when = glib::DateTime::from_unix_local(r.time)
                .ok()
                .and_then(|d| d.format("%-d %b %H:%M").ok())
                .map(|s| s.to_string())
                .unwrap_or_default();
            app_update::last_line(&r, &when)
        }
        None => app_update::NEVER_RAN.to_string(),
    });
    apps_group.add(&last_row);
    b.append(&apps_group);

    // What is installed, read again each time the page is shown.
    let versions = adw::Bin::new();
    b.append(&versions);
    let update_row = open_row.clone();
    b.connect_map(move |_| {
        let read = nizho_update::status::read_published_timed();
        let step = read.as_ref().map_or(NextStep::Check, |r| next_step(&r.0, nizho_update::status::read_failed().as_ref(), false));
        next.set_label(step.words());
        update_row.set_subtitle(match step {
            NextStep::Restart if read.as_ref().is_ok_and(|r| r.0.rollback_queued) => "The previous version starts after a restart. You are asked first.",
            NextStep::Restart => "A downloaded version takes over after a restart. You are asked first.",
            NextStep::Download => "Opens the Updates app, where you can download it.",
            NextStep::Check => "Opens the Updates app.",
        });
        versions.set_child(Some(&health::version_section(&read)));
    });
    add_all(&b, more::updates());
    b.upcast()
}

// ── Backup ──────────────────────────────────────────────────────────────────

fn recovery_key_dialog(window: &adw::ApplicationWindow, key: &str, folder: &str) -> adw::MessageDialog {
    let d = adw::MessageDialog::new(
        Some(window),
        Some("Save your recovery key"),
        Some("Write this key down or keep a copy somewhere other than this computer. If this computer is lost \
              and you do not have the key, the backup cannot be opened. It is shown only now."),
    );
    let k = gtk4::Label::new(None);
    k.set_markup(&format!(
        "<span font_family=\"monospace\" size=\"x-large\" weight=\"bold\">{}</span>",
        glib::markup_escape_text(key)
    ));
    k.set_selectable(true);
    k.set_wrap(true);
    k.set_wrap_mode(gtk4::pango::WrapMode::Char);
    k.set_margin_top(6);
    let f = gtk4::Label::new(Some(&format!("Backup folder: {folder}")));
    f.set_wrap(true);
    f.add_css_class("dim-label");
    let col = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    col.append(&k);
    col.append(&f);
    d.set_extra_child(Some(&col));
    d.add_response("copy", "Copy key");
    d.add_response("done", "I have saved it");
    d.set_default_response(Some("done"));
    d.set_close_response("done");
    d
}

/// The old way: type the path of the file or folder. Returns None if they cancel or the path is not usable.
async fn ask_typed_path(window: &adw::ApplicationWindow, status_row: &gtk4::Label) -> Option<String> {
    let entry = gtk4::Entry::new();
    entry.set_placeholder_text(Some("Documents/report.odt"));
    entry.set_activates_default(true);
    let d = adw::MessageDialog::new(
        Some(window),
        Some("Get a file back"),
        Some("Type the file or folder as it appears in your home folder. You will choose where the older copy goes."),
    );
    d.set_extra_child(Some(&entry));
    d.add_response("cancel", "Cancel");
    d.add_response("go", "Choose a folder");
    d.set_response_appearance("go", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("go"));
    d.set_close_response("cancel");
    if d.choose_future().await != "go" {
        return None;
    }
    let path = entry.text().to_string();
    if !backup::valid_restore_path(&path) {
        status_row.set_text("Write the file or folder as it appears in your home folder, for example Documents/report.odt.");
        return None;
    }
    Some(path)
}

/// Asks once for an empty folder, then restores all of `paths` there in one go (from one chosen backup, or
/// the newest). If any item is missing nothing is restored, and the tool's message says which.
async fn restore_into_folder(window: &adw::ApplicationWindow, status_row: &gtk4::Label, paths: Vec<String>, snapshot: Option<String>) {
    let title = if paths.len() == 1 { "Choose an empty folder for the older copy" } else { "Choose an empty folder for the older copies" };
    let dlg = gtk4::FileDialog::builder().title(title).build();
    let Ok(folder) = dlg.select_folder_future(Some(window)).await else { return };
    let Some(target) = folder.path() else { return };
    status_row.set_text(&if paths.len() == 1 { "Restoring\u{2026}".to_string() } else { format!("Restoring {} items\u{2026}", paths.len()) });
    let res = gtk4::gio::spawn_blocking(move || {
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        backup::restore(&refs, &target, snapshot.as_deref())
    })
    .await
    .unwrap_or_else(|_| Err("The restore did not finish.".into()));
    status_row.set_text(&match res { Ok(m) => m, Err(e) => e });
}

fn page_backup(window: &adw::ApplicationWindow) -> gtk4::Widget {
    let b = page_box(
        "Saves your files, encrypted, to a drive you choose, and keeps older copies so you can get back \
         something you deleted. It does not copy the system.",
    );
    // Status card (design 2026-11-11): what the backup is doing in large type, the main action beside it.
    let status_title = gtk4::Label::new(Some("Checking\u{2026}"));
    status_title.add_css_class("backup-status-title");
    status_title.set_xalign(0.0);
    status_title.set_wrap(true);
    let status_row = gtk4::Label::new(Some("Encrypted, on the drive you choose."));
    status_row.add_css_class("dim-label");
    status_row.set_xalign(0.0);
    status_row.set_wrap(true);
    let status_icon = parts::icon("hard-drives", 22, "ic");
    status_icon.add_css_class("backup-status-icon");
    status_icon.set_valign(gtk4::Align::Center);
    let status_col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    status_col.set_hexpand(true);
    status_col.set_valign(gtk4::Align::Center);
    status_col.append(&status_title);
    status_col.append(&status_row);
    let setup_row = gtk4::Button::with_label("Choose a drive\u{2026}");
    setup_row.add_css_class("suggested-action");
    setup_row.add_css_class("pill");
    setup_row.set_valign(gtk4::Align::Center);
    setup_row.set_tooltip_text(Some("Pick a folder on an external drive. It cannot be inside your home folder."));
    setup_row.set_visible(false);
    let now_row = gtk4::Button::with_label("Back up now");
    now_row.add_css_class("suggested-action");
    now_row.add_css_class("pill");
    now_row.set_valign(gtk4::Align::Center);
    now_row.set_visible(false);
    let status_card = gtk4::Box::new(gtk4::Orientation::Horizontal, 18);
    status_card.add_css_class("card");
    status_card.add_css_class("backup-status");
    status_icon.set_halign(gtk4::Align::Start);
    status_card.append(&status_icon);
    status_card.append(&status_col);
    // The action button gets a slot of its own with a fixed width, so the status text keeps the same
    // width (and the same wrapping) before and after the button shows up.
    let action_slot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    action_slot.set_size_request(160, -1);
    action_slot.set_halign(gtk4::Align::End);
    action_slot.set_valign(gtk4::Align::Center);
    action_slot.append(&setup_row);
    action_slot.append(&now_row);
    status_col.set_height_request(65);   // a title line plus two lines of detail
    status_card.append(&action_slot);

    let group = adw::PreferencesGroup::new();
    let restore_row = adw::ActionRow::new();
    restore_row.set_title("Get a file back");
    restore_row.set_subtitle("Puts an older copy in a folder you choose. Your current files are not changed.");
    restore_row.set_activatable(true);
    restore_row.add_suffix(&parts::chevron());
    restore_row.set_visible(false);
    group.add(&restore_row);
    for (title, sub) in [
        ("Schedule", "Once a day, while the drive is plugged in"),
        ("Older copies kept", backup::KEEP_TEXT),
        ("Recovery key", "Shown once, when backups were set up. If this computer is lost and you do not have the key, \
                          the backup cannot be opened."),
    ] {
        let r = adw::ActionRow::new();
        r.set_title(title);
        r.set_subtitle(sub);
        group.add(&r);
    }

    let limits = gtk4::Label::new(Some(
        "A backup drive kept next to this computer does not protect against fire or theft. \
         The system itself is not copied: updates keep the previous version for that.",
    ));
    limits.set_wrap(true);
    limits.set_xalign(0.0);
    limits.add_css_class("dim-label");

    let refresh: std::rc::Rc<dyn Fn()> = {
        let (status_title, status_row, setup_row, now_row, restore_row) =
            (status_title.clone(), status_row.clone(), setup_row.clone(), now_row.clone(), restore_row.clone());
        std::rc::Rc::new(move || {
            let (status_title, status_row, setup_row, now_row, restore_row) =
                (status_title.clone(), status_row.clone(), setup_row.clone(), now_row.clone(), restore_row.clone());
            glib::spawn_future_local(async move {
                let st = gtk4::gio::spawn_blocking(backup::status).await.unwrap_or_else(|_| backup::Status::unknown());
                status_title.set_text(backup::card(&st).0);
                status_row.set_text(backup::detail(&st));
                setup_row.set_visible(!st.configured);
                setup_row.set_sensitive(st.readable);
                now_row.set_visible(st.configured && st.connected);
                restore_row.set_visible(st.configured && st.connected);
            });
        })
    };
    refresh();

    {
        let (window, refresh, setup_row, status_row) = (window.clone(), refresh.clone(), setup_row.clone(), status_row.clone());
        setup_row.clone().connect_clicked(move |_| {
            let (window, refresh, setup_row, status_row) = (window.clone(), refresh.clone(), setup_row.clone(), status_row.clone());
            glib::spawn_future_local(async move {
                let dlg = gtk4::FileDialog::builder().title("Choose the drive or folder for your backup").build();
                let Ok(file) = dlg.select_folder_future(Some(&window)).await else { return };
                let Some(path) = file.path() else { return };
                setup_row.set_sensitive(false);
                status_row.set_text("Setting up\u{2026}");
                let dest = path.join("nizho-backup");
                let res = gtk4::gio::spawn_blocking(move || backup::setup(&dest))
                    .await
                    .unwrap_or_else(|_| Err("The setup did not finish.".into()));
                setup_row.set_sensitive(true);
                match res {
                    Ok(done) => loop {
                        let r = recovery_key_dialog(&window, &done.key, &done.folder).choose_future().await;
                        if r == "copy" {
                            gtk4::prelude::WidgetExt::display(&window).clipboard().set_text(&done.key);
                            continue;
                        }
                        break;
                    },
                    Err(e) => status_row.set_text(&e),
                }
                refresh();
            });
        });
    }

    {
        let (refresh, now_row, status_row) = (refresh.clone(), now_row.clone(), status_title.clone());
        now_row.clone().connect_clicked(move |_| {
            let (refresh, now_row, status_row) = (refresh.clone(), now_row.clone(), status_row.clone());
            glib::spawn_future_local(async move {
                now_row.set_sensitive(false);
                status_row.set_text("Backing up\u{2026}");
                let res = gtk4::gio::spawn_blocking(backup::backup_now).await.unwrap_or_else(|_| Err("The backup did not finish.".into()));
                now_row.set_sensitive(true);
                refresh();
                if let Err(e) = res {
                    status_row.set_text(&e);
                }
            });
        });
    }

    {
        let (window, restore_row, status_row) = (window.clone(), restore_row.clone(), status_row.clone());
        restore_row.clone().connect_activated(move |_| {
            let (window2, status_row2) = (window.clone(), status_row.clone());
            restore_browser::open(&window, move |pick| {
                let (window, status_row) = (window2.clone(), status_row2.clone());
                glib::spawn_future_local(async move {
                    match pick {
                        restore_browser::Pick::Items { paths, snapshot } => restore_into_folder(&window, &status_row, paths, Some(snapshot)).await,
                        restore_browser::Pick::TypeInstead => {
                            if let Some(path) = ask_typed_path(&window, &status_row).await {
                                restore_into_folder(&window, &status_row, vec![path], None).await;
                            }
                        }
                    }
                });
            });
        });
    }

    b.append(&status_card);
    b.append(&group);
    b.append(&limits);
    // Read again when the page is shown: a waiting backup may have run since.
    b.connect_map(move |_| refresh());
    add_all(&b, more::backup());
    b.upcast()
}

// The VARA Hub runs as this user's systemd service (vara-hub.service), off
// until switched on here, and listens on this computer only.
const HUB_URL: &str = "http://127.0.0.1:8737";

fn hub_dir(sub: &str) -> std::path::PathBuf {
    glib::user_data_dir().join("vara-hub").join(sub)
}

// The commit name and email: VARA's own setting first, Git's otherwise.
fn current_identity() -> (String, String) {
    let file = glib::user_config_dir().join("vara").join("identity");
    let (mut name, mut email) = (String::new(), String::new());
    for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "name" => name = v.trim().to_string(),
                "email" => email = v.trim().to_string(),
                _ => {}
            }
        }
    }
    let git = |key: &str| {
        Command::new("git").args(["config", "--global", "--get", key]).output()
            .ok().filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    };
    if name.is_empty() { name = git("user.name"); }
    if email.is_empty() { email = git("user.email"); }
    (name, email)
}

fn run_ok(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).current_dir(glib::home_dir())
        .output().map(|o| o.status.success()).unwrap_or(false)
}

fn page_developer() -> gtk4::Widget {
    let b = page_box("Languages, VS Code and version control for writing code. The Hub runs on this computer only. Your name and email are part of every commit you share.");

    // Name and email for commits, written to VARA's and Git's own settings.
    let id_group = adw::PreferencesGroup::new();
    id_group.set_title("Name and email for commits");
    id_group.set_description(Some("VARA and Git put these on every commit you make."));
    let (name, email) = current_identity();
    let name_row = adw::EntryRow::new();
    name_row.set_title("Name");
    name_row.set_text(&name);
    let email_row = adw::EntryRow::new();
    email_row.set_title("Email");
    email_row.set_text(&email);
    let save_row = adw::ActionRow::new();
    save_row.set_title("Save for VARA and Git");
    let save = gtk4::Button::with_label("Save");
    save.set_valign(gtk4::Align::Center);
    save_row.add_suffix(&save);
    {
        let (n, e, row) = (name_row.clone(), email_row.clone(), save_row.clone());
        save.connect_clicked(move |btn| {
            let (name, email) = (n.text().trim().to_string(), e.text().trim().to_string());
            if !nizho_shell_common::commit_identity::valid_name(&name) {
                row.set_subtitle("Enter the name to put on your commits.");
                return;
            }
            if !nizho_shell_common::commit_identity::valid_email(&email) {
                row.set_subtitle("Enter an email like you@example.com.");
                return;
            }
            btn.set_sensitive(false);
            let (row, btn) = (row.clone(), btn.clone());
            glib::spawn_future_local(async move {
                let done = gtk4::gio::spawn_blocking(move || {
                    let vara = run_ok("vara", &["identity", "set", "--default", "--name", &name, "--email", &email]);
                    let git = run_ok("git", &["config", "--global", "user.name", &name])
                        && run_ok("git", &["config", "--global", "user.email", &email]);
                    (vara, git)
                }).await;
                row.set_subtitle(match done {
                    Ok((true, true)) => "Saved for VARA and Git.",
                    Ok((true, false)) => "Saved for VARA. Git's setting could not be changed.",
                    Ok((false, true)) => "Saved for Git. VARA's setting could not be changed.",
                    _ => "Could not save. Nothing was changed.",
                });
                btn.set_sensitive(true);
            });
        });
    }
    id_group.add(&name_row);
    id_group.add(&email_row);
    id_group.add(&save_row);

    // The local VARA Hub.
    let hub_group = adw::PreferencesGroup::new();
    hub_group.set_title("VARA Hub on this computer");
    hub_group.set_description(Some(
        "A web view of the repositories in your VARA folder. It listens only on this computer; other computers can't reach it.",
    ));
    let hub_row = adw::SwitchRow::new();
    hub_row.set_title("Run the VARA Hub");
    hub_row.set_subtitle(HUB_URL);
    hub_row.set_active(run_ok("systemctl", &["--user", "is-enabled", "--quiet", "vara-hub.service"]));
    let pass_row = adw::PasswordEntryRow::new();
    pass_row.set_title("Choose a Hub password (8 characters or more), then press Enter");
    pass_row.set_show_apply_button(true);
    pass_row.set_visible(false);
    let open_row = adw::ActionRow::new();
    open_row.set_title("Open the Hub");
    open_row.set_subtitle("Sign in with your username and Hub password.");
    open_row.set_activatable(true);
    open_row.add_suffix(&parts::chevron());
    open_row.set_sensitive(hub_row.is_active());
    open_row.connect_activated(|_| { let _ = Command::new("xdg-open").arg(HUB_URL).spawn(); });

    // Start or stop the service; the switch shows the result, not the wish.
    let set_hub: std::rc::Rc<dyn Fn(bool)> = {
        let (hub_row, open_row) = (hub_row.clone(), open_row.clone());
        std::rc::Rc::new(move |on: bool| {
            let (hub_row, open_row) = (hub_row.clone(), open_row.clone());
            glib::spawn_future_local(async move {
                let ok = gtk4::gio::spawn_blocking(move || {
                    let verb = if on { "enable" } else { "disable" };
                    let ok = run_ok("systemctl", &["--user", verb, "--now", "vara-hub.service"]);
                    if on && !run_ok("systemctl", &["--user", "is-active", "--quiet", "vara-hub.service"]) {
                        // Enabled but not running: undo, so the switch and the unit agree.
                        run_ok("systemctl", &["--user", "disable", "--now", "vara-hub.service"]);
                        return false;
                    }
                    ok
                }).await.unwrap_or(false);
                let now = run_ok("systemctl", &["--user", "is-active", "--quiet", "vara-hub.service"]);
                hub_row.set_active(now);
                open_row.set_sensitive(now);
                hub_row.set_subtitle(if ok { HUB_URL } else if on { "The Hub could not start." } else { "The Hub could not stop." });
            });
        })
    };
    {
        let (pass_row, set_hub) = (pass_row.clone(), set_hub.clone());
        hub_row.connect_active_notify(move |row| {
            let has_account = std::fs::read_dir(hub_dir("accounts")).map(|mut d| d.next().is_some()).unwrap_or(false);
            let enabled = run_ok("systemctl", &["--user", "is-enabled", "--quiet", "vara-hub.service"]);
            if row.is_active() == enabled {
                return; // a state change made by set_hub itself
            }
            if row.is_active() && !has_account {
                // First use: the Hub needs an account before it starts.
                row.set_active(false);
                pass_row.set_visible(true);
                pass_row.grab_focus();
                return;
            }
            set_hub(row.is_active());
        });
    }
    {
        let (hub_row, set_hub) = (hub_row.clone(), set_hub.clone());
        pass_row.connect_apply(move |entry| {
            let pass = entry.text().to_string();
            if pass.chars().count() < 8 {
                entry.set_title("Use at least 8 characters, then press Enter");
                return;
            }
            entry.set_sensitive(false);
            let (entry, hub_row, set_hub) = (entry.clone(), hub_row.clone(), set_hub.clone());
            glib::spawn_future_local(async move {
                let created = gtk4::gio::spawn_blocking(move || {
                    for sub in ["accounts", "policy", "meta"] {
                        let _ = std::fs::create_dir_all(hub_dir(sub));
                    }
                    let _ = std::fs::create_dir_all(glib::home_dir().join("VARA"));
                    // The password goes in on stdin, never on the command line,
                    // where other programs on this computer could read it.
                    let (a, p) = (hub_dir("accounts"), hub_dir("policy"));
                    let child = Command::new("vara")
                        .args(["account", "create", "--accounts", &a.to_string_lossy(),
                            "--policy", &p.to_string_lossy(), "--username", &glib::user_name().to_string_lossy(),
                            "--password-stdin"])
                        .current_dir(glib::home_dir())
                        .stdin(std::process::Stdio::piped())
                        .stdout(std::process::Stdio::null())
                        .spawn();
                    let Ok(mut child) = child else { return false };
                    use std::io::Write;
                    let wrote = child.stdin.take().is_some_and(|mut i| i.write_all(format!("{pass}\n").as_bytes()).is_ok());
                    child.wait().map(|s| s.success()).unwrap_or(false) && wrote
                }).await.unwrap_or(false);
                entry.set_text("");
                entry.set_sensitive(true);
                if created {
                    entry.set_visible(false);
                    set_hub(true);
                } else {
                    hub_row.set_subtitle("Could not create the Hub account.");
                }
            });
        });
    }
    hub_group.add(&hub_row);
    hub_group.add(&pass_row);
    hub_group.add(&open_row);

    b.append(&devtools::group());
    b.append(&id_group);
    b.append(&hub_group);
    add_all(&b, more::developer());
    b.upcast()
}

fn page_advanced(window: &adw::ApplicationWindow) -> gtk4::Widget {
    let b = page_box("Remote login, and details for troubleshooting.");
    b.append(&remote_login_group(window));

    let group = adw::PreferencesGroup::new();
    group.set_title("System");

    let bootc_row = adw::ActionRow::new();
    bootc_row.set_title("System image status");
    bootc_row.set_subtitle("bootc status");
    bootc_row.set_activatable(true);
    bootc_row.connect_activated(|_| run_in_terminal("bootc status; read -p 'Press Enter...'"));
    bootc_row.add_suffix(&parts::chevron());
    group.add(&bootc_row);

    let composefs_row = adw::ActionRow::new();
    composefs_row.set_title("Read-only system image");
    composefs_row.set_subtitle("The bootc system image is read-only; user data and system configuration remain writable");
    composefs_row.add_suffix(&parts::icon("lock-simple", 16, "ic"));
    group.add(&composefs_row);

    let tpm_row = adw::ActionRow::new();
    tpm_row.set_title("TPM measurements");
    tpm_row.set_subtitle("systemd-analyze pcrs");
    tpm_row.set_activatable(true);
    tpm_row.connect_activated(|_| run_in_terminal("systemd-analyze pcrs 2>/dev/null || echo 'No TPM'; read -p 'Press Enter...'"));
    tpm_row.add_suffix(&parts::chevron());
    group.add(&tpm_row);

    let logs_group = adw::PreferencesGroup::new();
    logs_group.set_title("Logs");

    let journal_row = adw::ActionRow::new();
    journal_row.set_title("System log");
    journal_row.set_subtitle("The last 50 entries");
    journal_row.set_activatable(true);
    journal_row.connect_activated(|_| run_in_terminal("journalctl -n 50 --no-pager; read -p 'Press Enter...'"));
    journal_row.add_suffix(&parts::chevron());
    logs_group.add(&journal_row);

    let nizhod_row = adw::ActionRow::new();
    nizhod_row.set_title("Privacy service log");
    nizhod_row.set_subtitle("nizhod, the last 30 entries");
    nizhod_row.set_activatable(true);
    nizhod_row.connect_activated(|_| run_in_terminal("journalctl -u nizhod -n 30 --no-pager; read -p 'Press Enter...'"));
    nizhod_row.add_suffix(&parts::chevron());
    logs_group.add(&nizhod_row);

    b.append(&group);
    b.append(&logs_group);
    add_all(&b, more::advanced());
    b.upcast()
}

/// Remote login (SSH): off by default; on asks for the administrator password every time and works on
/// home networks only. Keys are the way in; passwords are a second switch with its own warning.
fn remote_login_group(window: &adw::ApplicationWindow) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title("Remote login");
    group.set_description(Some("Lets another computer on your home network sign in to this one with SSH."));

    let main = adw::SwitchRow::new();
    main.set_title("Allow remote login");
    let passwords = adw::SwitchRow::new();
    passwords.set_title("Also allow passwords");
    passwords.set_subtitle(home::PASSWORDS_WARNING);
    let hour = adw::SwitchRow::new();
    hour.set_title("Turn off after an hour");
    hour.set_subtitle("For a one-off: remote login switches itself off within an hour.");

    let keys = adw::ActionRow::new();
    keys.set_title("Keys");
    let key_entry = adw::EntryRow::new();
    key_entry.set_title("Add a public key (ssh-ed25519 \u{2026})");
    key_entry.set_show_apply_button(true);

    group.add(&main);
    group.add(&passwords);
    group.add(&hour);
    group.add(&keys);
    group.add(&key_entry);

    let read = || (home::remote_status(), home::networks().is_some_and(|n| home::any_home(&n)),
                   std::fs::read_to_string(home::authorized_keys()).map(|t| home::count_keys(&t)).unwrap_or(0));
    let show = {
        let (main, passwords, hour, keys) = (main.clone(), passwords.clone(), hour.clone(), keys.clone());
        move |(r, any_home, n): (home::Remote, bool, usize), msg: Option<String>| {
            main.set_active(r.on);
            main.set_subtitle(&msg.unwrap_or_else(|| home::remote_subtitle(r, any_home)));
            passwords.set_active(r.passwords);
            hour.set_active(r.timer);
            // The choices apply when remote login is turned on; while it is on they change it.
            keys.set_subtitle(&home::keys_subtitle(n));
        }
    };
    let refresh = { let show = show.clone(); move |msg: Option<String>| show(read(), msg) };
    refresh(None);

    // One handler for all three switches: whatever changed, ask the helper for the state the switches show.
    let busy = std::rc::Rc::new(std::cell::Cell::new(false));
    let apply = {
        let (win, main, passwords, hour, refresh, busy) = (window.clone(), main.clone(), passwords.clone(), hour.clone(), refresh.clone(), busy.clone());
        move || {
            if busy.get() { return; }
            let now = home::remote_status();
            let (on, pw, h) = (main.is_active(), passwords.is_active(), hour.is_active());
            if !on && !now.on { return; } // choosing options while off: they apply when it is turned on
            if on == now.on && pw == now.passwords && h == now.timer { return; }
            busy.set(true);
            let (win, refresh, busy, passwords) = (win.clone(), refresh.clone(), busy.clone(), passwords.clone());
            glib::spawn_future_local(async move {
                // The plan's warnings, before anything opens.
                let mut warn = Vec::new();
                if on && !now.on { warn.push(home::REMOTE_WARNING); }
                if on && pw && !now.passwords { warn.push(home::PASSWORDS_WARNING); }
                if !warn.is_empty() {
                    let d = adw::MessageDialog::new(Some(&win), Some(if now.on { "Allow passwords?" } else { "Allow remote login?" }), Some(&warn.join(" ")));
                    d.add_response("cancel", "Cancel");
                    d.add_response("go", "Allow");
                    d.set_response_appearance("go", adw::ResponseAppearance::Destructive);
                    d.set_close_response("cancel");
                    if d.choose_future().await != "go" {
                        refresh(None);
                        // Options chosen before turning on stay as chosen.
                        if !now.on { passwords.set_active(pw); }
                        busy.set(false);
                        return;
                    }
                }
                let out = gtk4::gio::spawn_blocking(move || home::set_remote(on, pw, h)).await
                    .unwrap_or(phone::Outcome::Failed("The helper did not finish.".into()));
                let msg = match out {
                    phone::Outcome::Done => None,
                    phone::Outcome::Cancelled => Some("The password prompt was cancelled, so nothing changed.".to_string()),
                    phone::Outcome::Failed(e) => Some(format!("Couldn't change remote login: {e}")),
                };
                refresh(msg);
                busy.set(false);
            });
        }
    };
    for row in [&main, &passwords, &hour] {
        let apply = apply.clone();
        row.connect_active_notify(move |_| apply());
    }

    // Read again each time this is shown: a network may have been marked as home on the Wi-Fi page, or
    // remote login may have turned itself off after its hour.
    group.connect_map(move |_| {
        let (show, busy, main, passwords, hour) = (show.clone(), busy.clone(), main.clone(), passwords.clone(), hour.clone());
        glib::spawn_future_local(async move {
            let Ok(now) = gtk4::gio::spawn_blocking(read).await else { return };
            // Not while a change is on its way, and showing what was read is not a change itself.
            if busy.replace(true) { return; }
            let chosen = (!now.0.on && !main.is_active()).then(|| (passwords.is_active(), hour.is_active()));
            show(now, None);
            // Options chosen before turning on stay as chosen.
            if let Some((pw, h)) = chosen { passwords.set_active(pw); hour.set_active(h); }
            busy.set(false);
        });
    });

    let refresh_keys = refresh.clone();
    key_entry.connect_apply(move |entry| {
        let text = entry.text().to_string();
        match home::add_key(&home::authorized_keys(), &text) {
            Ok(()) => { entry.set_text(""); refresh_keys(None); }
            Err(e) => entry.set_title(e),
        }
    });
    key_entry.connect_changed(|entry| entry.set_title("Add a public key (ssh-ed25519 \u{2026})"));
    group
}

// ── Helpers ─────────────────────────────────────────────────────────────────

/// An ordinary page: its groups stand in two columns when the window is wide.
fn page_box(sub: &str) -> columns::Columns {
    page_with(sub, columns::PAGE)
}

fn page_with(sub: &str, rule: columns::Rule) -> columns::Columns {
    let b = columns::Columns::new(rule);
    // In a wide window the rows stand on the same edge as the lines of parts.rs.
    b.add_css_class("flush");
    b.set_margin_top(14);
    b.set_margin_bottom(24);
    // The title stands in the window's header, as on every other page.
    let about = gtk4::Label::new(Some(sub));
    about.add_css_class("nizho-sub");
    about.set_xalign(0.0);
    about.set_wrap(true);
    b.add(&about, columns::Place::Across);
    b
}

fn add_all(page: &columns::Columns, sections: Vec<gtk4::Box>) {
    for section in &sections {
        page.append(section);
    }
}

fn run_in_terminal(cmd: &str) {
    let _ = Command::new("konsole").args(["-e", "sh", "-c", cmd]).spawn();
}

fn system_zone() -> Option<String> {
    let link = std::fs::read_link("/etc/localtime").ok()?;
    let s = link.to_string_lossy();
    s.split_once("zoneinfo/").map(|(_, z)| z.to_string()).filter(|z| !z.is_empty())
}

fn nizho_wallpaper(args: &[&str]) -> Option<String> {
    let out = Command::new("timeout").arg("30").arg("/usr/libexec/nizho-wallpaper").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Store a place (or go back to the time zone). `Some(true)`: the wallpaper uses it now;
/// `Some(false)`: stored, but the desktop could not be reached; `None`: not stored.
fn store_sun_place(args: &[&str]) -> Option<bool> {
    let status = Command::new("timeout").arg("30").arg("/usr/libexec/nizho-wallpaper").args(args).status().ok()?;
    match status.code() {
        Some(0) => Some(true),
        Some(3) => Some(false),
        // Stopped after 30 seconds: the place may already be stored, so read it back.
        Some(124) => {
            let now = Command::new("timeout").arg("30").arg("/usr/libexec/nizho-wallpaper").arg("place").output().ok()?;
            let stored = match args {
                ["place", "set", lat, lon, _] => now.status.success()
                    && String::from_utf8_lossy(&now.stdout).lines().nth(1) == Some(format!("{lat} {lon}").as_str()),
                // Exit code 1 is its answer "no place is chosen"; any other failure proves nothing.
                _ => now.status.code() == Some(1),
            };
            stored.then_some(false)
        }
        _ => None,
    }
}

/// Show the chosen place, or the time zone it falls back to.
fn refresh_sun_row(row: adw::ActionRow) {
    glib::spawn_future_local(async move {
        let chosen = gtk4::gio::spawn_blocking(|| nizho_wallpaper(&["place"]).as_deref().and_then(sun_place::chosen_from_output))
            .await.ok().flatten();
        row.set_subtitle(&sun_place::subtitle(chosen.as_deref(), system_zone().as_deref()));
    });
}

/// Pick a city from the list on this computer; or go back to the time zone.
fn sun_place_dialog(parent: &adw::ApplicationWindow, row: adw::ActionRow) {
    let win = adw::Window::builder().title(sun_place::TITLE).modal(true).transient_for(parent)
        .default_width(460).default_height(560).build();
    let header = adw::HeaderBar::new();
    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    body.set_margin_top(12);
    body.set_margin_bottom(12);
    body.set_margin_start(12);
    body.set_margin_end(12);
    let entry = gtk4::SearchEntry::new();
    entry.set_placeholder_text(Some("City or town"));
    entry.update_property(&[gtk4::accessible::Property::Label("City or town")]);
    body.append(&entry);
    let note = gtk4::Label::new(Some("Loading places…"));
    note.add_css_class("dim-label");
    note.set_wrap(true);
    note.set_xalign(0.0);
    body.append(&note);
    let list = gtk4::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk4::SelectionMode::None);
    list.set_visible(false);
    let scroll = gtk4::ScrolledWindow::builder().child(&list).vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never).build();
    body.append(&scroll);
    let zone_btn = gtk4::Button::with_label("Use my time zone");
    zone_btn.add_css_class("pill");
    zone_btn.set_halign(gtk4::Align::Start);
    body.append(&zone_btn);
    let credit = gtk4::Label::new(Some(sun_place::CREDIT));
    credit.add_css_class("caption");
    credit.add_css_class("dim-label");
    credit.set_wrap(true);
    credit.set_xalign(0.0);
    body.append(&credit);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&body));
    win.set_content(Some(&view));
    let esc = gtk4::EventControllerKey::new();
    {
        let win = win.clone();
        esc.connect_key_pressed(move |_, key, _, _| {
            if key == gtk4::gdk::Key::Escape { win.close(); glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
    }
    win.add_controller(esc);
    {
        // The search field keeps Escape for itself, so the window's own handler never sees it there.
        let win = win.clone();
        entry.connect_stop_search(move |_| win.close());
    }

    let cities: std::rc::Rc<std::cell::RefCell<Vec<sun_place::City>>> = Default::default();
    let first: std::rc::Rc<std::cell::RefCell<Option<sun_place::City>>> = Default::default();
    let busy = std::rc::Rc::new(std::cell::Cell::new(false));
    // Store the choice, then refresh the row; the window closes only when it worked.
    let choose = {
        let (win, row, note, busy) = (win.clone(), row.clone(), note.clone(), busy.clone());
        std::rc::Rc::new(move |pick: Option<sun_place::City>| {
            if busy.replace(true) { return; }
            note.set_text("Saving…");
            note.set_visible(true);
            let (win, row, note, busy) = (win.clone(), row.clone(), note.clone(), busy.clone());
            glib::spawn_future_local(async move {
                let done = gtk4::gio::spawn_blocking(move || match &pick {
                    Some(c) => store_sun_place(&["place", "set", &c.lat, &c.lon, &c.label()]),
                    None => store_sun_place(&["place", "clear"]),
                }).await.ok().flatten();
                busy.set(false);
                match done {
                    Some(true) => {
                        refresh_sun_row(row);
                        win.close();
                    }
                    Some(false) => {
                        refresh_sun_row(row);
                        note.set_text("Saved, but the wallpaper couldn't be changed just now. If it's still the same after you next sign in, choose this again.");
                        note.set_visible(true);     // typing meanwhile may have hidden it
                    }
                    None => {
                        note.set_text("Couldn't save this. Try again.");
                        note.set_visible(true);
                    }
                }
            });
        })
    };
    let show = {
        let (list, note, cities, first, choose) = (list.clone(), note.clone(), cities.clone(), first.clone(), choose.clone());
        // The computer's own country, from its time zone, so its places come first.
        let home = system_zone().and_then(|z| {
            std::fs::read_to_string("/usr/share/zoneinfo/zone.tab").ok().and_then(|t| sun_place::zone_country(&t, &z))
        });
        move |typed: &str| {
            while let Some(child) = list.first_child() { list.remove(&child); }
            let all = cities.borrow();
            let found = sun_place::search(&all, typed, 30, home.as_deref());
            *first.borrow_mut() = found.first().map(|c| (*c).clone());
            for c in &found {
                let r = adw::ActionRow::new();
                r.set_use_markup(false);
                r.set_title(&c.name);
                let mut where_ = vec![c.region.as_str(), c.country.as_str()];
                where_.retain(|p| !p.is_empty() && *p != c.name);
                where_.dedup();
                r.set_subtitle(&where_.join(", "));
                r.set_activatable(true);
                let (c, choose) = ((*c).clone(), choose.clone());
                r.connect_activated(move |_| choose(Some(c.clone())));
                list.append(&r);
            }
            let empty = typed.trim().is_empty();
            list.set_visible(!found.is_empty());
            note.set_visible(found.is_empty() || empty);
            note.set_text(&if all.is_empty() {
                "The list of places is missing on this computer.".to_string()
            } else if empty && !found.is_empty() {
                format!("The biggest places in {}. Type to find yours.", found[0].country)
            } else if empty {
                "Type the name of your city or town.".to_string()
            } else if found.is_empty() {
                "No place by that name. Try a bigger town nearby: the list has places with 15,000 or more people, and some smaller capitals.".to_string()
            } else {
                String::new()
            });
        }
    };
    {
        let show = show.clone();
        entry.connect_search_changed(move |e| show(&e.text()));
    }
    {
        let (first, choose, show) = (first.clone(), choose.clone(), show.clone());
        // Search again first: the list may still be the one for the text before the last key.
        entry.connect_activate(move |e| { show(&e.text()); if let Some(c) = first.borrow().clone() { choose(Some(c)) } });
    }
    {
        let choose = choose.clone();
        zone_btn.connect_clicked(move |_| choose(None));
    }
    {
        let (cities, entry) = (cities.clone(), entry.clone());
        glib::spawn_future_local(async move {
            let path = std::env::var("NIZHO_CITIES").unwrap_or_else(|_| sun_place::CITIES.into());
            let parsed = gtk4::gio::spawn_blocking(move || std::fs::read_to_string(path).map(|t| sun_place::parse(&t)).unwrap_or_default())
                .await.unwrap_or_default();
            *cities.borrow_mut() = parsed;
            show(&entry.text());
        });
    }
    win.present();
    entry.grab_focus();
}

/// What went wrong when Settings tried to open another app, if anything did. An app that cannot start,
/// or one that fails within `QUICK_FAIL` of starting, counts; one that runs longer and fails later is
/// that app's own business. (The Privacy row looked dead on a laptop: the app it opened closed at once
/// and Settings showed nothing, 13 Dec.)
const QUICK_FAIL: std::time::Duration = std::time::Duration::from_secs(3);

fn open_failure(spawned: Result<(), String>, exit_ok: bool, ran_for: std::time::Duration) -> Option<String> {
    match spawned {
        Err(e) => Some(format!("It could not be started: {e}")),
        Ok(()) if !exit_ok && ran_for < QUICK_FAIL => Some("It closed as it started.".into()),
        Ok(()) => None,
    }
}

/// Open another app (`argv[0]` plus its arguments) from a row. If it does not start, or closes with an
/// error at once, say so in a dialog instead of doing nothing. `name` is what the row calls the app.
fn open_app(from: &impl IsA<gtk4::Widget>, name: &'static str, argv: &'static [&'static str]) {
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
        }
        Ok(child) => {
            // Waiting also reaps the child, so no zombie is left behind while Settings stays open.
            child.wait_check_async(None::<&gtk4::gio::Cancellable>, move |res| {
                if let Some(why) = open_failure(Ok(()), res.is_ok(), started.elapsed()) {
                    report(&anchor, format!("{why} The system log may say more: journalctl --user -b _COMM={}", argv[0]));
                }
            });
        }
    }
}

/// On or off: the Ribbon's strands opening on the first desktop after a start.
fn reveal_row() -> adw::SwitchRow {
    const SUBTITLE: &str = "The Ribbon's strands open one after another the first time you sign in after a start. With Reduce motion on, it stays still.";
    let row = adw::SwitchRow::new();
    row.set_title("Animate the wallpaper after a start");
    row.set_subtitle(SUBTITLE);
    let on = || nizho_wallpaper(&["reveal"]).map_or(true, |out| out.trim() != "off");
    row.set_active(on());
    row.connect_active_notify(move |row| {
        let want = row.is_active();
        if want == on() {
            return; // the change made below, shown back to the switch
        }
        let row = row.clone();
        row.set_sensitive(false);
        glib::spawn_future_local(async move {
            let stored = gtk4::gio::spawn_blocking(move || store_sun_place(&["reveal", if want { "on" } else { "off" }]))
                .await.ok().flatten();
            row.set_active(on());
            row.set_sensitive(true);
            row.set_subtitle(match stored {
                Some(true) => SUBTITLE,
                Some(false) => "Saved. The desktop could not be reached; switch it again later.",
                None => "Couldn't change this.",
            });
        });
    });
    row
}

/// Forget the picked wallpaper and let nizho-wallpaper set the Nizho one for the current look.
fn reset_wallpaper(row: adw::ActionRow) {
    glib::spawn_future_local(async move {
        let look = current_look();
        let ok = gtk4::gio::spawn_blocking(move || {
            let rec = gtk4::glib::user_config_dir().join("nizho").join("wallpaper");
            match std::fs::remove_file(rec) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return false,
            }
            Command::new("timeout")
                .args(["30", "/usr/libexec/nizho-wallpaper", "apply", "--force", look])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        }).await.unwrap_or(false);
        if ok {
            set_default_wallpaper(&row, look);
        } else {
            row.set_subtitle("Could not apply wallpaper. Try Plasma Desktop Settings.");
        }
    });
}

/// A wallpaper in the list: its name, what picking it records, and the pictures that show it.
#[derive(Clone, Debug, PartialEq)]
struct Wall {
    name: String,
    pick: String,
    shows: Vec<String>,
}

/// Nizho's own wallpapers in `dir`: the Ribbon that changes through the day (when `through_day`:
/// its Plasma plugin is here), its six pictures, then the other Nizho ones by name. The
/// Light and Dark defaults are left out: they are what Reset gives back.
fn nizho_wallpapers(dir: &std::path::Path, through_day: bool) -> Vec<Wall> {
    // Folder suffix, name people see, in the order of the day.
    const MOODS: [(&str, &str); 6] = [("Sunrise", "Sunrise"), ("Morning", "Morning"), ("Day", "Day"), ("Afternoon", "Afternoon"),
                                      ("Evening", "Evening"), ("Night", "Night")];
    let picture = |id: &str| -> Option<String> {
        let files = std::fs::read_dir(dir.join(id).join("contents/images")).ok()?;
        let mut found: Vec<String> = files.flatten().map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| e == "jpg" || e == "png"))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        found.sort();
        found.into_iter().next()
    };
    let mut walls = Vec::new();
    let moods: Vec<Wall> = MOODS.iter()
        .filter_map(|(id, label)| picture(&format!("Nizho-Ribbon-{id}")).map(|p| Wall { name: format!("Ribbon, {}", label.to_lowercase()), pick: p.clone(), shows: vec![p] }))
        .collect();
    if through_day && moods.len() == MOODS.len() && dir.join("Nizho-Ribbon/contents/images/dynamic.avif").exists() {
        walls.push(Wall {
            name: "Ribbon, through the day".into(),
            pick: RIBBON.into(),
            shows: moods.iter().flat_map(|w| w.shows.clone()).collect(),
        });
    }
    walls.extend(moods);
    let mut rest: Vec<Wall> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| id.starts_with("Nizho-") && !id.starts_with("Nizho-Ribbon")
            && !["Nizho-Light", "Nizho-Dark"].iter().any(|d| id.starts_with(d)))
        .filter_map(|id| {
            let p = picture(&id)?;
            let name = id.trim_start_matches("Nizho-").replace('-', " ");
            Some(Wall { name, pick: p.clone(), shows: vec![p] })
        })
        .collect();
    rest.sort_by(|a, b| a.name.cmp(&b.name));
    walls.extend(rest);
    walls
}

/// What a picked file is called: the name in the list for Nizho's own, the path for yours.
fn wallpaper_label(path: &str) -> String {
    nizho_wallpapers(std::path::Path::new("/usr/share/wallpapers"), false).into_iter()
        .find(|w| wallpaper_now::is_pick(path, &w.pick))
        .map_or_else(|| path.to_string(), |w| w.name)
}

/// A small copy of a picture, as RGB(A) bytes: width, height, row length, has alpha, bytes.
fn small_picture(path: &str, width: i32) -> Option<(i32, i32, i32, bool, Vec<u8>)> {
    let p = gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(path, width, -1, true).ok()?;
    Some((p.width(), p.height(), p.rowstride(), p.has_alpha(), p.read_pixel_bytes().to_vec()))
}

const TILE: (i32, i32) = (168, 95);

/// The wallpapers that come with Nizho, as pictures to click.
fn wallpaper_gallery(row: &adw::ActionRow) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title("Nizho wallpapers");
    let flow = gtk4::FlowBox::new();
    flow.set_selection_mode(gtk4::SelectionMode::None);
    flow.set_homogeneous(true);
    flow.set_min_children_per_line(2);
    flow.set_max_children_per_line(6);
    flow.set_column_spacing(4);
    flow.set_row_spacing(4);
    group.add(&flow);

    let through_day = std::path::Path::new("/usr/share/plasma/wallpapers/com.github.zzag.dynamic").is_dir();
    let dir = std::env::var("NIZHO_WALLPAPERS").unwrap_or_else(|_| "/usr/share/wallpapers".into());
    let walls = nizho_wallpapers(std::path::Path::new(&dir), through_day || std::env::var_os("NIZHO_WALLPAPERS").is_some());
    if walls.is_empty() {
        flow.set_visible(false);
        group.set_description(Some("None found on this computer."));
        return group;
    }
    let tiles: std::rc::Rc<Vec<(String, gtk4::Button)>> =
        std::rc::Rc::new(walls.iter().map(|w| (w.pick.clone(), gtk4::Button::new())).collect());
    // The ring goes by the row below it, so a picture from your files or a reset moves it too.
    let mark = {
        let tiles = tiles.clone();
        move || {
            let now = wallpaper_now();
            for (pick, b) in tiles.iter() {
                let on = match &now {
                    Now::Ribbon => pick == RIBBON,
                    Now::Picture(p) => wallpaper_now::is_pick(p, pick),
                    Now::Other | Now::Unknown => false,
                };
                if on { b.add_css_class("chosen") } else { b.remove_css_class("chosen") }
                b.update_state(&[gtk4::accessible::State::Selected(Some(on))]);
            }
        }
    };
    let mut pictures = Vec::new();
    for (w, (_, b)) in walls.iter().zip(tiles.iter()) {
        // The one that changes is shown as strips of all its pictures side by side.
        let strips = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        strips.set_homogeneous(true);
        strips.set_overflow(gtk4::Overflow::Hidden);
        strips.add_css_class("wp-pic");
        strips.set_size_request(TILE.0, TILE.1);
        for path in &w.shows {
            let p = gtk4::Picture::new();
            p.set_content_fit(gtk4::ContentFit::Cover);
            p.set_can_shrink(true);
            p.set_size_request(TILE.0 / w.shows.len() as i32, TILE.1);
            strips.append(&p);
            pictures.push((path.clone(), p));
        }
        let frame = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        frame.add_css_class("wp-frame");
        frame.set_halign(gtk4::Align::Center);
        // A loaded picture asks for its own width; four side by side would make this tile wider.
        frame.append(&adw::Clamp::builder().maximum_size(TILE.0).tightening_threshold(TILE.0).child(&strips).build());
        let name = gtk4::Label::new(Some(&w.name));
        name.add_css_class("caption");
        name.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        col.append(&frame);
        col.append(&name);
        b.set_child(Some(&col));
        b.add_css_class("flat");
        b.add_css_class("wp-tile");
        b.set_tooltip_text(Some(&w.name));
        b.update_property(&[gtk4::accessible::Property::Label(&w.name)]);
        let (pick, row) = (w.pick.clone(), row.clone());
        b.connect_clicked(move |_| {
            if pick == RIBBON { apply_ribbon(row.clone()) } else { apply_wallpaper(pick.clone(), row.clone()) }
        });
        flow.append(b);
    }
    mark();
    row.connect_subtitle_notify(move |_| mark());

    // One at a time and off the main thread: they are full-size pictures.
    glib::spawn_future_local(async move {
        for (path, p) in pictures {
            let scale = p.scale_factor();
            let small = gtk4::gio::spawn_blocking(move || small_picture(&path, TILE.0 * scale)).await.ok().flatten();
            if let Some((w, h, stride, alpha, bytes)) = small {
                let format = if alpha { gtk4::gdk::MemoryFormat::R8g8b8a8 } else { gtk4::gdk::MemoryFormat::R8g8b8 };
                let t = gtk4::gdk::MemoryTexture::new(w, h, format, &glib::Bytes::from_owned(bytes), stride as usize);
                p.set_paintable(Some(&t));
            }
        }
    });
    group
}

/// Set the Ribbon that changes through the day, and remember it as a choice.
fn apply_ribbon(row: adw::ActionRow) {
    glib::spawn_future_local(async move {
        let look = current_look();
        let ok = gtk4::gio::spawn_blocking(move || {
            Command::new("timeout")
                .args(["30", "/usr/libexec/nizho-wallpaper", "apply", "--force", look])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        }).await.unwrap_or(false);
        if ok {
            let conf = gtk4::glib::user_config_dir().join("nizho");
            let _ = std::fs::create_dir_all(&conf);
            let _ = std::fs::write(conf.join("wallpaper"), RIBBON);
            wallpaper_now::set_here(Now::Ribbon);
            row.set_subtitle(RIBBON_LABEL);
        } else {
            row.set_subtitle("Could not apply wallpaper. Try Plasma Desktop Settings.");
        }
    });
}

fn apply_wallpaper(path: String, row: adw::ActionRow) {
    glib::spawn_future_local(async move {
        let selected = path.clone();
        let result = gtk4::gio::spawn_blocking(move || {
            Command::new("timeout").args(["15", "plasma-apply-wallpaperimage", &selected]).output()
        }).await;
        if matches!(result, Ok(Ok(ref out)) if out.status.success()) {
            let conf = gtk4::glib::user_config_dir().join("nizho");
            let _ = std::fs::create_dir_all(&conf);
            let _ = std::fs::write(conf.join("wallpaper"), &path);
            wallpaper_now::set_here(Now::Picture(path.clone()));
            row.set_subtitle(&wallpaper_label(&path));
        } else {
            row.set_subtitle("Could not apply wallpaper. Try Plasma Desktop Settings.");
        }
    });
}

#[cfg(test)]
mod accent_tests {
    use super::*;

    fn kg(v: &str) -> String { format!("[General]\nfoo=1\nAccentColor={v}\n[Other]\nx=2\n") }

    #[test]
    fn every_preset_maps_to_its_name() {
        for (name, (r, g, b)) in nizho_shell_common::theme::listed_accents() {
            assert_eq!(accent_name_from_kdeglobals(&kg(&format!("{r},{g},{b}"))), name);
            assert_eq!(accent_name_from_kdeglobals(&kg(&format!("{r}, {g}, {b}"))), name);
        }
    }

    #[test]
    fn an_unknown_colour_is_custom() {
        assert_eq!(accent_name_from_kdeglobals(&kg("1,2,3")), "custom");
        assert_eq!(accent_name_from_kdeglobals(&kg("84,151,218")), "custom"); // one off blue
    }

    #[test]
    fn missing_or_garbled_is_green() {
        for t in ["", "[General]\nx=1\n", "AccentColor=84,151,217\n", "[Other]\nAccentColor=84,151,217\n"] {
            assert_eq!(accent_name_from_kdeglobals(t), "green", "{t:?}");
        }
        for v in ["", "blue", "84,151", "84,151,217,255,1", "300,1,1", "-1,2,3", "#5497d9", "a,b,c"] {
            assert_eq!(accent_name_from_kdeglobals(&kg(v)), "green", "{v:?}");
        }
    }

    #[test]
    fn an_alpha_value_is_handled() {
        assert_eq!(accent_name_from_kdeglobals(&kg("84,151,217,255")), "blue");
        assert_eq!(accent_name_from_kdeglobals(&kg("1,2,3,255")), "custom");
    }

    #[test]
    fn default_wallpaper_follows_the_look_only() {
        assert_eq!(default_wallpaper("light"), "/usr/share/wallpapers/Nizho-Light");
        assert_eq!(default_wallpaper("dark"), "/usr/share/wallpapers/Nizho-Dark");
    }

    #[test]
    fn default_wallpaper_paths_are_recognised() {
        assert!(is_default_wallpaper("/usr/share/nizho/wallpapers/default-dark.png"));
        assert!(is_default_wallpaper("/usr/share/wallpapers/Nizho-Light"));
        assert!(is_default_wallpaper("/usr/share/wallpapers/Nizho-Dark\n"));
        assert!(is_default_wallpaper("/usr/share/nizho/wallpapers/default-light-blue.png"));
        assert!(!is_default_wallpaper("/usr/share/wallpapers/Nizho-Ribbon-Morning/contents/images/3840x2160.jpg"));
        assert!(!is_default_wallpaper("ribbon"));
        assert!(!is_default_wallpaper("/home/ram/Pictures/me.png"));
        assert!(!is_default_wallpaper(""));
    }
}

#[cfg(test)]
mod sidebar_tests {
    use super::*;

    fn hits(q: &str) -> Vec<&'static str> {
        PAGES.iter().filter(|p| page_matches(p, q)).map(|p| p.name).collect()
    }

    #[test]
    fn an_empty_search_shows_every_page_in_the_agreed_order() {
        let names: Vec<_> = PAGES.iter().map(|p| p.name).collect();
        assert_eq!(names, ["Wi-Fi", "Bluetooth", "Sound", "Devices", "Appearance", "Desktop", "Privacy", "Backup", "Meeting mode", "Updates", "Battery", "General", "Developer tools", "Advanced"]);
        assert_eq!(hits("").len(), PAGES.len());
    }

    #[test]
    fn groups_open_at_appearance_and_updates() {
        let starts: Vec<_> = PAGES.iter().filter(|p| p.group_start).map(|p| p.name).collect();
        assert_eq!(starts, ["Appearance", "Updates"]);
    }

    #[test]
    fn search_matches_names_and_keywords() {
        assert_eq!(hits("wi"), ["Wi-Fi"]);
        assert_eq!(hits("vpn"), ["Wi-Fi"]);
        assert_eq!(hits("dns"), ["Privacy"]);
        assert_eq!(hits("pair"), ["Bluetooth"]);
        assert_eq!(hits("printer"), ["Devices"]);
        for word in ["tamil", "hindi", "indian", "typing", "தமிழ்", "हिंदी"] { assert_eq!(hits(word), ["Devices"], "{word}"); }
        assert_eq!(hits("dev"), ["Devices", "Developer tools"]);
        assert_eq!(hits("accent"), ["Appearance"]);
        assert_eq!(hits("crest"), ["Desktop"]);
        assert_eq!(hits("playing"), ["Desktop"]);
        assert_eq!(hits("time zone"), ["General"]);
        assert_eq!(hits("password"), ["Wi-Fi", "General"]);
        assert_eq!(hits("default apps"), ["General"]);
        assert_eq!(hits("lid"), ["General"]);
        assert_eq!(hits("mouse"), ["Devices"]);
        for word in ["touchpad", "gesture", "swipe", "fingers", "tap to click", "natural scrolling"] { assert_eq!(hits(word), ["Devices"], "{word}"); }
        assert_eq!(hits("report a problem"), ["General"]);
        assert_eq!(hits("report problem"), ["General"]);
        assert_eq!(hits("help"), ["Desktop", "General"]); // Desktop has "helpers"
        assert!(hits("zzzz").is_empty());
    }

    #[test]
    fn the_words_people_type_find_their_page() {
        for (word, page) in [("internet", "Wi-Fi"), ("qr code", "Wi-Fi"), ("cable", "Wi-Fi"), ("earbuds", "Bluetooth"), ("kde connect", "Devices"), ("music", "Sound"), ("resolution", "Devices"),
                             ("background", "Appearance"), ("dock", "Appearance"), ("convert", "Desktop"), ("firefox", "Privacy"), ("usb", "Backup"),
                             ("automatic", "Updates"), ("saver", "Battery"), ("cpu", "General"), ("python", "Developer tools"), ("tpm", "Advanced")] {
            assert!(hits(word).contains(&page), "{word}: {:?}", hits(word));
        }
    }

    #[test]
    fn keyboard_words_find_the_page_with_the_keyboard_row() {
        for q in ["keyboard", "typing", "layout"] {
            assert_eq!(hits(q), ["Devices"], "{q}");
        }
        // General's "Language and region" row is about the desktop's language.
        assert_eq!(hits("language"), ["Devices", "General"]);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn leaving_and_coming_back_leaves_one_timer() {
        adw::init().expect("needs a display");
        let page = gtk4::Label::new(None);
        let window = gtk4::Window::builder().child(&page).build();
        let looks = std::rc::Rc::new(std::cell::Cell::new(0));
        let counted = looks.clone();
        while_shown(&page, 1, move || counted.set(counted.get() + 1));
        let wait = |ms: u64| {
            let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
            while std::time::Instant::now() < end {
                while glib::MainContext::default().iteration(false) {}
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        window.present();
        wait(100);
        for _ in 0..3 { page.set_visible(false); page.set_visible(true); }
        assert_eq!(looks.get(), 4, "once each time it is shown");
        wait(2600);
        let more = looks.get() - 4;
        assert!((1..=3).contains(&more), "one timer, not four: {more}");
        page.set_visible(false);
        let left = looks.get();
        wait(2200);
        assert_eq!(looks.get(), left, "nothing runs once it is left");
        window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run with xvfb-run and --ignored"]
    fn a_page_opens_at_its_top_whatever_the_last_one_was_scrolled_to() {
        adw::init().expect("GTK display for the page test");
        let stack = page_stack();
        for (name, height) in [("Wi-Fi", 4000), ("Devices", 3000)] {
            let long = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
            long.set_size_request(-1, height);
            stack.add_named(&long, Some(name));
        }
        stack.add_named(&gtk4::Label::new(Some("short")), Some("Advanced"));
        let scroll = gtk4::ScrolledWindow::builder().child(&stack).build();
        let window = gtk4::Window::builder().default_width(600).default_height(400).child(&scroll).build();
        window.present();
        let settle = || { let ctx = glib::MainContext::default(); for _ in 0..200 { ctx.iteration(false); std::thread::sleep(std::time::Duration::from_millis(2)); } };
        settle();
        let adj = scroll.vadjustment();
        assert!(adj.upper() >= 4000.0, "the long page did not get its height: {}", adj.upper());
        adj.set_value(2500.0);
        settle();
        assert_eq!(adj.value(), 2500.0);

        // Another long page: the old place would be a valid one there too.
        let title = gtk4::Label::new(None);
        show_page_from_top(&stack, &scroll, &title, "Devices");
        settle();
        assert_eq!(adj.value(), 0.0);
        adj.set_value(1500.0);
        settle();

        show_page_from_top(&stack, &scroll, &title, "Advanced");
        settle();
        assert_eq!(stack.visible_child_name().as_deref(), Some("Advanced"));
        assert_eq!(adj.value(), 0.0);
        // The short page has nothing below the window to scroll into.
        assert!(adj.upper() - adj.page_size() < 1.0, "{} of {}", adj.page_size(), adj.upper());

        show_page_from_top(&stack, &scroll, &title, "Wi-Fi");
        settle();
        assert_eq!(adj.value(), 0.0);
        assert_eq!(title.text(), "Wi-Fi");
        window.destroy();
    }

    fn descendants(widget: &gtk4::Widget, out: &mut Vec<gtk4::Widget>) {
        out.push(widget.clone());
        let mut child = widget.first_child();
        while let Some(c) = child {
            descendants(&c, out);
            child = c.next_sibling();
        }
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn headers_are_one_kind_and_backup_offers_nothing_it_cannot_do() {
        adw::init().expect("GTK display");
        std::env::set_var("NIZHO_BACKUP_BIN", "/nonexistent/nizho-backup");
        let settle = || { let ctx = glib::MainContext::default(); for _ in 0..300 { ctx.iteration(false); std::thread::sleep(std::time::Duration::from_millis(2)); } };
        let all = |w: &gtk4::Widget| { let mut out = Vec::new(); descendants(w, &mut out); out };
        let labels = |w: &gtk4::Widget| all(w).into_iter().filter_map(|w| w.downcast::<gtk4::Label>().ok()).collect::<Vec<_>>();

        // An ordinary page, a whole page and a page inside another carry the same title in the same strip.
        let (plain, title) = split::title_bar("Devices");
        assert!(title.has_css_class("t-list-title"));
        let back = parts::icon_button("caret-left", "Back to General");
        for view in [split::whole_page("Sound", None, &[]).upcast::<gtk4::Widget>(), split::sub_page("Health", &back, &[]).upcast(), plain.upcast()] {
            assert_eq!(labels(&view).iter().filter(|l| l.has_css_class("t-list-title")).count(), 1);
            let bar = all(&view).into_iter().find_map(|w| w.downcast::<adw::HeaderBar>().ok()).expect("header");
            assert!(bar.has_css_class("tall"));
            // A page inside another has its own arrow, so the folded columns add none.
            assert_eq!(bar.shows_back_button(), !all(bar.upcast_ref()).contains(back.upcast_ref()));
        }
        let body = page_box("What this page is for.");
        assert!(labels(body.upcast_ref()).iter().all(|l| !l.has_css_class("nizho-title")), "no second title in the page");

        // Backup without the tool: the reason is said and the button is off.
        let app = adw::Application::builder().application_id("org.nizho.settings.test").build();
        let window = adw::ApplicationWindow::builder().application(&app).default_width(876).default_height(620).build();
        let page = page_backup(&window);
        window.set_content(Some(&page));
        window.present();
        settle();
        let words: Vec<String> = labels(&page).iter().map(|l| l.text().to_string()).collect();
        assert!(words.iter().any(|w| w == "The nizho-backup program could not be run."), "{words:?}");
        let choose = all(&page).into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok())
            .find(|b| b.label().is_some_and(|l| l.starts_with("Choose a drive"))).expect("the button");
        assert!(choose.is_visible() && !choose.is_sensitive());
        window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_search_with_no_match_says_so() {
        adw::init().expect("GTK display");
        let label = nothing_found();
        let pages: Vec<&Page> = PAGES.iter().collect();
        assert!(!label.is_visible());
        say_nothing_found(&label, &pages, "zzzz");
        assert!(label.is_visible() && label.text() == "Nothing found");
        for q in ["", "tamil"] {
            say_nothing_found(&label, &pages, q);
            assert!(!label.is_visible(), "{q}");
        }
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn devices_reads_the_home_network_again_each_time_it_is_shown() {
        use std::os::unix::fs::PermissionsExt;
        adw::init().expect("GTK display");
        let dir = std::env::temp_dir().join(format!("nizho-devices-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        // KDE Connect runs and the rule is open; the network is not marked as home yet.
        script("pgrep", "exit 0");
        let helper = script("home", "printf '1\\twifi\\tno\\tyes\\tyes\\tCafe\\n'");
        std::fs::write(dir.join("state"), "on\n").unwrap();
        std::env::set_var("PATH", format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()));
        std::env::set_var("NIZHO_PHONE_STATE", dir.join("state"));
        std::env::set_var("NIZHO_HOME_NETWORK_HELPER", &helper);
        let app = adw::Application::builder().application_id("org.nizho.settings.test").build();
        let window = adw::ApplicationWindow::builder().application(&app).default_width(876).default_height(620).build();
        let group = phone_group(&window);
        let settle = || { let ctx = glib::MainContext::default(); for _ in 0..200 { ctx.iteration(false); std::thread::sleep(std::time::Duration::from_millis(2)); } };
        let row = || {
            let mut all = Vec::new();
            descendants(group.upcast_ref(), &mut all);
            all.into_iter().find_map(|w| w.downcast::<adw::SwitchRow>().ok()).expect("the phone row")
        };
        window.set_content(Some(&group));
        window.present();
        settle();
        assert_eq!(row().subtitle().unwrap(), phone::ON_NO_HOME);
        window.set_content(None::<&gtk4::Widget>);
        script("home", "printf '1\\twifi\\tyes\\tyes\\tyes\\tCafe\\n'");
        settle();
        window.set_content(Some(&group));
        settle();
        assert_eq!(row().subtitle().unwrap(), phone::ON);
        window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn remote_login_is_read_again_each_time_it_is_shown() {
        adw::init().expect("GTK display");
        let dir = std::env::temp_dir().join(format!("nizho-remote-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mark = |home: &str| backup::stand_in(&dir.join("home"), &format!("#!/bin/sh\nprintf '1\\twifi\\t{home}\\tyes\\tyes\\tCafe\\n'\n"));
        let (state, calls) = (dir.join("state"), dir.join("calls"));
        backup::stand_in(&dir.join("remote"), &format!("#!/bin/sh\necho \"$@\" >> '{}'\n", calls.display()));
        mark("no");
        std::fs::write(&state, "on\n").unwrap();
        std::env::set_var("NIZHO_REMOTE_LOGIN_STATE", &state);
        std::env::set_var("NIZHO_REMOTE_LOGIN_HELPER", dir.join("remote"));
        std::env::set_var("NIZHO_HOME_NETWORK_HELPER", dir.join("home"));
        let app = adw::Application::builder().application_id("org.nizho.settings.test").build();
        let window = adw::ApplicationWindow::builder().application(&app).default_width(876).default_height(620).build();
        let group = remote_login_group(&window);
        let mut all = Vec::new();
        descendants(group.upcast_ref(), &mut all);
        let rows: Vec<_> = all.into_iter().filter_map(|w| w.downcast::<adw::SwitchRow>().ok()).collect();
        let settle = || { let ctx = glib::MainContext::default(); for _ in 0..200 { ctx.iteration(false); std::thread::sleep(std::time::Duration::from_millis(2)); } };
        let show_again = || {
            window.set_content(None::<&gtk4::Widget>);
            settle();
            window.set_content(Some(&group));
            settle();
        };
        window.present();
        show_again();
        let away = format!("{}{}", home::REMOTE_ON_KEYS, home::REMOTE_NO_HOME);
        assert_eq!(rows[0].subtitle().unwrap(), away);
        mark("yes");
        show_again();
        assert_eq!(rows[0].subtitle().unwrap(), home::REMOTE_ON_KEYS);
        mark("no");
        show_again();
        assert_eq!(rows[0].subtitle().unwrap(), away);

        // It turned itself off; an option chosen since then stays.
        std::fs::write(&state, "off\n").unwrap();
        show_again();
        assert_eq!(rows[0].subtitle().unwrap(), home::REMOTE_OFF);
        assert!(!rows[0].is_active());
        rows[2].set_active(true);
        show_again();
        assert!(rows[2].is_active());
        assert!(!calls.exists(), "showing the state changed it: {:?}", std::fs::read_to_string(&calls));
        window.destroy();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_updates_page_makes_the_next_step_strong() {
        adw::init().expect("GTK display");
        let dir = std::env::temp_dir().join(format!("nizho-updates-page-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("status.json");
        std::env::set_var("NIZHO_BOOTC_STATUS", &file);
        std::env::set_var("NIZHO_UPDATE_RECORD", dir.join("none"));
        let entry = |version: &str, digest: &str| format!(r#"{{"image":{{"image":{{"image":"example.invalid/nizho"}},"version":"{version}","imageDigest":"{digest}"}},"incompatible":false,"pinned":false}}"#);
        let host = |booted: String, staged: &str| format!(r#"{{"apiVersion":"org.containers.bootc/v1","kind":"BootcHost","status":{{"booted":{booted},"staged":{staged},"rollback":null}}}}"#);
        let offered = entry("1", "sha256:1").replace(r#""pinned":false"#, r#""pinned":false,"cachedUpdate":{"version":"2","imageDigest":"sha256:2"}"#);
        let page = page_updates();
        let window = gtk4::Window::builder().default_width(876).default_height(620).build();
        window.present();
        for (json, want) in [(host(entry("1", "sha256:1"), &entry("2", "sha256:2")), "Restart now"),
                             (host(offered, "null"), "Download update"),
                             (host(entry("1", "sha256:1"), "null"), "Check for updates")] {
            std::fs::write(&file, json).unwrap();
            // The page reads the status again each time it is shown.
            window.set_child(None::<&gtk4::Widget>);
            window.set_child(Some(&page));
            let context = glib::MainContext::default();
            for _ in 0..200 {
                context.iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let mut all = Vec::new();
            descendants(&page, &mut all);
            let strong: Vec<String> = all.into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok())
                .filter(|b| b.is_visible() && b.has_css_class("suggested-action"))
                .map(|b| b.label().map(Into::into).unwrap_or_default()).collect();
            assert_eq!(strong, [want]);
            let mut all = Vec::new();
            descendants(&page, &mut all);
            let row = all.iter().filter_map(|w| w.downcast_ref::<adw::ActionRow>())
                .find(|r| r.title() == "Check, download, or go back").expect("row").clone();
            let subtitle = row.subtitle().unwrap().to_string();
            if want != "Restart now" {
                assert!(subtitle.starts_with("Opens the Updates app"), "{want}: {subtitle}");
                continue;
            }
            assert!(!subtitle.contains("Opens"), "{subtitle}");

            // Restart asks first; a stand-in `systemctl` notes what ran and refuses.
            use std::os::unix::fs::PermissionsExt;
            let (script, log) = (dir.join("systemctl"), dir.join("ran"));
            std::fs::write(&script, format!("#!/bin/sh\necho \"$@\" >> {}\nexit 1\n", log.display())).unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::env::set_var("PATH", format!("{}:/usr/bin", dir.display()));
            let button = all.into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok())
                .find(|b| b.label().is_some_and(|l| l == "Restart now")).expect("button");
            let pause = || for _ in 0..200 {
                context.iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(2));
            };
            let answer = |response: &str| {
                let question = gtk4::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<adw::MessageDialog>().ok())
                    .find(|d| d.is_visible()).expect("a question");
                assert_eq!(question.default_response().as_deref(), Some("no"));
                assert_eq!(question.close_response().as_str(), "no");
                question.response(response);
                question.close();
                pause();
            };
            button.emit_clicked();
            pause();
            assert!(!log.exists(), "restarted without asking");
            answer("no");
            assert!(!log.exists(), "restarted after Not now");
            button.emit_clicked();
            pause();
            answer("yes");
            assert_eq!(std::fs::read_to_string(&log).unwrap(), "reboot\n");
            assert!(row.subtitle().unwrap().contains("did not restart"), "{:?}", row.subtitle());
            std::fs::remove_file(&log).unwrap();
        }
        window.destroy();
    }

    #[test]
    fn every_sidebar_icon_is_shipped_with_the_app() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/hicolor/scalable/actions");
        for p in PAGES.iter().map(|p| p.icon).chain(["nizho-magnifying-glass-symbolic"]) {
            assert!(dir.join(format!("{p}.svg")).is_file(), "{p}");
        }
        assert!(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/PHOSPHOR-LICENSE.txt").is_file());
    }
}

#[cfg(test)]
mod wallpaper_tests {
    use super::{nizho_wallpapers, RIBBON};

    #[test]
    fn the_changing_one_comes_first_and_needs_its_plugin() {
        let dir = std::env::temp_dir().join(format!("nizho-walls-{}", std::process::id()));
        let add = |id: &str, file: &str| {
            let d = dir.join(id).join("contents/images");
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(file), "x").unwrap();
        };
        for m in ["Night", "Sunrise", "Morning", "Day", "Afternoon", "Evening"] {
            add(&format!("Nizho-Ribbon-{m}"), "3840x2160.jpg");
        }
        add("Nizho-Ribbon", "dynamic.avif");
        add("Nizho-Light", "3840x2160.jpg");
        add("Nizho-Dark-Blue", "3840x2160.png");
        add("Nizho-Lake-Dusk", "2880x1620.jpg");
        add("Next", "1920x1080.png");

        let names = |through| nizho_wallpapers(&dir, through).into_iter().map(|w| w.name).collect::<Vec<_>>();
        let walls = nizho_wallpapers(&dir, true);
        assert_eq!(walls[0].pick, RIBBON);
        assert_eq!(walls[0].shows.len(), 6);
        assert!(walls[1].pick.ends_with("Nizho-Ribbon-Sunrise/contents/images/3840x2160.jpg"));
        assert_eq!(names(true), ["Ribbon, through the day", "Ribbon, sunrise", "Ribbon, morning", "Ribbon, day", "Ribbon, afternoon",
                                 "Ribbon, evening", "Ribbon, night", "Lake Dusk"]);
        assert_eq!(names(false)[0], "Ribbon, sunrise");
        assert!(nizho_wallpapers(&dir.join("none"), true).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod launch_tests {
    use super::*;
    use std::time::Duration;

    fn args(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn the_page_comes_from_the_argument_first_then_the_environment() {
        assert_eq!(requested_page(&args(&["s", "--page", "Wi-Fi"]), Some("Privacy".into())).as_deref(), Some("Wi-Fi"));
        assert_eq!(requested_page(&args(&["s", "--page=Backup"]), None).as_deref(), Some("Backup"));
        assert_eq!(requested_page(&args(&["s"]), Some("Wi-Fi".into())).as_deref(), Some("Wi-Fi"));
        assert_eq!(requested_page(&args(&["s"]), Some(String::new())), None);
        assert_eq!(requested_page(&args(&["s", "--page"]), None), None);
        assert_eq!(requested_page(&args(&["s"]), None), None);
        assert_eq!(requested_page(&args(&["/usr/bin/nizho-sound"]), None).as_deref(), Some("Sound"));
        assert_eq!(requested_page(&args(&["nizho-perms", "--page=Backup"]), None).as_deref(), Some("Backup"));
    }

    #[test]
    fn every_page_the_desktop_asks_for_exists() {
        // A name that is not a page would open the first one silently. The quick settings ask for these,
        // and the old programs' names stand for the last three.
        for want in ["Wi-Fi", "Devices", "Battery", "Sound", "Privacy", "Privacy/apps"] {
            let page = address::resolve(want).0;
            assert!(PAGES.iter().any(|p| p.name == page), "{want} is not a Settings page");
        }
    }

    #[test]
    fn an_app_that_cannot_start_or_dies_at_once_is_reported() {
        assert!(open_failure(Err("No such file".into()), false, Duration::ZERO).unwrap().contains("No such file"));
        assert!(open_failure(Ok(()), false, Duration::from_millis(300)).is_some());
    }

    #[test]
    fn an_app_that_runs_or_hands_over_to_its_open_copy_is_not() {
        // A second launch of a single-window app exits at once with success: that is not a failure.
        assert_eq!(open_failure(Ok(()), true, Duration::from_millis(100)), None);
        // An app that was used for a while and then failed is not Settings' to report.
        assert_eq!(open_failure(Ok(()), false, Duration::from_secs(30)), None);
    }
}
