use adw::prelude::*;
use gtk4::prelude::*;
use libadwaita as adw;

mod operation;
use operation::Operation;

const APP_ID: &str = "org.nizho.update";

fn main() {
    let app = adw::Application::builder().application_id(APP_ID).build();
    nizho_shell_common::app::activate_once(&app, build_ui);
    std::process::exit(app.run().value());
}

const CSS: &str = "
.up-row { padding: 13px 2px; border-top: 1px solid alpha(@window_fg_color, 0.12); }
.up-rows { border-bottom: 1px solid alpha(@window_fg_color, 0.12); }
.up-key { font-size: 15px; font-weight: 600; }
.up-val { font-size: 14px; color: alpha(@window_fg_color, 0.75); }
.up-h { font-size: 17px; font-weight: 600; }
.up-note { font-size: 13px; color: alpha(@window_fg_color, 0.75); }
.up-warn { font-size: 14px; padding: 12px 14px; border-radius: 10px; border: 1px solid alpha(@warning_color, 0.6); }
button.up-quiet { border-radius: 999px; padding: 8px 18px; }
textview.up-log { font-size: 12px; }
";

fn build_ui(app: &adw::Application) {
    // Follow the desktop look (Light/Dark) instead of forcing dark.
    nizho_shell_common::theme::follow_look();
    let css = gtk4::CssProvider::new();
    css.load_from_data(CSS);
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("display"),
        &css,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Updates")
        .default_width(620)
        .default_height(640)
        .build();

    let label = |t: &str, c: &str| {
        let l = gtk4::Label::new(Some(t));
        l.add_css_class(c);
        l.set_xalign(0.0);
        l.set_wrap(true);
        l
    };

    let col = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    col.set_margin_top(28);
    col.set_margin_bottom(28);
    col.set_margin_start(32);
    col.set_margin_end(32);
    col.append(&label("Updates", "nizho-title"));
    let sub = label(
        "A new version is prepared next to the one you're using and only takes over when you \
         restart. The version you have now is kept, so you can go back\u{a0}to\u{a0}it.",
        "nizho-sub",
    );
    sub.set_margin_top(8);
    col.append(&sub);

    // Shown only after an update did not start properly (nizho-upgrade's record).
    let failed_box = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    failed_box.set_margin_top(16);
    failed_box.set_visible(false);
    let failed_text = label("", "up-warn");
    failed_box.append(&failed_text);
    let retry_btn = gtk4::Button::with_label("Try that version again");
    retry_btn.add_css_class("up-quiet");
    retry_btn.set_halign(gtk4::Align::Start);
    failed_box.append(&retry_btn);
    col.append(&failed_box);

    // Shown only while nizho-image-ref-check.service has left a warning in /run.
    let ref_warning = label("", "up-warn");
    ref_warning.set_margin_top(16);
    ref_warning.set_selectable(true);
    ref_warning.set_visible(false);
    col.append(&ref_warning);

    // status rows
    let rows = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    rows.add_css_class("up-rows");
    rows.set_margin_top(24);
    let mut vals = Vec::new();
    for k in ["Installed version", "Downloaded update", "Restart needed", "Previous version"] {
        let r = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        r.add_css_class("up-row");
        let key = label(k, "up-key");
        key.set_hexpand(true);
        let v = gtk4::Label::new(Some("Checking…"));
        v.add_css_class("up-val");
        v.set_wrap(true);
        v.set_xalign(1.0);
        r.append(&key);
        r.append(&v);
        rows.append(&r);
        vals.push(v);
    }
    col.append(&rows);

    // update actions
    let check_btn = gtk4::Button::with_label("Check for updates");
    check_btn.add_css_class("suggested-action");
    check_btn.add_css_class("up-quiet");
    let update_btn = gtk4::Button::with_label("Download update");
    update_btn.add_css_class("up-quiet");
    let restart_btn = gtk4::Button::with_label("Restart now");
    restart_btn.add_css_class("up-quiet");
    restart_btn.set_visible(false);
    let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    actions.set_margin_top(20);
    actions.append(&check_btn);
    actions.append(&update_btn);
    actions.append(&restart_btn);
    col.append(&actions);
    // Two short sentences, each its own label, so a narrow window breaks between them and never
    // leaves a few words of the first one alone at the end of a line.
    let act_note = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    act_note.set_margin_top(10);
    act_note.append(&label("Checking, downloading and going back ask for an administrator's password.", "up-note"));
    act_note.append(&label("Nothing restarts until you choose to.", "up-note"));
    col.append(&act_note);

    // What is happening, how it ended, and the tool's own words for those who want them. It sits under
    // the buttons that were pressed, so it is on screen.
    let progress = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    progress.set_visible(false);
    // The "status" role makes a screen reader read it when it changes.
    let status = gtk4::Label::builder().accessible_role(gtk4::AccessibleRole::Status).xalign(0.0).wrap(true).build();
    status.add_css_class("up-val");
    status.set_margin_top(20);
    status.set_selectable(true);
    progress.append(&status);
    let bar = gtk4::ProgressBar::new();
    bar.set_margin_top(10);
    bar.set_visible(false);
    bar.update_property(&[gtk4::accessible::Property::Label("Working")]);
    progress.append(&bar);
    let line = label("", "up-note");
    line.set_margin_top(6);
    line.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    line.set_wrap(false);
    line.set_visible(false);
    progress.append(&line);
    let log = gtk4::TextView::new();
    log.set_editable(false);
    log.set_cursor_visible(false);
    log.set_monospace(true);
    log.set_accepts_tab(false);
    log.set_wrap_mode(gtk4::WrapMode::WordChar);
    log.add_css_class("up-log");
    log.update_property(&[gtk4::accessible::Property::Label("Details")]);
    let details = gtk4::Expander::new(Some("Details"));
    details.set_margin_top(10);
    details.set_visible(false);
    details.set_child(Some(&gtk4::ScrolledWindow::builder().child(&log).height_request(160)
        .hscrollbar_policy(gtk4::PolicyType::Never).build()));
    progress.append(&details);
    col.append(&progress);

    // going back
    let back_h = label("Go back to the previous version", "up-h");
    back_h.set_margin_top(32);
    col.append(&back_h);
    let back_note = label(
        "Use this if something stopped working after an update. It changes the system only: files \
         and settings in your home folder stay as they are now, and older copies of personal files \
         are not restored. Any downloaded update is discarded.",
        "up-note",
    );
    back_note.set_margin_top(8);
    col.append(&back_note);
    let rb_btn = gtk4::Button::with_label("Use the previous version after restart");
    rb_btn.add_css_class("up-quiet");
    rb_btn.set_halign(gtk4::Align::Start);
    rb_btn.set_margin_top(14);
    rb_btn.set_sensitive(false);
    col.append(&rb_btn);

    let scroll = gtk4::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&adw::Clamp::builder().maximum_size(640).child(&col).build())
        .build();
    let toolbar = adw::ToolbarView::new();
    let hb = adw::HeaderBar::new();
    hb.set_show_title(false);
    toolbar.add_top_bar(&hb);
    toolbar.set_content(Some(&scroll));
    window.set_content(Some(&toolbar));

    // A change the helper reported that the published status does not show yet; true once given up on.
    let unconfirmed: Unconfirmed = Default::default();
    let refresh: std::rc::Rc<dyn Fn()> = {
        let unconfirmed = unconfirmed.clone();
        let (vals, restart_btn, rb_btn) = (vals.clone(), restart_btn.clone(), rb_btn.clone());
        let ref_warning = ref_warning.clone();
        let (failed_box, failed_text) = (failed_box.clone(), failed_text.clone());
        std::rc::Rc::new(move || {
            let failed = nizho_update::status::read_failed();
            failed_box.set_visible(failed.is_some());
            if let Some(f) = failed {
                failed_text.set_label(&failed_sentence(&f));
            }
            let (vals, restart_btn, rb_btn) = (vals.clone(), restart_btn.clone(), rb_btn.clone());
            let unconfirmed = unconfirmed.clone();
            let warning = nizho_update::status::read_image_ref_warning();
            ref_warning.set_visible(warning.is_some());
            ref_warning.set_label(warning.as_deref().unwrap_or(""));
            gtk4::glib::spawn_future_local(async move {
                let res = gtk4::gio::spawn_blocking(read_status).await.unwrap_or_else(|_| Err("status reader crashed".into()));
                show_status(res, &vals, &restart_btn, &rb_btn, &unconfirmed);
            });
        })
    };
    refresh();
    // Also observe background updates and expire stale publications while open.
    let periodic_refresh = refresh.clone();
    let weak_window = window.downgrade();
    gtk4::glib::timeout_add_local(std::time::Duration::from_secs(5), move || {
        if weak_window.upgrade().is_none() { return gtk4::glib::ControlFlow::Break; }
        periodic_refresh();
        gtk4::glib::ControlFlow::Continue
    });

    let ui = Ui {
        // Insensitive while something runs, so nothing is started twice.
        controls: vec![actions.clone().upcast(), rb_btn.clone().upcast(), retry_btn.clone().upcast()],
        column: col.clone(),
        progress,
        status,
        bar,
        line,
        details,
        log,
        unconfirmed,
    };
    let busy = std::rc::Rc::new(std::cell::Cell::new(false));
    for (button, operation, below) in [
        (check_btn, Operation::Check, actions.clone().upcast::<gtk4::Widget>()),
        (update_btn, Operation::Upgrade, actions.clone().upcast()),
        (retry_btn, Operation::Retry, failed_box.clone().upcast()),
        (rb_btn.clone(), Operation::Rollback, rb_btn.clone().upcast()),
    ] {
        let (ui, refresh, busy) = (ui.clone(), refresh.clone(), busy.clone());
        button.connect_clicked(move |_| {
            if !busy.get() {
                ui.column.reorder_child_after(&ui.progress, Some(&below));
            }
            run(operation, &ui, &busy, refresh.clone());
        });
    }
    restart_btn.connect_clicked(|_| {
        let _ = std::process::Command::new("systemctl").arg("reboot").spawn();
    });

    window.present();
    nizho_shell_common::theme::preview_shot(&window);
    nizho_shell_common::theme::layout_probe(&window);
}

