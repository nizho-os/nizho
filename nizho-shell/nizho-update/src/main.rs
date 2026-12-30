use adw::prelude::*;
use gtk4::prelude::*;
use libadwaita as adw;

mod operation;
use nizho_update::status::{Back, NextStep};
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
    css.load_from_data(&nizho_shell_common::theme::sizes_follow_font(CSS));
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("display"),
        &css,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Updates")
        .default_width(640)
        .default_height(696)
        // One size: a bigger window would only be empty. A small screen still makes it smaller.
        .resizable(false)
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

    // Shown only after an update did not finish starting (nizho-upgrade's record).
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

    // Shown when the version in use is not the one that starts next, and while a version the person went back
    // from is held back (status::back). One sentence and the one button that belongs to it.
    let back_box = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    back_box.set_margin_top(16);
    back_box.set_visible(false);
    let back_text = label("", "up-warn");
    back_box.append(&back_text);
    let back_btn = gtk4::Button::with_label("Keep this version");
    back_btn.add_css_class("up-quiet");
    back_btn.set_halign(gtk4::Align::Start);
    back_box.append(&back_btn);
    col.append(&back_box);
    // What that button asks for in the state shown.
    let back_op = std::rc::Rc::new(std::cell::Cell::new(Operation::Keep));

    // Shown only when nothing new came for a month, or nobody looked (status::stopped).
    let stopped_text = label("", "up-warn");
    stopped_text.set_margin_top(16);
    stopped_text.set_selectable(true);
    stopped_text.set_visible(false);
    col.append(&stopped_text);

    // Shown only while nizho-image-ref-check.service or nizho-update-trust.service has left a warning in /run.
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
    act_note.append(&label("Going back, and downloading a version that did not finish starting, ask for an administrator's password. Checking and other downloads don't.", "up-note"));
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
    col.insert_child_after(&progress, Some(&actions));

    // going back
    let back_h = label("Go back to the previous version", "up-h");
    back_h.set_margin_top(32);
    col.append(&back_h);
    let back_note = label(
        "Use this if something stopped working after an update. It changes the system and its \
         settings, not the files in your home folder. Older copies of personal files are not restored. \
         What you changed since the update is undone: the old sign-in password is valid again, and \
         Remote login or Phone linking can be on again. Any downloaded update is discarded.",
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

    // What is said about going back, from a status that was read. True when keeping the version in use is the
    // step to make strong: it was started from the start menu, and a restart would start the other one.
    type ShowBack = dyn Fn(&Result<nizho_update::status::UpdateStatus, String>, Option<&nizho_update::status::Failed>, Option<&nizho_update::status::Left>) -> bool;
    let show_back: std::rc::Rc<ShowBack> = {
        let (failed_box, failed_text, back_box, back_text, back_btn, back_op) =
            (failed_box.clone(), failed_text.clone(), back_box.clone(), back_text.clone(), back_btn.clone(), back_op.clone());
        let going_back = [back_h.clone().upcast::<gtk4::Widget>(), back_note.clone().upcast(), rb_btn.clone().upcast()];
        std::rc::Rc::new(move |res, failed, left| {
            // One thing at a time: which version starts next comes first, then a version that did not start.
            let back = res.as_ref().ok().and_then(|u| Some((u, nizho_update::status::back(u, left)?)));
            let starts_next = matches!(back, Some((_, Back::OtherStartsNext { .. })));
            failed_box.set_visible(failed.is_some() && !starts_next);
            let words = failed.map(|f| failed_sentence(f, res.as_ref().ok())).unwrap_or_default();
            if failed_text.label() != words {
                failed_text.set_label(&words);
            }
            let back = back.filter(|_| starts_next || failed.is_none());
            back_box.set_visible(back.is_some());
            // The part about going back is left out while the sentence above says it and its button could
            // not be used: after going back, and while the other version waits for the restart.
            let said_above = back.as_ref().is_some_and(|(u, _)| !nizho_update::status::can_go_back(u, left));
            for part in &going_back {
                part.set_visible(!said_above);
            }
            let keep_first = matches!(back, Some((_, Back::OtherStartsNext { chosen: false })));
            if let Some((u, back)) = back {
                let words = nizho_update::status::back_words(u, &back);
                if back_text.label() != words {
                    back_text.set_label(&words);
                }
                back_btn.set_visible(back.button().is_some());
                back_btn.set_label(back.button().unwrap_or_default());
                back_op.set(match back {
                    // Keeping the newer one is the helper's `again`: its `rollback` only ever leads to the earlier one.
                    Back::OtherStartsNext { .. } if u.running_is_newer()
                        || left.is_some_and(|l| u.running_digest.as_deref() == Some(l.digest.as_str())) => Operation::KeepLeft,
                    Back::OtherStartsNext { .. } => Operation::Keep,
                    Back::Held { .. } | Back::Skipped(_) => Operation::Again,
                });
            }
            keep_first
        })
    };
    // Once before the window is shown, so that it opens as it will stay. The file is small and in memory.
    if show_back(&read_status(), nizho_update::status::read_failed().as_ref(), nizho_update::status::read_left().as_ref()) {
        back_btn.add_css_class("suggested-action");
    }

    // A change the helper reported that the published status does not show yet; true once given up on.
    let unconfirmed: Unconfirmed = Default::default();
    // Set when a check made in this window said there is something newer.
    let found: std::rc::Rc<std::cell::Cell<bool>> = Default::default();
    let refresh: std::rc::Rc<dyn Fn()> = {
        let unconfirmed = unconfirmed.clone();
        let (check_btn, update_btn, found) = (check_btn.clone(), update_btn.clone(), found.clone());
        let (vals, restart_btn, rb_btn) = (vals.clone(), restart_btn.clone(), rb_btn.clone());
        let (ref_warning, stopped_text) = (ref_warning.clone(), stopped_text.clone());
        let (back_btn, show_back) = (back_btn.clone(), show_back.clone());
        let (progress, status_line, noted) = (progress.clone(), status.clone(), std::rc::Rc::new(std::cell::RefCell::new(String::new())));
        std::rc::Rc::new(move || {
            let (progress, status_line, noted) = (progress.clone(), status_line.clone(), noted.clone());
            let failed = nizho_update::status::read_failed();
            let left = nizho_update::status::read_left();
            let lost = nizho_update::status::read_lost();
            let (back_btn, show_back) = (back_btn.clone(), show_back.clone());
            let (vals, restart_btn, rb_btn) = (vals.clone(), restart_btn.clone(), rb_btn.clone());
            let unconfirmed = unconfirmed.clone();
            let (check_btn, update_btn, found) = (check_btn.clone(), update_btn.clone(), found.clone());
            let (strong_restart, stopped_text) = (restart_btn.clone(), stopped_text.clone());
            let warning = nizho_update::status::read_warnings();
            ref_warning.set_visible(warning.is_some());
            ref_warning.set_label(warning.as_deref().unwrap_or(""));
            gtk4::glib::spawn_future_local(async move {
                let res = gtk4::gio::spawn_blocking(read_status).await.unwrap_or_else(|_| Err("status reader crashed".into()));
                let lost = res.as_ref().is_ok_and(|u| nizho_update::status::is_lost(u, lost.as_deref()));
                let step = res.as_ref().map_or(NextStep::Check, |u| {
                    nizho_update::status::next_step_with(u, failed.as_ref(), left.as_ref(), found.get() || lost)
                });
                let keep_first = show_back(&res, failed.as_ref(), left.as_ref());
                let words = res.as_ref().ok().and_then(|u| {
                    let now = gtk4::glib::DateTime::now_utc().ok()?.to_unix();
                    stopped_sentence(nizho_update::status::stopped(u, nizho_update::status::read_looked(), now)?)
                });
                stopped_text.set_visible(words.is_some());
                // Only when it changed: setting it again would clear what someone has selected in it.
                let words = words.unwrap_or_default();
                if stopped_text.label() != words {
                    stopped_text.set_label(&words);
                }
                note(res.as_ref().map(|u| standing_words(u, step, lost)).unwrap_or_default(), &progress, &status_line, &noted);
                emphasise(step, &check_btn, &update_btn, &strong_restart);
                if keep_first {
                    strong_restart.remove_css_class("suggested-action");
                    back_btn.add_css_class("suggested-action");
                } else {
                    back_btn.remove_css_class("suggested-action");
                }
                show_status(res, left.as_ref(), &vals, &restart_btn, &rb_btn, &unconfirmed);
                if step != NextStep::Restart {
                    // Also when the version waiting is the one that failed.
                    strong_restart.set_visible(false);
                }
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
        controls: vec![actions.clone().upcast(), rb_btn.clone().upcast(), retry_btn.clone().upcast(), back_btn.clone().upcast()],
        column: col.clone(),
        scroll: scroll.clone(),
        progress,
        status,
        bar,
        line,
        details,
        log,
        unconfirmed,
        found,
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
    {
        // Under the buttons and their note: the rows above keep their place.
        let (ui, refresh, busy, below) = (ui.clone(), refresh.clone(), busy.clone(), act_note.clone());
        back_btn.connect_clicked(move |_| {
            if !busy.get() {
                ui.column.reorder_child_after(&ui.progress, Some(&below));
            }
            run(back_op.get(), &ui, &busy, refresh.clone());
        });
    }
    let (parent, said_in) = (window.clone(), ui.clone());
    restart_btn.connect_clicked(move |_| {
        let said_in = said_in.clone();
        nizho_update::restart::ask(Some(parent.clone().upcast()), move |why| said_in.say(why));
    });

    window.present();
    nizho_shell_common::theme::preview_shot(&window);
    nizho_shell_common::theme::layout_probe(&window);
}

/// What the status line says while nothing was done in this window.
fn standing_words(status: &nizho_update::status::UpdateStatus, step: NextStep, lost: bool) -> String {
    let lost = lost.then(|| nizho_update::status::LOST.to_string());
    lost.into_iter().chain(status.older.clone().filter(|_| step != NextStep::Check)).collect::<Vec<_>>().join(" ")
}

/// Put it into the status line, but never over what is happening or how the last button ended.
fn note(words: String, progress: &gtk4::Box, line: &gtk4::Label, noted: &std::cell::RefCell<String>) {
    let mine = !noted.borrow().is_empty() && line.label() == *noted.borrow();
    if (mine || !progress.is_visible()) && *noted.borrow() != words {
        line.set_label(&words);
        progress.set_visible(!words.is_empty());
        noted.replace(words);
    }
}

/// The next useful step is the one strong button; the others are plain.
fn emphasise(step: NextStep, check: &gtk4::Button, download: &gtk4::Button, restart: &gtk4::Button) {
    for (button, mine) in [(check, NextStep::Check), (download, NextStep::Download), (restart, NextStep::Restart)] {
        if step == mine {
            button.add_css_class("suggested-action");
        } else {
            button.remove_css_class("suggested-action");
        }
    }
}

/// Published by nizho-bootc-status.service; reading needs no privileges.
fn read_status() -> Result<nizho_update::status::UpdateStatus, String> {
    nizho_update::status::read_published()
}

fn show_status(
    res: Result<nizho_update::status::UpdateStatus, String>,
    left: Option<&nizho_update::status::Left>,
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
            // Nizho's own version first, then the build: it is new each week, also when the version stays the same.
            vals[0].set_text(&format!("{} (build {})", current_version(), ver(&u.installed)));
            vals[1].set_text(&match &u.staged {
                Some(d) if d.download_only => format!("{} (downloaded, not yet applied)", ver(d)),
                Some(d) => format!("{} (ready)", ver(d)),
                None => "None".into(),
            });
            vals[2].set_text(if u.restart_needed { "Yes" } else { "No" });
            vals[3].set_text(nizho_update::status::previous_words_with(&u, nizho_update::status::read_failed().as_ref(), left));
            restart_btn.set_visible(u.restart_needed);
            // Going back never leads to the newer version: that one has its own button above, when it was left.
            rb_btn.set_sensitive(nizho_update::status::can_go_back(&u, left));
            // Never list "None" or "No" for something that has just been reported as done.
            if let Some((want, gave_up)) = unconfirmed.get() {
                if want.shown_by(u.restart_needed, u.rollback_queued) {
                    unconfirmed.set(None);
                } else {
                    let text = if gave_up { "Couldn't check" } else { "Checking…" };
                    let rows = match want {
                        operation::Confirm::Staged => [1, 2],
                        operation::Confirm::RollbackQueued | operation::Confirm::RunningStarts => [2, 3],
                    };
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

fn failed_sentence(failed: &nizho_update::status::Failed, status: Option<&nizho_update::status::UpdateStatus>) -> String {
    let missing = if status.is_some_and(|s| s.misses_fixes_of(failed.built.as_deref())) { nizho_update::status::MISSING } else { "" };
    let date = failed.built.as_deref()
        .and_then(|b| gtk4::glib::DateTime::from_iso8601(b, None).ok())
        .and_then(|d| d.format("%-d %B %Y").ok());
    let which = match (date, &failed.version) {
        (Some(date), _) => format!("The update built on {date}"),
        (None, Some(version)) => format!("Version {version}"),
        (None, None) => "The last update".into(),
    };
    if failed.check_failed {
        return format!("{which} did not finish starting: one of Nizho's checks failed. This computer went back to the \
                        version before it. It will not be downloaded again unless you ask.{missing}");
    }
    format!("{which} did not finish starting, so this computer went back to the version before it. No failed check \
             was noted. The computer may have been switched off too early, or the version stopped before the checks. \
             It will not be downloaded again unless you ask.{missing}")
}

fn stopped_sentence(why: nizho_update::status::Stopped) -> Option<String> {
    use nizho_update::status::Stopped;
    let day = |time: i64| gtk4::glib::DateTime::from_unix_local(time).ok()?.format("%-d %B %Y").ok();
    // A computer that was only switched off is told how long it has to be on before this means anything.
    const TRY: &str = "If this computer has been on and online for most of a day since then, something may be wrong. \
                       Choose Check for updates to see whether it works.";
    Some(match why {
        Stopped::NeverLooked(time) => format!(
            "No automatic check for updates has worked since this computer was set up on {}. {TRY}", day(time)?),
        Stopped::NotLooking(time) => format!(
            "The last automatic check for updates that worked was on {}. {TRY}", day(time)?),
        Stopped::NothingNew { built, days } => {
            // After more than a year a clock that is ahead is as likely, and nothing here can tell the two apart.
            let begin = if days > 365 { "By this computer's clock, no new version came for more than a year".into() }
                else { format!("No new version for {days} days") };
            format!("{begin}: the newest one this computer knows of was built on {}.", day(built)?)
        }
    })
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
    scroll: gtk4::ScrolledWindow,
    progress: gtk4::Box,
    status: gtk4::Label,
    bar: gtk4::ProgressBar,
    line: gtk4::Label,
    details: gtk4::Expander,
    log: gtk4::TextView,
    unconfirmed: Unconfirmed,
    found: std::rc::Rc<std::cell::Cell<bool>>,
}

impl Ui {
    fn say(&self, text: &str) {
        self.progress.set_visible(true);
        self.status.set_label(text);
        // On a page that is longer than the window, what was said must not stay below its edge.
        let (scroll, column, progress) = (self.scroll.clone(), self.column.clone(), self.progress.clone());
        gtk4::glib::idle_add_local_once(move || {
            let adjustment = scroll.vadjustment();
            if let Some(bounds) = progress.compute_bounds(&column) {
                let end = f64::from(bounds.y() + bounds.height()) + f64::from(column.margin_top() + column.margin_bottom());
                let lowest = (end - adjustment.page_size()).min(adjustment.upper() - adjustment.page_size());
                if adjustment.value() < lowest {
                    adjustment.set_value(lowest);
                }
            }
        });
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
            // With less motion the minutes below say it. A bar that stands still would look stuck.
            let moving = nizho_shell_common::motion::animations_enabled();
            bar.set_visible(moving);
            if moving { bar.pulse(); }
            glib::ControlFlow::Continue
        }
    };
    glib::timeout_add_local(std::time::Duration::from_millis(120), pulse);
    let (started, running) = (std::time::Instant::now(), std::rc::Rc::new(std::cell::Cell::new(true)));
    if matches!(operation, Operation::Upgrade | Operation::Retry | Operation::Again) {
        let (line, running) = (ui.line.clone(), running.clone());
        glib::timeout_add_seconds_local(1, move || {
            if !running.get() { return glib::ControlFlow::Break; }
            let words = operation::so_far(started.elapsed().as_secs());
            if !words.is_empty() && line.label() != words { line.set_label(&words); }
            glib::ControlFlow::Continue
        });
    }
    let (ui, busy) = (ui.clone(), busy.clone());
    glib::spawn_future_local(async move {
        let mut output = String::new();
        if let Some(pipe) = child.stdout_pipe() {
            let reader = gio::DataInputStream::new(&pipe);
            while let Ok(Some(text)) = reader.read_line_utf8_future(glib::Priority::DEFAULT).await {
                if text == operation::READY {
                    ui.say(operation::GETTING_READY);
                    ui.line.set_label("");
                    continue;
                }
                ui.line.set_label(&text);
                output.push_str(&text);
                output.push('\n');
                let buffer = ui.log.buffer();
                buffer.insert(&mut buffer.end_iter(), &format!("{text}\n"));
            }
        }
        let waited = child.wait_future().await;
        let code = (waited.is_ok() && child.has_exited()).then(|| child.exit_status());
        let waiting = read_status().is_ok_and(|u| u.restart_needed && !u.other_starts());
        let mut result = operation::with_waiting(operation::outcome(operation, code, &output), waiting);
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
        running.set(false);
        ui.set_busy(false);
        // A check or a download settles whether something newer is waiting to be fetched.
        if matches!(operation, Operation::Check | Operation::Upgrade | Operation::Retry) {
            ui.found.set(operation::offers_update(result));
        }
        let lost = read_status().is_ok_and(|u| nizho_update::status::is_lost(&u, nizho_update::status::read_lost().as_deref()));
        ui.say(&with_lost(operation::with_older(result, &output), lost));
        ui.details.set_visible(!output.is_empty());
        refresh();
    });
}

/// For bootc nothing is new when it has downloaded that version before, also when it was not applied at the restart.
/// Here and not in operation.rs, which is also tested with rustc alone and so can't use the status module.
fn with_lost(result: String, lost: bool) -> String {
    if lost && result == operation::NOT_FOUND { nizho_update::status::LOST.into() } else { result }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_update_is_said_instead_of_nothing_newer() {
        use operation::{DOWNLOADED, NOT_FOUND};
        assert_eq!(with_lost(NOT_FOUND.into(), true), nizho_update::status::LOST);
        assert_eq!((with_lost(NOT_FOUND.into(), false), with_lost(DOWNLOADED.into(), true)), (NOT_FOUND.into(), DOWNLOADED.into()));
    }

    /// The words of the strong buttons on the screen.
    fn strong(widget: &gtk4::Widget, out: &mut Vec<String>) {
        if let Some(button) = widget.downcast_ref::<gtk4::Button>() {
            if button.is_visible() && button.has_css_class("suggested-action") {
                out.push(button.label().map(Into::into).unwrap_or_default());
            }
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            strong(&c, out);
            child = c.next_sibling();
        }
    }

    fn settle() {
        let context = gtk4::glib::MainContext::default();
        for _ in 0..300 {
            context.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn find(widget: &gtk4::Widget, label: &str) -> Option<gtk4::Button> {
        if let Some(button) = widget.downcast_ref::<gtk4::Button>() {
            if button.label().is_some_and(|l| l == label) {
                return Some(button.clone());
            }
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            if let Some(found) = find(&c, label) {
                return Some(found);
            }
            child = c.next_sibling();
        }
        None
    }

    fn has_words(widget: &gtk4::Widget, words: &str) -> bool {
        if widget.downcast_ref::<gtk4::Label>().is_some_and(|l| l.text().contains(words)) {
            return true;
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            if has_words(&c, words) {
                return true;
            }
            child = c.next_sibling();
        }
        false
    }

    /// A stand-in `systemctl` that notes it was run and refuses. Never the real one.
    fn restart_asks_first(window: &gtk4::Window) {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nizho-reboot-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (script, log) = (dir.join("systemctl"), dir.join("ran"));
        std::fs::write(&script, format!("#!/bin/sh\necho \"$@\" >> {}\nexit 1\n", log.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("PATH", format!("{}:/usr/bin", dir.display()));
        let press = || {
            find(window.upcast_ref(), "Restart now").expect("button").emit_clicked();
            settle();
        };
        let dialog = || {
            gtk4::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<adw::MessageDialog>().ok()).find(|d| d.is_visible())
        };
        press();
        assert!(!log.exists(), "restarted without asking");
        let question = dialog().expect("a question");
        assert_eq!(question.default_response().as_deref(), Some("no"));
        assert_eq!(question.close_response().as_str(), "no");
        question.response("no");
        question.close();
        settle();
        assert!(!log.exists(), "restarted after Not now");
        press();
        let question = dialog().expect("a question");
        question.response("yes");
        question.close();
        settle();
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "reboot\n");
        assert!(has_words(window.upcast_ref(), "did not restart"), "the refusal is not said");
        std::fs::remove_file(&log).unwrap();
    }

    #[test]
    fn no_new_version_is_one_plain_sentence_without_a_cause() {
        let said = stopped_sentence(nizho_update::status::Stopped::NothingNew { built: 1_799_000_000, days: 34 }).unwrap();
        assert!(said.starts_with("No new version for 34 days: the newest one this computer knows of was built on "), "{said}");
        assert!(said.ends_with(" January 2027.") && said.matches('.').count() == 1, "{said}");
        // It can also be the clock that is wrong, so the sentence says whose year it is.
        let year = |days| stopped_sentence(nizho_update::status::Stopped::NothingNew { built: 1_799_000_000, days }).unwrap();
        assert!(year(365).starts_with("No new version for 365 days: "));
        assert!(year(366).starts_with("By this computer's clock, no new version came for more than a year: the newest one this computer knows of was built on "));
        assert!(year(366).ends_with(" January 2027."));
    }

    #[test]
    fn a_version_is_blamed_only_when_a_check_failed() {
        let failed = |check_failed| nizho_update::status::Failed {
            digest: "sha256:1".into(), built: Some("2026-12-21T03:00:00Z".into()), version: None, check_failed };
        assert_eq!(failed_sentence(&failed(true), None),
            "The update built on 21 December 2026 did not finish starting: one of Nizho's checks failed. This computer \
             went back to the version before it. It will not be downloaded again unless you ask.");
        assert_eq!(failed_sentence(&failed(false), None),
            "The update built on 21 December 2026 did not finish starting, so this computer went back to the version \
             before it. No failed check was noted. The computer may have been switched off too early, or the version \
             stopped before the checks. It will not be downloaded again unless you ask.");
        // It is held back like one the person left, so the page says what that costs, when the days prove it.
        let running = |day| nizho_update::status::parse_status(&two_versions(("sha256:0", day), ("sha256:1", 21), false, None)).unwrap();
        for check_failed in [true, false] {
            assert!(failed_sentence(&failed(check_failed), Some(&running(14))).ends_with("unless you ask. Its fixes are missing here."));
            assert!(!failed_sentence(&failed(check_failed), Some(&running(28))).contains("fixes"));
        }
    }

    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn exactly_the_next_step_is_strong_in_each_state() {
        adw::init().expect("GTK display");
        let dir = std::env::temp_dir().join(format!("nizho-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("status.json");
        std::env::set_var("NIZHO_BOOTC_STATUS", &file);
        std::env::set_var("NIZHO_UPDATE_RECORD", dir.join("none"));
        let entry = |version: &str, digest: &str| format!(r#"{{"image":{{"image":{{"image":"example.invalid/nizho"}},"version":"{version}","imageDigest":"{digest}"}},"incompatible":false,"pinned":false}}"#);
        let host = |booted: String, staged: &str| format!(r#"{{"apiVersion":"org.containers.bootc/v1","kind":"BootcHost","status":{{"booted":{booted},"staged":{staged},"rollback":null}}}}"#);
        let offered = entry("1", "sha256:1").replace(r#""pinned":false"#, r#""pinned":false,"cachedUpdate":{"version":"2","imageDigest":"sha256:2"}"#);
        let app = adw::Application::builder().application_id("org.nizho.update.test").flags(gtk4::gio::ApplicationFlags::NON_UNIQUE).build();
        let dated = |json: &str, day: u32| json.replace(r#""imageDigest""#, &format!(r#""timestamp":"2026-12-{day}T03:00:00Z","imageDigest""#));
        let older = "An older version is offered: 2. This can happen when an update was taken back.";
        let older_offered = dated(&entry("1", "sha256:1"), 21).replace(r#""pinned":false"#, &dated(r#""pinned":false,"cachedUpdate":{"version":"2","imageDigest":"sha256:2"}"#, 14));
        let states = [(host(older_offered, "null"), "Download update"),
                      (host(dated(&entry("1", "sha256:1"), 21), &dated(&entry("2", "sha256:2"), 14)), "Restart now"),
                      (host(entry("1", "sha256:1"), &entry("2", "sha256:2")), "Restart now"),
                      (host(offered, "null"), "Download update"),
                      (host(entry("1", "sha256:1"), "null"), "Check for updates")];
        app.connect_activate(move |app| {
            for (json, want) in &states {
                std::fs::write(&file, json).unwrap();
                build_ui(app);
                let window = app.windows().into_iter().find(|w| w.is_visible()).expect("window");
                let context = gtk4::glib::MainContext::default();
                for _ in 0..300 {
                    context.iteration(false);
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                let mut out = Vec::new();
                strong(window.upcast_ref(), &mut out);
                assert_eq!(out, [*want]);
                assert_eq!(has_words(window.upcast_ref(), older), json.contains("timestamp"), "{json}");
                if *want == "Restart now" {
                    restart_asks_first(window.upcast_ref());
                }
                window.destroy();
            }
        });
        app.run_with_args::<&str>(&[]);
    }

    /// Two versions on the computer. Each is (digest, the day in December 2026 it was built).
    fn two_versions(running: (&str, u32), other: (&str, u32), other_starts: bool, waiting: Option<(&str, u32)>) -> String {
        let entry = |(digest, day): (&str, u32)| format!(r#"{{"image":{{"image":{{"image":"example.invalid/nizho"}},"version":"44.{day}","imageDigest":"{digest}","timestamp":"2026-12-{day}T03:00:00Z"}},"incompatible":false,"pinned":false}}"#);
        format!(r#"{{"apiVersion":"org.containers.bootc/v1","kind":"BootcHost","status":{{"booted":{},"staged":{},"rollback":{},"rollbackQueued":{other_starts}}}}}"#,
            entry(running), waiting.map_or("null".into(), entry), entry(other))
    }

    /// With a stand-in `pkexec` that notes what it was asked and prints what the helper prints.
    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_version_in_use_can_be_kept_and_a_left_one_is_shown_and_offered_again() {
        use std::os::unix::fs::PermissionsExt;
        adw::init().expect("GTK display");
        let dir = std::env::temp_dir().join(format!("nizho-update-back-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (script, ran, says) = (dir.join("pkexec"), dir.join("ran"), dir.join("says"));
        std::fs::write(&script, format!("#!/bin/sh\necho \"$@\" >> {}\n[ -e {1} ] && /usr/bin/cat {1}\nexit 0\n", ran.display(), says.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (file, record) = (dir.join("status.json"), dir.join("record.json"));
        std::env::set_var("PATH", &dir);
        std::env::set_var("NIZHO_BOOTC_STATUS", &file);
        std::env::set_var("NIZHO_UPDATE_RECORD", &record);
        let left = r#"{"left":{"digest":"sha256:2","version":"44.21","built":"2026-12-21T03:00:00Z","since":"2026-12-27T08:00:00Z"}}"#;
        let app = adw::Application::builder().application_id("org.nizho.update.test").flags(gtk4::gio::ApplicationFlags::NON_UNIQUE).build();
        app.connect_activate(move |app| {
            let open = |status: String, record_text: &str| {
                std::fs::write(&file, status).unwrap();
                std::fs::write(&record, record_text).unwrap();
                build_ui(app);
                settle();
                app.windows().into_iter().find(|w| w.is_visible()).expect("window")
            };
            let usable = |window: &gtk4::Window, label: &str| find(window.upcast_ref(), label).is_some_and(|b| b.is_mapped() && b.is_sensitive());
            let shot = |window: &gtk4::Window, name: &str| if let Some(to) = std::env::var_os("NIZHO_TEST_SHOTS") {
                let snapshot = gtk4::Snapshot::new();
                gtk4::WidgetPaintable::new(Some(window)).snapshot(&snapshot, window.width() as f64, window.height() as f64);
                let texture = window.renderer().unwrap().render_texture(snapshot.to_node().unwrap(), None);
                texture.save_to_png(std::path::Path::new(&to).join(name)).unwrap();
            };

            // The usual way back. After the press the window says what was chosen, and offers to take it back.
            let window = open(two_versions(("sha256:2", 21), ("sha256:1", 14), false, None), "{}");
            assert!(usable(&window, "Use the previous version after restart"));
            assert!(!usable(&window, "Keep this version") && !usable(&window, "Use it again"));
            shot(&window, "0-before.png");
            std::fs::write(&says, "Next boot: rollback deployment\nnizho-upgrade: the previous version starts after the next restart\n").unwrap();
            find(window.upcast_ref(), "Use the previous version after restart").unwrap().emit_clicked();
            settle();
            std::fs::write(&file, two_versions(("sha256:2", 21), ("sha256:1", 14), true, None)).unwrap();
            let start = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
            std::fs::write(&record, left.replace(r#""since""#, &format!(r#""boot":"{}","since""#, start.trim()))).unwrap();
            for _ in 0..12 { settle(); }
            assert_eq!(std::fs::read_to_string(&ran).unwrap(), "/usr/libexec/nizho-upgrade rollback\n");
            assert!(has_words(window.upcast_ref(), "The version in use, built on 21 December 2026, is not the one that starts next. \
                A restart starts the version built on 14 December 2026. You chose that here."));
            assert!(has_words(window.upcast_ref(), "The previous version starts after the next restart."));
            assert!(usable(&window, "Keep this version") && !usable(&window, "Use the previous version after restart"));
            let mut out = Vec::new();
            strong(window.upcast_ref(), &mut out);
            assert_eq!(out, ["Restart now"]);
            shot(&window, "0-chosen.png");
            // Taking it back asks for the left version, which is the one in use.
            std::fs::write(&says, format!("Next boot: current deployment\n{}\n", operation::KEPT)).unwrap();
            find(window.upcast_ref(), "Keep this version").unwrap().emit_clicked();
            settle();
            std::fs::write(&file, two_versions(("sha256:2", 21), ("sha256:1", 14), false, None)).unwrap();
            std::fs::write(&record, "{}").unwrap();
            for _ in 0..12 { settle(); }
            assert_eq!(std::fs::read_to_string(&ran).unwrap(), "/usr/libexec/nizho-upgrade rollback\n/usr/libexec/nizho-upgrade again\n");
            assert!(has_words(window.upcast_ref(), "This version starts from now on."));
            assert!(usable(&window, "Use the previous version after restart") && !usable(&window, "Keep this version"));
            std::fs::remove_file(&ran).unwrap();
            window.destroy();

            // "Previous version" was chosen in the start menu: the newer one still starts next.
            let window = open(two_versions(("sha256:1", 14), ("sha256:2", 21), true, None), "{}");
            assert!(has_words(window.upcast_ref(), "The version in use, built on 14 December 2026, is not the one that starts next. \
                A restart starts the version built on 21 December 2026."), "the window does not say which version starts next");
            assert!(has_words(window.upcast_ref(), "It is the newer one, and it starts at the next restart"));
            assert!(usable(&window, "Keep this version"), "nothing offers to keep the version in use");
            let mut out = Vec::new();
            strong(window.upcast_ref(), &mut out);
            assert_eq!(out, ["Keep this version"], "a restart into the other version is pushed forward");
            assert!(!usable(&window, "Use it again") && !usable(&window, "Use the previous version after restart"));
            shot(&window, "1-other-starts-next.png");
            std::fs::write(&says, format!("Next boot: current deployment\n{}\n{}\n", operation::KEPT, operation::NOW_HELD)).unwrap();
            find(window.upcast_ref(), "Keep this version").unwrap().emit_clicked();
            settle();
            std::fs::write(&file, two_versions(("sha256:1", 14), ("sha256:2", 21), false, None)).unwrap();
            std::fs::write(&record, left).unwrap();
            for _ in 0..12 { settle(); }
            assert_eq!(std::fs::read_to_string(&ran).unwrap(), "/usr/libexec/nizho-upgrade rollback\n");
            assert!(has_words(window.upcast_ref(), "This version starts from now on. The other one is held back until a newer one comes."));
            assert!(has_words(window.upcast_ref(), "On 27 December 2026 you went back from the version built on 21 December 2026."));
            shot(&window, "2-kept.png");
            window.destroy();

            // Gone back, by the button or as above: the left version is held back, shown, and offered again.
            std::fs::remove_file(&ran).unwrap();
            let window = open(two_versions(("sha256:1", 14), ("sha256:2", 21), false, None), left);
            assert!(has_words(window.upcast_ref(), "On 27 December 2026 you went back from the version built on 21 December 2026. \
                It is held back until a newer one comes. Until then its fixes are missing here."));
            assert!(has_words(window.upcast_ref(), "Available. You went back from it"));
            assert!(usable(&window, "Use it again"));
            assert!(!usable(&window, "Keep this version") && !usable(&window, "Use the previous version after restart"));
            let mut out = Vec::new();
            strong(window.upcast_ref(), &mut out);
            assert_eq!(out, ["Check for updates"]);
            shot(&window, "3-held-back.png");
            std::fs::write(&says, format!("Next boot: rollback deployment\n{}\n", operation::AGAIN)).unwrap();
            find(window.upcast_ref(), "Use it again").unwrap().emit_clicked();
            settle();
            std::fs::write(&file, two_versions(("sha256:1", 14), ("sha256:2", 21), true, None)).unwrap();
            std::fs::write(&record, "{}").unwrap();
            for _ in 0..12 { settle(); }
            assert_eq!(std::fs::read_to_string(&ran).unwrap(), "/usr/libexec/nizho-upgrade again\n");
            assert!(has_words(window.upcast_ref(), "That version starts after the next restart, with the sign-in password it had when you last used it."));
            window.destroy();

            // Chosen in the start menu, and `nizho-upgrade settle` has made it the first one: nothing to press to stay on it.
            std::fs::remove_file(&ran).unwrap();
            for (how, words) in [("menu", "This version was chosen in the start menu instead of the version built on 21 December 2026. \
                    This one starts from now on, and the other one is held back until a newer one comes. Until then its fixes are missing here."),
                ("unclear", "This version started instead of the version built on 21 December 2026. It was chosen in the start menu, \
                    or the other one could not start: Nizho can't tell which. \
                    This one starts from now on, and the other one is held back until a newer one comes. Until then its fixes are missing here.")] {
                let window = open(two_versions(("sha256:1", 14), ("sha256:2", 21), false, None),
                    &left.replace(r#""since":"2026-12-27T08:00:00Z""#, &format!(r#""boot":"x","how":"{how}""#)));
                assert!(has_words(window.upcast_ref(), words), "{how}");
                assert!(has_words(window.upcast_ref(), "Available. It is held back until a newer one comes"));
                assert!(usable(&window, "Use it again") && !usable(&window, "Keep this version") && !usable(&window, "Restart now"));
                let mut out = Vec::new();
                strong(window.upcast_ref(), &mut out);
                assert_eq!(out, ["Check for updates"]);
                shot(&window, &format!("6-{how}.png"));
                window.destroy();
            }
            std::fs::write(&ran, "").unwrap();

            // It waited for the restart and was not applied. The usual button downloads it again.
            std::fs::remove_file(&ran).unwrap();
            let lost = r#"{"lost":{"digest":"sha256:2","version":"44.21","over":"sha256:1"}}"#;
            let window = open(two_versions(("sha256:1", 14), ("sha256:0", 7), false, None), lost);
            assert!(has_words(window.upcast_ref(), "The last update was not applied at the restart. You still have the version you had before."));
            let mut out = Vec::new();
            strong(window.upcast_ref(), &mut out);
            assert_eq!(out, ["Download update"]);
            shot(&window, "5-lost.png");
            std::fs::write(&says, "No changes in: docker://x\n").unwrap();
            find(window.upcast_ref(), "Check for updates").unwrap().emit_clicked();
            for _ in 0..3 { settle(); }
            assert!(has_words(window.upcast_ref(), "was not applied at the restart") && !has_words(window.upcast_ref(), "No newer version was found."));
            window.destroy();
            // And it goes away while the window is open, once a version waits again.
            let window = open(two_versions(("sha256:1", 14), ("sha256:0", 7), false, None), lost);
            std::fs::write(&file, two_versions(("sha256:1", 14), ("sha256:0", 7), false, Some(("sha256:2", 21)))).unwrap();
            for _ in 0..12 { settle(); }
            assert!(!has_words(window.upcast_ref(), "was not applied at the restart"));
            window.destroy();

            // A newer one has come and is downloaded: the left one is skipped, and nothing offers it any more.
            let window = open(two_versions(("sha256:1", 14), ("sha256:2", 21), false, Some(("sha256:3", 28))), left);
            assert!(has_words(window.upcast_ref(), "On 27 December 2026 you went back from the version built on 21 December 2026. \
                It is skipped now: another version is downloaded and takes over when you restart. Until then its fixes are missing here."));
            assert!(!usable(&window, "Use it again") && !usable(&window, "Keep this version"));
            let mut out = Vec::new();
            strong(window.upcast_ref(), &mut out);
            assert_eq!(out, ["Restart now"]);
            shot(&window, "4-skipped.png");
            window.destroy();

            // It is no longer on this computer: bringing it back is a download.
            std::fs::remove_file(&ran).unwrap();
            let gone = two_versions(("sha256:1", 14), ("sha256:0", 7), false, None)
                .replace(r#""pinned":false},"staged""#, r#""pinned":false,"cachedUpdate":{"version":"44.21","imageDigest":"sha256:2"}},"staged""#);
            let window = open(gone, left);
            assert!(usable(&window, "Use it again") && usable(&window, "Use the previous version after restart"));
            assert!(has_words(window.upcast_ref(), "Available"));
            let mut out = Vec::new();
            strong(window.upcast_ref(), &mut out);
            assert_eq!(out, ["Check for updates"], "the held version is pushed forward as an update");
            std::fs::write(&says, "").unwrap();
            find(window.upcast_ref(), "Use it again").unwrap().emit_clicked();
            for _ in 0..3 { settle(); }
            assert_eq!(std::fs::read_to_string(&ran).unwrap(), "/usr/libexec/nizho-upgrade again\n");
            window.destroy();
        });
        app.run_with_args::<&str>(&[]);
    }

    fn shown_bar(widget: &gtk4::Widget) -> bool {
        if widget.downcast_ref::<gtk4::ProgressBar>().is_some_and(|b| b.is_mapped()) {
            return true;
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            if shown_bar(&c) {
                return true;
            }
            child = c.next_sibling();
        }
        false
    }

    /// With a stand-in `pkexec` that prints what the helper prints. NIZHO_TEST_SHOTS names a folder for pictures.
    #[test]
    #[ignore = "requires a display; run alone with xvfb-run and --ignored"]
    fn the_window_says_when_the_download_is_finished() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nizho-update-ready-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("config")).unwrap();
        let script = dir.join("pkexec");
        std::fs::write(&script, format!("#!/bin/sh\necho 'layers already present: 123; layers needed: 6 (510.7 MB)'\n\
            while [ ! -e {0}/go ]; do /usr/bin/sleep 0.1; done\necho '{1}'\nprintf 'Deploying...'\n\
            while [ ! -e {0}/end ]; do /usr/bin/sleep 0.1; done\necho 'done (29 seconds)'\nexit 1\n", dir.display(), operation::READY)).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("PATH", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
        std::env::set_var("NIZHO_BOOTC_STATUS", dir.join("status.json"));
        std::env::set_var("NIZHO_UPDATE_RECORD", dir.join("none"));
        std::fs::write(dir.join("status.json"), r#"{"apiVersion":"org.containers.bootc/v1","kind":"BootcHost","status":{"booted":{"image":{"image":{"image":"example.invalid/nizho"},"version":"44.20261221.0","imageDigest":"sha256:1"},"incompatible":false,"pinned":false,"cachedUpdate":{"version":"2","imageDigest":"sha256:2"}},"staged":null,"rollback":null}}"#).unwrap();
        let app = adw::Application::builder().application_id("org.nizho.update.test").flags(gtk4::gio::ApplicationFlags::NON_UNIQUE).build();
        app.connect_activate(move |app| {
            build_ui(app);
            let window = app.windows().into_iter().find(|w| w.is_visible()).expect("window");
            let shot = |name: &str| if let Some(to) = std::env::var_os("NIZHO_TEST_SHOTS") {
                let snapshot = gtk4::Snapshot::new();
                gtk4::WidgetPaintable::new(Some(&window)).snapshot(&snapshot, window.width() as f64, window.height() as f64);
                let texture = window.renderer().unwrap().render_texture(snapshot.to_node().unwrap(), None);
                texture.save_to_png(std::path::Path::new(&to).join(name)).unwrap();
            };
            settle();
            find(window.upcast_ref(), "Download update").expect("button").emit_clicked();
            settle();
            shot("1-downloading.png");
            assert!(has_words(window.upcast_ref(), operation::Operation::Upgrade.working()));
            assert!(has_words(window.upcast_ref(), "layers needed: 6"));
            assert!(!has_words(window.upcast_ref(), operation::GETTING_READY));
            assert!(shown_bar(window.upcast_ref()));
            std::fs::write(dir.join("go"), "").unwrap();
            settle();
            shot("2-getting-ready.png");
            assert!(has_words(window.upcast_ref(), operation::GETTING_READY));
            assert!(!has_words(window.upcast_ref(), "Downloading") && !has_words(window.upcast_ref(), operation::READY));
            assert!(shown_bar(window.upcast_ref()));
            // Less motion, chosen while it works.
            std::fs::write(dir.join("config/kdeglobals"), "[KDE]\nAnimationDurationFactor=0\n").unwrap();
            nizho_shell_common::motion::apply();
            settle();
            assert!(!shown_bar(window.upcast_ref()), "it still moves");
            if std::env::var_os("NIZHO_TEST_SHOTS").is_some() {
                // Only for the picture: the minutes need a minute.
                for _ in 0..100 { settle(); }
                shot("3-less-motion.png");
                assert!(has_words(window.upcast_ref(), "Still working, 1 minute so far"));
            }
            std::fs::write(dir.join("end"), "").unwrap();
            settle();
            assert!(has_words(window.upcast_ref(), "It didn't work"));
            window.destroy();
        });
        app.run_with_args::<&str>(&[]);
    }

    #[test]
    fn free_space_is_read_for_a_real_path_and_unknown_for_a_missing_one() {
        assert!(free_bytes("/").is_some());
        assert!(free_bytes("/nonexistent-nizho-update-test/path").is_none());
    }
}
