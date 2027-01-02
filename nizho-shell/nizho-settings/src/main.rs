use gtk4::glib;
use gtk4::prelude::*;
use nizho_shell_common::gestures;
use nizho_shell_common::side_bar::{End, Item, SideBar};
use nizho_update::status::{next_step_with, NextStep};
use libadwaita as adw;
use adw::prelude::*;
use std::process::Command;
use wallpaper_now::Now;

mod activity;
mod address;
mod app_update;
mod backup;
mod backup_page;
mod bar;
mod bluetooth;
mod chart;
mod columns;
mod current;
mod battery;
mod desktop;
mod desktop_page;
mod general_page;
mod paged;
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
mod night;
mod ondemand;
mod overview;
mod parts;
use parts::{open_app, open_page};
#[cfg(test)]
use parts::open_failure;
mod permissions;
mod phone;
mod projects;
mod privacy;
mod restore_browser;
mod saver_times;
mod screen_rate;
mod screen_saver;
mod share;
mod shell;
mod sign_in;
mod sound;
mod split;
mod style;
mod sun_place;
mod touchpad;
mod typing;
mod wallpaper_now;
mod wifi;
#[cfg(test)]
mod words;
#[cfg(test)]
#[path = "../examples/fake/mod.rs"]
mod fake;
#[cfg(test)]
#[path = "../examples/fake/net.rs"]
mod fake_net;
#[cfg(test)]
#[path = "../examples/fake/machine.rs"]
mod fake_machine;

const APP_ID: &str = "org.nizho.settings";

/// The size the window opens at: every page of the side bar shows, with the line under them.
const WINDOW: (i32, i32) = (1200, 840);

/// One sidebar row: its page name, Phosphor icon (installed as nizho-*-symbolic), search keywords and
/// whether it opens a new group (a line above it). Groups: network and devices; look, privacy,
/// backup; the rest.
struct Page {
    name: &'static str,
    icon: &'static str,
    keywords: &'static str,
    group_start: bool,
}

const PAGES: &[Page] = &[
    Page { name: "Overview", icon: "nizho-house-symbolic", keywords: "overview summary status dashboard storage disk space free", group_start: false },
    Page { name: "Wi-Fi", icon: "nizho-wifi-high-symbolic", keywords: "wifi wi-fi wireless network internet vpn ethernet connection cable lan share qr code home address hidden password connect join forget saved networks router ip", group_start: true },
    Page { name: "Bluetooth", icon: "nizho-bluetooth-symbolic", keywords: "bluetooth pair pairing headphones headset earbuds speaker controller earphones connect", group_start: false },
    Page { name: "Sound", icon: "nizho-speaker-high-symbolic", keywords: "sound audio volume speaker speakers headphones headset microphone mic mute output input music loud test earphones", group_start: false },
    Page { name: "Devices", icon: "nizho-devices-symbolic", keywords: "display screen monitor keyboard typing layout language tamil hindi indian தமிழ் हिन्दी हिंदी input resolution scale refresh gestures swipe fingers printer printers mouse touchpad pointer scroll scrolling natural speed tap tapping click phone kde connect link second external multiple monitors projector hdmi mirror duplicate extend arrange size brightness rotate rotation orientation hdr hz rate scaling hidpi trackpad cursor acceleration lefthanded capslock numlock repeat accessibility zoom magnifier reader sticky slow keys colorblind colourblind invert", group_start: false },
    Page { name: "Appearance", icon: "nizho-palette-symbolic", keywords: "look light dark accent colour color wallpaper theme motion night background picture photo ribbon animations evening warm dock screen saver screensaver mode lock font fonts text size bigger larger letters monospace taskbar", group_start: true },
    Page { name: "Desktop", icon: "nizho-squares-four-symbolic", keywords: "camera microphone dots tray wheel format helpers show stuck browsers top bar convert edit programs notices crest playing clipboard copied items projects folders commits missing bring back shortcut shortcuts keyboard hotkey hotkeys keybindings keys tile tiling snap windows", group_start: false },
    Page { name: "Privacy", icon: "nizho-shield-check-symbolic", keywords: "dashboard permissions apps security tracking dns lookups firewall mac hostname ipv6 sandbox activity log browser firefox hardware flatpak webcam camera microphone access open ports address", group_start: false },
    Page { name: "Backup", icon: "nizho-hard-drives-symbolic", keywords: "restore files recovery copy drive external usb key schedule", group_start: false },
    Page { name: "Meeting mode", icon: meeting::ICON, keywords: "meeting call focus do not disturb dnd notifications presentation screen sleep idle quiet", group_start: false },
    Page { name: "Updates", icon: "nizho-arrows-clockwise-symbolic", keywords: "update upgrade version rollback automatic restart previous windowsupdate", group_start: true },
    Page { name: "Battery", icon: "nizho-battery-high-symbolic", keywords: "charge charging limit laptop power saver charger health wear", group_start: false },
    Page { name: "General", icon: "nizho-gear-six-symbolic", keywords: "login lock screen computer name about sign-in time zone date clock language region format user users account password default apps browser sleep lid power suspend help report problem bug issue support docs health memory temperature processor cpu notifications alerts popups startup autostart fingerprint profile picture avatar photo locale formats email timeout button performance mode ram kernel", group_start: false },
    Page { name: "Developer tools", icon: "nizho-code-symbolic", keywords: "terminal git vara code commit developer vscode vs python node java rust go containers toolbox hub email npm", group_start: false },
    Page { name: "Advanced", icon: "nizho-sliders-horizontal-symbolic", keywords: "ssh remote login keys system image bootc logs tpm troubleshooting journal kernel secure boot uefi", group_start: false },
];

/// What the pages keep closed: the row that opens it, and words people type that stand only behind it.
const FOLDED: &[(&str, &str, &str)] = &[
    ("Bluetooth", "To add a device", ""),
    ("Bluetooth", "If a device does not connect", "charged nearby"),
    ("Sound", "If you hear nothing", "silent"),
    ("Sound", "If others can’t hear you", "quiet"),
    ("Devices", "Which swipes follow your hand", ""),
    ("Appearance", "Where Light and Dark do not reach", "login administrator"),
    ("Appearance", "When the screen saver stays away", "video"),
    ("Privacy", "How it is checked", "minute"),
    ("Privacy", "If a network blocks it", "unencrypted hotel"),
    ("Privacy", "If it changes", ""),
    ("Privacy", "What gets recorded", "history"),
    ("Privacy", "When a change takes effect", ""),
    ("Privacy", "If one is not in place", ""),
    ("Meeting mode", "What waits, and how long", "upkeep"),
    ("Meeting mode", "What stays on", ""),
    ("Meeting mode", "When it ends", ""),
    ("Updates", "How an update goes", "signature metered background"),
    ("Updates", "Which app updates wait", "metered"),
    ("Battery", "About these readings", "sensor"),
    ("General", "About these readings", "sensors instability estimate"),
    ("General", "When your password is still asked", "wallet"),
];

/// A search of four letters or more also finds what a page keeps closed: words of the row's name, or one of its own.
fn folded_matches(page: &str, query: &str) -> bool {
    let query = query.replace('\'', "’");
    query.chars().count() > 3 && FOLDED.iter().any(|(on, title, words)| *on == page
        && (format!(" {}", title.to_lowercase()).contains(&format!(" {query}")) || words.split(' ').any(|w| w.starts_with(&query))))
}

/// Words around what is looked for: "change my wallpaper", "display settings".
const ASIDE: [&str; 14] = ["a", "an", "the", "my", "how", "to", "do", "i", "and", "add", "change", "turn", "on", "off"];

/// The words of a search that say what is looked for; all of them when nothing else is typed. "settings" counts
/// from its third letter, so the list does not go empty while it is typed.
fn asked(query: &str) -> Vec<&str> {
    let words: Vec<&str> = query.split_whitespace().map(|w| w.trim_matches(|c: char| c.is_ascii_punctuation())).filter(|w| !w.is_empty()).collect();
    let left: Vec<&str> = words.iter().copied().filter(|w| !ASIDE.contains(w) && !(w.len() > 2 && "settings".starts_with(w))).collect();
    if left.is_empty() { words } else { left }
}

/// The page that Enter in the search opens: the first one left in the side bar.
fn first_found(pages: &[&Page], query: &str) -> Option<usize> {
    if query.is_empty() { return None; }
    pages.iter().position(|page| page_matches(page, query))
}

/// Does a (lower-case, trimmed) search match this page? Every word of it has to be in the page's name
/// or in one of its keywords, so "time zone" and "default apps" find their page. Up to four letters
/// count only at the start of a keyword, or "wi" would find "swipe" and "ram" the programs. A word
/// typed as two ("touch pad", "wi fi") counts, and one with an s more than the keyword. Empty matches all.
fn page_matches(page: &Page, query: &str) -> bool {
    let name = page.name.to_lowercase();
    // Battery has a choice about it only on a computer whose screen can go lower.
    let rate = if page.name == "Battery" && screen_rate::there() { "refresh rate hz" } else { "" };
    let keywords = || page.keywords.split_whitespace().chain(rate.split_whitespace());
    let has = |w: &str| keywords().any(|k| k.starts_with(w) || (w.chars().count() > 4 && k.contains(w)));
    let known = |w: &str| has(w) || (w.len() > 4 && w.strip_suffix('s').is_some_and(|one| keywords().any(|k| k == one)));
    let joined: String = query.split([' ', '-']).collect();
    let words = asked(query);
    name.contains(query)
        || folded_matches(page.name, query)
        || (joined.chars().count() > 3 && known(&joined))
        || (!words.is_empty() && words.iter().all(|w| name.contains(w) || known(w) || known(&w.replace('-', ""))))
}