/// Published by nizho-bootc-status.service; reading needs no privileges.
fn read_status() -> Result<nizho_update::status::UpdateStatus, String> {
    nizho_update::status::read_published()
}

fn show_status(
    res: Result<nizho_update::status::UpdateStatus, String>,
    vals: &[gtk4::Label],
    restart_btn: &gtk4::Button,
    rb_btn: &gtk4::Button,
    unconfirmed: &Unconfirmed,
) {
    let ver = |d: &nizho_update::status::Deployment| {
        d.version.clone().or_else(|| d.image.clone()).unwrap_or_else(|| "Unknown".into())
    };
    match res {
        Ok(u) => {
            // Nizho's own version first; the image's version label is Fedora's base.
            vals[0].set_text(&format!("{} (Fedora base {})", current_version(), ver(&u.installed)));
            vals[1].set_text(&match &u.staged {
                Some(d) if d.download_only => format!("{} (downloaded, not yet applied)", ver(d)),
                Some(d) => format!("{} (ready)", ver(d)),
                None => "None".into(),
            });
            vals[2].set_text(if u.restart_needed { "Yes" } else { "No" });
            vals[3].set_text(if u.rollback_queued {
                "Selected for the next restart"
            } else if u.rollback_available {
                "Available"
            } else {
                "None on this computer yet"
            });
            restart_btn.set_visible(u.restart_needed);
            rb_btn.set_sensitive(u.rollback_available && !u.rollback_queued);
            // Never list "None" or "No" for something that has just been reported as done.
            if let Some((want, gave_up)) = unconfirmed.get() {
                if want.shown_by(u.restart_needed, u.rollback_queued) {
                    unconfirmed.set(None);
                } else {
                    let text = if gave_up { "Couldn't check" } else { "Checking…" };
                    let rows = match want { operation::Confirm::Staged => [1, 2], operation::Confirm::RollbackQueued => [2, 3] };
                    for row in rows { vals[row].set_text(text); }
                }
            }
        }
        Err(e) => {
            vals[0].set_text(&current_version());
            for v in &vals[1..] { v.set_text("Couldn't check"); }
            vals[1].set_tooltip_text(Some(&e));
            restart_btn.set_visible(false);
            rb_btn.set_sensitive(false);
        }
    }
}

