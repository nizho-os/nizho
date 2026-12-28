//! The decisions, with nothing that talks to the system.

/// The answer to one question about the computer. `None`: an error, or no answer in time.
pub type Answer = Option<bool>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Locked,
    ReduceMotion,
    Inhibited,
    Captured,
    Meeting,
    FullScreen,
    /// Phone Transfer shows its code or sends a file.
    Transfer,
}

/// What is asked before the saver starts. `true` means "in the way".
#[derive(Debug, Clone, Copy)]
pub struct Start {
    pub locked: Answer,
    pub reduce_motion: Answer,
    pub inhibited: Answer,
    pub captured: Answer,
    pub meeting: Answer,
    pub full_screen: Answer,
    pub transfer: Answer,
}

impl Start {
    /// Why it may not start, or `None`. A question with no answer counts as "in the way".
    pub fn blocked(&self) -> Option<Blocked> {
        first([
            (Reason::Locked, self.locked),
            (Reason::ReduceMotion, self.reduce_motion),
            (Reason::Inhibited, self.inhibited),
            (Reason::Captured, self.captured),
            (Reason::Meeting, self.meeting),
            (Reason::FullScreen, self.full_screen),
            (Reason::Transfer, self.transfer),
        ])
    }
}

/// What keeps being asked while it shows.
#[derive(Debug, Clone, Copy)]
pub struct Showing {
    pub locked: Answer,
    pub inhibited: Answer,
    pub captured: Answer,
    pub meeting: Answer,
}

impl Showing {
    pub fn ends(&self) -> Option<Blocked> {
        first([
            (Reason::Locked, self.locked),
            (Reason::Inhibited, self.inhibited),
            (Reason::Captured, self.captured),
            (Reason::Meeting, self.meeting),
        ])
    }
}

/// What is in the way, and whether that was the answer or there was none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blocked {
    pub reason: Reason,
    pub answered: bool,
}

/// Settings reads this after a preview.
impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}{}", self.reason, if self.answered { "" } else { ", no answer" })
    }
}

/// What is known to be in the way comes before what is not known.
fn first<const N: usize>(answers: [(Reason, Answer); N]) -> Option<Blocked> {
    [Some(true), None].into_iter().find_map(|wanted| {
        let (reason, answer) = answers.iter().find(|(_, a)| *a == wanted)?;
        Some(Blocked { reason: *reason, answered: answer.is_some() })
    })
}

/// The keyboard is given back only when it is certain the screen is not locked and was not being
/// locked: it is never taken from the lock screen.
pub fn may_give_back(locked: Answer, lock_seen: bool) -> bool {
    !lock_seen && locked == Some(false)
}

/// `[KDE] AnimationDurationFactor=0` in this kdeglobals text; `None` when it does not say.
pub fn reduced_motion(kdeglobals: &str) -> Option<bool> {
    let mut section = "";
    for line in kdeglobals.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix('[') {
            section = rest.strip_suffix(']').unwrap_or("");
        } else if let Some((key, value)) = line.split_once('=') {
            // "[$i]" after a key is KDE's "may not be changed" mark.
            if section == "KDE" && key.trim().trim_end_matches("[$i]") == "AnimationDurationFactor" {
                return Some(value.trim().parse::<f64>().is_ok_and(|f| f == 0.0));
            }
        }
    }
    None
}

/// A KWin window id, `{8-4-4-4-12}` hex. Only such text goes into a script.
pub fn window_id(text: &str) -> Option<&str> {
    let inner = text.strip_prefix('{')?.strip_suffix('}')?;
    let groups: Vec<&str> = inner.split('-').collect();
    let good = groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()));
    good.then_some(text)
}

/// Our exit code from the view's: 0 shown, 3 no graphics, 4 not shown. A view ended by a signal
/// counts as shown.
pub fn exit_code(view: Option<i32>) -> u8 {
    match view {
        Some(0) | None => 0,
        Some(3) => 3,
        Some(4) => 4,
        Some(_) => 1,
    }
}

