use std::sync::mpsc::Sender;

use nizho_update::status::UpdateStatus;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use adw::prelude::*;

use nizho_dashboard::activity::{category_label, read_events, week, LogEvent};
use nizho_dashboard::checks::{
    ago, checked_text, clock_text, exceptions_note, last_check_text, now_secs, setting_rows, summary_title, Row,
};
use nizho_dashboard::dbus::{call_enforce_all, fetch_updates};
use nizho_dashboard::dns::{
    dns_box_button, dns_box_note, dns_choice, dns_does, dns_server_words, Net, Nets,
    resume_encrypted_dns, set_dns_exception, DnsMode,
};
use nizho_dashboard::health::{fmt_pct, fmt_temp, prediction_text, verdict_badge_text, verdict_subtitle};
use nizho_dashboard::state::{DashboardState, ReliabilityState, StateUpdate};

const CSS: &str = include_str!("style.css");

// --- helpers ----------------------------------------------------------------

fn load_css() {
    let provider = gtk4::CssProvider::new();
    provider.load_from_data(CSS);
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("display"),
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

fn set_badge(label: &gtk4::Label, text: &str, good: bool, warn: bool) {
    label.set_text(text);
    label.remove_css_class("badge-green");
    label.remove_css_class("badge-yellow");
    label.remove_css_class("badge-red");
    if good        { label.add_css_class("badge-green"); }
    else if warn   { label.add_css_class("badge-yellow"); }
    else           { label.add_css_class("badge-red"); }
}

fn make_icon(name: &str) -> gtk4::Image {
    let img = gtk4::Image::from_icon_name(name);
    img.set_icon_size(gtk4::IconSize::Normal);
    img
}

fn label(text: &str, class: &str) -> gtk4::Label {
    let l = gtk4::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l.set_halign(gtk4::Align::Start);
    l.set_wrap(true);
    l
}

/// A page: serif title, subtitle, then `body`, centred and scrollable. Every page has the same width,
/// so the title does not jump when you switch pages; Overview's settings need it to sit two to a row.
fn page(title: &str, sub: &str, body: &impl IsA<gtk4::Widget>) -> gtk4::ScrolledWindow {
    let col = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    col.set_margin_top(32);
    col.set_margin_bottom(32);
    col.set_margin_start(24);
    col.set_margin_end(24);
    col.append(&label(title, "dash-title"));
    let s = label(sub, "dash-sub");
    s.set_margin_top(8);
    col.append(&s);
    body.as_ref().set_margin_top(24);
    col.append(body);
    let clamp = adw::Clamp::builder().maximum_size(1120).tightening_threshold(820).child(&col).build();
    gtk4::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&clamp)
        .build()
}

// --- privacy rows -----------------------------------------------------------

/// The narrowest a setting row is drawn. Two columns need twice this plus the gap between them.
const ROW_MIN_WIDTH: i32 = 360;

/// One setting: what it does (never a promise of protection) + its status.
#[derive(Clone)]
struct SettingRow { dot: gtk4::Box, does: gtk4::Label, slot: gtk4::Stack, state: gtk4::Label, act: gtk4::Label }

impl SettingRow {
    fn new(parent: &gtk4::FlowBox, title: &str, does: &str) -> Self {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        row.add_css_class("dash-card");
        // A row is never squeezed below this, so two of them sit side by side only when the window
        // is wide enough for both to stay readable.
        row.set_width_request(ROW_MIN_WIDTH);
        let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        dot.add_css_class("dot");
        dot.set_valign(gtk4::Align::Start);
        dot.set_margin_top(7);
        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
        col.set_hexpand(true);
        // The text wraps at a modest width, so a row's natural width is small enough for two to sit
        // side by side in a wide window (GTK picks the number of columns from natural widths).
        let (name, detail) = (label(title, "dash-row-title"), label(does, "dash-row-sub"));
        for l in [&name, &detail] {
            l.set_wrap(true);
            l.set_max_width_chars(38);
            l.set_xalign(0.0);
        }
        col.append(&name);
        col.append(&detail);
        let act = label("", "dash-row-act");
        act.set_visible(false);
        col.append(&act);
        let state = gtk4::Label::new(Some("Checking…"));
        state.add_css_class("state");
        state.set_valign(gtk4::Align::Start);
        // The pill behind the words (style.css) is as wide as the words and sits at the row's end.
        state.set_halign(gtk4::Align::End);
        // The room is kept by a label that is never shown: "Not recently checked" fits, so the words beside it do not
        // re-wrap when the state arrives. The stack is as wide as its widest child.
        let room = gtk4::Label::new(None);
        room.add_css_class("state");
        room.set_width_chars(20);
        // Until the first answer from nizhod the state is a quiet skeleton chip; both take the same room.
        let slot = gtk4::Stack::new();
        slot.set_hhomogeneous(true);
        slot.set_vhomogeneous(true);
        slot.set_valign(gtk4::Align::Start);
        slot.add_named(&state, Some("text"));
        slot.add_named(&room, Some("room"));
        let chip = nizho_shell_common::motion::skeleton_block(84, 16);
        chip.set_halign(gtk4::Align::End);
        chip.set_valign(gtk4::Align::Center);
        slot.add_named(&chip, Some("loading"));
        slot.set_visible_child_name("loading");
        row.append(&dot);
        row.append(&col);
        row.append(&slot);
        parent.insert(&row, -1);
        SettingRow { dot, does: detail, slot, state, act }
    }