/// No page matches what is typed.
fn nothing_matches(pages: &[&Page], query: &str) -> bool {
    !pages.iter().any(|p| page_matches(p, query))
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
        .unwrap_or(WINDOW);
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
    /* Full accent ring on this one: libadwaita's half strength one was 2.0:1 on the grey button in Light. */
    #nizho-typing > button:focus-visible { outline-color: @accent_color; }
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
    "));
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("display"),
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    parts::install_css();

    // The content side keeps a quiet header: window buttons only. "Settings" and the search live in the sidebar.
    let (hb, page_title) = split::title_bar("Settings");

    // The Battery page is listed only when UPower reports a laptop battery.
    // Listed from sysfs so the window opens at once even when UPower is not running.
    let battery = battery::sysfs_has_battery(std::path::Path::new("/sys/class/power_supply"));
    if !battery { parts::leave_out("Battery"); }
    let pages: std::rc::Rc<Vec<&'static Page>> = std::rc::Rc::new(
        PAGES.iter().filter(|p| p.name != "Battery" || battery).collect());
    let items: Vec<_> = pages.iter().map(|p| Item { name: p.name, icon: p.icon, line: p.group_start }).collect();
    let bar = SideBar::new("Settings", "Search settings", &items);
    let nav = split::beside(&bar, "Settings");
    let (sidebar_list, search) = (bar.list().clone(), bar.search().clone());

    // Search: filter the rows by name and keywords.
    let query = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    {
        let (query, pages) = (query.clone(), pages.clone());
        sidebar_list.set_filter_func(move |row| page_matches(pages[row.index() as usize], &query.borrow()));
    }
    {
        let (asked_for, query, list, pages, bar) = (query.clone(), query.clone(), sidebar_list.clone(), pages.clone(), bar.clone());
        let again = std::rc::Rc::new(move || {
            list.invalidate_filter();
            bar.say_nothing_found(nothing_matches(&pages, &query.borrow()));
        });
        if battery { let again = again.clone(); screen_rate::learn(move || again()); }
        search.connect_changed(move |e| {
            *asked_for.borrow_mut() = e.text().trim().to_lowercase();
            again();
        });
    }
    {
        // Escape clears the search; Enter opens the first page that is left.
        let key = gtk4::EventControllerKey::new();
        let e = search.clone();
        key.connect_key_pressed(move |_, k, _, _| {
            if k == gtk4::gdk::Key::Escape && !e.text().is_empty() { e.set_text(""); glib::Propagation::Stop }
            else { glib::Propagation::Proceed }
        });
        search.add_controller(key);
        let (query, list, pages) = (query.clone(), sidebar_list.clone(), pages.clone());
        search.connect_activate(move |_| {
            if let Some(first) = first_found(&pages, &query.borrow()) { list.select_row(list.row_at_index(first as i32).as_ref()); }
        });
    }

    let stack = page_stack();
    if battery { stack.add_named(&page_battery(), Some("Battery")); }
    stack.add_named(&page_appearance(&window), Some("Appearance"));
    stack.add_named(&page_devices(&window), Some("Devices"));
    stack.add_named(&page_updates(),    Some("Updates"));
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
    shell.add("General", page_general(&window).widget());
    let anchor = window.downgrade();
    shell.add("Desktop", desktop_page::page(desktop_page::system(move || {
        if let Some(window) = anchor.upgrade() { open_page(&window, "Shortcuts", "kcm_keys"); }
    })).widget());
    shell.add("Backup", &page_backup(&window));
    let to_bluetooth = app.downgrade();
    shell.sound.on_open_bluetooth(move || {
        if let Some(app) = to_bluetooth.upgrade() {
            app.activate_action("show-page", Some(&"Bluetooth".to_variant()));
        }
    });

    let content_page = adw::NavigationPage::new(shell.widget(), "Settings");
    nav.set_content(Some(&content_page));
    window.set_content(Some(&nav));

    // In a narrow window the sidebar and the page are one column each; below 600 px the pages with a list
    // of their own fold too.
    let folded = split::fold();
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
    narrowest.add_setter(shell.sound.split().widget(), "collapsed", Some(&true.to_value()));
    narrowest.add_setter(shell.privacy.widget(), "collapsed", Some(&true.to_value()));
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
        let (list, pages, search, shell, nav, scroll) = (sidebar_list.clone(), pages.clone(), search.clone(), shell.clone(), nav.clone(), content_scroll.clone());
        std::rc::Rc::new(move |want: &str| {
            let (page, part) = address::resolve(want);
            let Some(i) = pages.iter().position(|p| p.name == page) else { return false };
            // A search hides rows; clear it so the row exists to be selected.
            search.set_text("");
            let Some(row) = list.row_at_index(i as i32) else { return false };
            list.select_row(Some(&row));
            show(page, &row);
            shell.open(part);
            if part == address::Part::Dock {
                dock::scroll_to(&scroll);
            }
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

    // The numbers in the side bar are read apart from the pages, so they are right before one is opened.
    let seen = overview::watch_side(std::sync::Arc::new(privacy::System), std::sync::Arc::new(overview::System), move |now| {
        bar.set_end("Overview", End::Attention(now.attention));
        bar.set_end("Battery", now.battery.clone().map_or(End::Nothing, End::Value));
        bar.set_foot(now.version.as_deref().unwrap_or(""));
    });
    // Only while a person can see the window: not when it is minimised or the desktop says it is not shown.
    let seen = std::rc::Rc::new(move |w: &adw::ApplicationWindow| seen(w.is_visible() && !w.is_suspended()));
    seen(&window);
    window.connect_visible_notify({ let seen = seen.clone(); move |w| seen(w) });
    window.connect_suspended_notify(move |w| seen(w));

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

fn page_general(window: &adw::ApplicationWindow) -> paged::Paged {
    let dirs = devices::plugin_dirs(std::env::var("QT_PLUGIN_PATH").ok().as_deref());
    let anchor = window.downgrade();
    let open = |rows: &'static [devices::Device]| -> Vec<general_page::Open> {
        devices::available(rows, |m| devices::module_installed(m, &dirs)).into_iter().map(|d| {
            let (title, module, anchor) = (d.title, d.module, anchor.clone());
            general_page::Open {
                title: d.title,
                sub: d.opens,
                now: current::What::of(d.module).map(|what| std::rc::Rc::new(move || current::label(what, d.title)) as std::rc::Rc<dyn Fn() -> gtk4::Box>),
                run: std::rc::Rc::new(move || if let Some(window) = anchor.upgrade() { open_page(&window, title, module) }),
            }
        }).collect()
    };

    // The release name, and the image build the dashboard and Updates show, so the two never seem to disagree.
    let build = nizho_update::status::read_published().ok().and_then(|s| s.installed.version);
    let details = help::details(std::path::Path::new("/"), build);
    let hostname = Command::new("hostname").output()
        .ok().and_then(|o| String::from_utf8(o.stdout).ok()).unwrap_or_default();
    let mut facts: Vec<(&'static str, String)> = vec![
        ("Name", hostname.trim().to_string()), ("Model", details.model), ("Nizho version", details.version),
        ("Build", details.build), ("Kernel", details.kernel),
    ];
    facts.extend(more::hardware());
    facts.retain(|(_, v)| !v.is_empty());

    let starts = sign_in::SignIn::new();
    let (parent, anchor) = (window.downgrade(), window.downgrade());
    general_page::page(general_page::General {
        language: open(general::LANGUAGE_AND_TIME),
        accounts: open(general::ACCOUNTS_AND_APPS),
        screen: open(general::SCREEN_AND_POWER),
        still_asks: starts.still_asks(),
        starts: std::rc::Rc::new(move || starts.view().upcast()),
        facts,
        guides: std::rc::Rc::new(move || if let Some(window) = anchor.upgrade() { open_app(&window, "the browser", &["xdg-open", help::HELP_URL]) }),
        report: std::rc::Rc::new(move || report_window(parent.upgrade().as_ref().map(|w| w.upcast_ref()))),
    })
}

/// A row that opens one Plasma settings page, with the sign of another window as in General.
fn plasma_row(d: &'static devices::Device) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(d.title);
    if !d.icon.is_empty() {
        row.add_prefix(&parts::icon(d.icon, 20, "ic"));
    }
    match current::What::of(d.module) {
        Some(what) => row.add_suffix(&current::label(what, d.title)),
        None if d.module == "kcm_kscreen" => row.add_suffix(&more::screen_now(d.title)),
        None => {}
    }
    row.add_suffix(&parts::elsewhere());
    row.set_activatable(true);
    let (title, module) = (d.title, d.module);
    row.connect_activated(move |row| open_page(row, title, module));
    row
}

thread_local! {
    /// What was written in the report window, so that closing it by mistake loses nothing. Gone when Settings closes.
    static REPORT_DRAFT: std::cell::RefCell<[String; 2]> = const { std::cell::RefCell::new([String::new(), String::new()]) };
}

/// The person writes, sees the details, then "Open in browser". Nothing is sent from here.
fn report_window(parent: Option<&gtk4::Window>) {
    let win = adw::Window::builder().title(help::REPORT_TITLE).modal(true)
        .default_width(560).default_height(660).build();
    win.set_transient_for(parent);

    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    for set in [gtk4::Box::set_margin_top, gtk4::Box::set_margin_bottom] { set(&body, 12); }
    body.set_margin_start(16);
    body.set_margin_end(16);
    let line = |text: &str| {
        let label = gtk4::Label::new(Some(text));
        label.set_wrap(true);
        label.set_xalign(0.0);
        label
    };
    body.append(&line(help::REPORT_INTRO));
    let text_box = |name: &str, height: i32| {
        let text = gtk4::TextView::new();
        text.set_wrap_mode(gtk4::WrapMode::WordChar);
        text.set_left_margin(12);
        text.set_right_margin(12);
        text.set_top_margin(10);
        text.set_bottom_margin(10);
        // Tab moves on to the next box instead of staying in the text.
        text.set_accepts_tab(false);
        text.update_property(&[gtk4::accessible::Property::Label(name)]);
        let scroll = gtk4::ScrolledWindow::builder().child(&text).min_content_height(height)
            .hscrollbar_policy(gtk4::PolicyType::Never).build();
        scroll.add_css_class("card");
        scroll.set_overflow(gtk4::Overflow::Hidden);
        (text, scroll)
    };
    let written = [(help::WHAT_LABEL, 72), (help::STEPS_LABEL, 48)].map(|(name, height)| {
        let (text, scroll) = text_box(name, height);
        let group = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
        group.append(&line(name));
        group.append(&scroll);
        body.append(&group);
        scroll.set_vexpand(name == help::WHAT_LABEL);
        text
    });
    let first = written[0].clone();
    let written = written.map(|text| text.buffer());
    REPORT_DRAFT.with_borrow(|draft| for (buffer, text) in written.iter().zip(draft) { buffer.set_text(text) });
    let include = gtk4::CheckButton::with_label(help::REPORT_INCLUDE);
    include.set_active(true);
    body.append(&include);
    let (shown, scroll) = text_box("Details about this computer", 96);
    shown.set_editable(false);
    shown.set_cursor_visible(false);
    shown.set_monospace(true);
    shown.buffer().set_text(help::READING);
    // As high as its text, so that all of it is in sight; only a long list of failed services scrolls.
    scroll.set_propagate_natural_height(true);
    scroll.set_max_content_height(250);
    body.append(&scroll);
    include.bind_property("active", &scroll, "visible").build();
    let note = line("");
    note.set_selectable(true);
    note.set_visible(false);
    body.append(&note);
    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label("Cancel");
    let copy = gtk4::Button::with_label("Copy text");
    let open = gtk4::Button::with_label(help::OPEN);
    open.add_css_class("suggested-action");
    for b in [&cancel, &copy, &open] { buttons.append(b); }
    body.append(&buttons);

    let details = std::rc::Rc::new(std::cell::RefCell::new(None::<[String; 3]>));
    let current = {
        let (include, details, written) = (include.clone(), details.clone(), written.clone());
        move || {
            let [what, steps] = written.each_ref().map(|b| b.text(&b.start_iter(), &b.end_iter(), false).to_string());
            help::Report { what, steps, details: details.borrow().clone().filter(|_| include.is_active()) }
        }
    };
    // After every change: is it still short enough for an address, and is everything shown that would be sent?
    let changed = std::rc::Rc::new({
        let (current, include, details) = (current.clone(), include.clone(), details.clone());
        let (note, open, copy) = (note.clone(), open.clone(), copy.clone());
        move || {
            let report = current();
            let fits = report.url().is_some();
            note.set_text(if fits { "" } else { help::TOO_LONG });
            note.set_visible(!fits);
            open.set_label(if fits { help::OPEN } else { help::OPEN_EMPTY });
            copy.set_label("Copy text");
            let ready = !include.is_active() || details.borrow().is_some();
            open.set_sensitive(ready);
            copy.set_sensitive(ready);
            REPORT_DRAFT.set([report.what, report.steps]);
        }
    });
    for buffer in &written {
        let changed = changed.clone();
        buffer.connect_changed(move |_| changed());
    }
    {
        let changed = changed.clone();
        include.connect_toggled(move |_| changed());
    }
    changed();
    {
        let changed = changed.clone();
        glib::spawn_future_local(async move {
            let looking = gtk4::gio::spawn_blocking(|| {
                let build = nizho_update::status::read_published().ok().and_then(|s| s.installed.version);
                (help::details(std::path::Path::new("/"), build), help::look())
            });
            // look() gives up by itself; this is for a disk or a systemctl that cannot even be stopped.
            let fields = match glib::future_with_timeout(std::time::Duration::from_secs(6), looking).await {
                Ok(Ok((computer, found))) => help::details_fields(&computer, Some(&found)),
                _ => help::details_fields(&help::Details::default(), None),
            };
            shown.buffer().set_text(&help::details_text(&fields));
            details.replace(Some(fields));
            changed();
        });
    }
    {
        let current = current.clone();
        copy.connect_clicked(move |b| {
            b.clipboard().set_text(&current().text());
            b.set_label("Copied");
        });
    }
    open.connect_clicked(move |_| {
        let url = current().url().unwrap_or_else(|| help::FORM_URL.to_string());
        if Command::new("xdg-open").arg(url).spawn().is_err() {
            note.set_text(&format!("{}{}", help::OPEN_FAILED, help::FORM_URL));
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
    first.grab_focus();
    // Preview only: draw this window instead of the main one, with this text in it.
    if let Ok(text) = std::env::var("NIZHO_REPORT_PREVIEW") {
        first.buffer().set_text(&text);
        nizho_shell_common::theme::preview_shot(&win);
    }
}

/// The look on the screen: the desktop's own colours, which System Settings can change too. nizho-look, the last choice
/// made here or in setup, only where they do not say.
fn look_from(kdeglobals: &str, chosen: &str) -> &'static str {
    let light = nizho_shell_common::theme::is_light_scheme(kdeglobals).unwrap_or(chosen.trim() == "light");
    if light { "light" } else { "dark" }
}

fn current_look() -> &'static str {
    let read = |name: &str| std::fs::read_to_string(gtk4::glib::user_config_dir().join(name)).unwrap_or_default();
    look_from(&read("kdeglobals"), &read("nizho-look"))
}

/// The colours are Nizho's own, not another scheme chosen in Plasma's settings. None named: a new account.
fn our_scheme(kdeglobals: &str) -> bool {
    let general = kdeglobals.split("\n[").find_map(|part| part.trim_start_matches('[').strip_prefix("General]"));
    general.and_then(|g| g.lines().find_map(|l| l.trim().strip_prefix("ColorScheme="))).is_none_or(|name| name.starts_with("Nizho"))
}

/// Everything has this look already. Not after System Settings changed only the colours (the bar and wallpaper then
/// have the other one, or the colours are not ours) and not after a switch that was cut off, which leaves
/// look-wanted: the button then does it all.
fn look_settled(look: &str) -> bool {
    let dir = gtk4::glib::user_config_dir();
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
    let chosen = read("nizho-look");
    current_look() == look && our_scheme(&read("kdeglobals")) && (chosen.is_empty() || chosen.trim() == look) && !dir.join("nizho").join("look-wanted").exists()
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

/// The plain picture of a look's default wallpaper: the Plasma wallpaper package folder (Nizho-Light /
/// Nizho-Dark), from which Plasma picks the image for each screen. It is the same for every
/// accent, as in nizho-apply-look; the old -blue pictures stay installed but are not used.
fn default_wallpaper(style: &str, look: &str) -> String {
    let base = if style == "dot" { "Nizho-Dot-" } else { "Nizho-" };
    let shade = if look == "light" { "Light" } else { "Dark" };
    format!("/usr/share/wallpapers/{base}{shade}")
}

const ACCENT_NOTE: &str = "The boot screen stays green.";
const CUSTOM_ACCENT_NOTE: &str = "A custom accent is set. The boot screen stays green.";
const DOT_ACCENT_NOTE: &str = "Dot uses its own mark colour. Your accent comes back with Nizho.";

fn accent_note(style: &str) -> &'static str {
    if style == "dot" { DOT_ACCENT_NOTE } else if current_accent() == "custom" { CUSTOM_ACCENT_NOTE } else { ACCENT_NOTE }
}

/// True for a stored wallpaper path that is one of Nizho's own defaults (old single PNGs or the
/// wallpaper packages), which follow the look, as opposed to a picture the user chose.
fn is_default_wallpaper(p: &str) -> bool {
    let p = p.trim();
    // Not the Ribbon moods (Nizho-Ribbon-*): picking one of those is a choice, kept across look changes.
    p.starts_with("/usr/share/nizho/wallpapers/default")
        || p.starts_with("/usr/share/wallpapers/Nizho-Light")
        || p.starts_with("/usr/share/wallpapers/Nizho-Dark")
        || p.starts_with("/usr/share/wallpapers/Nizho-Dot-")
}

/// Whether a wallpaper package in the system folder is listed in the gallery. The look's own defaults (Light,
/// Dark and the Dot pair) follow the look and are never "picked", so they are not offered.
fn gallery_lists(id: &str) -> bool {
    !["Nizho-Light", "Nizho-Dark", "Nizho-Dot-"].iter().any(|d| id.starts_with(d))
}

/// The wallpaper picked here: a file, RIBBON, EMERALD, or empty for the Nizho one that follows the look.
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
/// The same for Emerald Waves, the picture of the dark look.
const EMERALD: &str = "emerald";
const EMERALD_LABEL: &str = "Emerald Waves";
/// It as a plain picture, in the wallpaper folder.
const EMERALD_PICTURE: &str = "Nizho-Dark/contents/images/3840x2160.jpg";

/// What Settings shows for the Nizho wallpaper: the Ribbon that changes through the day in the light
/// look and Emerald Waves in the dark one when the plugin is installed, otherwise the package path.
/// In the Dot style it is the dotted Ribbon package for the look.
fn default_wallpaper_label(style: &str, look: &str) -> String {
    if style == "dot" {
        default_wallpaper("dot", look)
    } else if std::path::Path::new("/usr/share/plasma/wallpapers/com.github.zzag.dynamic").is_dir() {
        (if look == "light" { RIBBON_LABEL } else { EMERALD_LABEL }).to_string()
    } else {
        default_wallpaper("nizho", look)
    }
}

/// The wallpaper on the desktop. What Settings recorded counts only while it is newer than Plasma's own file.
fn wallpaper_now() -> Now {
    let file = gtk4::glib::user_config_dir().join("nizho").join("wallpaper");
    let recorded = match recorded_wallpaper() {
        r if r.is_empty() => None,
        r if r == RIBBON => Some(Now::Ribbon),
        r if r == EMERALD => Some(Now::Emerald),
        r => Some(Now::Picture(r)),
    };
    let since = std::fs::metadata(file).and_then(|m| m.modified()).ok();
    wallpaper_now::now(since.zip(recorded))
}

/// True when the desktop has Nizho's own wallpaper and nobody picked one: it changes with the look.
fn wallpaper_follows_look() -> bool {
    recorded_wallpaper().is_empty() && match wallpaper_now() {
        Now::Ribbon | Now::Emerald => wallpaper_now::set_by_nizho(),
        Now::Picture(p) => is_default_wallpaper(&p),
        Now::Other | Now::Unknown => false,
    }
}

fn wallpaper_now_label() -> String {
    match wallpaper_now() {
        Now::Ribbon => RIBBON_LABEL.to_string(),
        Now::Emerald => EMERALD_LABEL.to_string(),
        Now::Picture(p) => wallpaper_label(&p),
        Now::Other => "Set in Plasma's own settings".to_string(),
        Now::Unknown => "Couldn't be read".to_string(),
    }
}

/// After the desktop got the wallpaper that goes with `look`.
fn set_default_wallpaper(row: &adw::ActionRow, look: &str) {
    let label = default_wallpaper_label(style::current(), look);
    wallpaper_now::set_here(match label.as_str() {
        RIBBON_LABEL => Now::Ribbon,
        EMERALD_LABEL => Now::Emerald,
        _ => Now::Picture(label.clone()),
    });
    row.set_subtitle(&label);
}

fn reset_note(style: &str) -> &'static str {
    if style == "dot" { "The Ribbon drawn in dots" } else { "The Ribbon in Light, Emerald Waves in Dark" }
}

// Said on the row that was used, until the next change works.
const ACCENT_FAILED: &str = "Couldn't switch the accent completely. Try again, or sign out and back in.";
const LOOK_FAILED: &str = "Couldn't switch the look completely. Try again, or sign out and back in.";

fn page_appearance(window: &adw::ApplicationWindow) -> gtk4::Widget {
    let b = page_box("");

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
    let choose_btn = gtk4::Button::with_label("Browse…");
    choose_btn.add_css_class("suggested-action");
    choose_btn.add_css_class("pill");
    choose_btn.set_valign(gtk4::Align::Center);
    custom_row.add_suffix(&choose_btn);
    group.add(&custom_row);

    let reset_row = adw::ActionRow::new();
    reset_row.set_title("Use the Nizho wallpaper");
    reset_row.set_subtitle(reset_note(style::current()));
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
        group.add(&lock_row::row(window, &wp_row, || match wallpaper_now() {
            Now::Ribbon => RIBBON.to_string(),
            Now::Emerald => EMERALD.to_string(),
            Now::Picture(file) => gtk4::gio::File::for_path(file).uri().to_string(),
            Now::Other | Now::Unknown => match (style::current(), current_look()) {
                ("dot", look) => format!("file://{}", default_wallpaper("dot", look)),
                (_, "light") => RIBBON.to_string(),
                _ => EMERALD.to_string(),
            },
        }));
        if !nizho_shell_common::left_out::is_out("wallpaper-opening") { group.add(&reveal_row()); }
    }
    let gallery = wallpaper_gallery(&wp_row);

    let theme_group = adw::PreferencesGroup::new();
    theme_group.set_title("Look");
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
    accent_row.set_subtitle(accent_note(style::current()));
    accent_row.set_sensitive(style::current() != "dot");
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
    let dirs = devices::plugin_dirs(std::env::var("QT_PLUGIN_PATH").ok().as_deref());
    for page in devices::available(devices::LOOK, |m| devices::module_installed(m, &dirs)) {
        theme_group.add(&plasma_row(page));
    }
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
                    Command::new("timeout").args(["60", "/usr/libexec/nizho-apply-look"]).arg(look).arg(name).status().map(|s| s.success()).unwrap_or(false)
                }).await.unwrap_or(false);
                if !ok {
                    note.set_subtitle(ACCENT_FAILED);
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
    // The two buttons and the accent show what is in use, also when it was changed somewhere else. Not while a switch
    // from here runs: its first half would push the button back that was just pressed.
    let running = std::rc::Rc::new(std::cell::Cell::new(0u32));
    let show_look = {
        let (lb, db, running) = (light_btn.downgrade(), dark_btn.downgrade(), running.clone());
        move || {
            let (Some(lb), Some(db)) = (lb.upgrade(), db.upgrade()) else { return };
            if running.get() == 0 { if current_look() == "light" { lb.set_active(true) } else { db.set_active(true) } }
        }
    };
    nizho_shell_common::theme::watch_kdeglobals({
        let (show, reselect) = (show_look.clone(), select_current.clone());
        move || { show(); reselect(); }
    });
    for (btn, look) in [(&light_btn, "light"), (&dark_btn, "dark")] {
        let wp = wp_row.clone();
        let (running, show, said) = (running.clone(), show_look.clone(), look_row.clone());
        // clicked, not toggled: a second press of the same button finishes a switch that was cut off.
        btn.connect_clicked(move |_| {
            if running.get() == 0 && look_settled(look) { return; }
            let wp = wp.clone();
            let (running, show, said) = (running.clone(), show.clone(), said.clone());
            running.set(running.get() + 1);
            glib::spawn_future_local(async move {
                let follows = wallpaper_follows_look();
                let ok = gtk4::gio::spawn_blocking(move || {
                    Command::new("timeout").args(["60", "/usr/libexec/nizho-apply-look"]).arg(look).status().map(|s| s.success()).unwrap_or(false)
                }).await.unwrap_or(false);
                running.set(running.get() - 1);
                // The look that is in use, not the one that was asked for.
                show();
                said.set_subtitle(if ok { "" } else { LOOK_FAILED });
                if !ok {
                    return;
                }
                // Show the wallpaper that is now in use (unless the user picked their own).
                if follows && running.get() == 0 {
                    set_default_wallpaper(&wp, current_look());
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
        for kind in lock_row::PICTURES { filter.add_mime_type(kind); }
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

    let style_group = {
        let follows = std::rc::Rc::new(std::cell::Cell::new(false));
        let (theme, wallpapers, before) = (theme_group.clone(), group.clone(), follows.clone());
        let (wp, accent, reset) = (wp_row.clone(), accent_row.clone(), reset_row.clone());
        style::group(
            move |busy| {
                if busy { before.set(wallpaper_follows_look()); }
                // One change of the look at a time.
                theme.set_sensitive(!busy);
                wallpapers.set_sensitive(!busy);
            },
            move |now, ok| {
                accent.set_sensitive(now != "dot");
                accent.set_subtitle(accent_note(now));
                reset.set_subtitle(reset_note(now));
                if ok && follows.get() { set_default_wallpaper(&wp, current_look()); }
            },
        )
    };

    // Motion: KDE's own animation setting, which windows, menus and the shell
    // all follow. 0 turns the animations off; unset means normal speed.
    let motion_group = adw::PreferencesGroup::new();
    motion_group.set_title("Motion");
    let motion_row = adw::SwitchRow::new();
    motion_row.set_title("Reduce motion");
    motion_row.set_subtitle("Turns off most animations.");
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
                "Turns off most animations."
            } else {
                "Couldn't change this. Try System Settings > Animations."
            });
        });
    });
    motion_group.add(&motion_row);

    // Night light: warmer colours in the evening (night.rs).
    let night_group = adw::PreferencesGroup::new();
    night_group.set_title("Night light");
    let night_row = adw::SwitchRow::new();
    night_row.set_title("Warmer colours in the evening");
    night_row.set_subtitle(night::subtitle());
    night_row.set_active(night::on());
    night_row.connect_active_notify(|row| {
        let want = row.is_active();
        if want == night::on() {
            return; // the change made below, shown back to the switch
        }
        let row = row.clone();
        row.set_sensitive(false);
        glib::spawn_future_local(async move {
            let ok = gtk4::gio::spawn_blocking(move || night::set(want)).await.unwrap_or(false);
            row.set_active(night::on());
            row.set_sensitive(true);
            row.set_subtitle(if ok { night::subtitle() } else { "Couldn't change this. Try System Settings > Night Light." });
        });
    });
    night_group.add(&night_row);

    let dock_group = dock::group();

    b.append(&style_group);
    // Two things that would look like a fault.
    theme_group.add(&parts::section("", vec![parts::folded("appearance", "Where Light and Dark do not reach", &[
        "The Ribbon dock has its own Light setting in its menu.",
        "The login screen is shared by everyone on this computer and keeps its look until an administrator changes it.",
    ])]));
    b.append(&theme_group);
    b.append(&gallery);
    b.append(&group);
    b.append(&motion_group);
    b.append(&night_group);
    b.append(&screen_saver::group(&motion_row));
    b.append(&dock_group);
    add_all(&b, more::appearance());
    b.upcast()
}

