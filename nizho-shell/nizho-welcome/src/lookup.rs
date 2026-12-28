//! The calls to `nizho`: what a picked app can reach, what the picks would download, and starting
//! to install them. Everything runs beside the window. Nothing is asked before the first pick.

use crate::apps::{self, Size};
use gtk4::{gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::rc::Rc;
use std::time::Duration;

pub const PROGRAM: &str = "nizho";
/// After the last change of the picks.
const SETTLE: Duration = Duration::from_millis(300);
const GIVE_UP: Duration = Duration::from_secs(20);
/// The exit status of `nizho info` and `nizho size` when Flathub could not be reached.
const NO_ANSWER: i32 = 3;

/// Counts the changes; an answer that was asked for before the last change is not used.
#[derive(Default)]
pub struct Turn(Cell<u64>);

impl Turn {
    pub fn next(&self) -> u64 {
        self.0.set(self.0.get() + 1);
        self.0.get()
    }
    pub fn is(&self, turn: u64) -> bool {
        self.0.get() == turn
    }
}

/// What has been found out so far.
#[derive(Default)]
pub struct Found {
    /// Permission texts by app, kept once read. None: the last try for it failed.
    pub reach: HashMap<String, Option<String>>,
    pub size: Size,
}

#[derive(Default)]
struct State {
    turn: Turn,
    child: RefCell<Option<gio::Subprocess>>,
    found: RefCell<Found>,
}

#[derive(Clone, Default)]
pub struct Lookup(Rc<State>);

impl Found {
    /// What each of these can reach has been read, or the try has failed.
    pub fn read_all<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> bool {
        ids.into_iter().all(|id| self.reach.contains_key(id))
    }
}

enum Failed {
    /// Flathub could not be reached.
    NoAnswer,
    Other,
}

/// The program's output, or why there is none.
async fn run(state: &State, args: &[&str]) -> Result<String, Failed> {
    let argv: Vec<&OsStr> = std::iter::once(PROGRAM).chain(args.iter().copied()).map(OsStr::new).collect();
    let child = gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE)
        .map_err(|_| Failed::Other)?;
    state.child.replace(Some(child.clone()));
    let (out, _) = child.communicate_utf8_future(None).await.map_err(|_| Failed::Other)?;
    if child.is_successful() {
        Ok(out.map(String::from).unwrap_or_default())
    } else if child.has_exited() && child.exit_status() == NO_ANSWER {
        Err(Failed::NoAnswer)
    } else {
        Err(Failed::Other)
    }
}

impl Lookup {
    pub fn found(&self) -> std::cell::Ref<'_, Found> {
        self.0.found.borrow()
    }

    /// Ends the call that is running, if any, and drops its answer.
    pub fn stop(&self) {
        self.0.turn.next();
        if let Some(child) = self.0.child.take() {
            child.force_exit();
        }
    }

    /// The picks changed: `shown` is the app the lower part is about, `ids` all that are picked.
    /// `changed` is called whenever there is something new to show.
    pub fn picked(&self, shown: Option<String>, ids: Vec<String>, changed: Rc<dyn Fn()>) {
        self.stop();
        let turn = self.0.turn.next();
        {
            let mut found = self.0.found.borrow_mut();
            found.size = if ids.is_empty() { Size::Nothing } else { Size::Looking };
            // A read that failed is tried again.
            found.reach.retain(|_, text| text.is_some());
        }
        changed();
        let Some(shown) = shown else { return };

        let (me, late) = (self.clone(), changed.clone());
        let apps = ids.clone();
        glib::timeout_add_local_once(GIVE_UP, move || {
            if !me.0.turn.is(turn) {
                return;
            }
            let waiting = me.0.found.borrow().size == Size::Looking;
            if waiting {
                me.stop();
                let mut found = me.0.found.borrow_mut();
                // Not one answer about any pick in all this time: Flathub did not answer.
                let heard = apps.iter().any(|app| found.reach.get(app).is_some_and(Option::is_some));
                found.size = if heard { Size::Unknown } else { Size::NoAnswer };
                for app in &apps {
                    found.reach.entry(app.clone()).or_insert(None);
                }
                drop(found);
                late();
            }
        });

        let me = self.clone();
        glib::spawn_future_local(async move {
            let state = &me.0;
            glib::timeout_future(SETTLE).await;
            if !state.turn.is(turn) {
                return;
            }
            // One after the other: each may be the one that adds Flathub to a new account.
            // The app on show first, then any other pick not read yet: Install waits for them all.
            for app in std::iter::once(&shown).chain(ids.iter().filter(|&id| *id != shown)) {
                if !state.found.borrow().reach.contains_key(app) {
                    let text = run(state, &["info", app, "--raw"]).await;
                    if !state.turn.is(turn) {
                        return;
                    }
                    if matches!(text, Err(Failed::NoAnswer)) {
                        // The others would fail the same way, each after its own wait.
                        let mut found = state.found.borrow_mut();
                        for app in &ids {
                            found.reach.entry(app.clone()).or_insert(None);
                        }
                        found.size = Size::NoAnswer;
                        drop(found);
                        changed();
                        return;
                    }
                    state.found.borrow_mut().reach.insert(app.clone(), text.ok());
                    changed();
                }
            }
            let args: Vec<&str> = std::iter::once("size").chain(ids.iter().map(String::as_str)).collect();
            let size = match run(state, &args).await {
                Ok(out) => apps::read_size(&out),
                Err(Failed::NoAnswer) => Size::NoAnswer,
                Err(Failed::Other) => Size::Unknown,
            };
            if !state.turn.is(turn) {
                return;
            }
            state.found.borrow_mut().size = size;
            changed();
        });
    }
}

