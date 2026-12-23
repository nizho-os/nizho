import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P

// The top bar menu's parts (design 2026-12-23, B2): sizes from the approved stills, colours from the theme
// tokens, nothing outside its own box, and each control reachable with the pointer and the keyboard.
TestCase {
    id: test
    name: "MenuParts"
    when: windowShown
    width: 440
    height: 400
    visible: true

    P.Theme { id: light; dark: false }
    P.Theme { id: dark; dark: true }

    Component { id: tileC; P.Tile { t: dark; width: 200; icon: "wifi-high"; title: "Wi-Fi"; detail: "Kaveri-5G"; on: true; arrowLabel: "Wi-Fi settings" } }
    Component { id: sliderC; P.SliderRow { t: dark; width: 408; icon: "speaker-high"; title: "Speakers"; percent: 64; muteButton: true; muteLabel: "Mute"; arrowLabel: "Sound settings" } }
    Component { id: rowC; P.MenuRow { t: dark; width: 408; iconName: "bell"; title: "Notifications" } }
    Component { id: halfC; P.HalfButton { t: light; width: 200; iconName: "clipboard-text"; title: "Clipboard" } }
    Component { id: buttonC; P.IconButton { t: light; iconName: "power"; label: "Shut down" } }
    Component { id: switchC; P.MenuSwitch { t: light } }
    Component { id: headC; P.PageHeader { t: light; width: 408; title: "Wi-Fi"; backLabel: "Back" } }
    Component { id: frameC; P.MenuFrame { t: dark; width: 440; height: 383 } }
    Component { id: spyC; SignalSpy {} }
    Component { id: imageC; Image {} }

    function spy(on, name) { return createTemporaryObject(spyC, test, { target: on, signalName: name }) }

    // Every item inside `item` must stay inside it (focus rings that stick out on purpose are hidden here).
    function inside(item, box) {
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (!c.visible || c.width <= 0) continue
            var p = c.mapToItem(box, 0, 0)
            verify(p.x >= -0.5 && p.y >= -0.5 && p.x + c.width <= box.width + 0.5 && p.y + c.height <= box.height + 0.5,
                   c + " leaves its box: " + p.x + "," + p.y + " " + c.width + "x" + c.height)
            inside(c, box)
        }
    }

    function test_sizes_match_the_stills() {
        compare(createTemporaryObject(tileC, test).height, 60)
        compare(createTemporaryObject(tileC, test).arrowButton.width, 44)
        compare(createTemporaryObject(sliderC, test).height, 60)
        compare(createTemporaryObject(sliderC, test).arrowButton.width, 44)
        compare(createTemporaryObject(rowC, test).height, 44)
        compare(createTemporaryObject(rowC, test, { detail: "2 new" }).height, 56)
        compare(createTemporaryObject(halfC, test).height, 44)
        compare(createTemporaryObject(buttonC, test).width, 40)
        compare(createTemporaryObject(switchC, test).width, 40)          // pressed in 40 x 40, drawn 38 x 22
        compare(createTemporaryObject(switchC, test).height, 40)
        compare(createTemporaryObject(headC, test).backButton.width, 40)
        compare(createTemporaryObject(headC, test).backButton.height, 40)
        compare(createTemporaryObject(headC, test).height, 56)
        compare(createTemporaryObject(frameC, test).cut, 10)
    }

    function test_nothing_leaves_its_box() {
        var all = [tileC, sliderC, rowC, halfC]
        for (var i = 0; i < all.length; i++) {
            var o = createTemporaryObject(all[i], test)
            waitForRendering(o)
            inside(o, o)
        }
    }

    function test_colours_are_the_tokens() {
        compare(String(light.bg), "#ffffff")
        compare(String(dark.bg), "#202329")
        compare(String(light.ok), "#1f7a5c")
        compare(String(dark.ok), "#4db491")
        // The mark on a filled circle (a property called "onOk" would be read as a signal handler).
        compare(String(light.okInk), "#ffffff")
        compare(String(dark.okInk), "#07080e")
        var tile = createTemporaryObject(tileC, test)
        compare(tile.color, dark.tile)
    }

    function test_frame_corners_are_cut_and_edged() {
        var f = createTemporaryObject(frameC, test)
        // Whole device pixels at any scale.
        compare(f.line, Math.max(1, Math.round(f.dpr)))
        compare(f.bite, Math.round(10 * f.dpr))
        compare(f.deviceWidth, Math.round(440 * f.dpr))
        // grabImage's pixel() can only reach the whole picture at scale 1, so the colours are read there.
        if (f.dpr !== 1)
            return
        waitForRendering(f)
        wait(50)
        var img = grabImage(f)
        var at = function (x, y) { return String(img.pixel(x, y)) }
        verify(at(2, f.height - 3) !== String(dark.bg), "the lower corner is cut, so it is not filled: " + at(2, f.height - 3))
        compare(at(0, 0), String(dark.edge))
        compare(at(200, 0), String(dark.edge))
        compare(at(200, 5), String(dark.bg))
        compare(at(0, 200), String(dark.edge))
    }

    function test_tile_switches_on_the_left_and_opens_on_the_right() {
        var tile = createTemporaryObject(tileC, test)
        var toggled = spy(tile, "toggled"), opened = spy(tile, "opened")
        mouseClick(tile, 30, 30)
        compare(toggled.count, 1)
        compare(opened.count, 0)
        mouseClick(tile, tile.width - 20, 30)
        compare(toggled.count, 1)
        compare(opened.count, 1)
        tile.mainButton.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Return)
        keyClick(Qt.Key_Space)
        compare(toggled.count, 3)
        tile.arrowButton.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Return)
        compare(opened.count, 2)
    }

    function test_whole_tile_opens_from_anywhere() {
        var tile = createTemporaryObject(tileC, test, { whole: true, checkable: false })
        var toggled = spy(tile, "toggled"), opened = spy(tile, "opened")
        mouseClick(tile, 30, 30)
        mouseClick(tile, tile.width - 20, 30)
        compare(opened.count, 2)
        compare(toggled.count, 0)
    }

    function test_tile_without_hardware_cannot_be_pressed() {
        var tile = createTemporaryObject(tileC, test, { dim: true, on: false, arrow: false })
        var toggled = spy(tile, "toggled")
        mouseClick(tile, 30, 30)
        compare(toggled.count, 0)
        compare(tile.arrowButton.visible, false)
    }

    function test_slider_moves_by_keyboard_and_mutes() {
        var s = createTemporaryObject(sliderC, test)
        var moved = spy(s, "moved"), muted = spy(s, "muteClicked"), opened = spy(s, "opened")
        s.sliderItem.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Right)
        compare(moved.count, 1)
        compare(moved.signalArguments[0][0], 69)
        mouseClick(s, 16, 30)
        compare(muted.count, 1)
        mouseClick(s, s.width - 20, 30)
        compare(opened.count, 1)
    }

    function test_slider_with_nothing_to_set() {
        var s = createTemporaryObject(sliderC, test, { percent: -1, note: "No sound output", muteButton: false })
        compare(s.sliderItem.enabled, false)
        compare(s.sliderItem.handle.visible, false)
    }

    function test_row_half_button_switch_and_back_click() {
        var row = createTemporaryObject(rowC, test)
        var a = spy(row, "clicked")
        mouseClick(row)
        compare(a.count, 1)
        var half = createTemporaryObject(halfC, test)
        var b = spy(half, "clicked")
        half.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Return)
        compare(b.count, 1)
        var sw = createTemporaryObject(switchC, test)
        var c = spy(sw, "clicked")
        mouseClick(sw)
        compare(c.count, 1)
        var head = createTemporaryObject(headC, test)
        var d = spy(head, "backClicked")
        mouseClick(head.backButton)
        compare(d.count, 1)
    }

    function test_icons_load() {
        var names = ["wifi-high", "wifi-medium", "wifi-low", "wifi-slash", "wifi-x", "network", "bluetooth", "bluetooth-slash",
                     "bluetooth-x", "minus-circle", "device-mobile", "speaker-high", "speaker-low", "speaker-x", "sun", "bell",
                     "clipboard-text", "battery-high", "battery-medium", "battery-low", "battery-warning", "battery-charging",
                     "gear-six", "lock-key", "power", "caret-right", "caret-left", "caret-up", "caret-down", "arrow-fat-line-up"]
        for (var i = 0; i < names.length; i++) {
            var img = createTemporaryObject(imageC, test, { source: Qt.resolvedUrl("../../desktop/plasma-quicksettings/contents/icons/" + names[i] + ".svg") })
            compare(img.status, Image.Ready, "missing icon " + names[i])
        }
    }
}
