// The launcher's open mark. Run: QT_QPA_PLATFORM=offscreen qmltestrunner -input tests/tst_launcher.qml
import QtQuick
import QtTest
import "../qml/Launcher.js" as Launcher

TestCase {
    name: "launcher"

    function test_esc_clears_the_mark() {
        var open = Launcher.clicked(false, [])
        compare(open, true)
        var ids = Launcher.report([], 7, true)
        open = Launcher.reported(open, ids)
        compare(open, true)
        ids = Launcher.report(ids, 7, false)   // Esc on an empty desktop: only the launcher knows
        compare(ids, [])
        compare(Launcher.reported(open, ids), false)
    }
    function test_a_second_click_closes() {
        compare(Launcher.clicked(true, [7]), false)
        compare(Launcher.clicked(true, []), false)   // clicked again before the first report came
    }
    function test_opened_from_the_top_bar() {
        var ids = Launcher.report([], 7, true)
        compare(Launcher.reported(false, ids), false)   // the dock's mark stays plain
        compare(Launcher.clicked(false, ids), false)    // and a click on it closes that launcher
    }
    function test_moving_to_another_bar_keeps_the_mark() {
        var ids = Launcher.report([7], 9, true)         // the new one opens before the old one closes
        ids = Launcher.report(ids, 7, false)
        compare(ids, [9])
        compare(Launcher.reported(true, ids), true)
    }
    function test_a_launcher_that_never_reports() {
        compare(Launcher.reported(Launcher.clicked(false, []), []), false)   // what the dock's 5 s timer asks
    }
    function test_repeated_reports_count_once() {
        compare(Launcher.report([7], 7, true), [7])
        compare(Launcher.report([], 7, false), [])
    }
}
