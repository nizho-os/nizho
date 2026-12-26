// The TaskIcon rule: each icon's box is sized so its drawn part is 42 * z wide, capped at the plate.
// Run: RIBBON_ICONS_DIR=<folder with the five SVGs> QT_QPA_PLATFORM=offscreen ./ribbon-taskicon-test
// (build with -DRIBBON_BUILD_TESTS=ON). The five boxes at size 1.0 are the approved still's [50, 50, 44, 48, 47].
import QtQuick
import QtTest
import Nizho.Ribbon

TestCase {
    id: tc
    name: "taskicon"
    when: windowShown
    visible: true
    width: 200
    height: 200

    Component { id: comp; TaskIcon { } }

    function test_boxes_match_still_data() {
        var names = ["system-file-manager.svg", "utilities-terminal.svg", "firefox.svg", "nizho-settings.svg", "gwenview.svg"]
        var want = [50, 50, 44, 48, 47]
        return names.map(function (n, i) { return { tag: n, file: n, want: want[i] } })
    }
    function test_boxes_match_still(d) {
        if (IconsDir === "") skip("RIBBON_ICONS_DIR is not set")
        var it = createTemporaryObject(comp, tc, { icon: IconsDir + "/" + d.file, drawn: 42, plate: 52, dpr: 1 })
        verify(it !== null)
        verify(Math.abs(it.box - d.want) <= 1, d.file + ": box " + it.box + ", still " + d.want)
    }

    function test_scale_cap_and_device_pixels() {
        if (IconsDir === "") skip("RIBBON_ICONS_DIR is not set")
        var s = createTemporaryObject(comp, tc, { icon: IconsDir + "/utilities-terminal.svg", drawn: 42 * 0.8, plate: 52 * 0.8, dpr: 1 })
        verify(Math.abs(s.box - 40) <= 1, "0.8 box " + s.box)                 // 50 * 0.8
        var cap = createTemporaryObject(comp, tc, { icon: IconsDir + "/firefox.svg", drawn: 42, plate: 40, dpr: 1 })
        compare(cap.box, 40)                                                    // the plate caps it
        var hi = createTemporaryObject(comp, tc, { icon: IconsDir + "/gwenview.svg", drawn: 42, plate: 52, dpr: 1.25 })
        verify(Math.abs(hi.box * 1.25 - Math.round(hi.box * 1.25)) < 1e-6, "box " + hi.box)
    }

    // The caches are capped: 100 different icons (the same file under 100 keys) leave at most 64 entries.
    function test_cache_is_capped() {
        if (IconsDir === "") skip("RIBBON_ICONS_DIR is not set")
        var first = createTemporaryObject(comp, tc, { icon: "file://" + IconsDir + "/firefox.svg?0", drawn: 42, plate: 52, dpr: 1 })
        var before = first.box
        for (var i = 1; i < 100; ++i) {
            var it = createTemporaryObject(comp, tc, { icon: "file://" + IconsDir + "/firefox.svg?" + i, drawn: 42, plate: 52, dpr: 1 })
            verify(it.box > 0)
            it.width = 40; it.height = 40
            verify(grabImage(it).width > 0)      // painting fills the image cache
        }
        verify(first.cachedShares() <= 64, "shares " + first.cachedShares())
        verify(first.cachedShares() >= 60, "the cache is used, not bypassed: " + first.cachedShares())
        compare(first.box, before, "an evicted entry is simply computed again")
    }

    // The image cache is filled by painting: 100 different icons are painted, and at most 64 images stay.
    function test_image_cache_is_filled_by_painting_and_capped() {
        if (IconsDir === "") skip("RIBBON_ICONS_DIR is not set")
        var first = null
        for (var i = 0; i < 100; ++i) {
            var it = createTemporaryObject(comp, tc, { icon: "file://" + IconsDir + "/firefox.svg?k" + i, drawn: 42, plate: 52, dpr: 1 })
            if (!first) first = it
            it.width = 40; it.height = 40
            verify(grabImage(it).width > 0)
            if (i === 9) verify(first.cachedImages() >= 10, "painting fills it: " + first.cachedImages())
        }
        verify(first.cachedImages() <= 64 && first.cachedImages() >= 60, "images " + first.cachedImages())
    }

    // The dock's own pictures come from image://dock (pictures.cpp): each one loads, at the size asked for, and is drawn.
    Component { id: picture; Image { width: 40; height: 40; sourceSize: Qt.size(40, 40) } }
    function test_own_pictures_data() {
        return ["mark-dark", "mark-light", "caret-left/102030", "caret-right/102030", "box/102030", "box-checked/102030"].map(function (n) { return { tag: n } })
    }
    function test_own_pictures(d) {
        var it = createTemporaryObject(picture, tc, { source: "image://dock/" + d.tag })
        compare(it.status, Image.Ready)
        compare(it.implicitWidth, 40)
        compare(it.implicitHeight, 40)
        waitForRendering(it)
        var shot = grabImage(it), marks = 0
        for (var y = 0; y < 40; y += 2) for (var x = 0; x < 40; x += 2) if (!Qt.colorEqual(shot.pixel(x, y), "white")) marks++
        verify(marks > 10, d.tag + " is drawn")
    }
}
