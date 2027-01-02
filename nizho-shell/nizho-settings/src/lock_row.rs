//! The "Lock screen" row on the Appearance page: the desktop's picture, or one of your own.
//! /usr/libexec/nizho-wallpaper keeps the choice; this only shows it and asks for changes.

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

const TILE: (i32, i32) = (176, 99);
/// The kinds of picture that can be chosen, for the desktop and for the lock screen, which follows it.
pub const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const NOTE: &str = "The login screen keeps its own picture.";
const FAILED: &str = "Couldn't change this.";
/// As in nizho-lockscreen-patch.py.
const CSS: &str = "
    .lock-dim { background: rgba(0, 0, 0, 0.45); border-radius: 6px; }
    .lock-time { color: #ffffff; font-size: 17px; font-weight: 300; }
    .lock-date { color: #ffffff; font-size: 6px; }
    .lock-row .wp-tile.chosen .wp-frame { border-color: @window_fg_color; }
    .lock-row .wp-tile.chosen .caption { font-weight: 700; }
";

/// What the lock screen shows: the desktop's picture or its own, and what the desktop shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub own: Option<String>,
    pub desktop: String,
}

/// The two lines of "nizho-wallpaper lock status".
pub fn read_status(out: &str) -> Option<Shown> {
    let mut lines = out.lines();
    let (lock, desktop) = (lines.next()?.trim(), lines.next()?.trim());
    if lock.is_empty() || desktop.is_empty() {
        return None;
    }
    Some(Shown { own: (lock != "desktop").then(|| lock.to_string()), desktop: desktop.to_string() })
}

/// The Ribbon's still picture for an hour of the day, for the small preview only.
pub fn ribbon_at(hour: i32) -> &'static str {
    match hour {
        5..=6 => "Sunrise",
        7..=10 => "Morning",
        11..=14 => "Day",
        15..=16 => "Afternoon",
        17..=18 => "Evening",
        _ => "Night",
    }
}

/// The file to show for a picture as nizho-wallpaper names it: "ribbon", "emerald", a file:// address or a path.
fn file_of(picture: &str, wallpapers: &std::path::Path, hour: i32) -> Option<String> {
    let path = if picture == super::RIBBON {
        wallpapers.join(format!("Nizho-Ribbon-{}", ribbon_at(hour)))
    } else if picture == super::EMERALD {
        wallpapers.join(super::EMERALD_PICTURE)
    } else if picture.starts_with("file://") {
        gtk4::gio::File::for_uri(picture).path()?
    } else if picture.starts_with('/') {
        picture.into()
    } else {
        return None;
    };
    if !path.is_dir() {
        return Some(path.to_string_lossy().into_owned());
    }
    // A wallpaper folder: its largest picture comes last by name.
    let mut files: Vec<_> = std::fs::read_dir(path.join("contents/images")).ok()?.flatten().map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jpg" || e == "png" || e == "webp"))
        .collect();
    files.sort();
    files.pop().map(|p| p.to_string_lossy().into_owned())
}

struct Tile {
    button: gtk4::Button,
    picture: gtk4::Picture,
    clock: gtk4::Box,
    plus: gtk4::Image,
    name: gtk4::Label,
}

fn tile() -> Tile {
    let picture = gtk4::Picture::new();
    picture.set_content_fit(gtk4::ContentFit::Cover);
    picture.set_can_shrink(true);
    picture.set_size_request(TILE.0, TILE.1);
    let base = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    base.add_css_class("wp-pic");
    base.set_overflow(gtk4::Overflow::Hidden);
    base.set_size_request(TILE.0, TILE.1);
    base.append(&picture);

    let now = glib::DateTime::now_local().ok();
    let text = |format: &str, class: &str| {
        let l = gtk4::Label::new(now.as_ref().and_then(|n| n.format(format).ok()).as_deref());
        l.add_css_class(class);
        l.set_xalign(0.0);
        l
    };
    let clock = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    clock.add_css_class("lock-dim");
    let words = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    words.set_margin_start(15);
    words.set_margin_top(20);
    words.append(&text("%H:%M", "lock-time"));
    words.append(&text("%A, %-d %B", "lock-date"));
    clock.append(&words);

    let plus = gtk4::Image::from_icon_name("nizho-plus-symbolic");
    plus.set_pixel_size(20);
    let over = gtk4::Overlay::builder().child(&base).build();
    over.add_overlay(&clock);
    over.add_overlay(&plus);
    let frame = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    frame.add_css_class("wp-frame");
    frame.set_halign(gtk4::Align::Center);
    frame.append(&adw::Clamp::builder().maximum_size(TILE.0).tightening_threshold(TILE.0).child(&over).build());
    let name = gtk4::Label::new(None);
    name.add_css_class("caption");
    name.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    name.set_max_width_chars(22);
    let col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    col.append(&frame);
    col.append(&name);
    let button = gtk4::Button::builder().child(&col).valign(gtk4::Align::Center).build();
    button.add_css_class("flat");
    button.add_css_class("wp-tile");
    Tile { button, picture, clock, plus, name }
}

