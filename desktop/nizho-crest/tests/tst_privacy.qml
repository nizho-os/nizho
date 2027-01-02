import QtQuick
import QtTest
import "../qml/looks/nizho"
import "../qml/looks/nizho/Icons.js" as Icons

// The Privacy page: bars along the time axis from what the dots remember, two programs at once, times nobody looked,
// and words for the bar that is chosen.
TestCase {
    id: tc
    name: "Privacy"
    visible: true
    when: windowShown
    width: 948; height: 372

    Look { id: lk }
    QtObject { id: memory; property var uses: ({}); property bool hidden: false; property string hiddenWhy: "" }
    QtObject {
        id: stand
        readonly property var look: lk
        property real room: 2560
        readonly property var geo: lk.geoFor(room).page
        property real dpr: 1
        property bool wantOpen: true
        property bool keyboardUsed: false
        property int overControls: 0
        property bool barButton: false
        property var media: memory
        property var calls: []
        function closePanel() { calls = calls.concat("close") }
        readonly property var host: ({ menuDir: Qt.resolvedUrl("../../plasma-quicksettings/contents/ui"), open: function (w) { stand.calls = stand.calls.concat("open " + w) } })
    }
    Component { id: pageC; PrivacyPage { shell: stand } }
    property var page
    readonly property double n: Math.floor(Date.now() / 1000)
    function init() { stand.dpr = 1; stand.room = 2560; stand.keyboardUsed = false; stand.calls = []; memory.hidden = false; memory.hiddenWhy = "" }
    function use(kind, name, from, to) { return { kind: kind, name: name, own: name === "Zoom", icon: "", from: n - from * 3600, to: to === 0 ? 0 : n - to * 3600 } }
    function make(uses, since, unchecked) {
        memory.uses = uses ? { since: n - since * 3600, uses: uses, unchecked: unchecked || [] } : {}
        page = createTemporaryObject(pageC, tc)
    }
    function find(item, test, out) {
        out = out || []
        for (var i = 0; i < item.children.length; i++) { var c = item.children[i]; if (test(c)) out.push(c); find(c, test, out) }
        return out
    }
    function bars() { return find(page, function (c) { return c.high !== undefined }) }
    function says(t) { return find(page, function (c) { return c.textFormat !== undefined && c.visible && c.text === t })[0] }

    function test_bars() {
        make([use("microphone", "Firefox", 5, 4), use("camera", "Firefox", 5, 4), use("microphone", "Firefox", 1, 0)], 6)
        fuzzyCompare(page.from, n - 6 * 3600, 3)
        var b = bars()
        compare(b.map(function (x) { return x.y + " " + x.height }).join(), "7 40,61 40,7 40")
        fuzzyCompare(b[0].x, 176 + 720 / 6, 1.5); fuzzyCompare(b[0].width, 120, 2)
        fuzzyCompare(b[2].x + b[2].width, 896, 1)
        var c = b[2].color; verify(c.r > c.g + 0.05 && c.g > c.b + 0.05, "in use: the brown of the microphone's dot, " + c)
        verify(Qt.colorEqual(b[0].color, lk.track))
        verify(says("Firefox") && says("Now") && says("Since " + page.clockAt(page.from)))
        verify(page.marks.length >= 2 && page.marks.length <= 5, page.marks.length + " times are named")
    }
    function test_the_dividing_lines() {
        make([use("microphone", "Firefox", 5, 4)], 6)
        var lines = find(page, function (c) { return c.visible && c.border !== undefined && c.height === 1 && c.width > 600 })
        compare(lines.length, 4)
        lines = lines.concat(find(page, function (c) { return c.visible && c.border !== undefined && c.width === 1 && c.height > 100 && c.mapToItem(page, 0, 0).x === 176 }))
        compare(lines.length, 5, "and the one where the record starts")
        lines.forEach(function (l) { compare(String(l.color), String(lk.hair)) })
    }
    function test_the_axis() {
        make([], 100); fuzzyCompare(page.from, n - 8 * 3600, 3); verify(says("No use detected") && says("Microphone, camera and screen sharing, since " + page.dayOf(page.from) + page.clockAt(page.from) + ".") && says("Since " + page.clockAt(page.from)))
        make([use("screen", "x", 20, 19.9)], 23); fuzzyCompare(page.from, n - 20 * 3600 - 300, 3); compare(bars()[0].width >= 4, true)
        make([], 0.01); fuzzyCompare(page.from, n - 600, 3)
    }
    // Nothing was used: every lane says so, but only while the dots do look.
    function none() { return find(page, function (c) { return c.text === "None detected" && c.visible }).length }
    function test_nothing_used() {
        make([], 6); compare(none(), 3); compare(page.last, null); verify(!says("last use"))
        make([], 6, [{ from: n - 4 * 3600, to: n - 3 * 3600 }]); compare(none(), 0, "not when nobody looked for a while"); verify(says("Microphone, camera and screen sharing, right now."))
        make([use("microphone", "Firefox", 5, 4), use("camera", "Zoom", 4.5, 3)], 6); compare(none(), 0)
        verify(says("last use") || says("last use, yesterday")); verify(find(page, function (c) { return c.font !== undefined && c.visible && c.text === page.clockAt(n - 3 * 3600) && c.font.pixelSize === 30 })[0])
        compare(page.last.name, "Zoom")
    }
    // "No use detected" only when they look. Gone: what to do. Without a reading: that.
    function test_the_dots_do_not_look() {
        memory.hiddenWhy = "off"; make(null)
        verify(says("The camera and microphone dots aren't running")); compare(find(page, function (c) { return c.text === "Not checked" && c.visible }).length, 3); compare(bars().length, 0); compare(none(), 0); verify(!says("Now") && !says("No use detected"))
        var b = find(page, function (c) { return c.text === "Open settings" && c.label !== undefined && c.visible })[0]; verify(b)
        mouseClick(b, 20, 10); compare(stand.calls.join(), "open settings,close")
        memory.hiddenWhy = "unread"; verify(says("The camera and microphone dots have no reading yet")); verify(!b.visible)
        make([use("microphone", "Firefox", 5, 4), use("camera", "Zoom", 1, 0)], 6)
        verify(says("The camera and microphone dots have no reading right now") && says("What they saw before is below.")); compare(bars().length, 2); compare(page.length, ""); verify(!says("last use"))
        memory.hiddenWhy = ""; verify(says("Zoom is using the camera"))
        make([], 6); memory.hiddenWhy = "unread"; compare(find(page, function (c) { return c.text === "No reading now" && c.visible }).length, 3); compare(none(), 0); memory.hiddenWhy = ""; compare(none(), 3)
        make([], 6, [{ from: n - 60, to: 0 }]); verify(says("The camera and microphone dots have no reading right now") && !says("No use detected")); compare(none(), 0)
    }
    // A long name is cut in its middle; what it does is never cut.
    function test_a_long_name() {
        make([use("microphone", "Meeting Assistant and Screen Recorder for Teams, Community Edition Preview", 0.5, 0), use("camera", "Meeting Assistant and Screen Recorder for Teams, Community Edition Preview", 0.5, 0)], 6)
        var t = find(page, function (c) { return c.font !== undefined && c.visible && c.font.pixelSize === 22 })[0]
        verify(/^Meeting.*\u2026.*Preview is using the microphone and camera$/.test(t.text), t.text); verify(!t.truncated, t.text)
        compare(page.title.indexOf("Meeting Assistant and"), 0, "a screen reader gets the whole name")
        compare(find(page, function (c) { return c.path !== undefined && c.size === 30 && c.visible }).length, 2, "both signs beside the time")
    }
    function test_two_at_once() {
        make([use("microphone", "Firefox", 5, 2), use("microphone", "Zoom", 4, 3), use("microphone", "Rec", 2.5, 1), use("microphone", "Later", 0.5, 0)], 6)
        var b = bars()
        compare(b.map(function (x) { return x.y + " " + x.height }).join(), "7 19,28 19,28 19,7 40")
    }
    function test_words() {
        make([use("microphone", "Firefox", 3, 2), use("camera", "Zoom", 1, 0), use("screen", "", 0.5, 0.4)], 6)
        verify(page.focusFirst()); compare(page.picked, -1)
        keyClick(Qt.Key_Right); verify(stand.keyboardUsed); compare(page.picked, 0)
        verify(/^Firefox, microphone, .* to /.test(page.tell(page.bars[0]))); verify(says(page.tell(page.bars[0])))
        verify(/^Zoom \(name given by the app\), camera, since /.test(page.tell(page.bars[1])))
        verify(/^A program, screen, /.test(page.tell(page.bars[2])))
        keyClick(Qt.Key_Left); compare(page.picked, 0)
        keyClick(Qt.Key_Right); keyClick(Qt.Key_Right); keyClick(Qt.Key_Right); compare(page.picked, 2)
        var b = bars()[0]; mouseMove(b, 10, 10); compare(page.picked, 0); mouseMove(page, 10, 270); compare(page.picked, -1)
    }
    function test_unknown_start() {
        make([use("microphone", "A", 6, 0), use("camera", "B", 3, 2), use("screen", "C", 1, 0)], 6, [{ from: n - 4 * 3600, to: n - 3 * 3600 }])
        compare(page.tell(page.bars[0]), "A, microphone, in use")
        compare(page.tell(page.bars[1]), "B, camera, until " + page.clockAt(n - 2 * 3600))
        verify(/^C, screen, since /.test(page.tell(page.bars[2])))
    }
    // The line at the top: who, what, since when and how long this time.
    function test_in_use() {
        make([use("microphone", "Firefox", 1 + 22.5 / 60, 0), use("camera", "Firefox", 3, 2)], 6)
        verify(says("Firefox is using the microphone"))
        verify(says("Since " + page.dayOf(n - 82.5 * 60) + page.clockAt(n - 82.5 * 60) + ". Camera and screen sharing: no use detected."), page.note)
        verify(says("1 h 22 min") && says("this time")); verify(page.note.indexOf("itself") < 0)
        make([use("microphone", "Zoom", 0.5, 0)], 6)
        verify(says("Zoom is using the microphone")); verify(page.note.indexOf(". The app gave this name itself. Camera and ") > 0, page.note); verify(says(page.note) && !says(page.note).truncated)
        make([use("microphone", "Firefox", 0.5, 0), use("camera", "Firefox", 0.4, 0)], 6)
        verify(says("Firefox is using the microphone and camera")); verify(says("24 min"))
        make([use("microphone", "Zoom", 0.5, 0), use("microphone", "Firefox", 0.2, 0)], 6)
        verify(says("Firefox and 1 more are using the microphone"))
        compare(page.note.indexOf("Zoom since " + page.dayOf(n - 1800) + page.clockAt(n - 1800) + ", Firefox since " + page.dayOf(n - 720) + page.clockAt(n - 720) + ". "), 0, page.note)
        verify(says("30 min") && says("in all"), "from the first of them on")
        make([use("microphone", "Zoom", 6, 0), use("microphone", "Firefox", 0.2, 0)], 6); verify(says("at least")); compare(page.note.indexOf("Already in use"), 0)
        make([use("camera", "Zoom", 0.5, 0), use("microphone", "", 0.2, 0)], 6)
        verify(says("A program is using the microphone")); verify(/ Zoom is using the camera\. Screen sharing: no use detected\.$/.test(page.note), page.note)
    }
    function test_the_first_minute() {
        make([use("microphone", "Firefox", 20 / 3600, 0)], 6)
        verify(/^2\d s$/.test(page.length), page.length)
        var was = page.length; tryVerify(function () { return page.length !== was }, 2500, "the seconds go on")
        stand.wantOpen = false; wait(50); was = page.second; wait(1300); compare(page.second, was, "nothing counts while the panel is shut")
        stand.wantOpen = true
    }
    // When the start is not known: "at least", and why.
    function test_no_start_no_duration() {
        make([use("microphone", "Firefox", 6, 0)], 6)
        verify(says("Firefox is using the microphone")); compare(page.length, "6 h 0 min"); verify(!says("this time") && says("at least"))
        compare(page.note, "Already in use when the dots started. Camera and screen sharing: no use detected.")
        make([use("microphone", "Firefox", 3, 0)], 6, [{ from: n - 4 * 3600, to: n - 3 * 3600 }])
        verify(says("at least")); compare(page.note.indexOf("Already in use when the dots looked again."), 0)
    }
    function test_hidden_names() {
        memory.hidden = true
        make([use("microphone", "", 3, 2)], 6)
        verify(/ Program names are hidden while the screen is shared\.$/.test(page.note)); verify(says(page.note))
        make([use("microphone", "", 5, 4), use("screen", "", 0.5, 0)], 6)
        verify(says("The screen is shared or recorded")); verify(/^Since .* Program names are hidden until it ends\.$/.test(page.note.replace(" Microphone and camera: no use detected.", "")), page.note)
        compare(find(page, function (c) { return c.size !== undefined && c.visible && c.path === Icons.appWindow }).length, 3, "a window for each program, no name")
    }
    function test_nobody_looked() {
        make([], 6, [{ from: n - 4 * 3600, to: n - 2 * 3600 }, { from: n - 60, to: 0 }])
        var g = says("Not checked").parent
        fuzzyCompare(g.x, 176 + 240, 2); fuzzyCompare(g.width, 240, 2)
    }
    function test_places_data() { var out = []; [2560, 640].forEach(function (r) { [1, 1.25, 1.5, 1.75, 2].forEach(function (d) { out.push({ tag: r + " at " + d, room: r, dpr: d }) }) }); return out }
    function test_places(data) {
        stand.room = data.room; stand.dpr = data.dpr
        make([use("microphone", "Firefox", 5, 2), use("microphone", "Zoom", 4, 3), use("microphone", "Rec", 3.9, 0), use("camera", "A program with a very long name indeed", 2, 1.7)], 6, [{ from: n - 5.6 * 3600, to: n - 5.2 * 3600 }])
        find(page, function (c) { return c.visible && c.width > 0 && c.border !== undefined && c.border.width === 0 || c.textFormat !== undefined && c.visible }).forEach(function (c) {
            var v = c.mapToItem(page, 0, 0), k = data.dpr
            if (c.height > 1 / k + 0.01) verify(Math.abs(v.x * k - Math.round(v.x * k)) < 1e-6 && Math.abs(v.y * k - Math.round(v.y * k)) < 1e-6, c + " " + (c.text || "") + v)
            verify(v.x >= 0 && v.x + c.width <= page.width + 0.01 && v.y + c.height <= page.height + 0.01, c + " " + (c.text || "") + " sticks out " + v)
        })
    }
}