fn current_version() -> String {
    let v = std::fs::read_to_string("/usr/lib/nizho-release").unwrap_or_default();
    let v = v.trim();
    if v.is_empty() {
        "Unknown".into()
    } else {
        v.into()
    }
}

/// Space an unprivileged user can still write on the filesystem holding `path` (statvfs f_bavail,
/// read through GIO). None when it cannot be read.
fn free_bytes(path: &str) -> Option<u64> {
    const FREE: &str = "filesystem::free";
    let info = gtk4::gio::File::for_path(path)
        .query_filesystem_info(FREE, gtk4::gio::Cancellable::NONE)
        .ok()?;
    info.has_attribute(FREE).then(|| info.attribute_uint64(FREE))
}

fn failed_sentence(failed: &nizho_update::status::Failed) -> String {
    let date = failed.built.as_deref()
        .and_then(|b| gtk4::glib::DateTime::from_iso8601(b, None).ok())
        .and_then(|d| d.format("%-d %B %Y").ok());
    let which = match (date, &failed.version) {
        (Some(date), _) => format!("The update built on {date}"),
        (None, Some(version)) => format!("Version {version}"),
        (None, None) => "The last update".into(),
    };
    format!("{which} did not start properly, so this computer went back to the version before it. \
             It will not be downloaded again unless you ask.")
}

type Unconfirmed = std::rc::Rc<std::cell::Cell<Option<(operation::Confirm, bool)>>>;

/// When the status was last published.
fn published_at() -> Option<std::time::SystemTime> {
    nizho_update::status::read_published_timed().ok().map(|(_, at)| at)
}