impl Tile {
    fn show(&self, name: &str, file: Option<String>, chosen: bool) {
        self.name.set_label(name);
        self.button.update_property(&[gtk4::accessible::Property::Label(name)]);
        self.button.update_state(&[gtk4::accessible::State::Selected(Some(chosen))]);
        if chosen { self.button.add_css_class("chosen") } else { self.button.remove_css_class("chosen") }
        self.picture.set_paintable(None::<&gtk4::gdk::Paintable>);
        self.clock.set_visible(file.is_some());
        self.plus.set_visible(file.is_none());
        let Some(file) = file else { return };
        let picture = self.picture.clone();
        glib::spawn_future_local(async move {
            let width = TILE.0 * picture.scale_factor();
            let small = gtk4::gio::spawn_blocking(move || super::small_picture(&file, width)).await.ok().flatten();
            if let Some((w, h, stride, alpha, bytes)) = small {
                let format = if alpha { gtk4::gdk::MemoryFormat::R8g8b8a8 } else { gtk4::gdk::MemoryFormat::R8g8b8 };
                picture.set_paintable(Some(&gtk4::gdk::MemoryTexture::new(w, h, format, &glib::Bytes::from_owned(bytes), stride as usize)));
            }
        });
    }
}

/// The row. `desktop` names the picture just set on this page, as nizho-wallpaper takes it;
/// `wallpaper` is the row whose subtitle changes with it.
pub fn row(window: &adw::ApplicationWindow, wallpaper: &adw::ActionRow, desktop: impl Fn() -> String + 'static) -> adw::PreferencesRow {
    let css = gtk4::CssProvider::new();
    css.load_from_data(CSS);
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(&display, &css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    let title = gtk4::Label::builder().label("Lock screen").xalign(0.0).build();
    title.add_css_class("title");
    let note = gtk4::Label::builder().label(NOTE).xalign(0.0).wrap(true).natural_wrap_mode(gtk4::NaturalWrapMode::None).max_width_chars(34).build();
    note.add_css_class("subtitle");
    let words = gtk4::Box::builder().orientation(gtk4::Orientation::Vertical).spacing(4).hexpand(true).valign(gtk4::Align::Start).margin_top(6).build();
    words.append(&title);
    words.append(&note);
    let icon = gtk4::Image::builder().icon_name("nizho-lock-simple-symbolic").valign(gtk4::Align::Start).margin_top(7).build();
    let left = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    left.append(&icon);
    left.append(&words);

    let (same, own) = (Rc::new(tile()), Rc::new(tile()));
    let tiles = gtk4::Box::builder().spacing(8).halign(gtk4::Align::End).build();
    tiles.append(&same.button);
    tiles.append(&own.button);
    // Beside the words where there is room, below them in a narrow window.
    let flow = gtk4::FlowBox::builder().selection_mode(gtk4::SelectionMode::None).min_children_per_line(1).max_children_per_line(2)
        .column_spacing(12).row_spacing(8).margin_top(10).margin_bottom(10).margin_start(9).margin_end(1).build();
    flow.append(&left);
    flow.append(&tiles);
    for i in 0..2 {
        if let Some(child) = flow.child_at_index(i) { child.set_focusable(false); }
    }
    let row = adw::PreferencesRow::builder().title("Lock screen").activatable(false).focusable(false).child(&flow).build();
    row.add_css_class("lock-row");

    let last: Rc<RefCell<Option<Shown>>> = Rc::default();
    let refresh: Rc<dyn Fn(Option<Vec<String>>)> = {
        let (same, own, note, row) = (same.clone(), own.clone(), note.clone(), row.downgrade());
        Rc::new(move |change: Option<Vec<String>>| {
            let (same, own, note, row, last) = (same.clone(), own.clone(), note.clone(), row.clone(), last.clone());
            glib::spawn_future_local(async move {
                let (done, shown) = gtk4::gio::spawn_blocking(move || {
                    let done = change.is_none_or(|c| super::nizho_wallpaper(&c.iter().map(String::as_str).collect::<Vec<_>>()).is_some());
                    (done, super::nizho_wallpaper(&["lock", "status"]).as_deref().and_then(read_status))
                }).await.unwrap_or((false, None));
                note.set_label(if done { NOTE } else { FAILED });
                let Some(row) = row.upgrade() else { return };
                row.set_visible(shown.is_some() || !done);
                let Some(shown) = shown else { return };
                if last.replace(Some(shown.clone())).as_ref() == Some(&shown) {
                    return;
                }
                let dir = std::env::var("NIZHO_WALLPAPERS").unwrap_or_else(|_| "/usr/share/wallpapers".into());
                let hour = glib::DateTime::now_local().map_or(12, |n| n.hour());
                let file = |p: &str| file_of(p, std::path::Path::new(&dir), hour);
                same.show("Same as the desktop", file(&shown.desktop), shown.own.is_none());
                match &shown.own {
                    None => own.show("Your own picture…", None, false),
                    Some(p) if p == "other" => own.show("Set in System Settings", None, true),
                    Some(p) => own.show("Your own picture…", file(p), true),
                }
            });
        })
    };
    refresh(None);

    let desktop = Rc::new(desktop);
    {
        let (refresh, desktop) = (refresh.clone(), desktop.clone());
        same.button.connect_clicked(move |_| refresh(Some(vec!["lock".into(), "desktop".into(), desktop()])));
    }
    {
        let refresh = refresh.clone();
        wallpaper.connect_subtitle_notify(move |_| refresh(Some(vec!["lock".into(), "follow".into(), desktop()])));
    }
    let window = window.downgrade();
    own.button.connect_clicked(move |_| {
        let dialog = gtk4::FileDialog::builder().title("Choose a picture for the lock screen").build();
        let filter = gtk4::FileFilter::new();
        filter.set_name(Some("Pictures"));
        for kind in PICTURES {
            filter.add_mime_type(kind);
        }
        let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        let refresh = refresh.clone();
        dialog.open(window.upgrade().as_ref(), None::<&gtk4::gio::Cancellable>, move |picked| {
            // Only a file on this computer: the lock screen cannot fetch one from elsewhere.
            if let Some(uri) = picked.ok().filter(|f| f.path().is_some()).map(|f| f.uri()).filter(|u| u.starts_with("file:///")) {
                refresh(Some(vec!["lock".into(), "own".into(), uri.into()]));
            }
        });
    });
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_has_two_lines() {
        assert_eq!(read_status("desktop\nribbon\n"), Some(Shown { own: None, desktop: "ribbon".into() }));
        assert_eq!(read_status("file:///a%20b.png\nfile:///c.png\n"), Some(Shown { own: Some("file:///a%20b.png".into()), desktop: "file:///c.png".into() }));
        for bad in ["", "desktop\n", "\nribbon\n"] {
            assert_eq!(read_status(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn every_hour_has_a_ribbon() {
        let day: Vec<_> = (0..24).map(ribbon_at).collect();
        assert_eq!((day[0], day[6], day[8], day[12], day[16], day[18], day[23]),
                   ("Night", "Sunrise", "Morning", "Day", "Afternoon", "Evening", "Night"));
    }

    #[test]
    fn a_picture_becomes_its_file() {
        let dir = std::env::temp_dir().join(format!("nizho-lock-row-{}", std::process::id()));
        let images = dir.join("Nizho-Ribbon-Day/contents/images");
        std::fs::create_dir_all(&images).unwrap();
        std::fs::write(images.join("3840x2160.jpg"), "").unwrap();
        let day = file_of("ribbon", &dir, 12);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(file_of("emerald", std::path::Path::new("/w"), 12).as_deref(), Some("/w/Nizho-Dark/contents/images/3840x2160.jpg"));
        assert_eq!(day.as_deref(), images.join("3840x2160.jpg").to_str());
        assert_eq!(file_of("file:///home/u/my%20picture.png", &dir, 12).as_deref(), Some("/home/u/my picture.png"));
        assert_eq!(file_of("other", &dir, 12), None);
    }
}