    fn set(&self, st: Row) {
        self.slot.set_visible_child_name("text");
        for c in ["ok", "warn"] {
            self.dot.remove_css_class(c);
            self.state.remove_css_class(c);
        }
        let class = match st {
            Row::Configured => Some("ok"),
            Row::Attention | Row::Paused | Row::Blocked => Some("warn"),
            Row::Checking | Row::Unavailable | Row::Stale | Row::Vpn | Row::NoTemporary | Row::OffHere | Row::Changed | Row::Missing => None,
        };
        self.state.set_text(st.words());
        if let Some(c) = class {
            self.dot.add_css_class(c);
            self.state.add_css_class(c);
        }
        // Blocked is explained by the box under the list, not by a line in the row.
        self.act.set_visible(st.note().is_some());
        self.act.set_text(st.note().unwrap_or_default());
    }
}

/// The card above the settings: how many of the six are in place, as a count, never a score.
#[derive(Clone)]
struct Summary { dot: gtk4::Box, title: gtk4::Label, segs: Vec<gtk4::Box> }

impl Summary {
    fn set(&self, states: &[Row], exceptions: Option<&str>) {
        let in_place = states.iter().filter(|s| **s == Row::Configured).count();
        let attention = states.iter().filter(|s| matches!(s, Row::Attention | Row::Paused | Row::Blocked)).count();
        let unknown = states.iter().all(|s| matches!(s, Row::Unavailable));
        let title = summary_title(states);
        self.title.set_text(&match exceptions {
            Some(e) if states.iter().all(|s| !matches!(s, Row::Unavailable | Row::Checking)) => format!("{title} · {e}"),
            _ => title,
        });
        for c in ["ok", "warn"] { self.dot.remove_css_class(c); }
        if !unknown {
            self.dot.add_css_class(if attention > 0 { "warn" } else if in_place == states.len() { "ok" } else { "none" });
        }
        for (seg, st) in self.segs.iter().zip(states) {
            for c in ["ok", "warn"] { seg.remove_css_class(c); }
            match st {
                Row::Configured => seg.add_css_class("ok"),
                Row::Attention | Row::Paused | Row::Blocked => seg.add_css_class("warn"),
                _ => {}
            }
        }
    }
}

// --- system health (nizho-pulse) ---------------------------------------------

/// Handles for the live-updated widgets in the System Health group.
struct HealthRows {
    verdict: adw::ActionRow,
    verdict_badge: gtk4::Label,
    cpu: gtk4::Label,
    mem: gtk4::Label,
    temp: gtk4::Label,
    pred: gtk4::Label,
    pred_row: adw::ActionRow,
    group: adw::PreferencesGroup,
}

fn value_row(title: &str, icon: &str) -> (adw::ActionRow, gtk4::Label) {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_activatable(false);
    row.add_prefix(&make_icon(icon));
    let val = gtk4::Label::new(Some("…"));
    val.set_valign(gtk4::Align::Center);
    val.add_css_class("dim-label");
    // A long value (the prediction) wraps inside its own column. Without this it took the row's width and
    // the title broke mid-word ("Predicte-d instabilit-y", seen in the booted image 2026-11-07).
    val.set_wrap(true);
    val.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    val.set_width_chars(18); // minimum: "20%" never collapses to one character per line and "No sensor reading" stays on one line
    val.set_max_width_chars(32);
    val.set_xalign(1.0);
    val.set_justify(gtk4::Justification::Right);
    row.add_suffix(&val);
    (row, val)
}

/// The "one surface, two depths" reliability view from
/// docs/RELIABILITY-NIZHO-PULSE.md: a plain verdict on top, the evidence
/// (CPU/memory/temperature + any predicted instability) below it.
fn build_health_group() -> (adw::PreferencesGroup, HealthRows) {
    let group = adw::PreferencesGroup::new();
    group.set_title("System Health");
    group.set_description(Some("Your computer's reliability, measured on this computer. Nizho doesn't send it anywhere."));

    let verdict = adw::ActionRow::new();
    verdict.set_title("Checking system health…");
    verdict.add_prefix(&make_icon("emblem-ok-symbolic"));
    verdict.set_activatable(false);
    let verdict_badge = gtk4::Label::new(Some("…"));
    verdict_badge.set_valign(gtk4::Align::Center);
    verdict_badge.add_css_class("badge-yellow");
    verdict.add_suffix(&verdict_badge);
    group.add(&verdict);

    let (cpu_row, cpu)   = value_row("Processor", "computer-symbolic");
    let (mem_row, mem)   = value_row("Memory", "drive-harddisk-symbolic");
    let (temp_row, temp) = value_row("Temperature", "temperature-normal-symbolic");
    let (pred_row, pred) = value_row("Predicted instability", "emblem-system-symbolic");
    group.add(&cpu_row);
    group.add(&mem_row);
    group.add(&temp_row);
    group.add(&pred_row);

    let rows = HealthRows { verdict, verdict_badge, cpu, mem, temp, pred, pred_row, group: group.clone() };
    (group, rows)
}

