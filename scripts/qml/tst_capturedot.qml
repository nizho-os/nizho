import QtQuick
import QtTest
import "../../desktop/plasma-statuspill/contents/ui" as Pill

// The bar's capture dot fades with render-thread animators; it must still end at the right opacity and release its place.
TestCase {
    name: "CaptureDot"
    when: windowShown
    width: 100
    height: 100

    Component { id: dotC; Pill.CaptureDot { kind: "camera" } }

    function test_fades_in_and_out() {
        var d = createTemporaryObject(dotC, this)
        compare(d.held, false)
        d.shown = true
        compare(d.held, true)
        tryVerify(function() { return d.opacity === 1 }, 2000)
        d.shown = false
        tryVerify(function() { return d.held === false }, 2000)
    }
    function test_shown_again_during_fade_out_comes_back() {
        var d = createTemporaryObject(dotC, this)
        d.shown = true
        tryVerify(function() { return d.opacity === 1 }, 2000)
        d.shown = false
        wait(60)
        d.shown = true
        tryVerify(function() { return d.opacity === 1 }, 2000)
        compare(d.held, true)
    }
}