/// Whether the view must be kept to Mesa's EGL, given the kernel driver of the card KWin draws
/// with. The `nvidia` driver brings its own EGL; every other card is drawn by Mesa, and there
/// NVIDIA's library has no business being loaded (it could wake a sleeping second card). With no
/// known card nothing is changed.
pub fn keep_to_mesa(compositor_driver: Option<&str>) -> bool {
    compositor_driver.is_some_and(|d| d != "nvidia")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAR: Start = Start {
        locked: Some(false),
        reduce_motion: Some(false),
        inhibited: Some(false),
        captured: Some(false),
        meeting: Some(false),
        full_screen: Some(false),
        transfer: Some(false),
    };

    #[test]
    fn each_reason_alone_blocks_and_so_does_no_answer() {
        assert_eq!(CLEAR.blocked(), None);
        type Put = fn(&mut Start, Answer);
        let set: [(Reason, Put); 7] = [
            (Reason::Locked, |s, a| s.locked = a),
            (Reason::ReduceMotion, |s, a| s.reduce_motion = a),
            (Reason::Inhibited, |s, a| s.inhibited = a),
            (Reason::Captured, |s, a| s.captured = a),
            (Reason::Meeting, |s, a| s.meeting = a),
            (Reason::FullScreen, |s, a| s.full_screen = a),
            (Reason::Transfer, |s, a| s.transfer = a),
        ];
        for (reason, put) in set {
            for answer in [Some(true), None] {
                let mut s = CLEAR;
                put(&mut s, answer);
                assert_eq!(s.blocked(), Some(Blocked { reason, answered: answer.is_some() }), "{answer:?}");
            }
        }
    }

    #[test]
    fn what_is_not_known_is_said_to_be_so_and_comes_after_what_is() {
        let unknown = Start { captured: None, ..CLEAR };
        assert_eq!(unknown.blocked().unwrap().to_string(), "Captured, no answer");
        assert_eq!(Start { meeting: Some(true), ..unknown }.blocked().unwrap().to_string(), "Meeting");
    }

    #[test]
    fn each_reason_arriving_ends_it() {
        let clear = Showing { locked: Some(false), inhibited: Some(false), captured: Some(false), meeting: Some(false) };
        assert_eq!(clear.ends(), None);
        for answer in [Some(true), None] {
            let why = |reason| Some(Blocked { reason, answered: answer.is_some() });
            assert_eq!(Showing { locked: answer, ..clear }.ends(), why(Reason::Locked));
            assert_eq!(Showing { inhibited: answer, ..clear }.ends(), why(Reason::Inhibited));
            assert_eq!(Showing { captured: answer, ..clear }.ends(), why(Reason::Captured));
            assert_eq!(Showing { meeting: answer, ..clear }.ends(), why(Reason::Meeting));
        }
    }

    #[test]
    fn the_keyboard_is_never_taken_from_the_lock_screen() {
        assert!(may_give_back(Some(false), false));
        assert!(!may_give_back(Some(false), true));
        assert!(!may_give_back(Some(true), false));
        assert!(!may_give_back(None, false));
    }

    #[test]
    fn reduce_motion_is_read_from_the_kde_group_only() {
        assert_eq!(reduced_motion("[KDE]\nAnimationDurationFactor=0\n"), Some(true));
        assert_eq!(reduced_motion("[KDE]\nAnimationDurationFactor[$i]=0.0\n"), Some(true));
        assert_eq!(reduced_motion("[KDE]\nAnimationDurationFactor=0.5\n"), Some(false));
        assert_eq!(reduced_motion("[General]\nAnimationDurationFactor=0\n"), None);
        assert_eq!(reduced_motion(""), None);
    }

    #[test]
    fn only_a_window_id_is_accepted() {
        assert!(window_id("{0a1b2c3d-0000-1111-2222-0123456789ab}").is_some());
        for bad in ["", "{}", "0a1b2c3d-0000-1111-2222-0123456789ab", "{0a1b2c3d-0000-1111-2222-0123456789a\"}",
                    "{0a1b2c3d-0000-1111-2222-0123456789ab}\"; x=1; \""] {
            assert!(window_id(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn exit_codes() {
        assert_eq!([Some(0), None, Some(3), Some(4), Some(1), Some(101)].map(exit_code), [0, 0, 3, 4, 1, 1]);
    }

    #[test]
    fn only_a_known_card_that_is_not_nvidia_keeps_the_view_to_mesa() {
        assert!(keep_to_mesa(Some("amdgpu")) && keep_to_mesa(Some("i915")) && keep_to_mesa(Some("xe")));
        assert!(keep_to_mesa(Some("nouveau")));
        assert!(!keep_to_mesa(Some("nvidia")));
        assert!(!keep_to_mesa(None));
    }
}
