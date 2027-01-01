import QtQuick
import QtTest
import "WidgetPx.js" as Px
import "RibbonSamples.js" as Samples
import "../../desktop/plasma-ribbon-common/Ribbon.js" as Ribbon
import "../../desktop/plasma-ribbon-common"

// The Ribbon cards at this run's display scale: sizes, whole device pixels, nothing outside the card, the
// approved text in full, and colours equal to the tokens.
TestCase {
    name: "RibbonWidgets"
    width: 800
    height: 800
    when: windowShown
    visible: true

    readonly property real d: Screen.devicePixelRatio
    // 18 December 2026, the day on the stills.
    readonly property var day: new Date(2026, 11, 18)

    Component {
        id: stageC
        Rectangle {
            property var card
            property bool rightToLeft: false
            color: "#FF00FF"
            LayoutMirroring.enabled: rightToLeft
            LayoutMirroring.childrenInherit: true
            width: Px.stage(400, Screen.devicePixelRatio); height: width
        }
    }

    function make(entry, dark) {
        // Park the pointer away from the card, so an earlier test leaves no hover behind.
        mouseMove(this, 700, 700)
        var stage = createTemporaryObject(stageC, this)
        var component = Qt.createComponent("../../desktop/plasma-ribbon-common/" + entry.view + ".qml")
        compare(component.status, Component.Ready, component.errorString())
        var props = { dark: dark, x: 16, y: 16 }
        // As KI18n does: a placeholder with no value given to the translation is an error in the text.
        props.tr = function (s) {
            var given = arguments
            return String(s).replace(/%(\d)/g, function (m, n) { return given.length > Number(n) ? given[Number(n)] : "(I18N_ARGUMENT_MISSING)" })
        }
        for (var k in entry.props)
            props[k] = entry.props[k]
        if (entry.view === "CalendarView") {
            props.date = day
            props.names = Qt.locale("en_GB")
            props.firstDay = 0
        }
        var card = component.createObject(stage, props)
        verify(card, entry.name)
        card.width = card.implicitWidth
        card.height = card.implicitHeight
        stage.card = card
        waitForRendering(stage)
        return stage
    }

    function sample(name) {
        var list = Samples.all()
        for (var i = 0; i < list.length; i++)
            if (list[i].name === name)
                return list[i]
        fail("no sample " + name)
    }

    function walk(item, visit) {
        if (!item.visible)
            return
        visit(item)
        for (var i = 0; i < item.children.length; i++)
            walk(item.children[i], visit)
    }

    function find(item, name) {
        if (item.objectName === name)
            return item
        for (var i = 0; i < item.children.length; i++) {
            var f = find(item.children[i], name)
            if (f)
                return f
        }
        return null
    }

    function whole(v) { return Math.abs(v * d - Math.round(v * d)) < 0.02 }

    // Nothing may stick out of a small card at ten o'clock, or in a language with long words for AM and PM.
    function test_ten_oclock_keeps_the_margin() {
        var names = ["clock-S", "clock-S-ten", "clock-S-24", "clock-S-tamil", "world-S", "world-S-ten", "world-S-tamil"]
        for (var i = 0; i < names.length; i++) {
            var card = make(sample(names[i]), false).card
            walk(card, function (item) {
                if (item.text === undefined || item.contentWidth === undefined)
                    return
                var right = item.mapToItem(card, 0, 0).x + item.contentWidth
                verify(right <= 160 - 12, names[i] + ": " + item.text + " reaches " + right)
            })
        }
    }

    function test_sizes() {
        var want = { S: [160, 160], M: [336, 160], L: [336, 336] }
        var list = Samples.all()
        for (var i = 0; i < list.length; i++) {
            var card = make(list[i], false).card
            var w = want[list[i].props.size]
            compare(card.implicitWidth, w[0], list[i].name)
            compare(card.implicitHeight, w[1], list[i].name)
        }
    }

    function test_every_state_stays_inside_the_card_on_whole_pixels_with_its_text_in_full() {
        var list = Samples.all()
        for (var dark = 0; dark < 2; dark++) {
            for (var i = 0; i < list.length; i++) {
                var card = make(list[i], dark === 1).card
                var name = list[i].name + (dark ? " dark" : " light")
                var seen = 0
                walk(card, function (item) {
                    var isText = item.text !== undefined && item.truncated !== undefined
                    var isShape = item.color !== undefined && item.radius !== undefined
                    var isImage = item.sourceSize !== undefined && item.status !== undefined
                    if (!isText && !isShape && !isImage)
                        return
                    if (item.objectName === "focusRing")
                        return
                    seen++
                    if (isText)
                        verify(item.text.indexOf("I18N") < 0 && item.text.indexOf("%1") < 0, name + " " + item.text)
                    var p = item.mapToItem(card, 0, 0)
                    var what = name + " " + (item.objectName || (isText ? item.text : String(item)))
                    verify(whole(p.x) && whole(p.y), what + " at " + p.x + "," + p.y)
                    if (isText) {
                        // Only an app's own long name may be shortened.
                        var appName = list[i].name.indexOf("-long") > 0 && (item.objectName === "who" || item.objectName === "name")
                        verify(appName || !item.truncated, what + " is cut off: " + item.text + " w=" + item.width + " cw=" + item.contentWidth + " f=" + item.fontInfo.family)
                        var right = p.x + Math.max(0, item.contentWidth)
                        verify(p.x >= -0.5 && right <= card.width + 0.5, what + " reaches x " + right)
                        verify(p.y >= -0.5 && p.y + item.height <= card.height + 0.5, what + " reaches y " + (p.y + item.height))
                    } else {
                        verify(p.x >= -0.5 && p.y >= -0.5 && p.x + item.width <= card.width + 0.5
                               && p.y + item.height <= card.height + 0.5,
                               what + " is outside: " + p.x + "," + p.y + " " + item.width + "x" + item.height)
                    }
                    if (isImage)
                        tryCompare(item, "status", Image.Ready, 2000, what)
                })
                verify(seen >= 2, name + ": " + seen + " items")
            }
        }
    }

    function test_card_surface_and_edge_pixels() {
        for (var dark = 0; dark < 2; dark++) {
            var stage = make(sample("clock-S"), dark === 1)
            var t = stage.card.t
            var img = grabImage(stage)
            // A point of plain surface, the 1 px edge at the left, and the page outside the corner.
            verify(Px.same(Px.px(img, 16 + 140, 16 + 80, d), t.sf), "surface " + Px.text(Px.px(img, 156, 96, d)))
            var left = Px.dev(img, Math.round(16 * d), Math.round(96 * d))
            verify(Px.same(left, t.edge), "edge " + Px.text(left))
            var inside = Px.dev(img, Math.round(16 * d) + Math.round(d), Math.round(96 * d))
            verify(Px.same(inside, t.sf), "edge is one logical pixel " + Px.text(inside))
            verify(Px.same(Px.px(img, 17, 17, d), "#FF00FF"), "rounded corner")
        }
    }

    function test_hover_darkens_the_card_edge() {
        var stage = make(sample("clock-S"), false)
        mouseMove(stage, 96, 96)
        tryCompare(stage.card, "hovered", true)
        compare(find(stage.card, "body").border.color, Qt.color(stage.card.t.edgeh))
    }

    function test_power_hover_and_pressed_colours() {
        var sizes = ["power-S", "power-M"]
        for (var i = 0; i < sizes.length; i++) {
            var card = make(sample(sizes[i]), false).card
            var perf = find(card, "mode-performance"), fill = find(perf, "fill")
            mouseMove(perf, perf.width / 2, perf.height / 2)
            tryCompare(fill, "color", Qt.color(card.t.tileh))
            mousePress(perf)
            compare(fill.color, Qt.color(card.t.tilep))
            mouseRelease(perf)
        }
    }

    function test_focus_ring_is_outside_the_card() {
        var stage = make(sample("clock-S"), false)
        stage.card.focusRing = true
        waitForRendering(stage)
        var img = grabImage(stage)
        verify(Px.same(Px.px(img, 16 - 3, 96, d), stage.card.t.focus), Px.text(Px.px(img, 13, 96, d)))
        verify(Px.same(Px.px(img, 16 - 1, 96, d), "#FF00FF"), "2 px gap")
    }

    function test_a_card_looks_the_same_in_a_language_written_from_the_right() {
        var list = Samples.all()
        for (var i = 0; i < list.length; i++) {
            var stage = make(list[i], false)
            wait(30)
            var before = grabImage(stage)
            stage.rightToLeft = true
            wait(20)
            verify(grabImage(stage).equals(before), list[i].name)
            stage.destroy()
        }
    }

    function test_a_larger_area_scales_by_whole_numbers_only() {
        var card = make(sample("clock-S"), false).card
        card.width = 300; card.height = 300
        compare(card.s, 1)
        card.width = 330; card.height = 330
        compare(card.s, 2)
        var canvas = find(card, "canvas")
        verify(whole(canvas.x) && whole(canvas.y))
    }

    function test_recede_takes_the_tint() {
        var card = make(sample("battery-S-on"), false).card
        card.recede = true
        compare(String(card.t.sf).toUpperCase(), "#D4EFF6")
    }

    function test_low_battery_is_marked() {
        var card = make(sample("battery-S-low"), false).card
        compare(find(card, "number").color, Qt.color(card.t.warn))
        compare(find(card, "caption").color, Qt.color(card.t.warn))
        var fill = find(find(card, "meter"), "fill")
        compare(fill.color, Qt.color(card.t.warn))
        fuzzyCompare(fill.width, 128 * 0.12, 1)
        var normal = make(sample("battery-S-on"), false).card
        compare(find(normal, "number").color, Qt.color(normal.t.hi))
    }

    function test_battery_medium_without_other_devices_uses_the_whole_card() {
        var card = make({ name: "x", view: "BatteryView", props: { size: "M", percent: 50, caption: "c" } }, false).card
        verify(card.wide)
        compare(find(card, "meter").width, 304)
        compare(find(card, "number").font.pixelSize, 72)
        var words = []
        walk(card, function (item) { if (item.text !== undefined) words.push(item.text) })
        verify(words.join("|").indexOf("battery reported") < 0, words.join("|"))
        var with2 = make(sample("battery-M"), false).card
        verify(!with2.wide)
        compare(find(with2, "meter").width, 128)
        verify(find(with2, "device1"))
    }

    function texts(card) {
        var words = []
        walk(card, function (item) { if (item.text !== undefined && item.truncated !== undefined) words.push(item.text) })
        return words.join("|")
    }

    function test_a_switch_is_drawn_on_only_when_it_is_on() {
        var sizes = ["S", "M"]
        for (var i = 0; i < sizes.length; i++) {
            var card = make(sample("toggles-" + sizes[i]), false).card
            var spy = createTemporaryObject(spyC, this, { target: card, signalName: "toggled" })
            var wifi = find(card, "switch-wifi"), bt = find(card, "switch-bluetooth")
            compare(find(wifi, "fill").color, Qt.color(card.t.on))
            compare(find(bt, "fill").color, Qt.color(card.t.tile))
            mouseClick(bt)
            compare(spy.signalArguments[0][0], "bluetooth")
            // Asking changes nothing on the card.
            var drawn = String(find(bt, "fill").color)
            verify([card.t.tile, card.t.tileh, card.t.tilep].map(function (c) { return String(Qt.color(c)) }).indexOf(drawn) >= 0, drawn)
            bt.forceActiveFocus()
            verify(find(bt, "ring").visible)
            keyClick(Qt.Key_Space)
            compare(spy.count, 2)
            var bad = make(sample("toggles-" + sizes[i] + "-failed"), false).card
            compare(find(find(bad, "switch-bluetooth"), "fill").border.width, bad.px(2))
            var none = find(bad, "switch-dnd")
            var spy2 = createTemporaryObject(spyC, this, { target: bad, signalName: "toggled" })
            mouseClick(none)
            compare(spy2.count, 0)
            verify(!none.activeFocusOnTab)
            if (i === 1)
                verify(texts(bad).indexOf("Could not switch") >= 0)
        }
    }

    function test_timer_buttons_ask_for_the_right_thing() {
        var want = { idle: "startRequested", run: "pauseRequested", pause: "resumeRequested", done: "startRequested" }
        for (var phase in want) {
            var sizes = ["S", "M"]
            for (var i = 0; i < sizes.length; i++) {
                var card = make(sample("timer-" + sizes[i] + "-" + phase), false).card
                var spy = createTemporaryObject(spyC, this, { target: card, signalName: want[phase] })
                mouseClick(find(card, i ? "pill" : "main"))
                compare(spy.count, 1, sizes[i] + " " + phase)
                var stop = find(card, i ? "second" : "stop")
                compare(stop.visible, phase === "run" || phase === "pause" || (i === 1 && phase === "done"), sizes[i] + " " + phase)
                if (stop.visible) {
                    var spy2 = createTemporaryObject(spyC, this, { target: card, signalName: "stopRequested" })
                    mouseClick(stop)
                    compare(spy2.count, 1)
                }
            }
        }
        var idle = make(sample("timer-M-idle"), false).card
        var chosen = createTemporaryObject(spyC, this, { target: idle, signalName: "lengthChosen" })
        mouseClick(find(idle, "preset-50"))
        compare(chosen.signalArguments[0][0], 50)
    }

    function test_media_loads_only_a_cover_on_this_computer() {
        var bad = ["https://example.org/a.png", "http://example.org/a.png", "//example.org/a.png", "file://example.org/a.png", ""]
        for (var i = 0; i < bad.length; i++) {
            var card = make(sample("media-S-play"), false).card
            card.art = bad[i]
            var cover = find(card, "cover")
            compare(String(find(cover, "picture").source), "", bad[i])
            tryCompare(cover, "shown", false)
            verify(find(cover, "tile").visible)
        }
        var good = make(sample("media-M-play"), false).card
        tryCompare(find(good, "cover"), "shown", true)
    }

    function test_media_controls() {
        var card = make(sample("media-M-play"), false).card
        var names = { previous: "previousRequested", toggleMedium: "playPauseRequested", next: "nextRequested" }
        for (var n in names) {
            var spy = createTemporaryObject(spyC, this, { target: card, signalName: names[n] })
            mouseClick(find(card, n))
            compare(spy.count, 1, n)
        }
        card.canNext = false
        var none = createTemporaryObject(spyC, this, { target: card, signalName: "nextRequested" })
        mouseClick(find(card, "next"))
        compare(none.count, 0)
    }

    function test_media_names_nothing_while_the_title_is_hidden() {
        var sizes = ["S", "M"]
        for (var i = 0; i < sizes.length; i++) {
            var card = make(sample("media-" + sizes[i] + "-shared"), false).card
            card.title = "Evening Walk"; card.artist = "Lofi Room"; card.app = "Firefox"
            var words = texts(card)
            verify(!/Evening|Lofi|Firefox|3:40/.test(words), words)
            verify(words.indexOf("Title hidden") >= 0 && words.indexOf("shared or recorded") >= 0, words)
            verify(find(card, i ? "toggleMedium" : "toggle").visible)
            words = texts(make(sample("media-" + sizes[i] + "-untold"), false).card)
            verify(words.indexOf("Can't tell") >= 0, words)
        }
    }

    function test_privacy_never_reads_no_detector_as_no_use() {
        var sizes = ["S", "M"]
        for (var i = 0; i < sizes.length; i++) {
            var card = make(sample("privacy-" + sizes[i] + "-gone"), false).card
            var words = texts(card)
            verify(words.indexOf("Not detected") < 0 && words.indexOf("No use") < 0, words)
            verify(words.indexOf("Not available") >= 0, words)
            words = texts(make(sample("privacy-" + sizes[i] + "-unread"), false).card)
            verify(words.indexOf("Unknown") >= 0 && words.indexOf("No use") < 0 && words.indexOf("not running") < 0, words)
            var idle = texts(make(sample("privacy-" + sizes[i] + "-idle"), false).card)
            verify(idle.indexOf("No use detected") >= 0, idle)
            var both = texts(make(sample("privacy-" + sizes[i] + "-both"), false).card)
            verify(both.toLowerCase().indexOf("named by the app") >= 0, both)
        }
    }

    function test_privacy_dots_keep_their_colours_when_the_card_recedes() {
        for (var dark = 0; dark < 2; dark++) {
            var card = make(sample("privacy-M-both"), dark === 1).card
            var row = find(card, "row-camera"), dot = find(row, "dot")
            var before = String(dot.color)
            var surface = String(card.t.sf)
            card.recede = true
            verify(String(card.t.sf) !== surface)
            compare(String(dot.color), before)
            var ring = find(row, "dotRing")
            verify(ring.visible || Ribbon.contrast(before.toUpperCase(), String(card.t.sf)) >= 3,
                   "no ring at " + before + " on " + card.t.sf)
            verify(find(find(card, "row-microphone"), "rowDot").visible)
            verify(!find(find(card, "row-screen"), "rowDot").visible)
        }
    }

    function test_what_a_screen_reader_hears_has_its_values() {
        var names = ["privacy-M-both", "privacy-M-long", "privacy-S-recent"]
        for (var i = 0; i < names.length; i++) {
            var said = make(sample(names[i]), false).card.summary
            verify(said.indexOf("%") < 0 && said.indexOf("I18N") < 0, said)
        }
    }

    function test_privacy_opens_app_permissions() {
        var card = make(sample("privacy-S-cam"), false).card
        var spy = createTemporaryObject(spyC, this, { target: card, signalName: "manageRequested" })
        mouseClick(card, 80, 60)
        card.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(spy.count, 2)
    }

    function test_today_is_on_its_circle() {
        for (var i = 0; i < 2; i++) {
            var stage = make(sample(i ? "calendar-L" : "calendar-M"), false)
            var today = find(stage.card, "today")
            var mark = find(today, "todayMark")
            verify(mark.visible)
            var img = grabImage(stage)
            var p = mark.mapToItem(stage, 3, mark.height / 2)
            verify(Px.same(Px.px(img, p.x, p.y, d), stage.card.t.today), Px.text(Px.px(img, p.x, p.y, d)))
        }
    }

    function test_a_six_week_month_fits() {
        // August 2026 starts on a Saturday and has 31 days.
        var sizes = ["M", "L"]
        for (var i = 0; i < 2; i++) {
            var card = make(sample("calendar-" + sizes[i]), false).card
            card.date = new Date(2026, 7, 31)
            compare(card.grid.rows, 6)
            var month = find(card, "month")
            verify(month.y + month.height <= card.baseH, sizes[i] + " " + (month.y + month.height))
        }
    }

    function test_power_selection_and_choosing() {
        var sizes = ["power-S", "power-M"]
        for (var i = 0; i < sizes.length; i++) {
            var card = make(sample(sizes[i]), false).card
            var spy = createTemporaryObject(spyC, this, { target: card, signalName: "chosen" })
            var balanced = find(card, "mode-balanced"), perf = find(card, "mode-performance")
            compare(find(balanced, "fill").color, Qt.color(card.t.sel))
            verify(find(balanced, i ? "underline" : "selectionBar").visible)
            verify(!find(perf, i ? "underline" : "selectionBar").visible)
            mouseClick(balanced)
            compare(spy.count, 0, "the active mode asks for nothing")
            mouseClick(perf)
            compare(spy.count, 1)
            compare(spy.signalArguments[0][0], "performance")
            perf.forceActiveFocus()
            verify(find(perf, "ring").visible)
            keyClick(Qt.Key_Space)
            keyClick(Qt.Key_Return)
            compare(spy.count, 3)
            // The card shows what is reported, not what was asked for.
            compare(card.active, "balanced")
        }
    }

    Component { id: spyC; SignalSpy {} }

    function test_power_blocked_and_unavailable_modes_cannot_be_chosen() {
        var card = make(sample("power-M"), false).card
        var spy = createTemporaryObject(spyC, this, { target: card, signalName: "chosen" })
        card.blocked = "performance"
        mouseClick(find(card, "mode-performance"))
        card.usable = false
        mouseClick(find(card, "mode-power-saver"))
        compare(spy.count, 0)
        verify(!find(card, "mode-balanced").activeFocusOnTab)
        var small = make(sample("power-S"), false).card
        small.usable = false
        small.notice = "Power modes not available here"
        verify(find(small, "smallUnavailable").visible)
        verify(!find(small, "mode-balanced") || !find(small, "mode-balanced").visible)
    }

    function test_world_clock_without_a_city_asks_for_one() {
        var card = make({ name: "x", view: "WorldView", props: { size: "S" } }, false).card
        verify(card.empty && card.activeFocusOnTab)
        var spy = createTemporaryObject(spyC, this, { target: card, signalName: "chooseRequested" })
        mouseClick(card, 80, 80)
        keyClick(Qt.Key_Return)
        compare(spy.count, 2)
    }
}
