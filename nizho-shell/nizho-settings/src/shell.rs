//! The right side of the window: the ordinary pages in one scroller, and the pages that lay
//! themselves out (Sound, Privacy) or stand inside another (Health, Share, Touchpad).

use crate::address::Part;
use crate::{bluetooth, health, overview, parts, privacy, share, sound, split, touchpad, wifi};
use gtk4::prelude::*;
use gtk4::{glib, Orientation};
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// The Wi-Fi in use, if a code can be made for it. Blocks.
pub type Current = Arc<dyn Fn() -> Result<Option<share::Network>, String> + Send + Sync>;

/// Everything the new pages ask of the computer. A preview and the tests give their own.
pub struct Backends {
    pub sound: Arc<dyn sound::Backend>,
    pub privacy: Arc<dyn privacy::Backend>,
    pub health: Arc<dyn health::Backend>,
    pub share: Arc<dyn share::Backend>,
    pub current: Current,
    pub wifi: Arc<dyn wifi::Backend>,
    pub bluetooth: Arc<dyn bluetooth::Backend>,
    pub touchpad: Arc<dyn touchpad::Backend>,
    pub machine: Arc<dyn overview::Machine>,
}

impl Backends {
    pub fn system() -> Backends {
        Backends {
            sound: Arc::new(sound::PipeWire),
            privacy: Arc::new(privacy::System),
            health: Arc::new(health::System),
            share: Arc::new(share::NetworkManager),
            current: Arc::new(share::current),
            wifi: Arc::new(wifi::System),
            bluetooth: Arc::new(bluetooth::System),
            touchpad: Arc::new(touchpad::System),
            machine: Arc::new(overview::System),
        }
    }
}

/// Pages that fill the right side themselves, with their own header and scrolling.
pub const WHOLE: [&str; 8] = ["Overview", "Wi-Fi", "Bluetooth", "Sound", "Privacy", "Desktop", "Backup", "General"];

#[derive(Clone)]
pub struct Shell {
    root: gtk4::Stack,
    health: health::Health,
    /// The sidebar page shown last: where Health's back arrow leads.
    last: Rc<Cell<&'static str>>,
    pub sound: sound::Sound,
    pub privacy: privacy::Privacy,
    pub wifi: wifi::Wifi,
    pub bluetooth: bluetooth::Bluetooth,
    share: share::Share,
    share_head: adw::Bin,
    current: Current,
}

impl Shell {
    /// `plain` holds every ordinary page; `back` shows the page the person came from.
    pub fn new(plain: &impl IsA<gtk4::Widget>, backends: Backends, back: impl Fn(&str) + Clone + 'static) -> Shell {
        let root = gtk4::Stack::new();
        root.set_hhomogeneous(false);
        root.set_vhomogeneous(false);
        root.add_named(plain, Some("page"));

        let overview = overview::Overview::new(backends.privacy.clone(), backends.health.clone(), backends.machine);
        overview.widget().set_vexpand(true);
        root.add_named(overview.widget(), Some("Overview"));

        let wifi = wifi::Wifi::new(backends.wifi);
        root.add_named(wifi.widget(), Some("Wi-Fi"));
        let bluetooth = bluetooth::Bluetooth::new(backends.bluetooth);
        bluetooth.widget().set_vexpand(true);
        root.add_named(bluetooth.widget(), Some("Bluetooth"));

        let sound = sound::Sound::new(backends.sound);
        sound.widget().set_vexpand(true);
        root.add_named(sound.widget(), Some("Sound"));

        let privacy = privacy::Privacy::new(backends.privacy);
        root.add_named(privacy.widget(), Some("Privacy"));

        let health = health::Health::new(backends.health, crate::more::health());
        let to_general = back.clone();
        let last = Rc::new(Cell::new("General"));
        let from = last.clone();
        health.on_back(move || to_general(from.get()));
        root.add_named(health.widget(), Some("Health"));

        let touchpad = touchpad::Page::new(backends.touchpad);
        let to_devices = back.clone();
        touchpad.on_back(move || to_devices("Devices"));
        root.add_named(touchpad.widget(), Some("Touchpad"));

        let share = share::Share::new(backends.share);
        let share_head = adw::Bin::new();
        let button = parts::icon_button("caret-left", "Back to Wi-Fi");
        button.connect_clicked(move |_| back("Wi-Fi"));
        let column = gtk4::Box::new(Orientation::Vertical, 22);
        column.append(&share_head);
        column.append(share.widget());
        let view = split::sub_page("Share Wi-Fi", &button, &[(column.upcast(), crate::columns::Place::Any)]);
        view.set_vexpand(true);
        root.add_named(&view, Some("Share"));

        // The widgets hold only weak links to their page: the shell keeps them all.
        let keep = (health.clone(), touchpad.clone(), overview.clone());
        root.connect_destroy(move |_| { let _ = &keep; });

        Shell { root, health, last, wifi, bluetooth, sound, privacy, share, share_head, current: backends.current }
    }

    /// A whole page that is built by the window.
    pub fn add(&self, name: &str, page: &impl IsA<gtk4::Widget>) {
        page.set_vexpand(true);
        self.root.add_named(page, Some(name));
    }

    pub fn widget(&self) -> &gtk4::Stack {
        &self.root
    }

    /// Shows a whole page, or the ordinary pages' scroller for any other name.
    pub fn show(&self, page: &str) {
        let last = if page == "Overview" { "Overview" } else { "General" };
        self.last.set(last);
        self.health.leads_back_to(last);
        self.root.set_visible_child_name(if WHOLE.contains(&page) { page } else { "page" });
    }

    /// Shows the part of the page an address named; the page itself is already shown.
    pub fn open(&self, part: Part) {
        match part {
            Part::Top => {}
            Part::Privacy(key) => {
                self.privacy.go(key);
                self.privacy.widget().set_show_content(true);
            }
            Part::Health => self.root.set_visible_child_name("Health"),
            Part::Touchpad => self.root.set_visible_child_name("Touchpad"),
            Part::Share => self.share_wifi(),
        }
    }