fn apply_health(r: &ReliabilityState, rows: &HealthRows) {
    if !r.available {
        rows.verdict.set_title("System health unavailable");
        rows.verdict.set_subtitle("The health service could not be read, or its last sample is out of date");
        set_badge(&rows.verdict_badge, "Offline", false, true);
        rows.cpu.set_text("—");
        rows.mem.set_text("—");
        rows.temp.set_text("—");
        rows.pred.set_text("—");
        rows.pred_row.set_subtitle("");
        return;
    }

    // health/summary are the deterministic DETECT verdict — safe to state plainly.
    let (title, badge, good, warn) = match r.health.as_str() {
        "OK"   => ("Monitored checks look normal", "Normal", true, false),
        "WARN" => ("Attention may be needed", "Warning", false, true),
        "CRIT" => ("Critical — action recommended", "Critical", false, false),
        _      => ("Checking system health…", "…", false, true),
    };
    rows.verdict.set_title(title);
    rows.verdict.set_subtitle(&glib::markup_escape_text(&verdict_subtitle(&r.health, &r.summary, r.prediction.is_some())));
    set_badge(&rows.verdict_badge, &verdict_badge_text(badge, r.prediction.is_some()), good, warn);

    rows.cpu.set_text(&fmt_pct(r.cpu_util));
    rows.mem.set_text(&fmt_pct(r.mem_pct));
    // "—" alone does not say why; this does.
    rows.temp.set_text(&if r.temp_max.is_finite() && r.temp_max >= 0.0 { fmt_temp(r.temp_max) } else { "No sensor reading".into() });
    // When the numbers above were taken, so they are never mistaken for "right now".
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    rows.group.set_description(Some(&if r.sampled_at > 0 && r.sampled_at <= now {
        format!("Your computer's reliability, measured on this computer. Nizho doesn't send it anywhere. Sampled {}.", ago(now - r.sampled_at))
    } else {
        "Your computer's reliability, measured on this computer. Nizho doesn't send it anywhere.".to_string()
    }));

    // Predictions are a HEURISTIC — always framed as *possible*, never certain.
    // The value stays short; the sentence sits under the title at full width instead of in a squeezed column.
    match &r.prediction {
        Some((summary, _)) => {
            rows.pred.set_text("Possible");
            rows.pred_row.set_subtitle(&glib::markup_escape_text(&prediction_text(summary)));
        }
        None => {
            rows.pred.set_text("None estimated");
            rows.pred_row.set_subtitle("");
        }
    }
}

// --- timeline ---------------------------------------------------------------

fn event_icon(cat: &str, ev: &str) -> &'static str {
    if ev == "drift" { return "dialog-warning-symbolic"; }
    match cat {
        "dns"      => "network-server-symbolic",
        "mac"      => "network-wireless-symbolic",
        "hostname" => "computer-symbolic",
        "ipv6"     => "preferences-system-network-symbolic",
        "sandbox"  => "security-high-symbolic",
        "system"   => "emblem-system-symbolic",   // not dialog-information: Breeze draws it blue
        _          => "emblem-system-symbolic",
    }
}

fn event_class(ev: &str) -> &'static str {
    match ev {
        "drift"     => "ev-drift",
        "recovered" => "ev-recovered",
        "started" | "ready" | "active" => "ev-info",
        _           => "ev-other",
    }
}

/// Count recorded events. The log does not measure DNS coverage or browser launches.
fn weekly_report_card(all: &[LogEvent]) -> adw::PreferencesGroup {
    let now = glib::DateTime::now_local()
        .map(|d| d.to_unix() as u64)
        .unwrap_or(0);
    let week = week(all, now);

    let group = adw::PreferencesGroup::new();
    group.set_title("This Week");
    group.set_description(Some(if week.events == 0 {
        "No event records available for the last 7 days"
    } else {
        "Recorded events · last 7 days"
    }));

    let stats: [(&str, &str, String, &str); 3] = [
        ("Privacy events", "Everything recorded this week", week.events.to_string(), "view-list-symbolic"),
        (
            "Drift events",
            "A setting stopped matching what was set",
            week.drifts.to_string(),
            "security-high-symbolic",
        ),
        (
            "Recovery events",
            "A setting matched again",
            week.recovered.to_string(),
            "view-refresh-symbolic",
        ),
    ];

    for (title, subtitle, value, icon_name) in stats {
        let row = adw::ActionRow::new();
        row.set_title(title);
        row.set_subtitle(subtitle);
        let icon = gtk4::Image::from_icon_name(icon_name);
        row.add_prefix(&icon);
        let val = gtk4::Label::new(Some(&value));
        val.add_css_class("heading");
        row.add_suffix(&val);
        group.add(&row);
    }
    group
}