fn kread(file: &str, group: &str, key: &str) -> String {
    Command::new("kreadconfig6")
        .args(["--file", file, "--group", group, "--key", key])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// KDE's animation speed factor: 0 means no animations.
fn motion_reduced() -> bool {
    Command::new("kreadconfig6")
        .args(["--file", "kdeglobals", "--group", "KDE", "--key", "AnimationDurationFactor"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().map(|v| v == 0.0).unwrap_or(false))
        .unwrap_or(false)
}

/// An animation speed the person chose in Plasma, which "Reduce motion" must give back. Normal speed needs no note.
fn own_speed(now: &str) -> Option<&str> {
    let now = now.trim();
    now.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0 && *v != 1.0).map(|_| now)
}

fn set_motion_reduced(on: bool) -> bool {
    let kept = glib::user_config_dir().join("nizho").join("animation-speed");
    let now = kread("kdeglobals", "KDE", "AnimationDurationFactor");
    let before = std::fs::read_to_string(&kept).unwrap_or_default();
    if on {
        if let Some(speed) = own_speed(&now) {
            let _ = kept.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(&kept, speed);
        }
    }
    // --notify tells KWin and the shell; without it they keep the old speed.
    let mut args = vec!["--notify", "--file", "kdeglobals", "--group", "KDE", "--key", "AnimationDurationFactor"];
    args.push(if on { "0" } else { own_speed(&before).unwrap_or("--delete") });
    if !run_ok("kwriteconfig6", &args) {
        return false;
    }
    if !on { let _ = std::fs::remove_file(&kept); }
    // Windows and the shell pick the new value up when KWin is told to reread its settings.
    run_ok("dbus-send", &["--session", "--type=method_call", "--dest=org.kde.KWin", "/KWin", "org.kde.KWin.reconfigure"])
}

fn page_battery() -> gtk4::Widget {
    use columns::Place;
    let b = page_with("", columns::PAGE.shared(680, 832, 56));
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
        parts::link(Some("moon"), general::SCREEN_AND_POWER[0].title, None, "General", "General"),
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
                    let lines = battery::about(known.0, known.1);
                    let (missing, lines) = lines;
                    let mut facts: Vec<_> = missing.map(parts::sentence).into_iter().collect();
                    if !lines.is_empty() {
                        facts.push(parts::folded("battery", "About these readings", &lines));
                    }
                    now.about.append(&parts::section("", facts));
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
    let asked: std::rc::Rc<std::cell::Cell<Option<bool>>> = Default::default(); // what the user wants, until it is so
    let failed = std::rc::Rc::new(std::cell::Cell::new(false));
    let svc: std::rc::Rc<std::cell::RefCell<Option<gio::DBusProxy>>> = Default::default();

    let refresh = {
        let (row, on_battery, busy, asked, failed, svc) = (row.clone(), on_battery.clone(), busy.clone(), asked.clone(), failed.clone(), svc.clone());
        std::rc::Rc::new(move || {
            let Some(p) = svc.borrow().clone() else { return };
            // The service is at work on it: its answer decides what is shown.
            if asked.get().is_some() { return; }
            let flag = |n: &str| p.cached_property(n).and_then(|v| v.get::<bool>()).unwrap_or(false);
            let why = p.cached_property("BatterySaverNote").and_then(|v| v.get::<String>()).unwrap_or_default();
            let v = battery_saver::view(on_battery.get(), flag("Active"), flag("BatterySaver"), &why);
            if v.active || !v.sensitive || !why.is_empty() { failed.set(false); }
            busy.set(true);
            row.set_active(v.active);
            row.set_sensitive(v.sensitive);
            row.set_subtitle(if failed.get() { battery_saver::ERROR_TEXT } else { v.subtitle });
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
    // The user flips the switch. One call at a time: a click in between only changes what is wanted.
    row.connect_active_notify(move |row| {
        if busy.get() { return; }
        let Some(p) = svc.borrow().clone() else { return };
        let mut want = row.is_active();
        if asked.replace(Some(want)).is_some() { return; }
        failed.set(false);
        // tuned takes about half a second: say so only when it takes longer.
        {
            let (row, asked) = (row.clone(), asked.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || if let Some(want) = asked.get() {
                row.set_subtitle(if want { battery_saver::TURNING_ON } else { battery_saver::TURNING_OFF });
            });
        }
        let (refresh, asked, failed) = (refresh.clone(), asked.clone(), failed.clone());
        glib::spawn_future_local(async move {
            loop {
                let args = battery_saver::set_args(IFACE, "BatterySaver", want.to_variant());
                // The service answers when it is really on or off, or says why not.
                let done = p.call_future("org.freedesktop.DBus.Properties.Set", Some(&args), gio::DBusCallFlags::NONE, 45_000).await;
                if let Err(e) = &done {
                    eprintln!("nizho-settings: battery saver was not turned {}: {}", if want { "on" } else { "off" }, e.message());
                }
                match asked.get() {
                    Some(now) if now != want => want = now,
                    _ => {
                        failed.set(done.is_err());
                        break;
                    }
                }
            }
            asked.set(None);
            // Show what the service reports, not what was asked for.
            refresh();
        });
    });
}

fn page_devices(window: &adw::ApplicationWindow) -> gtk4::Widget {
    let pads = !gestures::touchpads(&gestures::input_devices()).is_empty();
    let b = page_box("");

    let group = adw::PreferencesGroup::new();
    let dirs = devices::plugin_dirs(std::env::var("QT_PLUGIN_PATH").ok().as_deref());
    let rows = devices::available(devices::DEVICES, |m| devices::module_installed(m, &dirs));
    if rows.is_empty() {
        let row = adw::ActionRow::new();
        row.set_title("No device settings found");
        row.set_subtitle("Plasma's settings are not installed.");
        group.add(&row);
    }
    // The touchpad stands before the printers, whichever of the others are there.
    let mut touchpad = pads.then(touchpad_row);
    for d in rows {
        if d.module == "kcm_printer_manager" {
            touchpad.take().inspect(|row| group.add(row));
        }
        group.add(&plasma_row(d));
        if d.module == "kcm_keyboard" && !nizho_shell_common::left_out::is_out("typing") { group.add(&typing::row()); }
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
    let row = phone_row.downgrade();
    port_button(&phone_row, move || if let Some(row) = row.upgrade() { show_phone(&row, None) });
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
                    Some(n) => format!("{} Phones can connect only on a network marked as home. Mark \u{201c}{}\u{201d} as home?", phone::WARNING, parts::clean(&n.name)),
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
                        home::Marked::Failed(e) => Some(format!("Phone linking is on, but the network could not be marked as home: {e}")),
                        home::Marked::Later => Some(format!("Phone linking is on. {}", home::HOME_NOT_YET)),
                        home::Marked::Unread => Some(format!("Phone linking is on. {}", home::HOME_UNREAD)),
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
    let plain = msg.is_none() && d && r && !no_home;
    row.set_subtitle(&msg.unwrap_or_else(|| if no_home { phone::ON_NO_HOME } else { phone::subtitle(d, r) }.to_string()));
    say_closed_port(row, "Phone linking", plain.then(|| phone::ON_PORT_CLOSED.into()));
}

const OPEN_PORT: &str = "open-port";

/// The button that opens the port of this switch on home networks again, shown only while somebody closed it.
/// `again` shows the row as it is.
fn port_button(row: &adw::SwitchRow, again: impl Fn() + 'static) {
    let button = gtk4::Button::with_label("Open port");
    button.set_widget_name(OPEN_PORT);
    button.set_valign(gtk4::Align::Center);
    button.set_visible(false);
    row.add_suffix(&button);
    let (row, again) = (row.downgrade(), std::rc::Rc::new(again));
    button.connect_clicked(move |button| {
        let (button, row, again) = (button.clone(), row.clone(), again.clone());
        button.set_sensitive(false);
        glib::spawn_future_local(async move {
            let done = gtk4::gio::spawn_blocking(|| nizho_dashboard::dbus::ask(nizho_dashboard::dbus::Ask::OpenPorts)).await;
            button.set_sensitive(true);
            match (done, row.upgrade()) {
                (Ok(Err(why)), Some(row)) => row.set_subtitle(&why),
                _ => again(),
            }
        });
    });
}

/// Says in the row of a switch that is on that its port is closed, when the privacy service says so.
/// `words` is None while the row has something else to say.
fn say_closed_port(row: &adw::SwitchRow, switch: &'static str, words: Option<String>) {
    fn find(w: &gtk4::Widget) -> Option<gtk4::Widget> {
        if w.widget_name() == OPEN_PORT { return Some(w.clone()); }
        std::iter::successors(w.first_child(), |c| c.next_sibling()).find_map(|c| find(&c))
    }
    let Some(button) = find(row.upcast_ref()) else { return };
    button.set_visible(false);
    let Some(words) = words else { return };
    let (row, said) = (row.clone(), row.subtitle());
    glib::spawn_future_local(async move {
        // Tests set NIZHO_PORT_SHUT to the switch it is about.
        let shut = gtk4::gio::spawn_blocking(move || std::env::var("NIZHO_PORT_SHUT").map_or_else(|_| nizho_dashboard::dbus::port_is_shut(switch), |s| s == switch)).await;
        if shut.unwrap_or(false) && row.is_active() && row.subtitle() == said {
            row.set_subtitle(&words);
            button.set_visible(true);
        }
    });
}

fn kdeconnect_running() -> bool {
    // Of this account only: another one that is signed in too may link its own phone.
    run_ok("pgrep", &["-u", &desktop::uid(), "-x", "kdeconnectd"])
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
        let _ = Command::new("pkill").args(["-u", &desktop::uid(), "-x", "kdeconnectd"]).status();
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

/// When the apps were last looked at, and what came of it.
fn last_app_check() -> String {
    match app_update::read_record() {
        Some(r) => {
            let when = glib::DateTime::from_unix_local(r.time)
                .ok()
                .and_then(|d| d.format("%-d %b %H:%M").ok())
                .map(|s| s.to_string())
                .unwrap_or_default();
            app_update::last_line(&r, &when)
        }
        None => app_update::NEVER_RAN.to_string(),
    }
}

/// The button's words when the step is one of the Updates app's own: nothing is checked or downloaded here.
const OPEN_UPDATES: &str = "Open Updates";

fn page_updates() -> gtk4::Widget {
    let b = page_box(
        "A new version of Nizho starts only when you restart, and the previous one is kept.",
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
    open_row.set_activatable(true);
    // Only a restart happens from here; everything else is done in the Updates app.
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
    apps_group.add(&last_row);
    b.append(&apps_group);

    // What is installed, read again each time the page is shown.
    let versions = adw::Bin::new();
    b.append(&versions);
    let update_row = open_row.clone();
    b.connect_map(move |_| {
        last_row.set_subtitle(&last_app_check());
        let read = nizho_update::status::read_published_timed();
        let step = read.as_ref().map_or(NextStep::Check, |r| next_step_with(&r.0, nizho_update::status::read_failed().as_ref(), nizho_update::status::read_left().as_ref(), false));
        next.set_label(if step == NextStep::Restart { step.words() } else { OPEN_UPDATES });
        let words = match step {
            // After "Previous version" in the start menu the other one is the newer one.
            NextStep::Restart if read.as_ref().is_ok_and(|r| r.0.other_starts() && r.0.other_is_newer()) => "A newer version starts after a restart. You are asked first.",
            NextStep::Restart if read.as_ref().is_ok_and(|r| r.0.other_starts()) => "The previous version starts after a restart. You are asked first.",
            NextStep::Restart => "A downloaded version starts after a restart. You are asked first.",
            // An older one is named below.
            NextStep::Download if read.as_ref().is_ok_and(|r| r.0.older.is_none()) => "An update can be downloaded.",
            NextStep::Download | NextStep::Check => "",
        };
        // An older version comes when an update was taken back: said here too, before what the row does.
        let older = read.as_ref().ok().filter(|_| step != NextStep::Check).and_then(|r| r.0.older.as_deref());
        update_row.set_subtitle(&older.map_or(words.to_string(), |older| format!("{older} {words}").trim_end().to_string()));
        versions.set_child(Some(&health::version_section(&read)));
    });
    add_all(&b, more::updates((app_update::WAITS_TITLE, app_update::WAITS)));
    b.upcast()
}

// ── Backup ──────────────────────────────────────────────────────────────────

/// In the tests there is no file window: the folder is the one the stand-in is told about.
fn page_backup(window: &adw::ApplicationWindow) -> gtk4::Widget {
    backup_page::page(window, cfg!(test).then(|| "/drive".into()))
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
    let b = page_box("");

    // Name and email for commits, written to VARA's and Git's own settings.
    let id_group = adw::PreferencesGroup::new();
    id_group.set_title("Name and email for commits");
    id_group.set_description(Some("Part of every commit you share."));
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
                row.set_subtitle("Enter a name.");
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
        "The repositories in your VARA folder, on a page only this computer can reach.",
    ));
    let hub_row = adw::SwitchRow::new();
    hub_row.set_title("Run the VARA Hub");
    hub_row.set_subtitle(HUB_URL);
    hub_row.set_active(run_ok("systemctl", &["--user", "is-enabled", "--quiet", "vara-hub.service"]));
    let pass_row = adw::PasswordEntryRow::new();
    pass_row.set_title("Hub password, 8 characters or more. Press Enter to save");
    pass_row.set_show_apply_button(true);
    pass_row.set_visible(false);
    let open_row = adw::ActionRow::new();
    open_row.set_title("Open the Hub");
    open_row.set_subtitle("Your username and Hub password");
    open_row.set_activatable(true);
    open_row.add_suffix(&parts::elsewhere());
    open_row.set_sensitive(hub_row.is_active());
    open_row.connect_activated(|row| open_app(row, "the Hub", &["xdg-open", HUB_URL]));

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
                row.set_subtitle("Choose a password for it first, below.");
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
    let b = page_box("");
    b.append(&remote_login_group(window));

    let group = adw::PreferencesGroup::new();
    group.set_title("System");

    let bootc_row = adw::ActionRow::new();
    bootc_row.set_title("System image status");
    bootc_row.set_subtitle("bootc status");
    bootc_row.set_activatable(true);
    bootc_row.connect_activated(|row| run_in_terminal(row, "bootc status; read -p 'Press Enter...'"));
    bootc_row.add_suffix(&parts::elsewhere());
    group.add(&bootc_row);

    let composefs_row = adw::ActionRow::new();
    composefs_row.set_title("Read-only system image");
    composefs_row.set_subtitle("User data and system configuration stay writable.");
    composefs_row.add_suffix(&parts::icon("lock-simple", 16, "ic"));
    group.add(&composefs_row);

    let tpm_row = adw::ActionRow::new();
    tpm_row.set_title("TPM measurements");
    tpm_row.set_subtitle("systemd-analyze pcrs");
    tpm_row.set_activatable(true);
    tpm_row.connect_activated(|row| run_in_terminal(row, "systemd-analyze pcrs 2>/dev/null || echo 'No TPM'; read -p 'Press Enter...'"));
    tpm_row.add_suffix(&parts::elsewhere());
    group.add(&tpm_row);

    let logs_group = adw::PreferencesGroup::new();
    logs_group.set_title("Logs");

    let journal_row = adw::ActionRow::new();
    journal_row.set_title("System log");
    journal_row.set_subtitle("The last 50 entries");
    journal_row.set_activatable(true);
    journal_row.connect_activated(|row| run_in_terminal(row, "journalctl -n 50 --no-pager; read -p 'Press Enter...'"));
    journal_row.add_suffix(&parts::elsewhere());
    logs_group.add(&journal_row);

    let nizhod_row = adw::ActionRow::new();
    nizhod_row.set_title("Privacy service log");
    nizhod_row.set_subtitle("nizhod, the last 30 entries");
    nizhod_row.set_activatable(true);
    nizhod_row.connect_activated(|row| run_in_terminal(row, "journalctl -u nizhod -n 30 --no-pager; read -p 'Press Enter...'"));
    nizhod_row.add_suffix(&parts::elsewhere());
    logs_group.add(&nizhod_row);

    b.append(&group);
    b.append(&logs_group);
    add_all(&b, more::advanced());
    b.upcast()
}

/// Remote login (SSH): off by default; on asks for the administrator password every time and works on
/// home networks only. Keys are the way in; passwords are a second switch with its own warning.
/// Under "Keys": how many there are and, at the end of the group, a row for each with a button that takes it out.
struct KeyRows {
    window: glib::WeakRef<adw::ApplicationWindow>,
    group: glib::WeakRef<adw::PreferencesGroup>,
    keys: glib::WeakRef<adw::ActionRow>,
    entry: glib::WeakRef<adw::EntryRow>,
    shown: std::cell::RefCell<Vec<(home::SavedKey, adw::ActionRow)>>,
}

impl KeyRows {
    fn show(self: &std::rc::Rc<Self>, saved: &[home::SavedKey]) {
        let (Some(group), Some(keys)) = (self.group.upgrade(), self.keys.upgrade()) else { return };
        keys.set_subtitle(&home::keys_subtitle(saved.len()));
        if self.shown.borrow().iter().map(|s| &s.0).eq(saved) { return; }
        for (_, row) in self.shown.take() { group.remove(&row); }
        for key in saved {
            let row = adw::ActionRow::builder().use_markup(false).title(&key.name).subtitle(&key.about).title_lines(1).subtitle_lines(1).build();
            row.set_tooltip_text(Some(&key.name));
            let out = parts::icon_button("x", &format!("Remove {}", key.name));
            out.set_valign(gtk4::Align::Center);
            row.add_suffix(&out);
            group.add(&row);
            let (this, key, weak) = (self.clone(), key.clone(), row.downgrade());
            self.shown.borrow_mut().push((key.clone(), row));
            out.connect_clicked(move |_| {
                glib::spawn_future_local(this.clone().remove(key.clone(), weak.clone()));
            });
        }
    }

    async fn remove(self: std::rc::Rc<Self>, key: home::SavedKey, row: glib::WeakRef<adw::ActionRow>) {
        let ask = adw::MessageDialog::new(self.window.upgrade().as_ref(), Some("Remove this key?"),
            Some(&format!("{} can no longer sign in with it. Who is signed in now stays until they leave.", key.name)));
        ask.add_response("cancel", "Cancel");
        ask.add_response("go", "Remove");
        ask.set_response_appearance("go", adw::ResponseAppearance::Destructive);
        ask.set_close_response("cancel");
        if ask.choose_future().await != "go" { return; }
        let file = home::authorized_keys();
        if home::remove_key(&file, &key.line).is_err() {
            if let Some(row) = row.upgrade() { row.set_subtitle("Couldn't remove it. It can still sign in."); }
            return;
        }
        self.show(&home::saved_keys(&std::fs::read_to_string(&file).unwrap_or_default()));
        // The row with the button is gone.
        if let Some(entry) = self.entry.upgrade() { entry.grab_focus(); }
    }
}

fn remote_login_group(window: &adw::ApplicationWindow) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title("Remote login");
    group.set_description(Some("Lets a computer on your home network sign in to this one with SSH."));

    let main = adw::SwitchRow::new();
    main.set_title("Allow remote login");
    let passwords = adw::SwitchRow::new();
    passwords.set_title("Also allow passwords");
    passwords.set_subtitle(home::PASSWORDS_WARNING);
    let hour = adw::SwitchRow::new();
    hour.set_title("Turn off after an hour");
    hour.set_subtitle("Turns remote login off within an hour and signs out whoever is connected; what they are running stops.");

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
                   std::fs::read_to_string(home::authorized_keys()).map(|t| home::saved_keys(&t)).unwrap_or_default());
    let key_rows = std::rc::Rc::new(KeyRows { window: window.downgrade(), group: group.downgrade(), keys: keys.downgrade(), entry: key_entry.downgrade(), shown: Default::default() });
    let show = {
        let (main, passwords, hour) = (main.clone(), passwords.clone(), hour.clone());
        move |(r, any_home, saved): (home::Remote, bool, Vec<home::SavedKey>), msg: Option<String>| {
            main.set_active(r.on);
            let plain = msg.is_none() && r.on && any_home;
            main.set_subtitle(&msg.unwrap_or_else(|| home::remote_subtitle(r, any_home)));
            say_closed_port(&main, "Remote login", plain.then(|| format!("{}{}", home::REMOTE_ON_PORT_CLOSED, if r.timer { home::REMOTE_TIMER } else { "" })));
            passwords.set_active(r.passwords);
            hour.set_active(r.timer);
            // The choices apply when remote login is turned on; while it is on they change it.
            key_rows.show(&saved);
        }
    };
    let refresh = { let show = show.clone(); move |msg: Option<String>| show(read(), msg) };
    port_button(&main, { let refresh = refresh.clone(); move || refresh(None) });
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
                    phone::Outcome::Cancelled => Some(phone::UNCHANGED.to_string()),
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
    if !sub.is_empty() {
        let about = gtk4::Label::new(Some(sub));
        about.add_css_class("nizho-sub");
        about.set_xalign(0.0);
        about.set_wrap(true);
        b.add(&about, columns::Place::Across);
    }
    b
}

fn add_all(page: &columns::Columns, sections: Vec<gtk4::Box>) {
    for section in &sections {
        page.append(section);
    }
}

fn run_in_terminal(from: &adw::ActionRow, cmd: &str) {
    open_app(from, "Konsole", &["konsole", "-e", "sh", "-c", cmd]);
}

fn system_zone() -> Option<String> {
    current::time_zone(std::path::Path::new("/etc/localtime"))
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
                        note.set_text("Saved, but the wallpaper didn't change yet. If it is still the same after you next sign in, choose this again.");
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
                String::new()
            } else if found.is_empty() {
                "Not in the list, which has places with 15,000 or more people. Try a bigger town nearby.".to_string()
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
        entry.connect_activate(move |e| { if e.text().trim().is_empty() { return; } show(&e.text()); if let Some(c) = first.borrow().clone() { choose(Some(c)) } });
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

/// On or off: the Ribbon's strands opening on the first desktop after a start.
fn reveal_row() -> adw::SwitchRow {
    const SUBTITLE: &str = "The Ribbon's strands open the first time you sign in after a start, unless Reduce motion is on.";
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

const NOT_SAVED: &str = "That could not be saved.";

/// Records the wallpaper picked here in the folder `conf`. False when it could not be written.
fn record_wallpaper(conf: &std::path::Path, value: &str) -> bool {
    std::fs::create_dir_all(conf).and_then(|()| std::fs::write(conf.join("wallpaper"), value)).is_ok()
}

#[derive(Debug, PartialEq)]
enum Reset { Done, NotApplied, NotForgotten }

/// Runs `apply` and forgets the picked wallpaper only when it worked, so a failed reset keeps the choice.
fn reset_then_forget(conf: &std::path::Path, apply: impl FnOnce() -> bool) -> Reset {
    if !apply() { return Reset::NotApplied; }
    match std::fs::remove_file(conf.join("wallpaper")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Reset::NotForgotten,
        _ => Reset::Done,
    }
}

/// Forget the picked wallpaper and set the default for the current look: in the Nizho style
/// nizho-wallpaper sets the Ribbon or Emerald Waves, in the Dot style the dotted Ribbon package is applied.
fn reset_wallpaper(row: adw::ActionRow) {
    glib::spawn_future_local(async move {
        let look = current_look();
        let style = style::current();
        let done = gtk4::gio::spawn_blocking(move || reset_then_forget(&gtk4::glib::user_config_dir().join("nizho"), move || {
            if style == "dot" {
                return Command::new("plasma-apply-wallpaperimage")
                    .arg(default_wallpaper("dot", look))
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
            }
            Command::new("timeout")
                .args(["30", "/usr/libexec/nizho-wallpaper", "apply", "--force", look])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        })).await.unwrap_or(Reset::NotApplied);
        match done {
            Reset::Done => set_default_wallpaper(&row, look),
            Reset::NotForgotten => {
                set_default_wallpaper(&row, look);
                row.set_subtitle(NOT_SAVED);
            }
            Reset::NotApplied => row.set_subtitle("Could not apply wallpaper. Try Plasma Desktop Settings."),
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
/// its Plasma plugin is here), its six pictures, Emerald Waves (with that plugin too), then the
/// other Nizho ones by name. The plain Light and Dark defaults are left out: they are what Reset
/// gives back without the plugin.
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
    let emerald = dir.join(EMERALD_PICTURE);
    let emerald = (through_day && dir.join("Nizho-Ribbon/contents/images/emerald-waves.avif").exists() && emerald.exists())
        .then(|| Wall { name: EMERALD_LABEL.into(), pick: EMERALD.into(), shows: vec![emerald.to_string_lossy().into_owned()] });
    if through_day && moods.len() == MOODS.len() && dir.join("Nizho-Ribbon/contents/images/dynamic.avif").exists() {
        walls.push(Wall {
            name: "Ribbon, through the day".into(),
            pick: RIBBON.into(),
            shows: moods.iter().flat_map(|w| w.shows.clone()).collect(),
        });
    }
    walls.extend(moods);
    walls.extend(emerald);
    let mut rest: Vec<Wall> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| id.starts_with("Nizho-") && !id.starts_with("Nizho-Ribbon")
            && gallery_lists(id))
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
                    Now::Emerald => pick == EMERALD,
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
            match pick.as_str() {
                RIBBON => pick_ours(RIBBON, Now::Ribbon, row.clone()),
                EMERALD => pick_ours(EMERALD, Now::Emerald, row.clone()),
                _ => apply_wallpaper(pick.clone(), row.clone()),
            }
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

/// Set the Ribbon that changes through the day or Emerald Waves, and remember it as a choice.
fn pick_ours(name: &'static str, now: Now, row: adw::ActionRow) {
    glib::spawn_future_local(async move {
        let ok = gtk4::gio::spawn_blocking(move || {
            Command::new("timeout")
                .args(["30", "/usr/libexec/nizho-wallpaper", "pick", name])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        }).await.unwrap_or(false);
        if ok {
            let saved = record_wallpaper(&gtk4::glib::user_config_dir().join("nizho"), name);
            wallpaper_now::set_here(now);
            row.set_subtitle(&if saved { wallpaper_now_label() } else { NOT_SAVED.into() });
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
            let saved = record_wallpaper(&gtk4::glib::user_config_dir().join("nizho"), &path);
            wallpaper_now::set_here(Now::Picture(path.clone()));
            row.set_subtitle(&if saved { wallpaper_label(&path) } else { NOT_SAVED.into() });
        } else {
            row.set_subtitle("Could not apply wallpaper. Try Plasma Desktop Settings.");
        }
    });
}

#[cfg(test)]
mod record_tests {
    use super::*;

    #[test]
    fn a_reset_forgets_the_choice_only_after_it_worked() {
        let dir = std::env::temp_dir().join(format!("nizho-wallpaper-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(record_wallpaper(&dir, "ribbon"));
        assert_eq!(reset_then_forget(&dir, || false), Reset::NotApplied);
        assert_eq!(std::fs::read_to_string(dir.join("wallpaper")).unwrap(), "ribbon");
        assert_eq!(reset_then_forget(&dir, || true), Reset::Done);
        assert!(!dir.join("wallpaper").exists());
        assert_eq!(reset_then_forget(&dir, || true), Reset::Done, "nothing was picked");
        // A folder where the file belongs: it can be neither written nor removed.
        std::fs::create_dir_all(dir.join("wallpaper")).unwrap();
        assert!(!record_wallpaper(&dir, "emerald"));
        assert_eq!(reset_then_forget(&dir, || true), Reset::NotForgotten);
        let _ = std::fs::remove_dir_all(&dir);
    }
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
        assert_eq!(default_wallpaper("nizho", "light"), "/usr/share/wallpapers/Nizho-Light");
        assert_eq!(default_wallpaper("nizho", "dark"), "/usr/share/wallpapers/Nizho-Dark");
        assert_eq!(default_wallpaper("dot", "light"), "/usr/share/wallpapers/Nizho-Dot-Light");
        assert_eq!(default_wallpaper("dot", "dark"), "/usr/share/wallpapers/Nizho-Dot-Dark");
        assert!(is_default_wallpaper(&default_wallpaper("dot", "dark")));
    }

    #[test]
    fn default_wallpaper_paths_are_recognised() {
        assert!(is_default_wallpaper("/usr/share/nizho/wallpapers/default-dark.png"));
        assert!(is_default_wallpaper("/usr/share/wallpapers/Nizho-Light"));
        assert!(is_default_wallpaper("/usr/share/wallpapers/Nizho-Dark\n"));
        assert!(is_default_wallpaper("/usr/share/nizho/wallpapers/default-light-blue.png"));
        assert!(!is_default_wallpaper("/usr/share/wallpapers/Nizho-Ribbon-Morning/contents/images/3840x2160.jpg"));
        assert!(!is_default_wallpaper("ribbon"));
        assert!(!is_default_wallpaper("emerald"));
        assert!(!is_default_wallpaper("/home/kim/Pictures/me.png"));
        assert!(!is_default_wallpaper(""));
    }

    #[test]
    fn gallery_skips_the_look_defaults_and_the_dot_packages() {
        for id in ["Nizho-Light", "Nizho-Dark", "Nizho-Dot-Light", "Nizho-Dot-Dark"] {
            assert!(!gallery_lists(id), "{id}");
        }
        assert!(gallery_lists("Nizho-Fold"));
        assert!(gallery_lists("Nizho-Doting"), "only the Nizho-Dot- prefix is skipped");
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
        assert_eq!(names, ["Overview", "Wi-Fi", "Bluetooth", "Sound", "Devices", "Appearance", "Desktop", "Privacy", "Backup", "Meeting mode", "Updates", "Battery", "General", "Developer tools", "Advanced"]);
        assert_eq!(hits("").len(), PAGES.len());
    }

    #[test]
    fn groups_open_at_appearance_and_updates() {
        let starts: Vec<_> = PAGES.iter().filter(|p| p.group_start).map(|p| p.name).collect();
        assert_eq!(starts, ["Wi-Fi", "Appearance", "Updates"]);
    }

    #[test]
    fn search_matches_names_and_keywords() {
        assert_eq!(hits("wi"), ["Wi-Fi", "Desktop", "Updates"], "windows too, but no swipe");
        assert_eq!(hits("vpn"), ["Wi-Fi"]);
        assert_eq!(hits("dns"), ["Privacy"]);
        assert_eq!(hits("pair"), ["Bluetooth"]);
        assert_eq!(hits("printer"), ["Devices"]);
        for word in ["tamil", "hindi", "indian", "typing", "தமிழ்", "हिंदी"] { assert_eq!(hits(word), ["Devices"], "{word}"); }
        assert_eq!(hits("dev"), ["Devices", "Developer tools"]);
        assert_eq!(hits("accent"), ["Appearance"]);
        assert_eq!(hits("crest"), ["Desktop"]);
        assert_eq!(hits("playing"), ["Desktop"]);
        for word in ["copied items", "projects", "add a folder"] { assert!(hits(word).contains(&"Desktop"), "{word}"); }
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
    fn what_a_page_keeps_closed_is_found_too() {
        for (typed, page) in [("if you hear nothing", "Sound"), ("others can't hear", "Sound"), ("password is still asked", "General"), ("does not connect", "Bluetooth"),
                              ("blocks it", "Privacy"), ("recorded", "Privacy"), ("follow your hand", "Devices"), ("screen saver stays", "Appearance"),
                              ("waits", "Meeting mode"), ("signature", "Updates"), ("app updates wait", "Updates"), ("instability", "General")] {
            assert_eq!(hits(typed), [page], "{typed}");
        }
        assert_eq!(hits("readings"), ["Battery", "General"]);
        assert_eq!(hits("whe"), ["Desktop"], "three letters of a small word find no closed row: only the wheel");
    }

    /// The list follows the pages: each name in it stands in the code of its page, and each row that opens is in the list.
    #[test]
    fn the_list_of_what_is_closed_is_the_pages_own() {
        let code = |text: &'static str| text.split("\n#[cfg(test)]\nmod ").next().unwrap();
        // Of this file only the two pages, not the list itself.
        let own = |name: &str| include_str!("main.rs").split(&format!("\nfn {name}(")).nth(1).unwrap().split("\n}\n").next().unwrap();
        let sources = [("Bluetooth", code(include_str!("bluetooth.rs"))), ("Sound", code(include_str!("sound.rs"))), ("Devices", code(include_str!("touchpad.rs"))),
            ("Appearance", code(include_str!("screen_saver.rs"))), ("Appearance", own("page_appearance")),
            ("Privacy", code(include_str!("privacy.rs"))), ("Meeting mode", code(include_str!("more.rs"))), ("Updates", code(include_str!("more.rs"))),
            ("Updates", code(include_str!("app_update.rs"))), ("Battery", own("battery_now")),
            ("General", code(include_str!("more.rs"))), ("General", code(include_str!("general_page.rs")))];
        for (page, title, words) in FOLDED {
            assert!(sources.iter().any(|(on, text)| on == page && text.contains(&format!("\"{title}\""))), "{page}: {title}");
            assert_eq!(*words, words.to_lowercase());
        }
        for (page, text) in sources {
            for call in ["folded(\"", "folded_plain(\""] {
                for piece in text.split(call).skip(1) {
                    let line = piece.lines().next().unwrap();
                    let names: Vec<_> = line.split('"').filter(|w| w.starts_with(|c: char| c.is_uppercase())).collect();
                    assert!(names.is_empty() || names.iter().any(|n| FOLDED.iter().any(|(on, title, _)| *on == page && title == n)), "{page}: {line}");
                }
            }
        }
    }

    #[test]
    fn the_screen_rate_is_found_on_battery_only_where_it_can_be_chosen() {
        assert_eq!((hits("refresh rate"), hits("hz")), (vec!["Devices"], vec!["Devices"]));
        screen_rate::set_there(true);
        assert_eq!((hits("refresh rate"), hits("hz")), (vec!["Devices", "Battery"], vec!["Devices", "Battery"]));
        screen_rate::set_there(false);
        assert_eq!(hits("refresh rate"), ["Devices"]);
        let code = include_str!("screen_rate.rs");
        assert_eq!(code.matches("set_there(").count(), 3, "the service's answer, at the start and on the page");
        assert!(code.contains("group.set_visible(available);\n                set_there(available);"));
        assert!(include_str!("main.rs").contains("if battery { let again = again.clone(); screen_rate::learn(move || again()); }"));
    }

    /// The whole list: each word finds the pages where the thing can be done, and no other.
    #[test]
    fn what_three_people_type_finds_the_right_pages() {
        let lists = [words::STUDENT, words::FROM_WINDOWS, words::DEVELOPER];
        let wrong: Vec<_> = lists.into_iter().flatten().filter(|(word, want)| hits(word).join(", ") != *want).map(|(word, want)| (word, want, hits(word))).collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The list never goes empty on the way to a word it finds, once four letters stand there.
    #[test]
    fn a_half_typed_word_finds_what_the_whole_word_finds() {
        for (word, want) in [words::STUDENT, words::FROM_WINDOWS, words::DEVELOPER].into_iter().flatten().filter(|(_, want)| !want.is_empty()) {
            let letters: Vec<char> = word.chars().collect();
            for n in 4..letters.len() {
                let half: String = letters[..n].iter().collect();
                let found = hits(half.trim());
                // "Settings", "change" and the like say nothing alone.
                if asked(half.trim()).iter().all(|w| ASIDE.contains(w) || "change".starts_with(w)) { continue; }
                assert!(want.split(", ").any(|p| found.contains(&p)), "{half} of {word}: {found:?}");
            }
        }
    }

    #[test]
    fn small_words_hyphens_and_split_words_do_not_hide_a_page() {
        for (typed, page) in [("how do i change my wallpaper", "Appearance"), ("wallpaper settings", "Appearance"), ("wallpaper sett", "Appearance"), ("dark  mode", "Appearance"),
                              ("add printer", "Devices"), ("touch pad", "Devices"), ("left-handed", "Devices"), ("turn off bluetooth", "Bluetooth"), ("blue tooth", "Bluetooth"),
                              ("wi fi", "Wi-Fi"), ("wi-fi?", "Wi-Fi"), ("start-up", "General"), ("accounts", "General")] {
            assert_eq!(hits(typed), [page], "{typed}");
        }
        for typed in ["?", "- -", "settings", "\u{0baa}\u{0baf}\u{0ba9}\u{0bcd}"] { assert!(hits(typed).is_empty(), "{typed}"); }
        assert_eq!(hits("lock"), ["Appearance", "General"], "not what a network blocks");
        assert_eq!(hits("port"), ["Privacy"], "not the support");
    }

    #[test]
    fn the_words_people_type_find_their_page() {
        for (word, page) in [("internet", "Wi-Fi"), ("qr code", "Wi-Fi"), ("cable", "Wi-Fi"), ("earbuds", "Bluetooth"), ("kde connect", "Devices"), ("music", "Sound"), ("resolution", "Devices"),
                             ("background", "Appearance"), ("dock", "Appearance"), ("screen saver", "Appearance"), ("screensaver", "Appearance"), ("convert", "Desktop"), ("firefox", "Privacy"), ("usb", "Backup"),
                             ("automatic", "Updates"), ("saver", "Battery"), ("cpu", "General"), ("python", "Developer tools"), ("tpm", "Advanced")] {
            assert!(hits(word).contains(&page), "{word}: {:?}", hits(word));
        }
    }

    #[test]
    fn light_or_dark_is_what_the_desktop_shows_not_the_last_choice_made_here() {
        let light = "[Colors:View]\nBackgroundNormal=23,25,29\n\n[Colors:Window]\nBackgroundNormal=246,247,249\n";
        let dark = "[Colors:View]\nBackgroundNormal=255,255,255\n\n[Colors:Window]\nBackgroundNormal=23,25,29\n";
        assert_eq!(look_from(light, "dark\n"), "light");
        assert_eq!(look_from(dark, "light\n"), "dark");
        // A new account: setup named the scheme, the colours are not written yet.
        assert_eq!(look_from("[General]\nColorScheme=NizhoLight\n", "light\n"), "light");
        assert_eq!(look_from("", ""), "dark");
    }

    #[test]
    fn enter_in_the_search_opens_the_first_page_found() {
        let pages: Vec<&Page> = PAGES.iter().collect();
        let found = |query| first_found(&pages, query).map(|i| pages[i].name);
        assert!(pages.iter().filter(|page| page_matches(page, "s")).count() > 1, "more than one page is left");
        assert_eq!(found("s"), pages.iter().find(|page| page_matches(page, "s")).map(|page| page.name));
        assert_eq!((found(""), found("zzzz")), (None, None));
    }

    #[test]
    fn only_a_speed_of_the_persons_own_is_kept() {
        for (now, kept) in [("0.5\n", Some("0.5")), ("2", Some("2")), ("1", None), ("0", None), ("", None), ("fast", None), ("--delete", None), ("inf", None)] {
            assert_eq!(own_speed(now), kept, "{now}");
        }
    }

    #[test]
    fn another_dark_scheme_is_not_our_dark() {
        for ours in ["", "[General]\nColorScheme=Nizho\n", "[KDE]\nx=1\n\n[General]\nfont=Inter\nColorScheme=NizhoDotLight\n", "[Other]\nColorScheme=BreezeDark\n"] {
            assert!(our_scheme(ours), "{ours}");
        }
        for other in ["[General]\nColorScheme=BreezeDark\n", "[KDE]\nx=1\n[General]\nColorScheme=\n"] {
            assert!(!our_scheme(other), "{other}");
        }
    }

    /// The button in the quick settings (backend/Look.qml) is tested with the same colours.
    #[test]
    fn light_or_dark_is_told_apart_as_in_the_quick_settings() {
        let cases = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/qml/look-cases.js")).unwrap();
        let mut seen = 0;
        for line in cases.lines().filter(|l| l.contains("\"colour\"")) {
            let colour = line.split('"').nth(3).unwrap();
            let want = if line.contains("true") { "light" } else { "dark" };
            assert_eq!(look_from(&format!("[Colors:Window]\nBackgroundNormal={colour}\n"), ""), want, "{colour}");
            seen += 1;
        }
        assert!(seen > 8);
    }

    #[test]
    fn keyboard_words_find_the_page_with_the_keyboard_row() {
        for q in ["typing", "layout"] {
            assert_eq!(hits(q), ["Devices"], "{q}");
        }
        assert_eq!(hits("keyboard"), ["Devices", "Desktop"], "the keyboard, and its shortcuts");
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
        assert!(words.iter().any(|w| w == "Look again") && !words.iter().any(|w| w.starts_with("Choose a drive")), "{words:?}");
        window.destroy();
    }

    /// A Backup page in a window, with a stand-in for the tool, and what its labels say after a while.
    fn backup_page(script: &str) -> (std::path::PathBuf, adw::ApplicationWindow, gtk4::Widget) {
        adw::init().expect("GTK display");
        let dir = std::env::temp_dir().join(format!("nizho-backup-page-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("nizho-backup");
        backup::stand_in(&tool, &format!("#!/bin/sh\nhere=$(dirname \"$0\")\n{script}\n"));
        std::env::set_var("NIZHO_BACKUP_BIN", &tool);
        let app = adw::Application::builder().application_id("org.nizho.settings.test").build();
        let window = adw::ApplicationWindow::builder().application(&app).default_width(876).default_height(620).build();
        let page = page_backup(&window);
        window.set_content(Some(&page));
        window.present();
        wait_a_while();
        (dir, window, page)
    }

    fn wait_a_while() {
        let ctx = glib::MainContext::default();
        for _ in 0..400 { ctx.iteration(false); std::thread::sleep(std::time::Duration::from_millis(3)); }
    }

    /// The text of every label that can be seen.
    fn seen(within: &gtk4::Widget) -> String {
        let mut all = Vec::new();
        descendants(within, &mut all);
        all.into_iter().filter(|w| w.is_mapped()).filter_map(|w| w.downcast::<gtk4::Label>().ok()).map(|l| l.text().to_string()).collect::<Vec<_>>().join("\n")
    }

    fn press(within: &gtk4::Widget, label: &str) {
        let mut all = Vec::new();
        descendants(within, &mut all);
        all.into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok()).find(|b| b.is_mapped() && (b.label().is_some_and(|l| l == label) || seen(b.upcast_ref()) == label))
            .unwrap_or_else(|| panic!("no button {label}: {}", seen(within))).emit_clicked();
        wait_a_while();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_open_backup_page_reads_again_when_the_backup_state_changes_and_not_by_the_clock() {
        let ok = r#"{"configured": true, "connected": true, "has_copies": true, "last_ok": "2026-12-21T10:00:00", "text": "Last backup: 2 days ago."}"#;
        let (dir, window, page) = backup_page(&format!("cat \"$here/status\" 2>/dev/null || echo '{ok}'"));
        assert!(seen(&page).contains("Get a file back"), "{}", seen(&page));
        // The drive is taken out. Nothing tells the page, and the clock alone does not make it ask.
        std::fs::write(dir.join("status"), r#"{"configured": true, "connected": false, "has_copies": true, "last_ok": "2026-12-21T10:00:00", "text": "Last backup: 2 days ago. The backup drive is not connected."}"#).unwrap();
        for _ in 0..5 { wait_a_while(); }
        assert!(seen(&page).contains("Get a file back"), "{}", seen(&page));
        // The backup program writes its state: the page that stayed open reads again.
        let state = backup::state_folder();
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(state.join("backup.problem"), "{}").unwrap();
        wait_a_while();
        let text = seen(&page);
        assert!(text.contains("The backup drive is not connected") && !text.contains("Get a file back"), "{text}");
        let _ = std::fs::remove_file(state.join("backup.problem"));
        window.destroy();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_backup_page_is_drawn_as_approved() {
        let (dir, window, page) = backup_page(
            "cat \"$here/status\" 2>/dev/null || echo '{\"configured\": true, \"connected\": true, \"last_ok\": \"2026-12-21T10:00:00\", \
             \"text\": \"Last backup: 2 days ago. The latest backup failed.\", \"problem\": {\"kind\": \"full\", \"text\": \"The backup drive is full.\", \"detail\": \"no space\"}}'");
        let has = |text: &str, line: &str| text.lines().any(|l| l == line);
        let again = |status: &str| {
            std::fs::write(dir.join("status"), status).unwrap();
            page.set_visible(false);
            page.set_visible(true);
            wait_a_while();
            seen(&page)
        };
        let text = seen(&page);
        for line in ["Last backup: 2 days ago", "Encrypted, on the drive you chose.", "The latest backup failed", "The backup drive is full.",
                     "Exact message", "Get a file back", "How it works", "When a backup waits or is skipped", "What is saved", "Versions of the system",
                     "Developer containers and their images, with everything you installed in them", "Databases"] {
            assert!(has(&text, line), "{line}: {text}");
        }
        assert!(text.find("Get a file back") < text.find("Exact message"), "{text}");
        assert!(has(&text, "It can contain names of your files."), "{text}");
        assert!(!has(&text, "Which drive") && !text.contains("check"), "{text}");

        let text = again(r#"{"configured": false, "text": "Backups are not set up."}"#);
        for line in ["Backups are not set up", "Which drive", "Fire and theft"] {
            assert!(has(&text, line), "{line}: {text}");
        }
        assert!(!has(&text, "Get a file back") && !has(&text, "Exact message"), "{text}");

        let text = again(r#"{"configured": true, "connected": false, "last_ok": "2026-12-20T10:00:00", "text": "Last backup: 3 days ago. The backup drive is not connected."}"#);
        for line in ["Last backup: 3 days ago", "The backup drive is not connected", "Connect it to back up, or to get a file back."] {
            assert!(has(&text, line), "{line}: {text}");
        }
        assert!(!has(&text, "Back up now") && !has(&text, "Get a file back"), "{text}");

        let text = again("not json");
        assert!(has(&text, "Couldn’t read the backup status") && has(&text, "Look again"), "{text}");
        window.destroy();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn an_old_backup_has_the_warning_sign_on_the_page() {
        fn warns(w: &gtk4::Widget) -> usize {
            let mut n = usize::from(w.has_css_class("ic-warn") && w.is_mapped());
            let mut child = w.first_child();
            while let Some(c) = child {
                n += warns(&c);
                child = c.next_sibling();
            }
            n
        }
        let (dir, window, page) = backup_page("cat \"$here/status\" 2>/dev/null || echo '{\"configured\": true, \"connected\": true, \"old\": true, \"last_ok\": \"2020-12-20T10:00:00\", \"text\": \"Last backup: 9 days ago.\"}'");
        let text = seen(&page);
        assert!(text.contains("Last backup: 9 days ago, 20 Dec 2020") && warns(page.upcast_ref()) == 1, "{} {text}", warns(page.upcast_ref()));
        std::fs::write(dir.join("status"), r#"{"configured": true, "connected": true, "old": false, "last_ok": "2020-12-20T10:00:00", "text": "Last backup: 6 days ago."}"#).unwrap();
        page.set_visible(false);
        page.set_visible(true);
        wait_a_while();
        let text = seen(&page);
        assert!(text.contains("Last backup: 6 days ago") && !text.contains("20 Dec") && warns(page.upcast_ref()) == 0, "{text}");
        window.destroy();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn why_a_backup_failed_stays_on_the_page() {
        let ok = r#"{"configured": true, "connected": true, "last_ok": "2026-12-23T10:00:00", "text": "Last backup: 3 days ago."}"#;
        let failed = r#"{"configured": true, "connected": true, "last_ok": "2026-12-23T10:00:00", "text": "Last backup: 3 days ago. The latest backup failed.", "problem": {"kind": "full", "text": "The backup drive is full.", "detail": "write x: no space left on device"}}"#;
        let (dir, window, page) = backup_page(&format!(
            "case $1 in status) cat \"$here/status\" 2>/dev/null || echo '{ok}';;\n\
             now) [ -e \"$here/busy\" ] && {{ echo 'nizho-backup: Another backup is running.' >&2; exit 1; }}\n\
             echo '{failed}' > \"$here/status\"; echo 'nizho-backup: The backup drive is full.' >&2; exit 1;; esac"));
        assert!(!seen(&page).contains("Exact message"));
        // One the tool does not keep stays as well, until something else is known.
        std::fs::write(dir.join("busy"), "").unwrap();
        press(&page, "Back up now");
        assert!(seen(&page).contains("Another backup is running"), "{}", seen(&page));
        std::fs::remove_file(dir.join("busy")).unwrap();
        press(&page, "Back up now");
        for _ in 0..2 {
            let text = seen(&page);
            assert!(text.contains("The backup drive is full.") && text.contains("Exact message") && text.contains("The latest backup failed"), "{text}");
            assert!(!text.contains("Another backup"), "{text}");
            page.set_visible(false);   // another page of Settings, and back
            page.set_visible(true);
            wait_a_while();
        }
        std::fs::remove_file(dir.join("status")).unwrap();   // a backup worked
        page.set_visible(false);
        page.set_visible(true);
        wait_a_while();
        let text = seen(&page);
        assert!(!text.contains("drive is full") && !text.contains("Exact message") && text.contains("Encrypted, on the drive you chose."), "{text}");
        window.destroy();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn why_a_set_up_was_refused_stays_on_the_page() {
        let (dir, window, page) = backup_page(
            "case $1 in status) echo '{\"configured\": false, \"text\": \"Backups are not set up.\"}';;\n\
             setup) printf 'write x: no space left on device\\nnizho-backup: That drive is full.\\n' >&2; exit 1;; esac");
        assert!(seen(&page).contains("Nizho can save your files, encrypted, to an external drive."), "{}", seen(&page));
        press(&page, "Choose a drive\u{2026}");
        let text = seen(&page);
        assert!(text.contains("That drive is full.") && text.contains("Exact message") && text.contains("Backups are not set up") && text.contains("Backups could not be set up"), "{text}");
        window.destroy();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn files_that_were_not_saved_are_named_on_the_page() {
        let (dir, window, page) = backup_page(
            "echo '{\"configured\": true, \"connected\": true, \"text\": \"Last backup: just now. Some files were not saved.\", \"unsaved\": \
             {\"count\": 3, \"text\": \"3 files or folders could not be read.\", \"items\": [[\"a <b> & c\", \"\"], [\"d\", \"\"], [\"e\", \"\"]]}}'");
        let text = seen(&page);
        for want in ["Some files were not saved", "3 files or folders could not be read.", "What was not saved", "a <b> & c, d and 1 more"] {
            assert!(text.contains(want), "{want}: {text}");
        }
        assert!(!text.contains("Exact message"), "{text}");
        window.destroy();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_lock_left_on_the_drive_goes_only_after_the_question() {
        let (dir, window, page) = backup_page(
            "case $1 in unlock) touch \"$here/gone\";; status) if [ -e \"$here/gone\" ]; then \
             echo '{\"configured\": true, \"connected\": true, \"text\": \"Last backup: 2 days ago.\"}'; else \
             echo '{\"configured\": true, \"connected\": true, \"text\": \"Last backup: 2 days ago.\", \"lock_left\": true, \
             \"problem\": {\"kind\": \"lock_left\", \"text\": \"Another backup on this drive did not finish.\"}}'; fi;; esac");
        assert!(seen(&page).contains("Another backup on this drive did not finish"), "{}", seen(&page));
        let answer = |response: &str| {
            let mut all = Vec::new();
            descendants(&page, &mut all);
            let row = all.into_iter().filter_map(|w| w.downcast::<gtk4::ListBoxRow>().ok()).find(|r| r.is_mapped() && seen(r.upcast_ref()).starts_with("Remove the lock\n")).unwrap();
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
            wait_a_while();
            let d = gtk4::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<adw::MessageDialog>().ok()).find(|d| d.is_visible()).expect("the question");
            assert_eq!((d.default_response().as_deref(), d.close_response().as_str()), (Some("cancel"), "cancel"));
            d.response(response);
            d.close();
            wait_a_while();
        };
        answer("cancel");
        assert!(!dir.join("gone").exists() && seen(&page).contains("Remove the lock"));
        answer("remove");
        assert!(dir.join("gone").exists());
        assert!(!seen(&page).contains("lock"), "{}", seen(&page));
        window.destroy();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_drive_with_a_backup_asks_for_its_key() {
        let (dir, window, page) = backup_page(
            "case $1 in status) [ -e \"$here/open\" ] && echo '{\"configured\": true, \"connected\": true, \"text\": \"Last backup: 9 days ago.\"}' \
             || echo '{\"configured\": false, \"text\": \"Backups are not set up.\"}';;\n\
             setup) echo 'nizho-backup: That folder already holds a backup.' >&2; exit 4;;\n\
             open) read -r k; [ \"$k\" = KEY-1 ] && touch \"$here/open\" && exit 0\n\
             [ -z \"$k\" ] && echo 'nizho-backup: The recovery key of that backup is needed.' >&2 || echo 'nizho-backup: That key does not open this backup.' >&2; exit 5;; esac");
        let question = || gtk4::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<adw::MessageDialog>().ok()).find(|d| d.is_visible()).expect("the question");
        let answer = |key: &str, response: &str| {
            let d = question();
            assert!(!d.is_response_enabled("open"), "nothing typed yet");
            d.extra_child().and_downcast::<gtk4::Entry>().unwrap().set_text(key);
            assert!(d.is_response_enabled("open"));
            d.response(response);
            d.close();
            wait_a_while();
        };
        press(&page, "Choose a drive\u{2026}");
        assert!(question().body().starts_with("Type its recovery key"));
        answer("x", "cancel");
        assert!(seen(&page).contains("The backup on that drive was not changed."), "{}", seen(&page));
        press(&page, "Choose a drive\u{2026}");
        answer("x", "open");
        assert!(question().body().starts_with("That key does not open this backup."));
        answer("KEY-1", "open");
        let text = seen(&page);
        assert!(text.contains("Last backup: 9 days ago") && text.contains("Get a file back"), "{text}");
        window.destroy();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_search_with_no_match_says_so() {
        adw::init().expect("GTK display");
        let pages: Vec<&Page> = PAGES.iter().collect();
        let bar = SideBar::new("Settings", "Search settings", &[]);
        let says = || {
            let mut all = Vec::new();
            descendants(bar.widget().upcast_ref(), &mut all);
            all.iter().filter_map(|w| w.downcast_ref::<gtk4::Label>()).any(|l| l.is_visible() && l.text() == "Nothing found")
        };
        assert!(!says());
        bar.say_nothing_found(nothing_matches(&pages, "zzzz"));
        assert!(says());
        for q in ["", "tamil"] {
            bar.say_nothing_found(nothing_matches(&pages, q));
            assert!(!says(), "{q}");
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
        let helper = script("home", "printf '1\\twifi\\tno\\tyes\\tyes\\t-\\tCafe\\n'");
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
        script("home", "printf '1\\twifi\\tyes\\tyes\\tyes\\t-\\tCafe\\n'");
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
        let mark = |home: &str| backup::stand_in(&dir.join("home"), &format!("#!/bin/sh\nprintf '1\\twifi\\t{home}\\tyes\\tyes\\t-\\tCafe\\n'\n"));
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
        // every saved key has a row with a button that takes it out, after a question
        let ssh = home::authorized_keys();
        assert!(!ssh.exists(), "a home of its own");
        let key = |name: &str| format!("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGq3lFQh4C2bq5n4mFjI4Kq2xXz6aGvB0lRZ1m3vYbQx {name}");
        home::add_key(&ssh, &key("<kim> & co")).unwrap();
        home::add_key(&ssh, &key("old laptop")).unwrap();
        show_again();
        let titles = || { let mut all = Vec::new(); descendants(group.upcast_ref(), &mut all); all.into_iter().filter_map(|w| w.downcast::<adw::ActionRow>().ok()).filter(|r| r.subtitle().is_some_and(|s| s.contains("ends in"))).map(|r| r.title().to_string()).collect::<Vec<_>>() };
        assert_eq!(titles(), ["<kim> & co", "old laptop"]);
        let remove = || {
            let mut all = Vec::new();
            descendants(group.upcast_ref(), &mut all);
            all.iter().find_map(|w| w.downcast_ref::<gtk4::Button>().filter(|b| b.tooltip_text().as_deref() == Some("Remove old laptop"))).expect("the button").emit_clicked();
            settle();
            gtk4::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<adw::MessageDialog>().ok()).find(|d| d.is_visible()).expect("a question")
        };
        remove().response("cancel");
        settle();
        assert_eq!(titles().len(), 2, "nothing goes without a yes");
        remove().response("go");
        settle();
        assert_eq!(titles(), ["<kim> & co"]);
        assert_eq!(std::fs::read_to_string(&ssh).unwrap(), key("<kim> & co") + "\n");
        let away = format!("{}{}", home::REMOTE_ON_KEYS, home::REMOTE_NO_HOME);
        assert_eq!(rows[0].subtitle().unwrap(), away);
        mark("yes");
        show_again();
        assert_eq!(rows[0].subtitle().unwrap(), home::REMOTE_ON_KEYS);
        // Somebody closed its port: said in the row, with the button that opens it.
        let button = || { let mut all = Vec::new(); descendants(group.upcast_ref(), &mut all); all.into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok()).find(|b| b.widget_name() == OPEN_PORT).expect("the button") };
        assert!(!button().is_visible());
        std::env::set_var("NIZHO_PORT_SHUT", "Phone linking");
        show_again();
        assert_eq!((rows[0].subtitle().unwrap().as_str(), button().is_visible()), (home::REMOTE_ON_KEYS, false), "of the other switch");
        std::env::set_var("NIZHO_PORT_SHUT", "Remote login");
        show_again();
        assert_eq!((rows[0].subtitle().unwrap().as_str(), button().is_visible()), (home::REMOTE_ON_PORT_CLOSED, true));
        std::env::set_var("NIZHO_PORT_SHUT", "");
        show_again();
        assert_eq!((rows[0].subtitle().unwrap().as_str(), button().is_visible()), (home::REMOTE_ON_KEYS, false));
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
        for (json, want, record) in [(host(entry("1", "sha256:1"), &entry("2", "sha256:2")), "Restart now", "{}"),
                             (host(offered.clone(), "null"), "Open Updates", "{}"),
                             // The one on offer is the one the person went back from: it is held back.
                             (host(offered, "null"), "Open Updates", r#"{"left":{"digest":"sha256:2"}}"#),
                             (host(entry("1", "sha256:1"), "null"), "Open Updates", "{}"),
                             (String::new(), "Open Updates", "{}")] {
            let (download, missing) = (json.contains("cachedUpdate") && record == "{}", json.is_empty());
            if missing { std::fs::remove_file(&file).unwrap(); } else { std::fs::write(&file, json).unwrap(); }
            std::fs::write(dir.join("none"), record).unwrap();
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
                assert_eq!(subtitle, if download { "An update can be downloaded." } else { "" });
                let shown: Vec<String> = all.iter().filter_map(|w| w.downcast_ref::<gtk4::Label>()).filter(|l| l.is_mapped()).map(|l| l.text().replace('\u{a0}', " ")).collect();
                assert_eq!(missing, shown.iter().any(|w| w == "Couldn't read the update status. Open Updates to check."), "{shown:?}");
                assert_eq!(missing, shown.iter().any(|w| w == "Details"));
                assert!(!shown.iter().any(|w| w.contains("os error")), "the raw error is folded away: {shown:?}");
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
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_side_bar_keeps_every_page_in_view_and_is_one_stop_for_tab() {
        adw::init().expect("GTK display");
        nizho_shell_common::theme::follow_look();
        let settle = || { let ctx = glib::MainContext::default(); for _ in 0..200 { ctx.iteration(false); std::thread::sleep(std::time::Duration::from_millis(2)); } };
        let items: Vec<_> = PAGES.iter().map(|p| Item { name: p.name, icon: p.icon, line: p.group_start }).collect();
        for (height, row, foot) in [(840, 40, true), (800, 40, false), (732, 36, true), (620, 32, false)] {
            let bar = SideBar::new("Settings", "Search settings", &items);
            bar.set_foot("Nizho 44.1");
            let page = gtk4::Button::with_label("on the page");
            let nav = split::beside(&bar, "Settings");
            nav.set_content(Some(&adw::NavigationPage::new(&page, "Page")));
            let window = gtk4::Window::builder().default_width(1200).default_height(height).child(&nav).build();
            window.present();
            settle();
            let (list, at) = (bar.list().clone(), |w: &gtk4::Widget| w.compute_bounds(bar.widget()).expect("in the bar"));
            assert_eq!((bar.widget().width(), bar.widget().height()), (240, height));
            let rows: Vec<_> = (0..PAGES.len() as i32).map(|i| list.row_at_index(i).unwrap()).collect();
            assert!(rows.iter().all(|r| at(r.upcast_ref()).height() == row as f32 && at(r.upcast_ref()).x() == 12.0 && at(r.upcast_ref()).width() == 216.0), "{height}");
            assert_eq!(at(rows[0].upcast_ref()).y(), 98.0);
            let last = at(rows.last().unwrap().upcast_ref());
            assert!(last.y() + last.height() <= height as f32 - 6.0 - if foot { 30.0 } else { 0.0 }, "{height}: {last:?}");
            assert_eq!(bar.widget().last_child().unwrap().is_child_visible(), foot, "{height}");
            let lines = || rows.iter().filter(|r| r.header().is_some()).count();
            assert_eq!(lines(), 3);

            // A number changes no row, and goes again.
            bar.set_end("Overview", End::Attention(3));
            settle();
            assert_eq!(at(rows[0].upcast_ref()).height(), row as f32);
            let words = |r: &gtk4::ListBoxRow| { let mut all = Vec::new(); descendants(r.upcast_ref(), &mut all); all.iter().filter_map(|w| w.downcast_ref::<gtk4::Label>()).map(|l| l.text().to_string()).collect::<Vec<_>>() };
            assert_eq!(words(&rows[0]), ["Overview", "3"]);
            bar.set_end("Overview", End::Attention(0));
            assert_eq!(words(&rows[0]), ["Overview"]);

            // Tab: the search, the list as one stop, the page. The arrows move inside the list.
            list.select_row(Some(&rows[1]));
            gtk4::prelude::GtkWindowExt::set_focus(&window, None::<&gtk4::Widget>);
            let stops: Vec<_> = (0..3).map(|_| { window.child_focus(gtk4::DirectionType::TabForward); gtk4::prelude::GtkWindowExt::focus(&window).unwrap() }).collect();
            assert!(stops[0].is_ancestor(bar.search()) && stops[1] == rows[1] && stops[2] == page, "{stops:?}");

            // What a search finds stands together: no lines.
            let found = std::rc::Rc::new(std::cell::Cell::new(false));
            let on = found.clone();
            list.set_filter_func(move |r| !on.get() || page_matches(&PAGES[r.index() as usize], "dev"));
            bar.search().set_text("dev");
            found.set(true);
            list.invalidate_filter();
            settle();
            assert_eq!(lines(), 0);
            assert_eq!(rows.iter().filter(|r| r.is_child_visible()).count(), 2);
            bar.search().set_text("");
            found.set(false);
            list.invalidate_filter();
            assert_eq!(lines(), 3);

            // It follows the desktop's text size while the window is open.
            let settings = gtk4::Settings::default().unwrap();
            let font = settings.gtk_font_name();
            settings.set_gtk_font_name(Some("Inter 12.5"));
            settle();
            assert_eq!(bar.widget().width(), 280);
            settings.set_gtk_font_name(Some("Inter 10"));
            settle();
            assert_eq!((bar.widget().width(), at(rows[0].upcast_ref()).y()), (240, 98.0));
            settings.set_gtk_font_name(font.as_deref());
            settle();

            // Folded it is the whole window and carries the window buttons. The rows stay where they were.
            nav.set_collapsed(true);
            nav.set_show_content(false);
            settle();
            assert_eq!(bar.widget().width(), 1200);
            assert_eq!(at(rows[0].upcast_ref()).y(), 98.0, "folded, {height}");
            window.destroy();
        }
    }

    #[test]
    fn the_window_opens_high_enough_for_every_page_and_the_last_line() {
        assert_eq!(WINDOW, (1200, 840));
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
    use super::{nizho_wallpapers, EMERALD, RIBBON};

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
        add("Nizho-Ribbon", "emerald-waves.avif");
        add("Nizho-Dark", "3840x2160.jpg");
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
                                 "Ribbon, evening", "Ribbon, night", "Emerald Waves", "Lake Dusk"]);
        assert_eq!(walls[7].pick, EMERALD);
        assert!(walls[7].shows[0].ends_with("Nizho-Dark/contents/images/3840x2160.jpg"));
        assert!(!names(false).contains(&"Emerald Waves".to_string()), "it needs the plugin too");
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
        for want in ["Wi-Fi", "Devices", "Battery", "Sound", "Privacy", "Privacy/apps", "Appearance/dock"] {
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

#[cfg(test)]
mod report_tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn all<T: IsA<gtk4::Widget>>(within: &gtk4::Widget) -> Vec<T> {
        let mut found: Vec<T> = within.downcast_ref::<T>().cloned().into_iter().collect();
        let mut child = within.first_child();
        while let Some(c) = child {
            found.extend(all(&c));
            child = c.next_sibling();
        }
        found
    }

    /// Runs the main loop until `done`; the longest time one step of it took is how long the window stood still.
    fn until(limit: u64, done: impl Fn() -> bool) -> Duration {
        let (start, mut longest) = (Instant::now(), Duration::ZERO);
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(limit), "still not done after {limit} s");
            let step = Instant::now();
            glib::MainContext::default().iteration(false);
            longest = longest.max(step.elapsed());
            std::thread::sleep(Duration::from_millis(2));
        }
        longest
    }

    /// The report window with a stand-in for systemctl, and one for xdg-open that only notes the address.
    fn opened() -> gtk4::Window {
        report_window(None);
        gtk4::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<gtk4::Window>().ok())
            .find(|w| w.is_visible() && w.title().as_deref() == Some(help::REPORT_TITLE)).expect("the window")
    }

    fn button(window: &gtk4::Window, label: &str) -> gtk4::Button {
        all::<gtk4::Button>(window.upcast_ref()).into_iter().find(|b| b.label().as_deref() == Some(label)).unwrap_or_else(|| panic!("no button {label}"))
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_report_is_written_shown_and_handed_over_whole() {
        use std::os::unix::fs::PermissionsExt;
        adw::init().expect("GTK display");
        let dir = std::env::temp_dir().join(format!("nizho-report-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = |name: &str, text: &str| {
            std::fs::write(dir.join(name), format!("#!/bin/sh\n{text}\n")).unwrap();
            std::fs::set_permissions(dir.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        std::env::set_var("PATH", format!("{}:/usr/bin:/bin", dir.display()));
        let noted = dir.join("address");
        program("xdg-open", &format!("printf %s \"$1\" > '{0}.new' && mv '{0}.new' '{0}'", noted.display()));
        // systemctl never answers: the window goes on working, and the buttons wait until everything that is sent is shown.
        program("systemctl", "sleep 60");
        let window = opened();
        let texts = all::<gtk4::TextView>(window.upcast_ref());
        let text = |n: usize| { let b = texts[n].buffer(); b.text(&b.start_iter(), &b.end_iter(), false).to_string() };
        assert_eq!((texts.len(), text(2).as_str()), (3, help::READING));
        assert!(!texts[2].is_editable() && texts[0].is_editable() && texts[1].is_editable());
        let open = button(&window, help::OPEN);
        assert!(!open.is_sensitive());
        texts[0].buffer().set_text("No sound & no picture");
        texts[1].buffer().set_text("Open a film");
        let stood_still = until(9, || open.is_sensitive());
        assert!(stood_still < Duration::from_millis(1500), "the window stood still for {stood_still:?}");
        assert!(text(2).contains("Failed services, system: could not be read"), "{}", text(2));

        open.emit_clicked();
        until(5, || noted.exists());
        let url = std::fs::read_to_string(&noted).unwrap();
        for part in ["issues/new?template=bug.yml&", "&what=No+sound+%26+no+picture&", "&steps=Open+a+film&", "&logs=Linux+kernel"] {
            assert!(url.contains(part), "{part}: {url}");
        }

        // Without the details nothing of them goes along.
        let include = all::<gtk4::CheckButton>(window.upcast_ref()).remove(0);
        include.set_active(false);
        std::fs::remove_file(&noted).unwrap();
        open.emit_clicked();
        until(5, || noted.exists());
        assert!(std::fs::read_to_string(&noted).unwrap().ends_with("&steps=Open+a+film"));

        // Too long: it says so at once, and only the empty form is opened.
        let said = |text: &str| all::<gtk4::Label>(window.upcast_ref()).iter().any(|l| l.is_visible() && l.text() == text);
        assert!(!said(help::TOO_LONG));
        let long = "a line of a log\n".repeat(600);
        texts[0].buffer().set_text(&long);
        assert!(said(help::TOO_LONG));
        std::fs::remove_file(&noted).unwrap();
        button(&window, help::OPEN_EMPTY).emit_clicked();
        until(5, || noted.exists());
        assert_eq!(std::fs::read_to_string(&noted).unwrap(), help::FORM_URL);

        // Closed by mistake: the text is still there.
        window.close();
        until(5, || !window.is_visible());
        let window = opened();
        let again = all::<gtk4::TextView>(window.upcast_ref())[0].buffer();
        assert_eq!(again.text(&again.start_iter(), &again.end_iter(), false), long);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