    fn share_wifi(&self) {
        self.share.close();
        self.share_head.set_child(None::<&gtk4::Widget>);
        self.root.set_visible_child_name("Share");
        let shell = self.clone();
        glib::spawn_future_local(async move {
            let current = shell.current.clone();
            let network = gtk4::gio::spawn_blocking(move || current()).await
                .unwrap_or_else(|_| Err("stopped".into()));
            // The person may have gone elsewhere while NetworkManager answered.
            if shell.root.visible_child_name().as_deref() != Some("Share") {
                return;
            }
            match network {
                Ok(Some(network)) => {
                    shell.share.open(network);
                }
                Ok(None) => shell.share_head.set_child(Some(&parts::paragraph("No code can be made: there is no Wi-Fi connection of a kind a code can carry.", "t-text"))),
                Err(_) => shell.share_head.set_child(Some(&parts::paragraph("The connection could not be read.", "t-warn"))),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{address, fake, fake_machine, fake_net, page_matches, PAGES};

    fn settle() {
        let context = glib::MainContext::default();
        for _ in 0..300 {
            context.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// The words of every label on the screen.
    fn shown(widget: &gtk4::Widget, out: &mut Vec<String>) {
        if !widget.is_mapped() {
            return;
        }
        if let Some(label) = widget.downcast_ref::<gtk4::Label>() {
            out.push(label.text().to_string());
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            shown(&c, out);
            child = c.next_sibling();
        }
    }

    fn backends() -> Backends {
        Backends {
            sound: Arc::new(fake::Sound::new("devices")),
            privacy: Arc::new(fake::Privacy::new("good")),
            health: Arc::new(fake::Health::new("good")),
            share: Arc::new(fake::Share),
            current: Arc::new(|| Ok(Some(fake::Share::network("wpa")))),
            wifi: Arc::new(fake_net::Wifi::new("wifi")),
            bluetooth: Arc::new(fake_net::Bluetooth::new("devices")),
            touchpad: Arc::new(fake::Touchpad::new(5)),
            machine: Arc::new(fake_machine::Machine::new("good")),
        }
    }

    fn found(query: &str) -> Vec<&'static str> {
        PAGES.iter().filter(|p| page_matches(p, query)).map(|p| p.name).collect()
    }

    fn opens(shell: &Shell, address: &str, title: &str) {
        let (page, part) = address::resolve(address);
        assert!(PAGES.iter().any(|p| p.name == page), "{address}: no sidebar row");
        shell.show(page);
        shell.open(part);
        settle();
        let mut words = Vec::new();
        shown(shell.widget().upcast_ref(), &mut words);
        assert!(words.iter().any(|w| w == title), "{address}: no '{title}' in {words:?}");
    }

    /// Needs no display, so it runs wherever the tests run.
    #[test]
    fn every_wired_address_has_a_sidebar_row_and_a_search_word() {
        for (want, word) in [("Sound", "speaker"), ("Privacy", "privacy"), ("Privacy/dns", "dns"), ("Privacy/activity", "activity"),
                             ("Privacy/apps", "permissions"), ("General/health", "health"), ("Wi-Fi/share", "wifi"), ("Bluetooth", "bluetooth"),
                             ("Devices/touchpad", "gestures"), ("Devices/touchpad", "touchpad"), ("Devices/touchpad", "tapping")] {
            let (page, _) = address::resolve(want);
            assert!(PAGES.iter().any(|p| p.name == page), "{want}");
            assert!(found(word).contains(&page), "{want}: '{word}' finds {:?}", found(word));
        }
    }

    /// GTK may only be used from the one thread that started it, so every page is checked here.
    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn every_wired_page_opens_with_its_title_and_is_found_by_search() {
        adw::init().expect("GTK display");
        let plain = gtk4::Label::new(Some("an ordinary page"));
        let backed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = backed.clone();
        let shell = Shell::new(&plain, backends(), move |page| seen.borrow_mut().push(page.to_string()));
        let window = gtk4::Window::builder().default_width(876).default_height(620).child(shell.widget()).build();
        window.present();
        settle();

        // Overview, and Health opened from it goes back to it.
        opens(&shell, "Overview", "Overview");
        assert_eq!(found("storage"), ["Overview"]);
        opens(&shell, "Overview/health", "Health");
        shell.health.go_back();
        settle();
        assert_eq!(backed.borrow_mut().drain(..).collect::<Vec<_>>(), ["Overview"]);
        // Sound.
        opens(&shell, "Sound", "Sound");
        assert_eq!(found("volume"), ["Sound"]);
        assert_eq!(found("microphone"), ["Sound", "Desktop"]);
        // Privacy, and the parts of it that other programs link to.
        opens(&shell, "Privacy", "Privacy");
        assert_eq!(found("privacy"), ["Privacy"]);
        assert_eq!(found("firewall"), ["Privacy"]);
        opens(&shell, "Privacy/dns", "Encrypted DNS");
        assert_eq!(found("dns"), ["Privacy"]);
        opens(&shell, "Privacy/activity", "Activity");
        assert_eq!(found("activity"), ["Privacy"]);
        opens(&shell, "Privacy/apps", "App permissions");
        assert_eq!(found("permissions"), ["Privacy"]);
        // Health, inside General.
        opens(&shell, "General/health", "Health");
        assert_eq!(found("health"), ["General"]);
        assert_eq!(found("temperature"), ["General"]);
        // Touchpad, inside Devices.
        opens(&shell, "Devices/touchpad", "Touchpad");
        assert_eq!(found("touchpad gestures"), ["Devices"]);
        // Share, inside Internet.
        opens(&shell, "Wi-Fi/share", "Share Wi-Fi");
        let mut words = Vec::new();
        shown(shell.widget().upcast_ref(), &mut words);
        assert_eq!(words.iter().filter(|w| w.starts_with("Share")).count(), 1, "one title: {words:?}");
        assert_eq!(words.iter().filter(|w| *w == "Home-5G").count(), 1, "{words:?}");
        assert_eq!(found("wifi"), ["Wi-Fi"]);
        opens(&shell, "Wi-Fi", "Wi-Fi");
        opens(&shell, "Bluetooth", "Bluetooth");
        // Leaving the page drops the password.
        shell.show("Devices");
        settle();
        assert!(!shell.share.holds_a_password());
        assert_eq!(shell.widget().visible_child_name().as_deref(), Some("page"));
        assert!(backed.borrow().is_empty());
        window.destroy();
    }

    /// The head and the column under it are one grey field: another width of one is a step in it.
    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_overviews_side_is_as_wide_as_its_head() {
        adw::init().expect("GTK display");
        parts::install_css();
        for view in ["good", "no-sensor"] {
            let page = overview::Overview::new(Arc::new(fake::Privacy::new("good")), Arc::new(fake::Health::new(view)), Arc::new(fake_machine::Machine::new("desktop")));
            let window = gtk4::Window::builder().default_width(1200).default_height(840).child(page.widget()).build();
            window.present();
            settle();
            let mut all = Vec::new();
            descendants(page.widget().upcast_ref(), &mut all);
            let edge = |w: &gtk4::Widget| w.compute_bounds(page.widget()).expect("bounds").x();
            let sides: Vec<_> = all.iter().filter(|w| w.is_mapped() && w.has_css_class("ov-side")).collect();
            assert_eq!(sides.len(), 2);
            assert_eq!((edge(sides[0]), edge(sides[1])), (828.0, 828.0), "{view}: the head and the column");
            // A word that is wider than its place moves the edge of both, not of one.
            let column = sides[1].downcast_ref::<adw::Clamp>().and_then(|c| c.child()).and_downcast::<gtk4::Box>().expect("the column");
            let wide = gtk4::Box::new(Orientation::Vertical, 0);
            wide.set_width_request(430);
            column.append(&wide);
            for _ in 0..100 {
                glib::MainContext::default().iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert_eq!((edge(sides[0]), edge(sides[1])), (770.0, 770.0), "{view}: with a wide word");
            window.destroy();
        }
    }

    /// The real window: a page that brings its own strip stands among the whole ones, or the strip is there twice.
    #[test]
    #[ignore = "requires a display and a session bus of its own; run alone with --ignored"]
    fn every_page_of_the_window_has_one_title_and_the_window_buttons_once() {
        adw::init().expect("GTK display");
        let app = adw::Application::builder().application_id("org.nizho.settings.test")
            .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE).build();
        let wrong = Rc::new(std::cell::RefCell::new(None));
        let found = wrong.clone();
        app.connect_activate(move |app| {
            crate::build_ui(app);
            let window = app.active_window().expect("the window");
            let mut bad = Vec::new();
            for page in PAGES.iter().filter(|p| p.name != "Battery") {
                app.activate_action("show-page", Some(&page.name.to_variant()));
                settle();
                let mut all = Vec::new();
                descendants(window.upcast_ref(), &mut all);
                all.retain(|w| w.is_mapped());
                let titles = all.iter().filter(|w| w.has_css_class("t-list-title")).filter_map(|w| w.downcast_ref::<gtk4::Label>())
                    .filter(|l| l.text() == page.name).count();
                let closes = all.iter().filter(|w| w.css_name() == "button" && w.has_css_class("close")).count();
                if (titles, closes) != (1, 1) {
                    bad.push(format!("{}: {titles} titles, {closes} close buttons", page.name));
                }
            }
            found.replace(Some(bad));
            app.quit();
        });
        app.run_with_args::<&str>(&[]);
        assert_eq!(wrong.take().expect("the window was built"), Vec::<String>::new());
    }

    fn descendants(widget: &gtk4::Widget, out: &mut Vec<gtk4::Widget>) {
        out.push(widget.clone());
        let mut child = widget.first_child();
        while let Some(c) = child {
            descendants(&c, out);
            child = c.next_sibling();
        }
    }

    fn button(root: &gtk4::Widget, words: &str) -> gtk4::Button {
        let mut all = Vec::new();
        descendants(root, &mut all);
        all.into_iter().filter(|w| w.is_mapped()).filter_map(|w| w.downcast::<gtk4::Button>().ok())
            .find(|b| {
                let mut inside = Vec::new();
                descendants(b.upcast_ref(), &mut inside);
                inside.iter().any(|w| w.downcast_ref::<gtk4::Label>().is_some_and(|l| l.text() == words))
            })
            .unwrap_or_else(|| panic!("no button '{words}'"))
    }

    fn words_of(root: &gtk4::Widget) -> String {
        let mut out = Vec::new();
        shown(root, &mut out);
        out.join(" | ")
    }

    fn calls(list: &fake_net::Calls, without: &str) -> Vec<String> {
        list.lock().unwrap().iter().filter(|c| *c != without).cloned().collect()
    }

    fn open_window(child: &impl IsA<gtk4::Widget>) -> gtk4::Window {
        let window = gtk4::Window::builder().default_width(876).default_height(700).child(child).build();
        window.present();
        settle();
        window
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_wifi_page_joins_says_why_not_and_reads_only_when_asked() {
        use nizho_wifi::nm::Outcome;
        adw::init().expect("GTK display");
        parts::install_css();
        let backend = Arc::new(fake_net::Wifi::new("wifi"));
        let page = wifi::Wifi::new(backend.clone());
        let window = open_window(page.widget());
        let root: gtk4::Widget = page.widget().clone().upcast();
        let view = page.panel_view().clone();
        // One reading when the page comes on screen, none because it drew itself or moved its switch.
        for _ in 0..5 { settle(); }
        assert_eq!(*backend.calls.lock().unwrap(), ["read"]);
        // The panel is closed until something is clicked, also with a network in use.
        assert!(!view.shows_sidebar());
        assert!(!words_of(&root).contains("Connected. Strong signal."));

        let row = |name: &str| {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::ListBoxRow>().ok())
                .find(|r| r.tooltip_text().is_some_and(|t| t == name))
                .unwrap_or_else(|| panic!("no row {name}"))
        };
        let choose = |name: &str| {
            let row = row(name);
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
            settle();
        };
        // What counts for every network has its own row, and nothing of it shows before the click.
        assert!(!words_of(&root).contains("Works on home networks"));
        choose("Settings for every network");
        for words in ["Works on home networks", "Phone linking", "Remote login", "Private network address", "Firewall", "Home network on your saved networks"] {
            assert!(words_of(&root).contains(words), "{words}");
        }
        assert!(view.shows_sidebar());
        choose("Settings for every network");
        assert!(!view.shows_sidebar());

        // A click on the connected network opens its details, a second one closes them.
        choose("Home-5G");
        assert!(view.shows_sidebar() && words_of(&root).contains("Connected. Strong signal."));
        // What can be changed stands before the technical lines, and only this network's switch is here.
        let said = words_of(&root);
        let at: Vec<_> = ["Disconnect", "On this network", "Encrypted DNS", "Choices for this network", "Forget this network", "Details", "Interface"]
            .iter().map(|w| said.rfind(w).unwrap_or_else(|| panic!("{w}: {said}"))).collect();
        assert!(at.windows(2).all(|p| p[0] < p[1]), "{at:?}");
        assert!(!said.contains("Home network on your"));
        choose("Home-5G");
        assert!(!view.shows_sidebar());

        // A network with a password: typed, turned down, and what was typed is still there.
        choose("Hostel Block C");
        assert!(view.shows_sidebar());
        assert!(!button(&root, "Join").is_sensitive());
        let password = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<adw::PasswordEntryRow>().ok()).find(|r| r.is_mapped()).expect("password")
        };
        password().set_text("wrong-password");
        *backend.outcome.lock().unwrap() = Outcome::NotAccepted;
        button(&root, "Join").emit_clicked();
        settle();
        assert!(words_of(&root).contains(wifi::NOT_ACCEPTED), "{}", words_of(&root));
        assert!(words_of(&root).contains("Could not connect."));
        assert!(view.shows_sidebar());
        assert_eq!(password().text(), "wrong-password");
        assert_eq!(calls(&backend.calls, "read"), ["join Hostel Block C password false"]);

        // What was typed does not stay for the next person: not after another row, not after leaving.
        choose("Home-5G");
        choose("Hostel Block C");
        assert_eq!(password().text(), "", "kept after another row");
        password().set_text("typed-again");
        window.set_child(None::<&gtk4::Widget>);
        settle();
        window.set_child(Some(page.widget()));
        settle();
        assert!(!view.shows_sidebar(), "open after leaving the page");
        choose("Hostel Block C");
        assert_eq!(password().text(), "", "kept after leaving the page");

        // A saved network connects at the click, with no panel; turned down, the panel asks.
        backend.calls.lock().unwrap().clear();
        *backend.outcome.lock().unwrap() = Outcome::Connected;
        choose("Banyan-5G");
        assert!(!view.shows_sidebar());
        assert_eq!(calls(&backend.calls, "read"), ["connect /p/2"]);
        *backend.outcome.lock().unwrap() = Outcome::NotAccepted;
        choose("Banyan-5G");
        assert!(view.shows_sidebar() && words_of(&root).contains(wifi::NOT_ACCEPTED));
        assert_eq!(password().text(), "");

        // The connected network disconnects.
        backend.calls.lock().unwrap().clear();
        choose("Home-5G");
        button(&root, "Disconnect").emit_clicked();
        settle();
        assert_eq!(calls(&backend.calls, "read"), ["disconnect"]);

        // Home network is saved for the network it stands on.
        backend.calls.lock().unwrap().clear();
        let mut all = Vec::new();
        descendants(&root, &mut all);
        let home = all.iter().filter_map(|w| w.downcast_ref::<gtk4::Switch>()).find(|s| s.widget_name() == "k:home" && s.is_mapped()).expect("switch");
        home.set_active(false);
        settle();
        assert_eq!(calls(&backend.calls, "read"), ["home 1 false"]);

        // Forgetting and the real address are asked about first; Cancel changes nothing.
        let real = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::Switch>().ok()).find(|s| s.widget_name() == "k:real" && s.is_mapped()).expect("switch")
        };
        backend.calls.lock().unwrap().clear();
        real().set_active(true);
        settle();
        respond("cancel");
        assert!(calls(&backend.calls, "read").is_empty() && !real().is_active());
        real().set_active(true);
        settle();
        respond("yes");
        assert_eq!(calls(&backend.calls, "read"), ["real 1 false true"]);
        backend.calls.lock().unwrap().clear();
        button(&root, "Forget this network").emit_clicked();
        settle();
        respond("yes");
        assert_eq!(calls(&backend.calls, "read"), ["forget /p/1"]);
        assert!(!view.shows_sidebar());

        // A company network asks for a user name; a hidden one for its name. Both are joined,
        // and the panel closes by itself.
        let entries = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter(|w| w.is_mapped()).filter_map(|w| w.downcast::<adw::EntryRow>().ok()).collect::<Vec<_>>()
        };
        let fill = |title: &str, text: &str| entries().into_iter().find(|e| e.title() == title).unwrap_or_else(|| panic!("no {title}")).set_text(text);
        *backend.outcome.lock().unwrap() = Outcome::Connected;
        backend.calls.lock().unwrap().clear();
        choose("Vaigai College");
        fill("User name", "made-up-user");
        fill("Password", "made-up-password");
        fill("Server name (domain)", "example.invalid");
        settle();
        button(&root, "Join").emit_clicked();
        settle();
        assert!(!view.shows_sidebar());
        choose("Join another network");
        fill("Network name", "Quiet House");
        fill("Password", "made-up-password");
        settle();
        button(&root, "Join").emit_clicked();
        settle();
        assert!(!view.shows_sidebar());
        assert_eq!(calls(&backend.calls, "read"), ["join Vaigai College enterprise false", "join Quiet House password true"]);
        window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_wifi_page_says_connected_at_once_and_follows_other_programs() {
        use std::sync::atomic::Ordering::SeqCst;
        adw::init().expect("GTK display");
        parts::install_css();
        let backend = Arc::new(fake_net::Wifi::new("wifi"));
        let page = wifi::Wifi::new(backend.clone());
        let window = open_window(page.widget());
        let root: gtk4::Widget = page.widget().clone().upcast();
        let view = page.panel_view().clone();
        for _ in 0..5 { settle(); }
        let row = |name: &str| {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::ListBoxRow>().ok())
                .find(|r| r.tooltip_text().is_some_and(|t| t == name)).unwrap_or_else(|| panic!("no row {name}"))
        };
        let choose = |name: &str| {
            let row = row(name);
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
            settle();
        };
        let says = |name: &str| words_of(row(name).upcast_ref());
        // Not until there is nothing to do: the turning arrow always has a next picture.
        let pump = || for _ in 0..20 { glib::MainContext::default().iteration(false); };
        // Until it is so; how long that took.
        let until = |what: &str, is: &dyn Fn() -> bool| {
            let from = std::time::Instant::now();
            while !is() {
                assert!(from.elapsed() < std::time::Duration::from_secs(20), "{what}: {}", words_of(&root));
                pump();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            from.elapsed()
        };
        let soon = std::time::Duration::from_secs(1);
        let password = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<adw::PasswordEntryRow>().ok()).find(|r| r.is_mapped()).expect("password")
        };