fn populate_timeline(container: &gtk4::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }

    let today = glib::DateTime::now_local().map(|d| d.format("%Y-%m-%d").unwrap_or_default());
    let today_str = today.unwrap_or_default();

    let all_events = read_events();

    let report = weekly_report_card(&all_events);
    report.set_margin_bottom(16);
    container.append(&report);

    let mut events: Vec<LogEvent> = all_events
        .into_iter()
        .filter(|e| {
            glib::DateTime::from_unix_local(e.ts as i64)
                .map(|d| d.format("%Y-%m-%d").unwrap_or_default() == today_str)
                .unwrap_or(false)
        })
        .collect();

    events.reverse(); // newest first

    if events.is_empty() {
        let empty = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        empty.set_halign(gtk4::Align::Center);
        empty.set_valign(gtk4::Align::Center);
        empty.set_margin_top(60);

        let icon = gtk4::Image::from_icon_name("security-high-symbolic");
        icon.set_pixel_size(48);
        icon.add_css_class("dim-label");

        let lbl = gtk4::Label::new(Some("No events today yet"));
        lbl.add_css_class("dim-label");

        let sub = gtk4::Label::new(Some("Nizho logs privacy events here as they happen"));
        sub.add_css_class("dim-label");
        sub.add_css_class("caption");

        empty.append(&icon);
        empty.append(&lbl);
        empty.append(&sub);
        container.append(&empty);
        return;
    }

    // Group events: use a single PreferencesGroup for today
    let group = adw::PreferencesGroup::new();
    group.set_title(&format!("Today — {} events", events.len()));

    for ev in &events {
        let time_str = glib::DateTime::from_unix_local(ev.ts as i64)
            .map(|d| clock_text(&d))
            .unwrap_or_else(|_| "??:??".to_string());

        let row = adw::ActionRow::new();
        row.set_title(&glib::markup_escape_text(&ev.msg));
        row.set_subtitle(&glib::markup_escape_text(&format!("{time_str}  ·  {}", category_label(&ev.cat))));

        let icon = gtk4::Image::from_icon_name(event_icon(&ev.cat, &ev.ev));
        icon.set_pixel_size(16);

        icon.add_css_class(event_class(&ev.ev));

        row.add_prefix(&icon);
        group.add(&row);
    }

    container.append(&group);
}

// --- build ------------------------------------------------------------------

fn connect_collapsed_navigation(list: &gtk4::ListBox, split: &adw::NavigationSplitView) {
    let split = split.clone();
    list.connect_row_activated(move |_, _| split.set_show_content(true));
}

