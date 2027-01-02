import QtQuick
import QtTest
import "../qml/looks/nizho"

// The Clipboard page: every copied thing in the size of its kind, one line to stand on, paste by click and by keyboard,
// and its words when there is nothing, when it may not be seen and when the history cannot be read.
PageCase {
    id: tc
    name: "Clipboard"
    Look { id: lk }
    QtObject {
        id: box
        property bool active: false
        property var items: []
        property string why: ""
        property var pasted: []
        signal picked()
        function paste(id) { pasted = pasted.concat(id) }
    }
    stand: Stand { inside: true; look: lk; clips: box }
    Component { id: pageC; ClipboardPage { shell: tc.stand } }
    readonly property string dot: Qt.resolvedUrl("../../nizho-icons/small/apps/org.kde.ark.svg")
    function init() { reset(); box.items = []; box.why = ""; box.pasted = [] }
    function make(items) { box.items = items; page = createTemporaryObject(pageC, tc) }
    function ago(m) { return Date.now() - m * 60000 }
    function image(m, w, h) { return { id: "i" + m, kind: "image", when: m === 0 ? 0 : ago(m), picture: dot + "#" + w, width: w || 1600, height: h || 1053 } }
    function link(m) { return { id: "l" + m, kind: "link", text: "nizho-os.github.io", path: "/nizhoweb", when: ago(m) } }
    function colour(m) { return { id: "c" + m, kind: "colour", text: "#C8553D", colour: "#c8553d", when: ago(m) } }
    function words(m, t, more) { return Object.assign({ id: "t" + m, kind: "text", text: t.replace(/\s+/g, " "), body: t, more: false, code: false, when: ago(m) }, more || {}) }
    function file(m, n, name) { return { id: "f" + m, kind: "files", count: n, text: name, ending: n > 1 ? "" : name.slice(name.lastIndexOf(".")), when: ago(m) } }
    function tiles() { return find(page, function (c) { return c.floor !== undefined }) }
    function drawn() { return tiles().map(function (t) { return t.mapToItem(page, 0, 0).x + "," + t.y + " " + t.width + "x" + t.height }) }

    function test_as_drawn() {
        make([image(2), link(9), colour(20), words(34, "Meeting moved to 4 pm, same room.")])
        verify(box.active)
        compare(drawn().join("; "), "24,24 310x204; 366,96 210x132; 608,132 96x96; 736,96 160x132")
        ;["2 min", "9 min", "#C8553D", "34 min", "nizho-os.github.io", "/nizhoweb", "Meeting moved to 4 pm, same room.", "Paste"].forEach(function (t) { verify(says(t), t) })
        var p = button("Paste"); compare(p.y, 238); compare(p.height, 32); compare(p.parent.x + p.x + p.width, 334)
        compare(says("nizho-os.github.io").font.family, "Noto Serif"); compare(says("nizho-os.github.io").elide, Text.ElideLeft)
        compare(says("Meeting moved to 4 pm, same room.").font.pixelSize, 20)
        apart()
        page.destroy(); wait(0); verify(!box.active)
    }
    function test_text_and_code() {
        var code = "def mean(values):\n    total = 0\n    for v in values:\n        total += v\n    return total / len(values)\n\nmarks = [72, 64]\nprint(mean(marks))"
        make([words(2, code, { code: true }), words(41, "The lab report is due on Monday. Please add the second table, check the units in part three and write two lines about why the last reading is higher than all the others.", { more: true }), file(50, 1, "report.pdf")])
        var c = says(code); compare(c.font.family, "JetBrains Mono"); compare(c.font.pixelSize, 13); compare(c.lineCount, 8); verify(!c.truncated); compare(c.parent.width, 310)
        var l = texts().filter(function (t) { return /^The lab/.test(t.text) })[0]; compare(l.font.pixelSize, 14); compare(l.lineCount, 6); verify(l.truncated); verify(l.height <= 132)
        verify(says(".pdf") && says("report.pdf"))
        apart()
    }
    function test_newest_of_each_kind() {
        [link(1), colour(1), file(1, 1, "a.pdf"), file(1, 3, "a.pdf, b.pdf, c.pdf"), words(1, "Hi"), image(1, 100, 900), image(1, 900, 100), image(0)].forEach(function (it, i) {
            make([it, colour(8)])
            compare(drawn()[0].split(" ")[1], ["310x204", "310x204", "153x204", "153x204", "310x204", "96x204", "310x204", "310x204"][i])
            var p = button("Paste"), cap = says(page.caption(it))
            verify(cap && cap.x + cap.width <= p.x - 11, "the caption and Paste have room")
            apart()
        })
        compare(page.caption(image(0)), "On the clipboard")
        compare(page.caption(file(1, 3, "a")), "3 files")
    }
    // beside a few things the places for the other kinds wait, where the empty page has them
    function test_places_that_wait() {
        make([words(1, "Hello")]); ["Link", "Colour", "File"].forEach(function (t) { verify(says(t), t) }); verify(!says("Text")); compare(says("Colour").parent.x, 608); compare(says("File").parent.x, 736); apart()
        box.items = [words(1, "Hello"), image(3)]; verify(says("Link")); verify(!says("Colour") && !says("File"), "no room"); apart()
        box.items = [image(2), link(9), colour(20), words(34, "Hi")]; verify(!says("File"))
        box.items = [link(1), image(0, 600, 1600)]; verify(!says("On the clipboard").truncated); apart()
    }
    function test_ages() {
        make([]); page.now = Date.now()
        compare([0, 0.9, 1, 59.5, 60, 1439, 1440, 2879, 2881].map(function (m) { return page.age(page.now - m * 60000) }).join("|"), "just now|just now|1 min|59 min|1 h|23 h|1 day|1 day|2 days")
        compare(page.age(page.now + 5000), "just now")
    }
    function test_pointer() {
        make([image(2), link(9)])
        mouseClick(tiles()[1], 20, 20); compare(box.pasted.join(), "l9")
        mouseClick(button("Paste")); compare(box.pasted.join(), "l9,i2")
        compare(stand.calls.length, 0, "shut only when the thing is on the clipboard")
        box.picked(); compare(stand.calls.join(), "close")
        stand.reduced = false
        mouseMove(tiles()[1], 20, 20); tryCompare(tiles()[1], "y", 92); mousePress(tiles()[1], 20, 20); tryCompare(tiles()[1], "y", 96); mouseRelease(tiles()[1], 20, 20)
        mouseMove(page, 5, 5); tryCompare(tiles()[1], "y", 96)
        stand.reduced = true; mouseMove(tiles()[1], 20, 20); wait(30); compare(tiles()[1].y, 96, "nothing lifts in reduced motion")
    }
    function test_keyboard() {
        make([image(2), link(9), colour(20)]); stand.keyboardUsed = true
        verify(page.focusFirst()); verify(tiles()[0].activeFocus && tiles()[0].ringed)
        keyClick(Qt.Key_Right); keyClick(Qt.Key_Right); keyClick(Qt.Key_Right); verify(tiles()[2].activeFocus)
        keyClick(Qt.Key_Return); compare(box.pasted.join(), "c20")
        keyClick(Qt.Key_Left); keyClick(Qt.Key_Space); compare(box.pasted.join(), "c20,l9")
        compare(tiles().filter(function (t) { return t.activeFocusOnTab }).length, 1, "one stop for Tab")
        verify(/^Paste\. Link, nizho-os\.github\.io\/nizhoweb, copied 9 min ago$/.test(tiles()[1].Accessible.name), tiles()[1].Accessible.name)
        box.items = [colour(20)]; compare(page.focusFirst(), true); verify(tiles()[0].activeFocus)
    }
    function test_more_than_fit() {
        make([image(1), image(2, 1600, 1000), image(3, 1600, 1001), image(4, 1600, 1002), link(5), link(6)]); stand.keyboardUsed = true
        var row = page.children[0]; verify(row.longer); compare(row.contentX, 0)
        page.focusFirst(); for (var i = 0; i < 5; i++) keyClick(Qt.Key_Right)
        var last = tiles()[5], x = last.mapToItem(page, 0, 0).x; verify(last.activeFocus); verify(x >= 24 && x + last.width <= page.width - 23.9, "the thing with the keyboard is seen whole: " + x)
        mouseWheel(row, 400, 100, 0, 1200); tryCompare(row, "contentX", 0)
        mouseWheel(row, 400, 100, 0, -12000); tryCompare(row, "contentX", row.contentWidth - row.width)
    }
    function test_nothing_data() {
        return [{ tag: "empty", why: "", says: "Copy something and\nit shows up here." }, { tag: "none", why: "none", says: "Crest cannot read the\nclipboard history." }, { tag: "shared", why: "shared", says: "Hidden while the screen\nis shared or recorded" },
            { tag: "meeting", why: "meeting", says: "Hidden while\nMeeting mode is on" }, { tag: "off", why: "off", says: "Hidden: Crest can't tell\nif the screen is shared" }, { tag: "unread", why: "unread", says: "Hidden: Crest can't tell\nif the screen is shared" }]
    }
    function test_nothing(data) {
        box.why = data.why; make([])
        verify(says(data.says)); compare(texts().map(function (t) { return t.text }).sort().join(), [data.says, "Colour", "File", "Link", "Text"].sort().join())
        verify(!page.focusFirst()); apart()
        stand.room = 640; wait(0); verify(says(data.says)); places(1)
    }
    function test_places_data() { return sizes }
    function test_places(data) {
        stand.room = data.room; stand.dpr = data.dpr
        make([words(1, "Milk\nBread\nRice, 2 kg"), image(5, 333, 217), link(9), file(12, 1, "a-rather-long-name-of-a-report-for-the-lab.pdf"), words(30, "x".repeat(300), { more: true })])
        places(data.dpr, true); apart()
        page.destroy(); make([]); places(data.dpr); apart()
    }
}