/// Wait until a newly published status shows the change. False if it did not come in time.
async fn confirmed(want: operation::Confirm, before: Option<std::time::SystemTime>) -> bool {
    let mut waited = 0;
    loop {
        let now = nizho_update::status::read_published_timed().ok();
        let again = now.as_ref().is_some_and(|(_, at)| Some(*at) != before);
        let shown = now.as_ref().is_some_and(|(s, _)| want.shown_by(s.restart_needed, s.rollback_queued));
        match operation::confirm_step(again, shown, waited) {
            operation::Step::Done => return true,
            operation::Step::GiveUp => return false,
            operation::Step::Wait => {}
        }
        gtk4::glib::timeout_future(std::time::Duration::from_secs(1)).await;
        waited += 1;
    }
}

/// The parts of the window that change while the helper runs.
#[derive(Clone)]
struct Ui {
    controls: Vec<gtk4::Widget>,
    column: gtk4::Box,
    progress: gtk4::Box,
    status: gtk4::Label,
    bar: gtk4::ProgressBar,
    line: gtk4::Label,
    details: gtk4::Expander,
    log: gtk4::TextView,
    unconfirmed: Unconfirmed,
}

impl Ui {
    fn say(&self, text: &str) {
        self.progress.set_visible(true);
        self.status.set_label(text);
    }

    fn set_busy(&self, on: bool) {
        for c in &self.controls { c.set_sensitive(!on); }
        self.bar.set_visible(on);
        self.line.set_visible(on);
    }
}

/// Run one operation through pkexec, showing its output as it comes. Nothing here runs as root: polkit
/// asks for the password and starts the helper.
fn run(operation: Operation, ui: &Ui, busy: &std::rc::Rc<std::cell::Cell<bool>>, refresh: std::rc::Rc<dyn Fn()>) {
    use gtk4::{gio, glib};
    if busy.get() {
        return;
    }
    // Before anything starts: a download onto a nearly full disk fails part way through.
    if let Some(refusal) = operation::space_refusal(operation, free_bytes(operation::SYSTEM_STORE)) {
        ui.say(&refusal);
        return;
    }
    let before = published_at();
    let argv = operation.argv();
    let os: Vec<&std::ffi::OsStr> = argv.iter().map(std::ffi::OsStr::new).collect();
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_MERGE;
    let child = match gio::Subprocess::newv(&os, flags) {
        Ok(child) => child,
        Err(error) => {
            ui.say(&format!("Could not start it: {}", error.message()));
            return;
        }
    };
    busy.set(true);
    ui.unconfirmed.set(None);
    ui.set_busy(true);
    ui.line.set_label("");
    ui.log.buffer().set_text("");
    ui.details.set_visible(false);
    ui.details.set_expanded(false);
    ui.say(operation.working());
    let pulse = {
        let bar = ui.bar.clone();
        let busy = busy.clone();
        move || {
            if !busy.get() { return glib::ControlFlow::Break; }
            bar.pulse();
            glib::ControlFlow::Continue
        }
    };
    glib::timeout_add_local(std::time::Duration::from_millis(120), pulse);
    let (ui, busy) = (ui.clone(), busy.clone());
    glib::spawn_future_local(async move {
        let mut output = String::new();
        if let Some(pipe) = child.stdout_pipe() {
            let reader = gio::DataInputStream::new(&pipe);
            while let Ok(Some(text)) = reader.read_line_utf8_future(glib::Priority::DEFAULT).await {
                ui.line.set_label(&text);
                output.push_str(&text);
                output.push('\n');
                let buffer = ui.log.buffer();
                buffer.insert(&mut buffer.end_iter(), &format!("{text}\n"));
            }
        }
        let waited = child.wait_future().await;
        let code = (waited.is_ok() && child.has_exited()).then(|| child.exit_status());
        let mut result = operation::outcome(operation, code, &output);
        // The status is published after the helper ends, so what was done is not in it yet.
        if let Some(want) = operation::to_confirm(operation, code, &output) {
            ui.unconfirmed.set(Some((want, false)));
            ui.say(operation::CONFIRMING);
            ui.line.set_visible(false);
            refresh();
            if !confirmed(want, before).await {
                ui.unconfirmed.set(Some((want, true)));
                result = operation::UNCONFIRMED;
            }
        }
        busy.set(false);
        ui.set_busy(false);
        ui.say(result);
        ui.details.set_visible(!output.is_empty());
        refresh();
    });
}

#[cfg(test)]
mod tests {
    use super::free_bytes;

    #[test]
    fn free_space_is_read_for_a_real_path_and_unknown_for_a_missing_one() {
        assert!(free_bytes("/").is_some());
        assert!(free_bytes("/nonexistent-nizho-update-test/path").is_none());
    }
}