pub fn build(
    window: &adw::ApplicationWindow,
    tx: Sender<StateUpdate>,
) -> Box<dyn Fn(StateUpdate)> {
    load_css();

    // ── Overview: what Nizho has set up, as last checked ────────────────────
    let rows_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    rows_box.add_css_class("dash-rows");
    // The six settings: one column in a narrow window, two in a wide one, so a wide screen is used
    // instead of leaving a thin strip down the middle.
    let grid = gtk4::FlowBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(1)
        .max_children_per_line(2)
        .column_spacing(12)
        .row_spacing(0)
        .activate_on_single_click(false)
        .build();
    grid.add_css_class("dash-grid");
    rows_box.append(&grid);
    let dns = SettingRow::new(&grid, "Encrypted DNS", dns_does(&DashboardState::default(), 0));
    let mac = SettingRow::new(&grid, "Private network address", nizho_shell_common::PRIVATE_ADDRESS_WORDS);
    let host = SettingRow::new(&grid, "Computer name", nizho_shell_common::COMPUTER_NAME_WORDS);
    let ipv6 = SettingRow::new(&grid, "Temporary IPv6 addresses", "Uses temporary IPv6 addresses that change over time.");
    let sandbox = SettingRow::new(&grid, "Sandboxed browser", "Opens Firefox in a sandbox. Of your files it sees only Downloads, its own folder, and files you have picked in the file dialog.");
    let fw = SettingRow::new(&grid, "Firewall", nizho_shell_common::FIREWALL_WORDS);

    // Per-network exception for networks that block encrypted DNS (hotels,
    // captive portals). Shown only when DNS isn't encrypted right now.
    let dns_box = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    dns_box.add_css_class("dash-dns");
    dns_box.set_margin_top(16);
    let dns_note = label("", "dash-note");
    let dns_btn = gtk4::Button::new();
    dns_btn.add_css_class("pill");
    dns_btn.set_halign(gtk4::Align::Start);
    dns_box.append(&dns_note);
    dns_box.append(&dns_btn);
    // Right after the six rows, in a revealer that slides open (instantly when motion is reduced), so
    // nothing moves on load; when DNS really fails only what is below it (the details header) moves.
    let dns_revealer = gtk4::Revealer::new();
    dns_revealer.set_transition_type(gtk4::RevealerTransitionType::SlideDown);
    dns_revealer.set_transition_duration(nizho_shell_common::motion::BASE);
    dns_revealer.set_child(Some(&dns_box));
    rows_box.append(&dns_revealer);
    // (what the button does, on which network), set by update_dns_box.
    let dns_target: DnsTarget = std::rc::Rc::new(std::cell::RefCell::new(None));
    {
        let (note, btn, target) = (dns_note.clone(), dns_btn.clone(), dns_target.clone());
        dns_btn.connect_clicked(move |b| {
            let Some((mode, net)) = target.borrow().clone() else { return };
            b.set_sensitive(false);
            let (note, btn) = (note.clone(), btn.clone());
            glib::spawn_future_local(async move {
                let result = gtk4::gio::spawn_blocking(move || match mode {
                    DnsMode::Allow => set_dns_exception(&net, true),
                    DnsMode::Restore => set_dns_exception(&net, false),
                    DnsMode::Resume => resume_encrypted_dns(&net),
                }).await
                    .unwrap_or_else(|_| Err("Could not confirm whether the DNS setting changed. Recheck before retrying.".into()));
                btn.set_sensitive(true);
                match result {
                    Ok(()) if mode == DnsMode::Resume => note.set_text("Encrypted DNS turned back on. Waiting for the privacy service to check it."),
                    Ok(()) => note.set_text("Setting saved. Waiting for the privacy service to check it."),
                    Err(message) => note.set_text(&message),
                }
            });
        });
    }

    let fresh = label("Checking…", "dash-note");

    let reapply = gtk4::Button::with_label("Re-apply settings");
    reapply.add_css_class("pill");
    let reapply_note = label("Asks for an administrator password.", "dash-note");
    reapply_note.set_xalign(1.0);
    let actions = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    actions.set_valign(gtk4::Align::Center);
    actions.set_halign(gtk4::Align::End);
    reapply.set_halign(gtk4::Align::End);
    actions.append(&reapply);
    actions.append(&reapply_note);

    // Summary card: a count of what is in place and one segment per setting. Not a score.
    let sum_dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    sum_dot.add_css_class("dot");
    sum_dot.set_valign(gtk4::Align::Center);
    let sum_title = label("Checking…", "dash-sum-title");
    let sum_head = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    sum_head.append(&sum_dot);
    sum_head.append(&sum_title);
    let seg_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    seg_row.set_homogeneous(true);
    seg_row.set_halign(gtk4::Align::Start);
    seg_row.set_size_request(360, -1);
    let mut segs = Vec::new();
    for _ in 0..6 {
        let s = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        s.add_css_class("seg");
        seg_row.append(&s);
        segs.push(s);
    }
    let sum_col = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    sum_col.set_hexpand(true);
    sum_col.append(&sum_head);
    sum_col.append(&seg_row);
    sum_col.append(&fresh);
    let sum_card = gtk4::Box::new(gtk4::Orientation::Horizontal, 24);
    sum_card.add_css_class("dash-card");
    sum_card.add_css_class("dash-summary");
    sum_card.set_margin_bottom(16);
    sum_card.append(&sum_col);
    sum_card.append(&actions);
    let summary = Summary { dot: sum_dot, title: sum_title, segs };

    let tech = label("", "mono");
    tech.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    tech.set_selectable(true);
    let expander = gtk4::Expander::new(Some("Technical details"));
    expander.set_child(Some(&tech));
    expander.set_margin_top(24);

    let overview_body = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    overview_body.append(&sum_card);
    overview_body.append(&rows_box);
    overview_body.append(&expander);
    let overview = page("Privacy", "What Nizho has set up on this computer. Covers only what's listed here.",
                        &overview_body);

    // ── Activity ─────────────────────────────────────────────────────────────
    let timeline_content = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    populate_timeline(&timeline_content);
    let activity = page("Activity", "What Nizho recorded on this computer. It stays here: Nizho doesn't send it anywhere.", &timeline_content);

    // ── Health (nizho-pulse: read-only, estimates labelled as such) ───────────
    let (health_group, health_rows) = build_health_group();
    let health = page("Health", "Watched locally on this computer. Predictions are estimates, never certainties.", &health_group);

    // ── Updates & recovery ───────────────────────────────────────────────────
    let upd_rows = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    upd_rows.add_css_class("dash-list");
    let mut upd_vals = Vec::new();
    for t in ["Installed version", "Downloaded update", "Restart needed", "Previous version"] {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        row.add_css_class("dash-row");
        let k = label(t, "dash-row-title");
        k.set_hexpand(true);
        let v = gtk4::Label::new(Some("Checking…"));
        v.add_css_class("state");
        v.set_wrap(true);
        v.set_xalign(1.0);
        row.append(&k);
        row.append(&v);
        upd_rows.append(&row);
        upd_vals.push(v);
    }
    let upd_note = label(
        "Switching back to the previous version changes the system and its settings, \
         not the files in your home folder. Older copies of personal files are not restored. \
         What you changed since the update is undone: the old sign-in password is valid again, and \
         Remote login or Phone linking can be on again.",
        "dash-note",
    );
    upd_note.set_margin_top(16);
    let upd_stamp = label("", "dash-note");
    upd_stamp.set_margin_top(16);
    let upd_err = label("", "dash-note");
    upd_err.set_visible(false);
    upd_err.set_margin_top(8);
    let open_updates = gtk4::Button::with_label("Open Updates");
    open_updates.add_css_class("pill");
    open_updates.set_halign(gtk4::Align::Start);
    open_updates.set_margin_top(20);
    open_updates.connect_clicked(|_| { let _ = std::process::Command::new("nizho-update").spawn(); });
    let upd_body = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    upd_body.append(&upd_rows);
    upd_body.append(&upd_stamp);
    upd_body.append(&upd_note);
    upd_body.append(&upd_err);
    upd_body.append(&open_updates);
    let updates = page("Updates & recovery", "Which version of Nizho is running, and what you can go back to.", &upd_body);

    // ── navigation: sidebar + content, with Plasma's real window controls ───
    let stack = gtk4::Stack::new();
    stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
    let pages: [(&str, &str, &str, &gtk4::ScrolledWindow); 4] = [
        ("overview", "Overview", "security-high-symbolic", &overview),
        ("activity", "Activity", "document-open-recent-symbolic", &activity),
        ("health", "Health", "computer-symbolic", &health),
        ("updates", "Updates & recovery", "system-software-update-symbolic", &updates),
    ];
    let list = gtk4::ListBox::new();
    list.add_css_class("navigation-sidebar");
    for (id, title, icon, w) in pages {
        stack.add_named(w, Some(id));
        let r = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        r.set_margin_top(6);
        r.set_margin_bottom(6);
        r.append(&make_icon(icon));
        r.append(&gtk4::Label::new(Some(title)));
        let row = gtk4::ListBoxRow::new();
        row.set_child(Some(&r));
        row.set_widget_name(id);
        list.append(&row);
    }
    {
        let (stack, tc, tx) = (stack.clone(), timeline_content.clone(), tx.clone());
        list.connect_row_selected(move |_, row| {
            let Some(row) = row else { return };
            let id = row.widget_name();
            stack.set_visible_child_name(&id);
            match id.as_str() {
                "activity" => populate_timeline(&tc),
                "updates" => fetch_updates(tx.clone()),
                _ => {}
            }
        });
    }
    list.select_row(list.row_at_index(0).as_ref());

    let side_tb = adw::ToolbarView::new();
    let side_hb = adw::HeaderBar::new();
    side_hb.set_show_end_title_buttons(false);
    side_hb.set_title_widget(Some(&adw::WindowTitle::new("Nizho", "")));
    side_tb.add_top_bar(&side_hb);
    side_tb.set_content(Some(&list));
    let side_page = adw::NavigationPage::new(&side_tb, "Nizho");

    let content_tb = adw::ToolbarView::new();
    let content_hb = adw::HeaderBar::new();
    content_hb.set_title_widget(Some(&adw::WindowTitle::new("Privacy Dashboard", "")));
    content_tb.add_top_bar(&content_hb);
    content_tb.set_content(Some(&stack));
    let content_page = adw::NavigationPage::new(&content_tb, "Privacy Dashboard");

    let split = adw::NavigationSplitView::new();
    split.set_sidebar(Some(&side_page));
    split.set_content(Some(&content_page));
    split.set_min_sidebar_width(200.0);
    split.set_max_sidebar_width(240.0);
    connect_collapsed_navigation(&list, &split);
    {
        let bp = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 600sp").expect("breakpoint"));
        bp.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(bp);
    }

    let toast_overlay = adw::ToastOverlay::new();
    toast_overlay.set_child(Some(&split));
    window.set_content(Some(&toast_overlay));

    // Keyboard: Ctrl+1..4 switch pages.
    {
        let keys = gtk4::EventControllerKey::new();
        let (list, split) = (list.clone(), split.clone());
        keys.connect_key_pressed(move |_, key, _, m| {
            use gtk4::gdk::Key;
            if m.contains(gtk4::gdk::ModifierType::CONTROL_MASK) {
                let i = match key { Key::_1 => 0, Key::_2 => 1, Key::_3 => 2, Key::_4 => 3, _ => return glib::Propagation::Proceed };
                list.select_row(list.row_at_index(i).as_ref());
                split.set_show_content(true);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        window.add_controller(keys);
    }

    {
        let (tx, reapply2) = (tx.clone(), reapply.clone());
        reapply.connect_clicked(move |_| {
            reapply2.set_sensitive(false);
            call_enforce_all(tx.clone());
        });
    }

    // ── updater ──────────────────────────────────────────────────────────────
    // The skeleton chips last until nizhod's first answer, at most 3 s; then the plain, honest
    // "can't check right now" state shows (the same one a failed answer gives).
    let answered = std::rc::Rc::new(std::cell::Cell::new(false));
    {
        let (answered, rows6, summary, fresh, tech) =
            (answered.clone(), [dns.clone(), mac.clone(), host.clone(), ipv6.clone(), sandbox.clone(), fw.clone()], summary.clone(), fresh.clone(), tech.clone());
        glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
            if !answered.get() {
                let [a, b, c, d, e, f] = &rows6;
                apply_privacy(&DashboardState::default(), [a, b, c, d, e, f], &summary, &fresh, &tech);
            }
        });
    }
    Box::new(move |update: StateUpdate| match update {
        StateUpdate::Full(s) => {
            answered.set(true);
            apply_privacy(&s, [&dns, &mac, &host, &ipv6, &sandbox, &fw], &summary, &fresh, &tech);
            update_dns_box(&s, &dns_revealer, &dns_note, &dns_btn, &dns_target);
            apply_health(&s.reliability, &health_rows);
        }
        StateUpdate::EnforceResult(r) => {
            reapply.set_sensitive(true);
            let msg = match r {
                Ok(()) => "Settings re-applied. Statuses update after the next check.".to_string(),
                Err(e) => format!("Couldn't re-apply settings: {e}"),
            };
            toast_overlay.add_toast(adw::Toast::new(&msg));
        }
        StateUpdate::Updates(r) => apply_updates(r, &upd_vals, &upd_err, &upd_stamp),
    })
}

#[cfg(test)]
mod presentation_tests {
    use super::*;

    #[test]
    fn the_firewall_line_names_the_open_port_of_a_transfer() {
        let line = |open| firewall_words(&DashboardState { transfer_port: open, ..Default::default() });
        assert_eq!(line(false), nizho_shell_common::FIREWALL_WORDS);
        assert!(line(true).starts_with("Rejects connections from other computers, except one port that Phone Transfer has open now. At home"), "{}", line(true));
    }

    /// The pill behind a state is as wide as its words and sits at the row's end; the room for the longest words stays.
    #[test]
    #[ignore = "requires a display; run with xvfb-run and --ignored"]
    fn the_pill_of_a_state_is_as_wide_as_its_words() {
        adw::init().expect("GTK display for the row test");
        load_css();
        let list = gtk4::FlowBox::new();
        let row = SettingRow::new(&list, "Encrypted DNS", "Looks up website names over an encrypted connection.");
        let window = gtk4::Window::builder().default_width(900).default_height(300).child(&list).build();
        window.present();
        let settle = || {
            let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
            while std::time::Instant::now() < until {
                glib::MainContext::default().iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        let mut rooms = Vec::new();
        for st in [Row::Configured, Row::Paused, Row::Stale, Row::Missing] {
            row.set(st);
            settle();
            let at = row.state.compute_bounds(&row.slot).expect("the state is in its slot");
            // The words as drawn, and style.css's 10 px of padding on each side of them.
            let words = row.state.layout().pixel_size().0;
            assert!(words > 0 && (at.width().round() as i32 - words - 20).abs() <= 1, "{st:?}: the pill is {} wide, its words {words}", at.width());
            assert_eq!((at.x() + at.width()).round() as i32, row.slot.width(), "{st:?}: at the end of the row");
            rooms.push(row.slot.width());
        }
        row.set(Row::Configured);
        settle();
        assert!(rooms[0] > row.state.layout().pixel_size().0 + 20, "room for longer words than Configured is kept");
        assert_eq!(rooms[..3], [rooms[0]; 3], "the words beside it do not wrap again when the state changes");
        window.destroy();
    }

    #[test]
    #[ignore = "requires a display; run with xvfb-run and --ignored"]
    fn collapsed_sidebar_opens_content_even_when_reselecting_the_same_page() {
        adw::init().expect("GTK display for navigation test");
        let list = gtk4::ListBox::new();
        let row = gtk4::ListBoxRow::new();
        list.append(&row);
        let split = adw::NavigationSplitView::new();
        split.set_sidebar(Some(&adw::NavigationPage::new(&list, "Pages")));
        split.set_content(Some(&adw::NavigationPage::new(&gtk4::Label::new(Some("Privacy")), "Privacy")));
        split.set_collapsed(true);
        connect_collapsed_navigation(&list, &split);
        for _ in 0..2 {
            split.set_show_content(false);
            list.emit_by_name::<()>("row-activated", &[&row]);
            assert!(split.shows_content());
        }
    }
}

/// The firewall's line, which names the port Phone Transfer has open.
fn firewall_words(s: &DashboardState) -> String {
    nizho_shell_common::send_port::rejects(nizho_shell_common::FIREWALL_WORDS, s.transfer_port)
}

fn apply_privacy(s: &DashboardState, rows: [&SettingRow; 6], summary: &Summary, fresh: &gtk4::Label, tech: &gtk4::Label) {
    let now = now_secs();
    let shown = setting_rows(s, now);
    rows[0].does.set_text(dns_does(s, now));
    rows[5].does.set_text(&firewall_words(s));
    for (r, st) in rows.into_iter().zip(shown) {
        r.set(st);
    }
    fresh.set_text(&checked_text(s, now));
    if !s.available {
        summary.set(&shown, None);
        tech.set_text("Service: org.nizho.nizhod on the system D-Bus — not reachable");
        return;
    }
    summary.set(&shown, exceptions_note(s.phone_link_at_home, s.remote_login_at_home));
    tech.set_text(&format!(
        "Service    org.nizho.nizhod (system D-Bus, read-only properties)\n\
         nizhod::dns       DnsStatus = {}\n\
         nizhod::mac       MacRandomization = {}\n\
         nizhod::hostname  HostnamePrivacy = {}\n\
         nizhod::ipv6      Ipv6Privacy = {}\n\
         nizhod::sandbox   SandboxStatus = {}, BrowserSandbox = {}\n\
         nizhod::firewall  Firewall = {}\n\
         LastCheck  {}",
        s.dns_status.as_str(), s.mac_randomization, s.hostname_privacy, s.ipv6_privacy,
        s.sandbox_status.as_str(), s.browser_sandbox.as_str(), s.firewall, last_check_text(s.last_check),
    ));
}

fn apply_updates(r: Result<(UpdateStatus, std::time::SystemTime), String>, vals: &[gtk4::Label], err: &gtk4::Label,
                 stamp: &gtk4::Label) {
    match r {
        Ok((u, read_at)) => {
            err.set_visible(false);
            // The status is published by a service every hour. The time shown is the one the
            // content above was read with, never a fresh look at a file that may have changed since.
            let published = read_at.duration_since(std::time::UNIX_EPOCH).ok()
                .and_then(|d| glib::DateTime::from_unix_local(d.as_secs() as i64).ok());
            stamp.set_text(&match published {
                Some(dt) => format!("Status as of {}, refreshed every hour. It shows what is installed on this computer; it does not check the internet.", clock_text(&dt)),
                None => "It shows what is installed on this computer; it does not check the internet.".to_string(),
            });
            let ver = |d: &nizho_update::status::Deployment| {
                d.version.clone().or_else(|| d.image.clone()).unwrap_or_else(|| "Unknown".into())
            };
            vals[0].set_text(&ver(&u.installed));
            vals[1].set_text(&match &u.staged {
                Some(d) if d.download_only => format!("{} (downloaded, not yet applied)", ver(d)),
                Some(d) => ver(d),
                None => "None".into(),
            });
            vals[2].set_text(if u.restart_needed { "Yes" } else { "No" });
            let left = nizho_update::status::read_left();
            vals[3].set_text(nizho_update::status::previous_words_with(&u, nizho_update::status::read_failed().as_ref(), left.as_ref()));
            // Which version starts next when it is not the one in use, or the version that is held back after
            // going back: the sentence of the Updates app, where the button for it is.
            if let Some(back) = nizho_update::status::back(&u, left.as_ref()) {
                err.set_text(&nizho_update::status::back_words(&u, &back));
                err.set_visible(true);
            }
        }
        Err(e) => {
            stamp.set_text("");
            for v in vals { v.set_text("—"); }
            err.set_text(&format!("Couldn't read the update status ({e}). Open Updates to check."));
            err.set_visible(true);
        }
    }
}

// --- per-network encrypted-DNS exception --------------------------------------

type DnsTarget = std::rc::Rc<std::cell::RefCell<Option<(DnsMode, Net)>>>;

fn update_dns_box(s: &DashboardState, bx: &gtk4::Revealer, note: &gtk4::Label, btn: &gtk4::Button, target: &DnsTarget) {
    let mode = dns_choice(s);
    let Some(mode) = mode else {
        bx.set_reveal_child(false);
        DNS_BOX_LAST.with(|l| l.set((0, None)));
        return;
    };
    // The networks are looked up (nmcli) once for each check of the service, not on every refresh.
    let asked = (s.last_check, Some(mode));
    if DNS_BOX_LAST.with(|l| l.replace(asked) == asked) { return; }
    let state = s.clone();
    let (bx, note, btn, target) = (bx.clone(), note.clone(), btn.clone(), target.clone());
    glib::spawn_future_local(async move {
        let nets = gtk4::gio::spawn_blocking(Nets::read).await.unwrap_or_default();
        let Some(net) = nets.for_choice(&state, mode) else { bx.set_reveal_child(false); return };
        let own = dns_server_words(&state, &nets).filter(|_| mode == DnsMode::Restore);
        note.set_text(&own.unwrap_or_else(|| dns_box_note(&state.dns_status, mode, net, &nets.server)));
        btn.set_label(&dns_box_button(mode, net, &nets.server));
        *target.borrow_mut() = Some((mode, net.clone()));
        bx.set_reveal_child(true);
    });
}

thread_local!(static DNS_BOX_LAST: std::cell::Cell<(u64, Option<DnsMode>)> = const { std::cell::Cell::new((0, None)) });