/// Asks `nizho` to install the picks in the background. True when it has taken them.
pub async fn queue(ids: &[String]) -> bool {
    let argv: Vec<&OsStr> = [PROGRAM, "queue"].into_iter().chain(ids.iter().map(String::as_str)).map(OsStr::new).collect();
    let Ok(child) = gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE) else { return false };
    child.wait_future().await.is_ok() && child.is_successful()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_from_before_the_last_change_is_late() {
        let turn = Turn::default();
        let first = turn.next();
        assert!(turn.is(first));
        let second = turn.next();
        assert!(!turn.is(first) && turn.is(second));
    }

    /// The real lookup with a stand-in for `nizho` whose size call hangs: the call that a new pick
    /// ends has no say any more. The only test that runs a main loop or changes PATH.
    #[test]
    fn a_size_call_that_a_new_pick_ended_says_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nizho-welcome-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join(PROGRAM);
        std::fs::write(&script, "#!/bin/sh\n[ \"$1\" = size ] && exec /usr/bin/sleep 5\necho x\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("PATH", &dir);
        let context = glib::MainContext::default();
        let _owned = context.acquire().unwrap();
        let go_on = |millis| {
            let until = std::time::Instant::now() + Duration::from_millis(millis);
            while std::time::Instant::now() < until {
                context.iteration(false);
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let lookup = Lookup::default();
        let pick = |ids: &[&str]| lookup.picked(Some(ids[0].into()), ids.iter().map(|i| i.to_string()).collect(), Rc::new(|| {}));
        pick(&["a"]);
        go_on(900);
        assert!(lookup.found().reach.contains_key("a") && lookup.0.child.borrow().is_some(), "the size call is running");
        pick(&["a", "b"]);
        go_on(150);
        assert!(lookup.found().size == Size::Looking, "the ended call's answer was shown");
        lookup.stop();
        go_on(100);

        // Picks made faster than they are read: each is read before the last one's turn ends,
        // one that could not be read counts as tried.
        std::fs::write(&script, "#!/bin/sh\n[ \"$1 $2\" = \"info d\" ] && exit 1\necho x\n").unwrap();
        pick(&["c"]);
        pick(&["c", "d", "e"]);
        assert!(!lookup.found().read_all(["c", "d", "e"]));
        go_on(1200);
        assert!(lookup.found().read_all(["c", "d", "e"]));
        assert!(lookup.found().reach["d"].is_none() && lookup.found().reach["e"].is_some());

        // Flathub not reached, from a read or from the size call; a failure of another kind is not that.
        for (script_body, said) in [
            ("exit 3\n", Size::NoAnswer),
            ("[ \"$1\" = size ] && exit 3\necho x\n", Size::NoAnswer),
            ("exit 1\n", Size::Unknown),
        ] {
            std::fs::write(&script, format!("#!/bin/sh\n{script_body}")).unwrap();
            let lookup = Lookup::default();
            lookup.picked(Some("f".into()), vec!["f".into(), "g".into()], Rc::new(|| {}));
            go_on(900);
            assert!(lookup.found().size == said, "{script_body:?}");
            assert!(lookup.found().read_all(["f", "g"]), "{script_body:?}: the button must not stay off");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