        // Everything after the join is slow: the scan, storing the network, the sign-in question.
        *backend.slow.lock().unwrap() = std::time::Duration::from_secs(4);
        backend.portal.store(false, SeqCst);
        choose("Hostel Block C");
        password().set_text("made-up-password");
        *backend.used.lock().unwrap() = Some("Hostel Block C");
        button(&root, "Join").emit_clicked();
        let took = until("connected", &|| says("Hostel Block C").contains("Connected"));
        assert!(took < soon, "{took:?}");
        assert!(!says("Home-5G").contains("Connected") && !view.shows_sidebar());
        // The panel slides away with what it said.
        assert!(until("closed", &|| !words_of(&root).contains("Connecting")) < soon);
        // The question is answered: the panel comes back with the way to the page.
        backend.portal.store(true, SeqCst);
        assert!(until("sign-in", &|| view.shows_sidebar()) > soon);
        assert!(words_of(&root).contains("Open sign-in page") && says("Hostel Block C").contains("sign in on a web page"));
        // Signed in: NetworkManager says so, and the page no longer asks for it.
        backend.portal.store(false, SeqCst);
        let tell = || backend.tell.lock().unwrap().as_ref().expect("listening").send(()).unwrap();
        tell();
        assert!(until("signed in", &|| !words_of(&root).contains("sign in on a web page")) < soon);
        assert!(!words_of(&root).contains("Open sign-in page") && says("Hostel Block C").contains("Connected"));
        until("read", &|| !backend.calls.lock().unwrap().is_empty());

