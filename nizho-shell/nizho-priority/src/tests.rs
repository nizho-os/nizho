use super::*;
use std::sync::{Arc, Mutex};

const HEAD: &str = "0::/user.slice/user-1000.slice/user@1000.service";

fn app(rest: &str) -> Target {
    classify(&format!("{HEAD}/{rest}\n"))
}

fn dir(rest: &str) -> Target {
    Target::App(format!("user.slice/user-1000.slice/user@1000.service/{rest}"))
}

#[test]
fn app_scope_is_marked() {
    assert_eq!(app("app.slice/app-org.mozilla.firefox-4242.scope"), dir("app.slice/app-org.mozilla.firefox-4242.scope"));
}

#[test]
fn app_service_is_marked() {
    assert_eq!(app("app.slice/app-foo@autostart.service"), dir("app.slice/app-foo@autostart.service"));
}

#[test]
fn nested_main_scope_resolves_to_the_unit_above() {
    assert_eq!(
        app("app.slice/app-org.kde.konsole-3298.scope/main.scope"),
        dir("app.slice/app-org.kde.konsole-3298.scope")
    );
    assert_eq!(
        app("app.slice/app-org.kde.konsole-3298.scope/tab(1958).scope"),
        dir("app.slice/app-org.kde.konsole-3298.scope")
    );
}

#[test]
fn session_slice_and_other_slices_are_skipped() {
    assert_eq!(app("session.slice/plasma-kwin_wayland.service"), Target::Skip);
    assert_eq!(app("background.slice/foo.service"), Target::Skip);
    assert_eq!(classify("0::/user.slice/user-1000.slice/session-3.scope\n"), Target::Skip);
    assert_eq!(classify("0::/system.slice/app.slice/app-x.scope\n"), Target::Skip);
}

#[test]
fn a_unit_that_is_not_a_direct_child_or_not_app_is_skipped() {
    assert_eq!(app("app.slice/app-org.gnome.slice/app-x.scope"), Target::Skip);
    assert_eq!(app("app.slice/dbus-:1.5-org.x.service"), Target::Skip);
    assert_eq!(app("app.slice"), Target::Skip);
}

#[test]
fn desktop_pieces_are_never_marked() {
    for u in [
        "app-plasma\\x2dplasmashell@autostart.service",
        "app-org.kde.plasma.browser_integration-1.scope",
        "app-xdg\\x2ddesktop\\x2dportal.service",
        "app-kwin_wayland-9.scope",
        "app-nizho\\x2ddock@autostart.service",
        "app-nizho\\x2dprivacy\\x2ddots@autostart.service",
        "app-nizho\\x2dwheel@autostart.service",
        "app-org.nizho.Wheel-5.scope",
        "app-crystal\\x2ddock-77.scope",
    ] {
        assert_eq!(app(&format!("app.slice/{u}")), Target::Skip, "{u}");
    }
}

#[test]
fn other_lines_and_garbage_are_skipped() {
    assert_eq!(classify(""), Target::Skip);
    assert_eq!(classify("1:name=systemd:/x\n"), Target::Skip);
    assert_eq!(target_for_pid(0), Target::Skip);
    assert_eq!(target_for_pid(-5), Target::Skip);
}

#[test]
fn a_pid_that_is_gone_is_skipped() {
    assert_eq!(target_for_pid(i32::MAX), Target::Skip);
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Vec<(String, String)>>>);

impl Marker for Fake {
    fn set(&mut self, d: &str, v: &str) -> std::io::Result<()> {
        if d.contains("gone") {
            return Err(std::io::Error::from_raw_os_error(libc::ENOENT));
        }
        self.0.lock().unwrap().push((d.into(), v.into()));
        Ok(())
    }
}

fn now() -> i64 {
    123456
}

fn t(n: &str) -> Target {
    Target::App(n.into())
}

#[test]
fn focus_marks_new_app_active_and_old_one_inactive_with_a_timestamp() {
    let log = Fake::default();
    let mut f = Focus::new(log.clone(), now);
    f.focus(t("a"));
    f.focus(t("b"));
    let l = log.0.lock().unwrap().clone();
    assert_eq!(l, vec![("a".into(), "-1".into()), ("a".into(), "123456".into()), ("b".into(), "-1".into())]);
    assert_eq!(f.active(), Some("b"));
}

#[test]
fn same_app_again_and_desktop_pieces_write_nothing() {
    let log = Fake::default();
    let mut f = Focus::new(log.clone(), now);
    f.focus(t("a"));
    f.focus(t("a"));
    f.focus(Target::Skip);
    assert_eq!(log.0.lock().unwrap().len(), 1);
    assert_eq!(f.active(), Some("a"));
}

#[test]
fn stop_puts_back_what_it_touched_and_only_once() {
    let log = Fake::default();
    let mut f = Focus::new(log.clone(), now);
    f.focus(t("a"));
    f.deactivate();
    f.deactivate();
    let l = log.0.lock().unwrap().clone();
    assert_eq!(l, vec![("a".into(), "-1".into()), ("a".into(), "123456".into())]);
    assert_eq!(f.active(), None);
}

