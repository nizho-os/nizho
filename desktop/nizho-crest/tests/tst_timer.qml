import QtQuick
import QtTest
import "../qml/looks/nizho"

// The Timer page: digits, lengths, the scale, the buttons. The timer behind it is a stand-in.
TestCase {
    id: tc
    name: "Timer"
    visible: true
    when: windowShown
    width: 948; height: 372

    Look { id: lk }
    QtObject {
        id: fake
        property bool running: false
        property bool paused: false
        property bool failed: false
        property int length: 1500
        property double end: 0
        property int rest: 0
        property int asked: 0
        signal changed()
        function left() { asked++; return paused ? rest : running ? Math.max(0, Math.ceil((end - Date.now()) / 1000)) : 0 }
        function start(s) { length = s; end = Date.now() + s * 1000; running = true; paused = false; changed() }
        function pause() { rest = left(); running = false; paused = true; changed() }
        function resume() { end = Date.now() + rest * 1000; paused = false; running = true; changed() }
        function stop() { running = false; paused = false; changed() }
    }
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
        property var countdown: fake
    }
    Component { id: pageC; TimerPage { shell: stand } }
    property var page
    function init() {
        stand.dpr = 1; stand.room = 2560; stand.keyboardUsed = false; stand.wantOpen = true
        fake.running = false; fake.paused = false; fake.failed = false; fake.length = 1500; fake.rest = 0
        make()
    }
    function make() { page = createTemporaryObject(pageC, tc) }
    function find(item, test, out) {
        out = out || []
        for (var i = 0; i < item.children.length; i++) { var c = item.children[i]; if (test(c)) out.push(c); find(c, test, out) }
        return out
    }
    function button(label) { return find(page, function (c) { return c.label !== undefined && c.label.indexOf(label) === 0 })[0] }
    function big() { return find(page, function (c) { return c.textFormat !== undefined && c.visible && c.font.pixelSize > 40 })[0] }
    function scale() { return find(page, function (c) { return c.minute !== undefined })[0] }
    function lines(colour) { return find(scale(), function (c) { return c.n !== undefined && c.visible && (!colour || Qt.colorEqual(c.color, colour)) }) }
    function now() { return find(page, function (c) { return c.digits !== undefined })[0] }
    function press(b) { mouseClick(b, b.width / 2, b.height / 2) }

    function test_digits() {
        compare([1500, 1096, 59, 3600, 7325, 0].map(function (t) { return now().digits(t) }).join(), "25:00,18:16,0:59,1:00:00,2:02:05,0:00")
        compare(now().spoken(3665), "1 h 1 min 5 s")
    }
    function test_one_click_starts() {
        compare(big().text, "25:00")
        verify(!button("Stop").visible, "nothing to stop"); compare(String(big().color), String(lk.ink2))
        ;[5, 15, 25, 50].forEach(function (n) { verify(Qt.colorEqual(button(n + " minutes").fill, lk.track), "none looks chosen") })
        press(button("5 minutes"))
        verify(fake.running && fake.length === 300)
        compare(big().text, "5:00")
        verify(big().Accessible.name.indexOf(" left") > 0)
        tryCompare(big(), "text", "4:58", 3000)
        // while it runs one click cannot throw it away: the other lengths rest, the set one is marked in ink
        verify(button("5 minutes").current && button("5 minutes").label === "5 minutes, set")
        ;[15, 25, 50].forEach(function (n) { verify(!button(n + " minutes").enabled && !button(n + " minutes").current); press(button(n + " minutes")) })
        compare(fake.length, 300); verify(fake.running)
        press(button("Pause"))
        verify(fake.paused); compare(big().text, "4:58"); verify(says("Paused") && String(big().color) === String(lk.ink2)); verify(Qt.colorEqual(button("Stop").fill, lk.track))
        press(button("15 minutes")); compare(fake.length, 300)
        press(button("Go on"))
        verify(fake.running)
        press(button("Stop"))
        verify(!fake.running && !fake.paused)
        compare(big().text, "5:00")          // ready to begin again
        verify(!button("5 minutes").current && button("15 minutes").enabled)
        press(button("Start, 5"))
        compare(fake.length, 300); verify(fake.running)
    }
    function test_scale_sets_the_length() {
        var t = scale(), mid = t.width / 2
        compare(t.at, 25)
        mousePress(t, mid, 30); mouseMove(t, mid - 30, 30); mouseMove(t, mid - 150, 30); mouseRelease(t, mid - 150, 30)
        compare(big().text, "30:00")
        mouseClick(t, mid + 60, 30); compare(big().text, "32:00")
        mouseWheel(t, mid, 30, 0, -120); compare(big().text, "31:00")
        verify(!fake.running)
        t.forceActiveFocus()
        keyClick(Qt.Key_Left); compare(big().text, "30:00"); verify(stand.keyboardUsed)
        keyClick(Qt.Key_PageUp); compare(big().text, "35:00")
        for (var i = 0; i < 40; i++) keyClick(Qt.Key_PageDown)
        compare(big().text, "1:00")
        for (i = 0; i < 40; i++) keyClick(Qt.Key_PageUp)
        compare(big().text, "3:00:00")
        press(button("Start, 180")); compare(fake.length, 10800)
        // while it runs the scale is read only
        mousePress(t, mid, 30); mouseMove(t, mid + 200, 30); mouseRelease(t, mid + 200, 30)
        verify(fake.running && /^(3:00:00|2:59:5\d)$/.test(big().text), big().text)
    }
    function test_scale_drawing() {
        fake.length = 1500; fake.end = Date.now() + 1095900; fake.running = true
        make()
        compare(big().text, "18:16")
        var on = lines(lk.accent), all = lines()
        verify(on.length > 0 && on.every(function (l) { return l.n / 5 <= 1096 / 60 }) && on.length === all.filter(function (l) { return l.n / 5 <= 1096 / 60 }).length)
        // edge to edge, a line every 6 px
        var xs = all.map(function (l) { return l.x }).sort(function (a, b) { return a - b })
        verify(xs[0] < 7 && xs[xs.length - 1] > page.width - 8, xs[0] + " " + xs[xs.length - 1])
        for (var i = 1; i < xs.length; i++) verify(xs[i] - xs[i - 1] >= 5 && xs[i] - xs[i - 1] <= 7)
        // nothing below zero and nothing above three hours
        page.destroy(); fake.running = false; fake.length = 60; make()
        verify(lines().every(function (l) { return l.n >= 0 }) && lines(lk.accent).length === 0)
        page.destroy(); fake.length = 10800; make()
        verify(lines().every(function (l) { return l.n <= 900 }))
    }
    function test_nothing_moves_at_rest() {
        fake.asked = 0; wait(1300); compare(fake.asked, 0)          // nothing set: no clock
        fake.start(1500); wait(50); stand.wantOpen = false; wait(30); fake.asked = 0; wait(1300); compare(fake.asked, 0)   // shut
        stand.wantOpen = true; wait(30); fake.pause(); wait(30); fake.asked = 0; wait(1300); compare(fake.asked, 0)        // paused
    }
    // when it is over, beside the scale while that leaves room, and only while it runs
    function test_over_at() {
        fake.length = 1500; fake.end = Date.now() + 600000; fake.running = true; make()
        var t = new Date(fake.end).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
        verify(says("Over at") && says(t))
        var end = says(t).mapToItem(page, says(t).width, 0).x; lines().forEach(function (l) { verify(l.mapToItem(page, 0, 0).x > end + 8, "clear of the scale") })
        fake.pause(); verify(!says("Over at")); fake.resume(); verify(says("Over at"))
        fake.end = Date.now() + 1200000; fake.changed(); verify(!says("Over at"), "no room")
    }
    function says(t) { return find(page, function (c) { return c.textFormat !== undefined && c.text === t && c.visible })[0] }
    function test_refused_data() { return [{ tag: "wide", room: 2560 }, { tag: "narrow", room: 640 }] }
    function test_refused(data) {
        stand.room = data.room; make()
        var t = "The timer could not be set." + (data.room > 1000 ? "\n" : " ") + "Press play to try again."
        verify(!says(t)); fake.failed = true; verify(says(t))
        var at = says(t).mapToItem(page, 0, 0)
        verify(!says(t).truncated && says(t).contentWidth <= says(t).width + 0.01)
        if (data.room > 1000) { verify(at.x > big().x + big().implicitWidth + 20); compare(says(t).lineCount, 2) } else { compare(says(t).lineCount, 1); verify(at.y >= 110 && at.y + says(t).height <= 140) }
        verify(Qt.colorEqual(button("25 minutes").fill, lk.track) && !Qt.colorEqual(button("5 minutes").fill, lk.track), "the length that was asked for")
        press(button("Start")); verify(fake.running && fake.length === 1500, "play tries again")
    }
    function test_keyboard() {
        verify(page.focusFirst()); verify(button("Start").activeFocus)
        keyClick(Qt.Key_Space); verify(fake.running)
        keyClick(Qt.Key_Space); verify(fake.paused)
        keyClick(Qt.Key_Tab); keyClick(Qt.Key_Return); verify(!fake.paused && !fake.running); verify(button("Start").activeFocus)
    }
    function test_places_data() { var out = []; [2560, 640].forEach(function (r) { [1, 1.25, 1.5, 1.75, 2].forEach(function (d) { [false, true].forEach(function (l) { out.push({ tag: r + " at " + d + (l ? " long" : ""), room: r, dpr: d, long: l }) }) }) }); return out }
    function test_places(data) {
        stand.room = data.room; stand.dpr = data.dpr; fake.length = data.long ? 10740 : 1500
        make()
        find(page, function (c) { return c.visible && c.width > 0 && c.border !== undefined || c.textFormat !== undefined && c.visible }).forEach(function (c) {
            var v = c.mapToItem(page, 0, 0), k = data.dpr
            if (c.font === undefined || !c.parent.label) verify(Math.abs(v.x * k - Math.round(v.x * k)) < 1e-6 && Math.abs(v.y * k - Math.round(v.y * k)) < 1e-6, c + " " + (c.text || "") + v)
            if (c.parent.n === undefined && c.m === undefined) verify(v.x >= 0 && v.x + c.width <= page.width + 0.01 && v.y >= 0 && v.y + c.height <= page.height + 0.01, c + " sticks out " + v)
        })
        var b = button("5 minutes").mapToItem(page, 0, 0)
        verify(24 + big().implicitWidth <= b.x, "digits " + big().implicitWidth + " next to " + b.x)
    }
}
