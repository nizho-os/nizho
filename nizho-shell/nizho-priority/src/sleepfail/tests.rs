use super::*;

#[test]
fn a_new_failure_is_due_once() {
    assert_eq!(due(Some("1060\n"), None, "b1"), Some("b1 1060".into()));
    assert_eq!(due(Some("1060\n"), Some("b1 1060\n"), "b1"), None);
    // A later failure, or the same number after another start of the computer, is a new one.
    assert_eq!(due(Some("2000\n"), Some("b1 1060\n"), "b1"), Some("b1 2000".into()));
    assert_eq!(due(Some("1060\n"), Some("b1 1060\n"), "b2"), Some("b2 1060".into()));
}

#[test]
fn no_mark_or_a_broken_one_tells_nothing() {
    for mark in [None, Some(""), Some("\n"), Some("x y"), Some("10 60"), Some("-5")] {
        assert_eq!(due(mark, None, "b1"), None, "{mark:?}");
    }
}

#[test]
fn what_was_told_is_remembered_on_disk() {
    let dir = std::env::temp_dir().join(format!("nizho-sleepfail-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let marks = Marks { mark: dir.join("mark"), told: dir.join("state/nizho/told"), boot: "b1".into() };
    assert_eq!(marks.due(), None);
    std::fs::write(&marks.mark, "1060\n").unwrap();
    let this = marks.due().unwrap();
    marks.remember(&this).unwrap();
    assert_eq!(marks.due(), None);
    std::fs::write(&marks.mark, "1500\n").unwrap();
    assert_eq!(marks.due(), Some("b1 1500".into()));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_words() {
    assert_eq!(TEXT, "This computer could not go to sleep and stayed on while the lid was closed.");
    assert_eq!(TITLE, "Sleep did not work");
}