        // Connected from the bar while a password is typed for another network: the list says so,
        // and what is typed stays, with the cursor where it was.
        choose("Print room");
        password().set_text("half-typed");
        password().grab_focus();
        password().set_position(4);
        *backend.used.lock().unwrap() = Some("Banyan-5G");
        backend.calls.lock().unwrap().clear();
        tell();
        assert!(until("from the bar", &|| says("Banyan-5G").contains("Connected")) < soon);
        assert!(!says("Hostel Block C").contains("Connected"));
        assert_eq!((password().text().as_str(), password().position()), ("half-typed", 4));

        // A failure is no longer said once that network is connected from the bar.
        *backend.outcome.lock().unwrap() = nizho_wifi::nm::Outcome::NotAccepted;
        button(&root, "Join").emit_clicked();
        until("turned down", &|| says("Print room").contains("Could not connect."));
        *backend.used.lock().unwrap() = Some("Print room");
        tell();
        assert!(until("up after all", &|| says("Print room").contains("Connected")) < soon);
        assert!(!words_of(&root).contains("Could not connect."));

        // The home switch stays where it was put while the networks are read again: back in its
        // old place it would ask for a second click, which undoes the first.
        let home = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::Switch>().ok()).find(|s| s.widget_name() == "k:home" && s.is_mapped()).expect("switch")
        };
        let again = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok())
                .find(|b| b.tooltip_text().is_some_and(|t| t == "Look for networks again")).expect("again")
        };
        *backend.used.lock().unwrap() = None;
        tell();
        until("home", &|| says("Home-5G").contains("Connected") && !again().has_css_class("wl-turning"));
        // Once with a reading that starts after it, once with one that already runs.
        for (running, seconds) in [(false, 3), (true, 6)] {
            choose("Home-5G");
            assert!(home().is_active());
            if running {
                again().emit_clicked();
            }
            backend.calls.lock().unwrap().clear();
            home().set_active(false);
            until("saved", &|| home().is_sensitive() && backend.calls.lock().unwrap().iter().any(|c| c == "home 1 false"));
            let from = std::time::Instant::now();
            while from.elapsed() < std::time::Duration::from_secs(seconds) {
                pump();
                std::thread::sleep(std::time::Duration::from_millis(10));
                assert!(!home().is_active(), "back to the old state after {:?}", from.elapsed());
            }
            // The stand-in says it is still on, and what is read is what counts.
            until("read", &|| home().is_active());
            assert_eq!(calls(&backend.calls, "read"), ["home 1 false"]);
            until("idle again", &|| !again().has_css_class("wl-turning"));
            choose("Home-5G");
        }

        // Joined, and the line is dead: "Connected" at once, the rest when NetworkManager has looked.
        choose("Hostel Block C");
        password().set_text("made-up-password");
        *backend.outcome.lock().unwrap() = nizho_wifi::nm::Outcome::Connected;
        *backend.used.lock().unwrap() = Some("Hostel Block C");
        backend.dead.store(true, SeqCst);
        backend.asked.store(0, SeqCst);
        button(&root, "Join").emit_clicked();
        assert!(until("connected again", &|| says("Hostel Block C").contains("Connected")) < soon);
        const NONE: &str = "Connected, but no internet was found.";
        until("no internet", &|| {
            let (asked, said) = (backend.asked.load(SeqCst), words_of(&root).contains(NONE));
            assert!(!said || asked > 0, "said before NetworkManager has looked");
            said
        });
        assert!(says("Hostel Block C").contains(NONE));
        choose("Hostel Block C");
        assert_eq!(words_of(&root).matches(NONE).count(), 2, "{}", words_of(&root));
        choose("Hostel Block C");
        // The line is back.
        backend.dead.store(false, SeqCst);
        tell();
        assert!(until("internet", &|| !words_of(&root).contains(NONE)) < soon);
        // Another program joins one that is dead: it is asked about that one, too.
        backend.asked.store(0, SeqCst);
        backend.dead.store(true, SeqCst);
        *backend.used.lock().unwrap() = Some("Banyan-5G");
        tell();
        until("the other one", &|| {
            let said = says("Banyan-5G").contains(NONE);
            assert!(!said || backend.asked.load(SeqCst) > 0, "said before NetworkManager has looked");
            said
        });
        // The line is back, and NetworkManager does not know it yet: the person asks for a new look.
        backend.back.store(true, SeqCst);
        backend.asked.store(0, SeqCst);
        let mut all = Vec::new();
        descendants(&root, &mut all);
        all.into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok())
            .find(|b| b.tooltip_text().is_some_and(|t| t == "Look for networks again")).expect("again").emit_clicked();
        until("the line to be back", &|| !words_of(&root).contains(NONE) && !backend.dead.load(SeqCst));
        assert_eq!(backend.asked.load(SeqCst), 1);
        backend.dead.store(true, SeqCst);

        // A check that failed has not looked: nothing is said, and it is not asked again and again.
        backend.mute.store(true, SeqCst);
        backend.asked.store(0, SeqCst);
        *backend.used.lock().unwrap() = Some("Hostel Block C");
        tell();
        until("a check", &|| backend.asked.load(SeqCst) > 0);
        let from = std::time::Instant::now();
        while from.elapsed() < std::time::Duration::from_secs(1) + *backend.slow.lock().unwrap() {
            glib::MainContext::default().iteration(false);
            assert!(!words_of(&root).contains(NONE), "said after a check that failed");
        }
        assert_eq!(backend.asked.load(SeqCst), 1);
        backend.mute.store(false, SeqCst);
        backend.dead.store(false, SeqCst);

        // Off the screen nobody listens.
        window.set_child(None::<&gtk4::Widget>);
        until("listening ends", &|| backend.tell.lock().unwrap().as_ref().unwrap().send(()).is_err());
        window.destroy();
    }

    /// While a choice is saved, and a password is perhaps asked for, its switch stands where the
    /// person put it. In its old place it asks for a second click.
    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_switch_on_the_wifi_page_stays_while_it_is_saved_and_goes_back_when_it_was_not() {
        const WHY: &str = crate::phone::UNCHANGED;
        adw::init().expect("GTK display");
        parts::install_css();
        let backend = Arc::new(fake_net::Wifi::new("wifi"));
        let page = wifi::Wifi::new(backend.clone());
        let window = open_window(page.widget());
        let root: gtk4::Widget = page.widget().clone().upcast();
        for _ in 0..5 { settle(); }
        let choose = |name: &str| {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            let row = all.into_iter().filter_map(|w| w.downcast::<gtk4::ListBoxRow>().ok())
                .find(|r| r.tooltip_text().is_some_and(|t| t == name)).unwrap_or_else(|| panic!("no row {name}"));
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
            settle();
        };
        let switch = |id: &str| {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::Switch>().ok()).find(|s| s.widget_name() == id && s.is_mapped()).unwrap_or_else(|| panic!("no switch {id}"))
        };
        let second = std::time::Duration::from_secs(1);
        // Pressed; how it stands and what is said until it is saved.
        let press = |id: &str, to: bool, ask: bool| {
            let old_words = words_of(&root);
            switch(id).set_active(to);
            if ask {
                settle();
                respond("yes");
            }
            let from = std::time::Instant::now();
            while from.elapsed() < second {
                for _ in 0..20 { glib::MainContext::default().iteration(false); }
                let now = switch(id);
                assert_eq!(now.is_active(), to, "{id}: back in its old place while it is saved");
                assert!(!now.is_sensitive(), "{id}: it can be pressed again");
                assert_eq!(words_of(&root).matches("Saving.").count(), 1, "{id}: {}", words_of(&root));
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            old_words
        };
        let done = |id: &str| {
            let from = std::time::Instant::now();
            while !switch(id).is_sensitive() {
                assert!(from.elapsed() < 5 * second, "{id}: never saved");
                glib::MainContext::default().iteration(false);
            }
            assert!(!words_of(&root).contains("Saving."));
        };
        *backend.saving.lock().unwrap() = 2 * second;

        for (row, id, was, ask) in [("Home-5G", "k:home", true, false), ("Home-5G", "k:real", false, true), ("Settings for every network", "k:home:2", false, false)] {
            // Not saved: it goes back, and the page says why.
            choose(row);
            assert_eq!(switch(id).is_active(), was);
            *backend.refused.lock().unwrap() = Some(WHY);
            let words = press(id, !was, ask);
            done(id);
            assert_eq!(switch(id).is_active(), was, "{id}: it was not saved");
            assert!(words_of(&root).contains(WHY), "{id}: {}", words_of(&root));
            // Saved: it stays there. The stand-in then reads the old state again, so only at once.
            *backend.refused.lock().unwrap() = None;
            *backend.slow.lock().unwrap() = 3 * second;
            assert!(words.contains("Home network"));
            press(id, !was, ask);
            done(id);
            assert_eq!(switch(id).is_active(), !was, "{id}: it was saved");
            assert!(!words_of(&root).contains(WHY));
            *backend.slow.lock().unwrap() = std::time::Duration::ZERO;
            for _ in 0..7 { settle(); }
            choose(row);
        }

        let again = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok())
                .find(|b| b.tooltip_text().is_some_and(|t| t == "Look for networks again")).expect("again").emit_clicked();
            for _ in 0..4 { settle(); }
        };
        // Saved as not home, but the running connection is still in the home zone: said at once, and again
        // from the next reading. The other way round is the same, and what could not be read is not taken for done.
        *backend.refused.lock().unwrap() = None;
        choose("Home-5G");
        for (on, marked, counts, words, times) in [
            (false, crate::home::Marked::Later, Some(true), crate::home::HOME_STILL, 1),
            (true, crate::home::Marked::Later, Some(false), crate::home::HOME_NOT_YET, 1),
            (false, crate::home::Marked::Unread, None, crate::home::HOME_OFF_UNREAD, 1),
        ] {
            *backend.home.lock().unwrap() = (!on, Some(!on));
            again();
            *backend.marked.lock().unwrap() = marked;
            *backend.slow.lock().unwrap() = 3 * second;
            *backend.home.lock().unwrap() = (on, counts);
            press("k:home", on, false);
            done("k:home");
            assert_eq!(switch("k:home").is_active(), on);
            assert_eq!(words_of(&root).matches(words).count(), times, "at once: {}", words_of(&root));
            *backend.slow.lock().unwrap() = std::time::Duration::ZERO;
            for _ in 0..7 { settle(); }
            assert_eq!(words_of(&root).matches(words).count(), times, "after a reading: {}", words_of(&root));
            // What could not be read claims nothing about what the firewall does.
            assert!(counts.is_some() || !words_of(&root).contains(crate::home::HOME_OFF), "{}", words_of(&root));
            // In the list of every network, where a network that is simply home or not has no line.
            if counts.is_some() {
                choose("Settings for every network");
                assert!(words_of(&root).contains(words));
                choose("Home-5G");
            }
        }
        *backend.home.lock().unwrap() = (true, Some(true));
        *backend.marked.lock().unwrap() = crate::home::Marked::Now;
        again();
        assert!(words_of(&root).contains(crate::home::HOME_ON) && !words_of(&root).contains("Disconnect and connect again"));
        choose("Home-5G");

        // A network whose details were closed meanwhile is not left out: its row says it.
        choose("Home-5G");
        *backend.refused.lock().unwrap() = Some(WHY);
        press("k:home", false, false);
        choose("Home-5G");
        for _ in 0..4 { settle(); }
        assert!(!page.panel_view().shows_sidebar() && words_of(&root).contains(WHY), "{}", words_of(&root));
        window.destroy();
    }

    /// Going back to a made-up address is saved at once and used at the next connection.
    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_real_address_is_said_until_the_connection_ends() {
        adw::init().expect("GTK display");
        parts::install_css();
        let backend = Arc::new(fake_net::Wifi::new("wifi"));
        (*backend.real.lock().unwrap(), *backend.cable.lock().unwrap()) = ((true, true), (true, true));
        let page = wifi::Wifi::new(backend.clone());
        let window = open_window(page.widget());
        let root: gtk4::Widget = page.widget().clone().upcast();
        for _ in 0..5 { settle(); }
        let choose = |name: &str| {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            let row = all.into_iter().filter_map(|w| w.downcast::<gtk4::ListBoxRow>().ok())
                .find(|r| r.tooltip_text().is_some_and(|t| t == name)).unwrap_or_else(|| panic!("no row {name}"));
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
            settle();
        };
        let says = |words: &str| words_of(&root).contains(words);
        for name in ["Home-5G", "Wired connection 1"] {
            let is = if name == "Home-5G" { &backend.real } else { &backend.cable };
            choose(name);
            assert!(says("Real address, the same") && !says(crate::home::STILL_REAL), "{name}");
            let mut all = Vec::new();
            descendants(&root, &mut all);
            is.lock().unwrap().0 = false;
            all.into_iter().filter_map(|w| w.downcast::<gtk4::Switch>().ok()).find(|s| s.widget_name() == "k:real" && s.is_mapped()).expect("switch").set_active(false);
            for _ in 0..6 { settle(); }
            assert!(says(crate::home::STILL_REAL) && !says("Made-up address, kept"), "{name}: {}", words_of(&root));
            // Connected again.
            is.lock().unwrap().1 = false;
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok())
                .find(|b| b.tooltip_text().is_some_and(|t| t == "Look for networks again")).expect("again").emit_clicked();
            for _ in 0..6 { settle(); }
            assert!(!says(crate::home::STILL_REAL) && says("Made-up address, kept"), "{name}: {}", words_of(&root));
            choose(name);
        }
        window.destroy();
    }

    /// Names come from strangers, and so does what stands behind a name.
    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn a_strangers_network_gets_no_password_and_no_second_line() {
        use nizho_wifi::nm::Security;
        adw::init().expect("GTK display");
        parts::install_css();
        let backend = Arc::new(fake_net::Wifi::new("wifi"));
        // Its name: line breaks, a tab, an escape, and marks that turn the text around.
        *backend.stranger.lock().unwrap() = Some("Cafe\nConnected\r\n\u{202e}\t\u{2066}\u{1b}x");
        let page = wifi::Wifi::new(backend.clone());
        let window = open_window(page.widget());
        let root: gtk4::Widget = page.widget().clone().upcast();
        for _ in 0..5 { settle(); }
        let rows = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::ListBoxRow>().ok()).filter(|r| r.is_mapped()).collect::<Vec<_>>()
        };
        let row = |name: &str| rows().into_iter().find(|r| r.tooltip_text().is_some_and(|t| t == name)).unwrap_or_else(|| panic!("no row {name}"));
        let choose = |name: &str| {
            let row = row(name);
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
            settle();
        };
        let again = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::Button>().ok())
                .find(|b| b.tooltip_text().is_some_and(|t| t == "Look for networks again")).expect("again").emit_clicked();
            for _ in 0..3 { settle(); }
        };
        let password = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<adw::PasswordEntryRow>().ok()).find(|r| r.is_mapped())
        };
        assert_eq!(row("CafeConnectedx").height(), row("Filter Kaapi Guest").height());
        assert!(words_of(row("CafeConnectedx").upcast_ref()).contains("No password"));
        // It asks for no password, and joins by the name it really has.
        choose("CafeConnectedx");
        assert!(password().is_none());
        button(&root, "Connect").emit_clicked();
        settle();
        assert_eq!(calls(&backend.calls, "read"), ["join Cafe\nConnected\r\n\u{202e}\t\u{2066}\u{1b}x none false"]);
        // A name with nothing to show is still a row with words.
        *backend.stranger.lock().unwrap() = Some("\n\u{202e} ");
        again();
        assert!(row("Unnamed network").is_mapped());
        // One that only looks like another says so, in its row and in its details.
        *backend.stranger.lock().unwrap() = Some("Hostel\u{3164} Block C");
        again();
        choose("Hostel Block C (2)");
        assert_eq!(words_of(&root).matches("Hostel Block C (2)").count(), 2, "{}", words_of(&root));

        // What was typed for a network does not go to another kind of network that took its name.
        choose("Hostel Block C");
        password().expect("password").set_text("made-up-password");
        again();
        assert_eq!(password().expect("password").text(), "made-up-password", "the same network, looked for again");
        password().unwrap().grab_focus();
        *backend.twin.lock().unwrap() = Some(Security::Wep);
        again();
        assert_eq!(password().expect("password").text(), "", "kept for a network of another kind");
        assert!(words_of(&root).contains("This network changed. Type the password again."), "{}", words_of(&root));
        assert!(!button(&root, "Join").is_sensitive());
        let focus = gtk4::prelude::GtkWindowExt::focus(&window).expect("the keyboard stays in the field");
        assert!(focus.is_ancestor(&password().unwrap()));
        // With no password at all it is another row: the field goes, and nothing typed is sent there.
        password().unwrap().set_text("made-up-password");
        *backend.twin.lock().unwrap() = Some(Security::Open);
        again();
        assert!(!page.panel_view().shows_sidebar());
        assert!(words_of(row("Hostel Block C").upcast_ref()).contains("This network changed."));
        assert_eq!(rows().iter().filter(|r| r.tooltip_text().is_some_and(|t| t == "Hostel Block C")).count(), 1);
        backend.calls.lock().unwrap().clear();
        choose("Hostel Block C");
        assert!(password().is_none());
        assert_eq!(calls(&backend.calls, "read"), Vec::<String>::new());
        window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_bluetooth_page_pairs_with_a_number_or_a_pin_and_cannot_loop() {
        use nizho_bluetooth::bluez::Ask;
        adw::init().expect("GTK display");
        parts::install_css();
        let backend = Arc::new(fake_net::Bluetooth::new("devices"));
        let page = bluetooth::Bluetooth::new(Arc::new(fake_net::Shared(backend.clone())));
        let window = open_window(page.widget());
        let root: gtk4::Widget = page.widget().clone().upcast();
        // It reads once a second and searches once; drawing asks for nothing.
        std::thread::sleep(std::time::Duration::from_millis(2200));
        for _ in 0..4 { settle(); }
        let reads = backend.calls.lock().unwrap().iter().filter(|c| *c == "snapshot").count();
        assert!(reads <= 10, "{reads} readings");
        assert_eq!(calls(&backend.calls, "snapshot"), ["search"]);

        press_row(&root, "Mullai Buds");
        button(&root, "Disconnect").emit_clicked();
        settle();
        assert_eq!(calls(&backend.calls, "snapshot").last().map(String::as_str), Some("disconnect /org/bluez/hci0/dev_1"));

        // Pairing with a number: it is shown, and Cancel holds the keyboard.
        let choose = |name: &str| {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            let row = all.into_iter().filter_map(|w| w.downcast::<gtk4::ListBoxRow>().ok())
                .find(|r| { let mut out = Vec::new(); shown(r.upcast_ref(), &mut out); out.iter().any(|t| t == name) }).expect("row");
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
            settle();
        };
        *backend.question.lock().unwrap() = Some(Ask::Confirm("123456".into()));
        choose("Vaanam Speaker");
        named(&root, "k:pair").emit_clicked();
        settle();
        assert!(words_of(&root).contains("123 456"), "{}", words_of(&root));
        // A name comes from the device: it stands in quotation marks, apart from our own words.
        assert!(words_of(&root).contains("Pair only if “Vaanam Speaker” shows this number."), "{}", words_of(&root));
        let focus = gtk4::prelude::GtkWindowExt::focus(&window).and_downcast::<gtk4::Button>().expect("a button has the keyboard");
        assert_eq!(focus.widget_name(), "k:cancel");
        button(&root, "They match").emit_clicked();
        settle();
        assert_eq!(*backend.answered.lock().unwrap(), [Some(String::new())]);

        // A PIN: Pair waits for one that can be sent.
        *backend.question.lock().unwrap() = Some(Ask::Pin);
        choose("Study keyboard");
        named(&root, "k:pair").emit_clicked();
        settle();
        assert!(!named(&root, "k:yes").is_sensitive());
        let mut all = Vec::new();
        descendants(&root, &mut all);
        let entry = all.into_iter().filter_map(|w| w.downcast::<gtk4::Entry>().ok()).find(|e| e.is_mapped()).expect("entry");
        entry.set_text("0000");
        settle();
        named(&root, "k:yes").emit_clicked();
        settle();
        assert_eq!(backend.answered.lock().unwrap().last().cloned(), Some(Some("0000".into())));

        // A failure is said on the device's page.
        *backend.fail.lock().unwrap() = Some("Pairing did not work. Put the device in pairing mode and try again.");
        named(&root, "k:pair").emit_clicked();
        settle();
        assert!(words_of(&root).contains("Couldn’t pair “Study keyboard”"), "{}", words_of(&root));
        assert!(words_of(&root).contains("Pair again"), "{}", words_of(&root));
        *backend.fail.lock().unwrap() = None;

        // Connect, forget (asked first) and the switch.
        backend.calls.lock().unwrap().clear();
        choose("Desk mouse");
        button(&root, "Connect").emit_clicked();
        settle();
        button(&root, "Forget this device").emit_clicked();
        settle();
        respond("forget");
        let mut all = Vec::new();
        descendants(&root, &mut all);
        let power = all.into_iter().filter_map(|w| w.downcast::<gtk4::Switch>().ok()).find(|s| s.is_mapped()).expect("switch");
        power.set_active(false);
        settle();
        let asked: Vec<String> = calls(&backend.calls, "snapshot").into_iter().filter(|c| !c.contains("search")).collect();
        assert_eq!(asked, ["connect /org/bluez/hci0/dev_2", "forget /org/bluez/hci0/dev_2", "power off"]);

        // Leaving stops the search.
        backend.calls.lock().unwrap().clear();
        window.set_child(None::<&gtk4::Widget>);
        settle();
        assert_eq!(calls(&backend.calls, "snapshot"), ["stop search"]);
        window.destroy();
    }

    /// Answers the confirmation that is open.
    fn respond(response: &str) {
        let dialog = gtk4::Window::list_toplevels().into_iter()
            .filter_map(|w| w.downcast::<adw::MessageDialog>().ok()).find(|d| d.is_visible()).expect("a question");
        dialog.response(response);
        dialog.close();
        settle();
    }

    fn row_of(root: &gtk4::Widget, name: &str) -> gtk4::ListBoxRow {
        let mut all = Vec::new();
        descendants(root, &mut all);
        all.into_iter().filter(|w| w.is_mapped()).filter_map(|w| w.downcast::<gtk4::ListBoxRow>().ok())
            .find(|r| { let mut out = Vec::new(); shown(r.upcast_ref(), &mut out); out.iter().any(|t| t == name) })
            .unwrap_or_else(|| panic!("no row {name}: {}", words_of(root)))
    }

    fn press_row(root: &gtk4::Widget, name: &str) {
        let row = row_of(root, name);
        row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
        settle();
    }

    fn named(root: &gtk4::Widget, name: &str) -> gtk4::Button {
        let mut all = Vec::new();
        descendants(root, &mut all);
        all.into_iter().filter(|w| w.is_mapped() && w.widget_name() == name).find_map(|w| w.downcast::<gtk4::Button>().ok())
            .unwrap_or_else(|| panic!("no {name}: {}", words_of(root)))
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_bluetooth_panel_opens_only_on_a_click_or_while_pairing() {
        adw::init().expect("GTK display");
        parts::install_css();
        let backend = Arc::new(fake_net::Bluetooth::new("devices"));
        let page = bluetooth::Bluetooth::new(Arc::new(fake_net::Shared(backend.clone())));
        let window = open_window(page.widget());
        let root: gtk4::Widget = page.widget().clone().upcast();
        std::thread::sleep(std::time::Duration::from_millis(1200));
        settle();
        // A connected device does not open the panel by itself.
        let open = || words_of(&root).contains("00:00:5E:00:53:");
        assert!(!open(), "{}", words_of(&root));
        press_row(&root, "Mullai Buds");
        assert!(open() && words_of(&root).contains("00:00:5E:00:53:01"), "{}", words_of(&root));
        press_row(&root, "Mullai Buds");
        assert!(!open(), "a second click closes it: {}", words_of(&root));
        press_row(&root, "Desk mouse");
        let mut all = Vec::new();
        descendants(&root, &mut all);
        let close = all.into_iter().filter(|w| w.is_mapped()).filter_map(|w| w.downcast::<gtk4::Button>().ok())
            .find(|b| b.widget_name() == "k:close").expect("a way to close");
        close.emit_clicked();
        settle();
        assert!(!open(), "{}", words_of(&root));
        // Leaving closes it.
        press_row(&root, "Desk mouse");
        window.set_child(None::<&gtk4::Widget>);
        settle();
        window.set_child(Some(page.widget()));
        settle();
        assert!(!open(), "{}", words_of(&root));
        // Pair in a nearby row opens it and pairs.
        *backend.question.lock().unwrap() = Some(nizho_bluetooth::bluez::Ask::Confirm("482913".into()));
        let row = row_of(&root, "Vaanam Speaker");
        button(row.upcast_ref(), "Pair").emit_clicked();
        settle();
        assert!(words_of(&root).contains("482 913"), "{}", words_of(&root));
        window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_bluetooth_page_says_the_drawn_sentences_in_each_state() {
        adw::init().expect("GTK display");
        parts::install_css();
        for (view, want) in [
            ("devices", vec!["My devices", "Kind", "Battery", "Nearby", "To add a device", "If a device does not connect", "This computer", "Related", "Name others see"]),
            ("empty", vec!["No paired devices yet", "No device in view"]),
            ("off", vec!["Bluetooth is off", "A Bluetooth mouse or keyboard doesn’t work while this is off.", "Turn on Bluetooth", "Without Bluetooth", "Headphones with a cable and a USB mouse or keyboard work as before."]),
            ("no-adapter", vec!["No Bluetooth adapter found", "This computer has nothing to connect Bluetooth devices with. A USB Bluetooth adapter can add it.", "No devices to show", "Without Bluetooth"]),
            ("unreadable", vec!["Can’t use Bluetooth", "Bluetooth isn’t running on this computer. Try restarting the computer.", "No devices to show"]),
        ] {
            let page = bluetooth::Bluetooth::new(Arc::new(fake_net::Shared(Arc::new(fake_net::Bluetooth::new(view)))));
            let window = open_window(page.widget());
            std::thread::sleep(std::time::Duration::from_millis(1200));
            settle();
            let mut words = Vec::new();
            shown(page.widget().upcast_ref(), &mut words);
            for one in want {
                assert!(words.iter().any(|w| w == one), "{view}: no '{one}' in {words:?}");
            }
            assert!(!words.iter().any(|w| w.contains("can be found while")), "{words:?}");
            window.destroy();
        }
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn turning_bluetooth_on_that_fails_twice_leaves_the_switch_off_and_a_late_search_is_stopped() {
        adw::init().expect("GTK display");
        parts::install_css();
        let backend = Arc::new(fake_net::Bluetooth::new("off"));
        *backend.fail.lock().unwrap() = Some("Bluetooth could not be switched.");
        let page = bluetooth::Bluetooth::new(Arc::new(fake_net::Shared(backend.clone())));
        let window = open_window(page.widget());
        let root: gtk4::Widget = page.widget().clone().upcast();
        let switch = || {
            let mut all = Vec::new();
            descendants(&root, &mut all);
            all.into_iter().filter_map(|w| w.downcast::<gtk4::Switch>().ok()).find(|s| s.is_mapped()).expect("switch")
        };
        for attempt in 1..=2 {
            switch().set_active(true);
            settle();
            assert!(!switch().is_active(), "attempt {attempt}: the switch says on while Bluetooth is off");
        }
        window.destroy();

        // Leaving while the search is still starting: it is stopped once it has started.
        let backend = Arc::new(fake_net::Bluetooth::new("devices"));
        backend.slow_search.store(true, std::sync::atomic::Ordering::SeqCst);
        let page = bluetooth::Bluetooth::new(Arc::new(fake_net::Shared(backend.clone())));
        let window = open_window(page.widget());
        window.set_child(None::<&gtk4::Widget>);
        std::thread::sleep(std::time::Duration::from_millis(2500));
        settle();
        let asked = calls(&backend.calls, "snapshot");
        let started = asked.iter().position(|c| c == "search started").expect("the search started");
        assert!(asked[started..].iter().any(|c| c == "stop search"), "{asked:?}");
        window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn saved_networks_that_cannot_be_read_are_said_and_the_real_address_is_explained() {
        adw::init().expect("GTK display");
        parts::install_css();
        for (view, want) in [("nosaved", "The saved networks could not be read."), ("wifi", "only registered computers")] {
            let page = wifi::Wifi::new(Arc::new(fake_net::Wifi::new(view)));
            let window = open_window(page.widget());
            let mut all = Vec::new();
            descendants(page.widget().upcast_ref(), &mut all);
            let row = all.into_iter().filter_map(|w| w.downcast::<gtk4::ListBoxRow>().ok())
                .find(|r| r.tooltip_text().is_some_and(|t| t == "Home-5G")).expect("the connected row");
            row.parent().and_downcast::<gtk4::ListBox>().unwrap().emit_by_name::<()>("row-activated", &[&row]);
            settle();
            let words = words_of(page.widget().upcast_ref());
            assert!(words.contains(want), "{view}: {words}");
            window.destroy();
        }
    }
}