#[test]
fn a_cgroup_that_vanished_does_not_stick() {
    let log = Fake::default();
    let mut f = Focus::new(log.clone(), now);
    f.focus(t("gone-app"));
    assert_eq!(f.active(), None);
    f.focus(t("a"));
    f.focus(t("gone-2")); // marking fails after a was released
    assert_eq!(f.active(), None);
}

#[tokio::test(start_paused = true)]
async fn debounce_returns_only_the_last_value_after_quiet() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    tx.send(1).unwrap();
    tx.send(2).unwrap();
    let tx2 = tx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        tx2.send(3).unwrap();
    });
    let start = tokio::time::Instant::now();
    let v = debounce(&mut rx, Duration::from_millis(300)).await;
    assert_eq!(v, Some(3));
    assert!(start.elapsed() >= Duration::from_millis(500));
}

#[tokio::test(start_paused = true)]
async fn debounce_on_a_closed_channel_ends() {
    let (tx, mut rx) = mpsc::unbounded_channel::<i32>();
    tx.send(7).unwrap();
    drop(tx);
    assert_eq!(debounce(&mut rx, Duration::from_millis(300)).await, Some(7));
    assert_eq!(debounce(&mut rx, Duration::from_millis(300)).await, None);
}

#[test]
fn monotonic_clock_moves_forward() {
    let a = monotonic_micros();
    assert!(a > 0 && monotonic_micros() >= a);
}

