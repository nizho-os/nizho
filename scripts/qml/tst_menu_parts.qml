import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui/MenuText.js" as Text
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

    Component { id: tileC; P.Tile { t: dark; width: 200; icon: "wifi-high"; title: "Wi-Fi"; detail: "Home-5G"; on: true; arrowLabel: "Wi-Fi settings" } }
    Component { id: sliderC; P.SliderRow { t: dark; width: 408; icon: "speaker-high"; title: "Speakers"; percent: 64; muteButton: true; muteLabel: "Mute"; arrowLabel: "Sound settings" } }
    Component { id: rowC; P.MenuRow { t: dark; width: 408; iconName: "bell"; title: "Notifications" } }
    Component { id: halfC; P.HalfButton { t: light; width: 200; iconName: "clipboard-text"; title: "Clipboard" } }
    Component { id: buttonC; P.IconButton { t: light; iconName: "power"; label: "Shut down" } }
    Component { id: switchC; P.MenuSwitch { t: light } }
    Component { id: headC; P.PageHeader { t: light; width: 408; title: "Wi-Fi"; backLabel: "Back" } }
    Component { id: frameC; P.MenuFrame { t: dark; width: 440; height: 383 } }
    // A small one on a loud ground, so that both lower corners are within reach of pixel() at every scale.
    Component {
        id: groundC
        Rectangle {
            id: ground
            required property var t
            property alias frame: small
            width: 440; height: 400; color: "#ff00ff"
            P.MenuFrame { id: small; t: ground.t; x: 20; y: 20; width: 120; height: 80 }
        }
    }
    Component { id: spyC; SignalSpy {} }
    Component { id: imageC; Image {} }

    function spy(on, name) { return createTemporaryObject(spyC, test, { target: on, signalName: name }) }

    // Every item inside `item` must stay inside it (focus rings that stick out on purpose are hidden here).
    function inside(item, box) {
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (!c.visible || c.width <= 0) continue
            var p = c.mapToItem(box, 0, 0)
            verify(p.x >= -0.5 && p.y >= -0.5 && p.x + c.width * c.scale <= box.width + 0.5 && p.y + c.height * c.scale <= box.height + 0.5,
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
        compare(f.line, Math.max(1, Math.floor(f.dpr)))          // 1 below 200 %, as every thin line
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

    // Outside the cut there is only what lies behind the menu, inside it only the menu.
    function test_nothing_is_drawn_outside_the_cut_corners_data() { return [{ tag: "light", t: light }, { tag: "dark", t: dark }] }
    function test_nothing_is_drawn_outside_the_cut_corners(data) {
        var ground = createTemporaryObject(groundC, test, { t: data.t }), f = ground.frame
        waitForRendering(ground)
        wait(50)
        var img = grabImage(ground), s = f.dpr, out = 0, inner = 0
        var left = Math.round(20 * s), right = left + f.deviceWidth - 1, low = Math.round(20 * s) + f.deviceHeight - 1
        for (var up = 0; up < f.bite; up++) for (var side = 0; side < f.bite; side++) {
            var far = side + up - (f.bite - 1)             // steps from the cut line, less than 0 is outside
            var want = far < -1 ? "#ff00ff" : far > 3 * f.line && side >= f.line && up >= f.line ? String(data.t.bg) : ""
            if (want === "") continue
            compare(String(img.pixel(left + side, low - up)), want, "left " + side + "," + up)
            compare(String(img.pixel(right - side, low - up)), want, "right " + side + "," + up)
            if (far < 0) out++; else inner++
        }
        verify(out >= 36 && inner >= 6, out + " " + inner)
    }

    // Marks piled up on a letter stay in the line of their own name.
    function test_a_name_does_not_draw_over_its_neighbours_data() {
        return [{ tag: "network", part: "ShortRow", as: "title" }, { tag: "in use, device", part: "ListRow", as: "title" },
                { tag: "tile", part: "Tile", as: "detail" }, { tag: "sound", part: "SliderRow", as: "title" }]
    }
    function test_a_name_does_not_draw_over_its_neighbours(data) {
        var pile = "N" + "\u0300".repeat(14) + "\u0323".repeat(14)
        function picture(clipped) {
            var ground = createTemporaryObject(groundC, test, { t: light })
            ground.frame.visible = false
            var part = Qt.createComponent("../../desktop/plasma-quicksettings/contents/ui/parts/" + data.part + ".qml")
            var how = { t: light, y: 100, width: 300 }
            how[data.as] = pile
            var row = part.createObject(ground, how), line = null
            ;(function walk(item) { for (var i = 0; i < item.children.length; i++) { var c = item.children[i]; if (c.text === pile) line = c; walk(c) } })(row)
            verify(line !== null)
            if (!clipped) line.clip = false
            waitForRendering(ground)
            wait(30)
            var img = grabImage(ground), s = Math.round(ground.Screen.devicePixelRatio * 100) / 100, top = Math.floor(line.mapToItem(ground, 0, 0).y * s), out = 0
            for (var y = Math.max(0, top - Math.round(60 * s)); y < top - 1; y++) for (var x = 0; x < 100 * s; x++) if (row.y * s > y && String(img.pixel(x, y)) !== "#ff00ff") out++
            row.destroy()
            ground.destroy()
            return out
        }
        if (picture(false) === 0) skip("no font here piles marks up")
        compare(picture(true), 0)
    }
    function test_a_name_is_drawn_on_one_line_without_hidden_signs() {
        compare(["Nila-Home", "மலர் இல்லம்\u200d", "a\nb", "a\r\n\u0000\u2029b", "\u202Etxt\u2066.\u2069", "a\u200bb\u00ad\ufeff", "\n\u202e", "",
                 "a\u115f\u1160\u3164\uffa0\ufff9\ufffcb", "a\udb40\udc41\udb40\udc7fb", "\u3164\u2800", " \u200d\u200c ", "\ud83c\udfe0 Home",
                 // A Mongolian name keeps its vowel separator, and the empty Braille cell is a space in Braille.
                 "\u182d\u180e\u1820", "\u2809\u2800\u2801", "\u180e", "\u2800", " \u180e\u200d\u2800"].map(Text.plain),
                ["Nila-Home", "மலர் இல்லம்\u200d", "ab", "ab", "txt.", "ab", "", "",
                 "ab", "ab", "", "", "\ud83c\udfe0 Home",
                 "\u182d\u180e\u1820", "\u2809 \u2801", "", "", ""])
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
