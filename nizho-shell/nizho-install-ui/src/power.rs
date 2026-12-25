//! The "running on battery" line, and keeping it true while its page is on screen.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gio, glib, graphene};

use crate::backend::{self, Power};

/// How often the charger is read while a page that shows the line is on screen.
const EVERY: Duration = Duration::from_secs(2);

/// A line that is on screen only while the computer runs on battery.
pub struct PowerLine {
    /// What is shown or hidden as a whole: the line, or the box it shares.
    area: gtk4::Widget,
    line: gtk4::Widget,
    /// Other lines share the box, so it stays when this one goes.
    shared: bool,
    text: &'static str,
    on: Cell<bool>,
}

impl PowerLine {
    /// Hidden until `show(true)`.
    pub fn new(area: &impl IsA<gtk4::Widget>, line: &impl IsA<gtk4::Widget>, shared: bool, text: &'static str) -> Self {
        line.set_visible(false);
        area.set_visible(shared);
        Self { area: area.clone().upcast(), line: line.clone().upcast(), shared, text, on: Cell::new(false) }
    }

    /// Follows the real state. A screen reader is told once, when the line appears.
    pub fn show(&self, on: bool) {
        if self.on.replace(on) == on {
            return;
        }
        keep_place(below(&self.area), || {
            self.line.set_visible(on);
            self.area.set_visible(on || self.shared);
        });
        if on {
            announce(&self.area, self.text);
        }
    }
}

/// Tells a screen reader, without moving the focus.
pub fn announce(from: &impl IsA<gtk4::Widget>, text: &str) {
    if let Some(root) = from.root() {
        root.announce(text, gtk4::AccessibleAnnouncementPriority::Medium);
    }
}

/// Calls `show` with the battery and charger when `page` comes on screen and every few seconds after
/// that, until it leaves the screen.
pub fn follow(page: &gtk4::Box, show: impl Fn(&Power) + 'static) {
    let show = Rc::new(show);
    let job: Rc<RefCell<Option<glib::JoinHandle<()>>>> = Rc::default();
    let running = job.clone();
    page.connect_map(move |_| {
        show(&backend::power());
        let show = show.clone();
        let next = glib::spawn_future_local(async move {
            loop {
                glib::timeout_future(EVERY).await;
                // Off the main thread: some firmware is slow to answer about the battery.
                if let Ok(p) = gio::spawn_blocking(backend::power).await {
                    show(&p);
                }
            }
        });
        if let Some(old) = running.replace(Some(next)) {
            old.abort();
        }
    });
    page.connect_unmap(move |_| {
        if let Some(j) = job.take() {
            j.abort();
        }
    });
}

/// The next thing on screen after `w`, in the same box or list.
pub fn below(w: &impl IsA<gtk4::Widget>) -> Option<gtk4::Widget> {
    std::iter::successors(w.next_sibling(), |n| n.next_sibling()).find(|n| n.is_visible())
}

/// Makes a change just above `below`. When that is above what is on screen, the page scrolls by
/// the same amount before it is drawn, so the text being read stays where it is.
pub fn keep_place(below: Option<gtk4::Widget>, change: impl FnOnce()) {
    let page = below.and_then(|b| {
        let scroll = b.ancestor(gtk4::ScrolledWindow::static_type()).and_downcast::<gtk4::ScrolledWindow>()?;
        let y = b.compute_point(&scroll, &graphene::Point::zero())?.y();
        (scroll.vadjustment().value() > 0.0 && y <= 0.0).then_some((scroll.vadjustment(), scroll.child()?))
    });
    let Some((adj, page)) = page else { return change() };
    let content = page.first_child().unwrap_or(page.clone());
    let height = || content.measure(gtk4::Orientation::Vertical, page.width()).0;
    let before = height();
    change();
    let grew = f64::from(height() - before);
    adj.set_upper(adj.upper() + grew);
    adj.set_value(adj.value() + grew);
}
