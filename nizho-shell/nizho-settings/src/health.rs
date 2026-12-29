//! General, Health: the health service's last sample, read only; and the four
//! version lines that move to Updates. An estimate is always called one.

use crate::columns::Place;
use crate::parts;
use crate::split;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::Orientation;
use nizho_dashboard::checks::{ago, clock_text, now_secs};
use nizho_dashboard::health::{fmt_pct, fmt_temp, prediction_text};
use nizho_dashboard::state::{ReliabilityState, StateUpdate};
use nizho_update::status::{previous_words, read_failed, Deployment, Failed, UpdateStatus};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::SystemTime;

pub trait Backend: Send + Sync {
    /// Sends the services' answers until the receiver is dropped.
    fn watch(&self, to: mpsc::Sender<StateUpdate>);
}

pub struct System;

impl Backend for System {
    fn watch(&self, to: mpsc::Sender<StateUpdate>) {
        nizho_dashboard::dbus::start_worker(to);
    }
}

// ── what is shown, worked out without any widget ────────────────────────────

#[derive(Debug, PartialEq)]
pub struct Model {
    pub icon: &'static str,
    pub warn: bool,
    pub title: &'static str,
    pub sub: String,
    /// (name, value); empty while there is no sample.
    pub measured: Vec<(&'static str, String)>,
    pub estimate: Option<String>,
    pub note: String,
}

const WHERE: &str = "Measured on this computer. Nizho doesn't send it anywhere.";

/// `state` is None before the first answer.
pub fn model(state: Option<&ReliabilityState>, now: u64) -> Model {
    let empty = |title, sub: &str| Model {
        icon: "warning-circle", warn: false, title, sub: sub.into(), measured: Vec::new(), estimate: None, note: WHERE.into(),
    };
    let Some(r) = state else { return empty("Checking system health…", "Asking the health service.") };
    if !r.available {
        return empty("System health unavailable", "The health service could not be read, or its last sample is out of date.");
    }
    let predicted = r.prediction.is_some();
    let (title, icon, warn) = match r.health.as_str() {
        "OK" => ("Monitored checks look normal", "check", false),
        "WARN" => ("Attention may be needed", "warning-circle", true),
        "CRIT" => ("Critical: action recommended", "warning-circle", true),
        _ => ("Health not reported", "warning-circle", false),
    };
    let sampled = (r.sampled_at > 0 && r.sampled_at <= now).then(|| format!("Sampled {}.", ago(now - r.sampled_at)));
    let temperature = if r.temp_max.is_finite() && r.temp_max >= 0.0 { fmt_temp(r.temp_max) } else { "No sensor reading".into() };
    Model {
        icon,
        warn,
        title,
        // Under a warning, what the service found; otherwise only when it looked, so that
        // the title is not said again in other words.
        sub: if warn { r.summary.clone() } else { sampled.clone().unwrap_or_else(|| "Sample time not reported.".into()) },
        measured: vec![("Processor", fmt_pct(r.cpu_util)), ("Memory", fmt_pct(r.mem_pct)), ("Temperature", temperature),
                       ("Predicted instability", if predicted { "Possible" } else { "None estimated" }.into())],
        estimate: r.prediction.as_ref().map(|(summary, _)| prediction_text(summary)),
        note: match sampled.filter(|_| warn) {
            Some(sampled) => format!("{WHERE} {sampled}"),
            None => WHERE.into(),
        },
    }
}

/// Installed version, downloaded update, restart needed, previous version.
pub fn versions(status: Option<&UpdateStatus>, failed: Option<&Failed>) -> [(&'static str, String); 4] {
    const NAMES: [&str; 4] = ["Installed version", "Downloaded update", "Restart needed", "Previous version"];
    let Some(u) = status else { return NAMES.map(|n| (n, "Not read".into())) };
    let ver = |d: &Deployment| d.version.clone().or_else(|| d.image.clone()).unwrap_or_else(|| "Unknown".into());
    let values = [
        ver(&u.installed),
        match &u.staged {
            Some(d) if d.download_only => format!("{} (downloaded, not yet applied)", ver(d)),
            Some(d) => ver(d),
            None => "None".into(),
        },
        if u.restart_needed { "Yes" } else { "No" }.into(),
        previous_words(u, failed).into(),
    ];
    std::array::from_fn(|i| (NAMES[i], values[i].clone()))
}

/// The version lines and when they were read, for the Updates page.
pub fn version_section(read: &Result<(UpdateStatus, SystemTime), String>) -> gtk4::Box {
    let column = gtk4::Box::new(Orientation::Vertical, 12);
    let facts = versions(read.as_ref().ok().map(|r| &r.0), read_failed().as_ref()).iter().map(|(k, v)| parts::fact(k, v)).collect();
    column.append(&parts::section("Versions", facts));
    match read {
        Ok((_, at)) => {
            let time = at.duration_since(std::time::UNIX_EPOCH).ok()
                .and_then(|d| glib::DateTime::from_unix_local(d.as_secs() as i64).ok());
            let stamp = time.map(|t| format!("Status as of {}, refreshed every hour. ", clock_text(&t))).unwrap_or_default();
            column.append(&parts::paragraph(&format!("{stamp}It shows what is installed on this computer; it does not check the internet."), "t-small"));
        }
        Err(e) => column.append(&parts::paragraph(&format!("Couldn't read the update status ({e}). Open Updates to check."), "t-warn")),
    }
    column.append(&parts::paragraph("Switching back to the previous version changes the system only. Files and settings in your home folder stay as they are now; older copies of personal files are not restored. If you changed your sign-in password after the update, the old one is valid again.", "t-small"));
    column
}

// ── the page ────────────────────────────────────────────────────────────────

struct Inner {
    backend: Arc<dyn Backend>,
    root: gtk4::Box,
    /// The part that is rebuilt; the header and its back button stay.
    body: gtk4::Box,
    arrow: gtk4::Button,
    state: RefCell<Option<ReliabilityState>>,
    shown_as: RefCell<Option<Model>>,
    shown: Cell<u32>,
    back: RefCell<Box<dyn Fn()>>,
}

#[derive(Clone)]
pub struct Health {
    inner: Rc<Inner>,
}

impl Health {
    /// `after`: sections that stand after the readings.
    pub fn new(backend: Arc<dyn Backend>, after: Vec<(gtk4::Widget, Place)>) -> Health {
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        let body = gtk4::Box::new(Orientation::Vertical, 22);
        let back = parts::icon_button("caret-left", "Back to General");
        let kept = back.clone();
        let view = split::sub_page("Health", &back, &std::iter::once((body.clone().upcast(), Place::First)).chain(after).collect::<Vec<_>>());
        view.set_vexpand(true);
        root.append(&view);
        let page = Health {
            inner: Rc::new(Inner {
                backend, root, body, arrow: kept,
                state: RefCell::new(None),
                shown_as: RefCell::new(None),
                shown: Cell::new(0),
                back: RefCell::new(Box::new(|| {})),
            }),
        };
        let weak = Rc::downgrade(&page.inner);
        back.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                (inner.back.borrow())();
            }
        });
        page.render();
        let weak = Rc::downgrade(&page.inner);
        page.inner.root.connect_map(move |_| {
            if let Some(inner) = weak.upgrade() {
                Health { inner }.listen();
            }
        });
        page
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.inner.root
    }

    /// Says where the back button leads.
    /// Presses the back arrow, as a person would.
    #[cfg(test)]
    pub fn go_back(&self) {
        self.inner.arrow.emit_clicked();
    }

    pub fn leads_back_to(&self, page: &str) {
        let words = format!("Back to {page}");
        self.inner.arrow.set_tooltip_text(Some(&words));
        self.inner.arrow.update_property(&[gtk4::accessible::Property::Label(&words)]);
    }

    /// Where the back button goes.
    pub fn on_back(&self, call: impl Fn() + 'static) {
        *self.inner.back.borrow_mut() = Box::new(call);
    }

    fn listen(&self) {
        let (to, from) = mpsc::channel();
        self.inner.backend.watch(to);
        let shown = self.inner.shown.get() + 1;
        self.inner.shown.set(shown);
        let weak = Rc::downgrade(&self.inner);
        glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
            // Returning drops the receiver, which ends the service's worker.
            let Some(inner) = weak.upgrade() else { return glib::ControlFlow::Break };
            if inner.shown.get() != shown || !inner.root.is_mapped() {
                return glib::ControlFlow::Break;
            }
            while let Ok(update) = from.try_recv() {
                if let StateUpdate::Full(state) = update {
                    inner.state.replace(Some(state.reliability.clone()));
                }
            }
            Health { inner }.render();
            glib::ControlFlow::Continue
        });
    }

    pub fn render(&self) {
        let inner = &self.inner;
        let model = model(inner.state.borrow().as_ref(), now_secs());
        if inner.shown_as.borrow().as_ref() == Some(&model) {
            return;
        }
        while let Some(child) = inner.body.first_child() {
            inner.body.remove(&child);
        }
        let head = parts::name_header(model.icon, model.title, &model.sub, if model.warn { "ic-warn" } else { "ic-hi" });
        inner.body.append(&head);
        if !model.measured.is_empty() {
            let facts = model.measured.iter().map(|(k, v)| parts::fact(k, v)).collect();
            inner.body.append(&parts::section("Now", facts));
        }
        if let Some(estimate) = &model.estimate {
            inner.body.append(&parts::paragraph(estimate, "t-text"));
        }
        inner.body.append(&parts::paragraph(&model.note, "t-small"));
        inner.shown_as.replace(Some(model));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ReliabilityState {
        ReliabilityState { available: true, health: "OK".into(), summary: "System healthy".into(), cpu_util: 7.0, mem_pct: 41.0, temp_max: -1.0, prediction: None, sampled_at: 100 }
    }

    #[test]
    fn nothing_is_called_normal_without_a_fresh_sample() {
        for state in [None, Some(ReliabilityState::default())] {
            let m = model(state.as_ref(), 200);
            assert!(m.measured.is_empty());
            assert!(!format!("{m:?}").contains("normal"), "{m:?}");
            assert_ne!(m.icon, "check");
        }
        let odd = ReliabilityState { health: "??".into(), ..sample() };
        assert_eq!(model(Some(&odd), 200).title, "Health not reported");
    }

    #[test]
    fn an_estimate_is_called_one_and_a_missing_sensor_is_said() {
        let m = model(Some(&ReliabilityState { prediction: Some(("memory pressure".into(), 0.9)), ..sample() }), 130);
        assert_eq!(m.estimate.as_deref(), Some("Estimated: possible memory pressure."));
        assert_eq!(m.sub, "Sampled 30 s ago.");
        assert_eq!(m.measured[2], ("Temperature", "No sensor reading".to_string()));
        // "Normal" is said once, and the service's own "System healthy" not at all.
        let ok = model(Some(&sample()), 130);
        assert!(!format!("{ok:?}").contains("healthy") && !ok.sub.contains("ormal") && !ok.note.contains("Sampled"), "{ok:?}");
        let warn = model(Some(&ReliabilityState { health: "WARN".into(), summary: "Disk is nearly full".into(), ..sample() }), 130);
        assert_eq!(warn.sub, "Disk is nearly full");
        assert!(warn.note.ends_with("Sampled 30 s ago."));
        assert!(!format!("{m:?}").contains('%') || m.measured[0].1 == "7%");
    }

    #[test]
    fn unread_versions_are_not_shown_as_none() {
        assert_eq!(versions(None, None).map(|v| v.1), ["Not read", "Not read", "Not read", "Not read"].map(String::from));
        let d = Deployment { version: Some("1.0".into()), image: None, download_only: false };
        let u = UpdateStatus { installed: d.clone(), staged: None, restart_needed: false, rollback_available: true, rollback_queued: false, read_only: false, available: None, next_digest: None, previous_digest: Some("sha256:1".into()), newest_built: None, running_digest: None, running_built: None, previous_built: None, waiting_built: None, older: None };
        assert_eq!(versions(Some(&u), None).map(|v| v.1), ["1.0", "None", "No", "Available"].map(String::from));
        let failed = Failed { digest: "sha256:1".into(), built: None, version: None, check_failed: false };
        assert_eq!(versions(Some(&u), Some(&failed))[3].1, "Available, but it did not finish starting");
    }
}