#[test]
fn stale_front_marks_are_cleared_on_start() {
    let root = std::env::temp_dir().join(format!("nizho-prio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for d in ["app-a.scope", "app-b.scope", "app-c.scope"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let (a, b, c) = (root.join("app-a.scope"), root.join("app-b.scope"), root.join("app-c.scope"));
    if set_attr(&a, "-1").is_err() {
        // This filesystem has no user xattrs (tmpfs on older kernels): nothing to check here.
        let _ = std::fs::remove_dir_all(&root);
        return;
    }
    set_attr(&b, "-1").unwrap();
    set_attr(&c, "42").unwrap();
    assert_eq!(clear_stale(&root, 999), 2);
    assert_eq!(get_attr(&a).as_deref(), Some("999"));
    assert_eq!(get_attr(&b).as_deref(), Some("999"));
    assert_eq!(get_attr(&c).as_deref(), Some("42"));
    assert_eq!(clear_stale(&root, 1000), 0);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn clearing_a_missing_directory_does_nothing() {
    assert_eq!(clear_stale(Path::new("/nonexistent/nizho-prio"), 1), 0);
}

fn fake_proc(entries: &[(u32, Option<&str>, Option<&str>)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("prio-proc-{}-{:?}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&root);
    for (pid, exe, comm) in entries {
        let d = root.join(pid.to_string());
        std::fs::create_dir_all(&d).unwrap();
        if let Some(e) = exe {
            std::os::unix::fs::symlink(e, d.join("exe")).unwrap();
        }
        if let Some(c) = comm {
            std::fs::write(d.join("comm"), format!("{c}\n")).unwrap();
        }
    }
    root
}

fn mock_lookup(pid: Option<u32>) -> PidLookup {
    Arc::new(move |_sender| Box::pin(async move { pid }))
}

#[tokio::test]
async fn the_front_window_is_taken_from_the_window_manager() {
    let root = fake_proc(&[
        (10, Some("/usr/bin/nizhowm"), Some("nizhowm")),
        (12, None, Some("kwin_wayland")), // kwin_wayland's exe link is unreadable to its user
        (13, Some("/usr/bin/kwin_wayland (deleted)"), None),
    ]);
    for pid in [10, 12, 13] {
        assert!(FrontSender::new(mock_lookup(Some(pid)), &root).accepts(":1.5").await, "pid {pid}");
    }
}

#[tokio::test]
async fn the_front_window_is_refused_from_anyone_else() {
    let root = fake_proc(&[
        (20, Some("/home/u/bin/nizhowm"), Some("nizhowm")), // right name, wrong place
        (21, Some("/usr/bin/firefox"), Some("firefox")),
        (22, None, Some("firefox")),
        (23, None, None),
    ]);
    for pid in [Some(20), Some(21), Some(22), Some(23), Some(999), Some(0), None] {
        assert!(!FrontSender::new(mock_lookup(pid), &root).accepts(":1.9").await, "pid {pid:?}");
    }
}

#[tokio::test]
async fn only_a_sender_that_passed_is_remembered() {
    let root = fake_proc(&[(30, None, Some("kwin_wayland")), (31, None, Some("firefox"))]);
    let asked = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let count = asked.clone();
    let front = FrontSender::new(Arc::new(move |sender| {
        count.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move { Some(if sender == ":1.5" { 30 } else { 31 }) })
    }), &root);
    for _ in 0..3 { assert!(front.accepts(":1.5").await); }
    assert_eq!(asked.load(Ordering::Relaxed), 1);
    for _ in 0..2 { assert!(!front.accepts(":1.9").await); }
    assert_eq!(asked.load(Ordering::Relaxed), 3);
}

#[tokio::test]
async fn a_refusal_is_logged_once_for_each_name() {
    let mut procs = vec![(40, None, Some("kwin_wayland_wr")), (41, None, Some("kwin_wayland_wr")), (42, None, Some("two\nlines"))];
    let names: Vec<String> = (0..20).map(|n| format!("other{n}")).collect();
    procs.extend(names.iter().enumerate().map(|(n, name)| (50 + n as u32, None, Some(name.as_str()))));
    let front = FrontSender::new(mock_lookup(None), fake_proc(&procs));
    let line = front.refusal(Some(40)).expect("the first refusal is logged");
    assert!(line.contains("refused \"kwin_wayland_wr\" (process 40)"), "{line}");
    assert_eq!(front.refusal(Some(40)), None);
    assert_eq!(front.refusal(Some(41)), None);
    assert!(!front.refusal(Some(42)).unwrap().contains('\n'));
    assert!(front.refusal(None).unwrap().contains("unknown"));
    assert_eq!((50..70).filter(|pid| front.refusal(Some(*pid)).is_some()).count(), REFUSED_LOGGED - 3);
}

thread_local! { static LOG: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) }; }

/// Keeps what this thread logs; every test has its own thread.
struct Log;

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        LOG.with_borrow_mut(|log| log.extend_from_slice(bytes));
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

#[tokio::test]
async fn the_log_shows_who_was_refused_and_who_was_accepted() {
    let root = fake_proc(&[(60, None, Some("kwin_wayland_wr")), (61, None, Some("kwin_wayland"))]);
    // For the whole run, not for this thread: with a logger of its own a line could get lost
    // while another test, which has none, reached the same place in the program.
    tracing::subscriber::set_global_default(tracing_subscriber::fmt().with_ansi(false).with_writer(|| Log).finish()).unwrap();
    let front = FrontSender::new(Arc::new(|sender| Box::pin(async move { Some(if sender == ":1.6" { 60 } else { 61 }) })), &root);
    for _ in 0..3 { front.accepts(":1.6").await; }
    for _ in 0..3 { front.accepts(":1.7").await; }
    let text = String::from_utf8(LOG.take()).unwrap();
    assert_eq!(text.matches("refused \"kwin_wayland_wr\"").count(), 1, "{text}");
    assert_eq!(text.matches("the window manager (process 61)").count(), 1, "{text}");
}

mod screen_saver {
    use crate::idle::*;
    use std::time::Duration;

    fn plugged_in() -> Idle {
        let mut idle = Idle::new(true, 3);
        idle.charger = true;
        idle
    }

    #[test]
    fn idle_starts_it_once_and_input_stops_it() {
        let mut idle = plugged_in();
        assert_eq!(idle.event(Event::Input), None);
        assert_eq!(idle.event(Event::Idle), Some(Action::Start));
        assert_eq!(idle.event(Event::Idle), None, "one attempt for each idle period");
        assert_eq!(idle.event(Event::Input), Some(Action::Stop));
        assert_eq!(idle.event(Event::Idle), Some(Action::Start));
    }

    #[test]
    fn no_start_on_battery_in_a_meeting_or_switched_off_and_each_stops_it() {
        let changes: [fn(&mut Idle); 3] = [|i| i.charger = false, |i| i.meeting = true, |i| i.switch = false];
        for change in changes {
            let mut idle = plugged_in();
            change(&mut idle);
            assert!(!idle.watching());
            assert_eq!(idle.event(Event::Idle), None);
            assert_eq!(idle.settle(), None, "nothing to stop");
            let mut idle = plugged_in();
            assert_eq!(idle.event(Event::Idle), Some(Action::Start));
            assert_eq!(idle.settle(), None, "still watching");
            change(&mut idle);
            assert_eq!(idle.settle(), Some(Action::Stop));
            assert_eq!(idle.settle(), None);
        }
        // Power not known counts as battery.
        assert!(!Idle::new(true, 3).watching());
    }

    #[test]
    fn only_the_seven_times_are_kept_and_anything_else_means_three_minutes() {
        let dir = std::env::temp_dir().join(format!("nizho-idle-{}", std::process::id()));
        let file = dir.join("screen-saver-minutes");
        assert_eq!(load_minutes(&file), 3);
        for m in MINUTES {
            save(&file, &m.to_string()).unwrap();
            assert_eq!(load_minutes(&file), m);
        }
        for bad in ["0", "4", "31", "-5", "10 minutes", "", "999999999999"] {
            save(&file, bad).unwrap();
            assert_eq!(load_minutes(&file), 3, "{bad:?}");
        }
        let switch = dir.join("screen-saver");
        assert!(load_switch(&switch), "on until someone turns it off");
        save(&switch, "off").unwrap();
        assert!(!load_switch(&switch));
        save(&switch, "on").unwrap();
        assert!(load_switch(&switch));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_test_override_has_a_floor() {
        assert_eq!(wait_for(3, None), Duration::from_secs(180));
        assert_eq!(wait_for(30, Some("junk")), Duration::from_secs(1800));
        assert_eq!(wait_for(30, Some("20")), Duration::from_secs(20));
        assert_eq!(wait_for(30, Some("1")), Duration::from_secs(5));
    }
}
