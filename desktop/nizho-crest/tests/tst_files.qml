import QtQuick
import QtTest
import "../qml/looks/nizho"

// The Files page: files as their own pictures, the place to drop more, opening, Convert, taking one off, and its words.
PageCase {
    id: tc
    name: "Files"
    Look { id: lk }
    QtObject {
        id: box
        property bool active: false
        property var files: []
        readonly property bool full: files.length >= 12
        property string why: ""
        property var calls: []
        property string answer: ""
        signal handedOver()
        signal notHandedOver()
        function noPicture(id) { calls = calls.concat("none " + id); files = files.map(function (f) { return f.id === id ? Object.assign({}, f, { preview: false, picture: "" }) : f }) }
        function open(id) { calls = calls.concat("open " + id); return answer }
        function convert(id) { calls = calls.concat("convert " + id) }
        function remove(id) { calls = calls.concat("remove " + id); files = files.filter(function (f) { return f.id !== id }) }
    }
    stand: Stand { inside: true; look: lk; shelf: box }
    Component { id: pageC; FilesPage { shell: tc.stand } }
    readonly property string dot: Qt.resolvedUrl("../../nizho-icons/small/apps/org.kde.ark.svg")
    function init() { reset(); box.files = []; box.why = ""; box.calls = []; box.answer = "" }
    function make(files) { box.files = files; page = createTemporaryObject(pageC, tc) }
    function file(id, name, kind, pict) { var d = name.lastIndexOf("."); return { id: id, name: name, kind: kind, preview: !!pict, picture: pict ? dot + "#" + id : "", icon: "", ending: d > 0 ? name.slice(d) : "" } }
    readonly property var three: [file("1", "lab-report.pdf", "page", true), file("2", "coonoor.mp4", "video", true), file("3", "lizard.jpg", "picture", true)]
    function tiles() { return find(page, function (c) { return c.floor !== undefined }) }
    function shapes(list) { list.forEach(function (r, i) { page.shaped(box.files[i].id, r * 100, 100) }) }
    // the pictures of this test are square; wait until they have told so, then give the shapes the test is about
    function ready() { tryVerify(function () { return find(page, function (c) { return c.sourceSize !== undefined && c.source.toString() !== "" && c.status === Image.Loading }).length === 0 }); wait(10) }

    function test_as_drawn() {
        make(three); ready(); shapes([0.75, 310 / 174, 220 / 168])
        verify(box.active)
        compare(tiles().map(function (t) { return t.mapToItem(page, 0, 0).x + "," + t.y + " " + t.width + "x" + t.height }).join("; "), "24,36 138x184; 194,46 310x174; 536,52 220x168")
        ;["lab-report.pdf", "coonoor.mp4", "lizard.jpg", "Drop files here"].forEach(function (t) { verify(says(t), t) })
        var a = says("Drop files here").parent; compare(a.mapToItem(page, 0, 0).x + "," + a.y + " " + a.width + "x" + a.height, "784,36 112x184")
        verify(!button("Convert")); apart()
        page.destroy(); wait(0); verify(!box.active)
    }
    // photographs are mostly 3:2: three files still fit, and show a little less of the wide ones
    function test_a_little_too_wide() {
        make(three); ready(); shapes([0.75, 16 / 9, 1.5])
        var row = find(page, function (c) { return c.spots !== undefined })[0]; verify(!row.longer); compare(tiles()[0].mapToItem(page, 0, 0).x, 24)
        compare(tiles()[1].width, 309); verify(tiles()[2].width >= 210 && tiles()[2].width <= 252, "" + tiles()[2].width)
        var a = says("Drop files here").parent; verify(a.width >= 112 && a.width < 116); compare(a.mapToItem(page, 0, 0).x + a.width, 896)
        shapes([1.4, 16 / 9, 1.9]); verify(row.longer); compare(tiles()[1].width, 309, "far too much: it scrolls, and nothing is cut")
    }
    function test_drop_area() {
        make([three[2]]); ready(); shapes([1])
        var a = says("Drop files here").parent; compare(a.mapToItem(page, 0, 0).x, 24 + 168 + 28); compare(a.mapToItem(page, 0, 0).x + a.width, 896, "it takes what is left")
        stand.dragged = "report.docx"; verify(says("Add report.docx")); verify(!says("Drop files here"))
        verify(find(a, function (c) { return c.border && c.border.width === 2 && seen(c) && Qt.colorEqual(c.border.color, lk.accent) }).length === 1)
        stand.dragged = ""; var all = []; for (var i = 0; i < 12; i++) all.push(file("n" + i, "n" + i + ".txt", "other"))
        box.files = all; verify(!says("Drop files here"), "no place when the shelf is full")
    }
    function test_without_a_picture() {
        make([file("a", "notes.txt", "other"), file("b", "README", "other"), file("c", "clip.mkv", "video", true)]); ready()
        verify(says(".txt")); compare(tiles()[0].width, 138); compare(tiles()[0].height, 168)
        verify(find(tiles()[1], function (c) { return c.path !== undefined && c.size === 48 && seen(c) }).length === 1, "a sign for a file without an ending")
        box.files = [file("d", "gone.png", "picture", true)]; box.files[0].picture = dot + ".not-there"; box.files = box.files.slice(); page.destroy(); make(box.files)
        tryCompare(box, "calls", ["none d"]); verify(says(".png")); compare(tiles()[0].width, 138)
    }
    function test_many() {
        make([file("0", "notes.txt", "other"), three[0], three[1], file("4", "interview-with-a-very-long-name-part-2.mp3", "sound"), three[2], file("5", "readings.csv", "other")])
        ready(); shapes([1, 0.75, 310 / 174, 1, 220 / 168, 1])
        var row = find(page, function (c) { return c.spots !== undefined })[0]
        verify(row.longer); fuzzyCompare(row.contentX, row.contentWidth - row.width, 0.01); compare(says("readings.csv") !== undefined, true)
        var n = texts().filter(function (t) { return /^interview/.test(t.text) })[0]; verify(n.truncated && n.elide === Text.ElideMiddle)
        stand.keyboardUsed = true; page.focusFirst(); verify(tiles()[5].activeFocus, "the newest first")
        for (var i = 0; i < 5; i++) keyClick(Qt.Key_Left)
        compare(row.contentX, 0)
        row.go(130); var v = says("lab-report.pdf"); verify(v.mapToItem(page, 0, 0).x >= 24, "the name of a tile that is cut stays in the panel"); places(1, true)
    }
    function test_open_convert_remove() {
        make(three); ready(); shapes([0.75, 310 / 174, 220 / 168])
        mouseMove(tiles()[1], 100, 90); verify(button("Convert")); compare(button("Convert").y, 230); compare(find(page, function (c) { return c.text === "Convert" && c.implicitTextWidth !== undefined && seen(c) }).length, 1)
        mouseClick(tiles()[1], 100, 90); compare(box.calls.join(), "open 2"); box.handedOver(); compare(stand.calls.join(), "close")
        mouseMove(tiles()[1], 100, 90); mouseClick(button("Convert coonoor.mp4")); compare(box.calls.join(), "open 2,convert 2")
        box.notHandedOver(); verify(says("Convert did not answer"))
        mouseMove(tiles()[0], 60, 90); apart(); mouseClick(button("Take lab-report.pdf off the shelf")); compare(box.files.length, 2)
        box.answer = "missing"; mouseClick(tiles()[0], 100, 90); verify(says("The file is gone"))
    }
    function test_keyboard() {
        make(three); ready(); stand.keyboardUsed = true; verify(page.focusFirst())
        keyClick(Qt.Key_Return); compare(box.calls.join(), "open 3"); verify(button("Convert lizard.jpg"))
        keyClick(Qt.Key_Tab); verify(button("Convert lizard.jpg").activeFocus); keyClick(Qt.Key_Return); compare(box.calls.join(), "open 3,convert 3")
        verify(button("Convert lizard.jpg"), "it stays while it has the keyboard")
        keyClick(Qt.Key_Tab, Qt.ShiftModifier); verify(tiles()[2].activeFocus); keyClick(Qt.Key_Left); keyClick(Qt.Key_Delete); wait(0); compare(box.files.map(function (f) { return f.id }).join(), "1,3")
        verify(tiles()[1].activeFocus, "the keyboard stays in the row")
        compare(find(page, function (c) { return c.activeFocusOnTab && seen(c) }).length <= 2, true)
    }
    function test_refusals_data() { return [{ tag: "full", says: "The shelf is full (12 files)" }, { tag: "folder", says: "Folders do not fit here, only files" }, { tag: "network", says: "Files on network drives do not work here" }, { tag: "missing", says: "The file is gone" }, { tag: "unreadable", says: "This file cannot be read" },
        { tag: "unsaved", says: "Not saved yet: save it first" }, { tag: "saved", says: "Saved in your Screenshots folder" }] }
    function test_refusals(data) {
        make(three); stand.dropped = "added"; compare(page.said, "")
        stand.dropped = data.tag; var t = says(data.says); verify(t); verify(t.x >= page.stripFrom && t.x + t.width <= page.stripTo); verify(!t.truncated)
        stand.dropped = ""
    }
    // the page is loaded by the drop itself
    function test_dropped_before() { stand.dropped = "folder"; make([]); verify(says("Folders do not fit here, only files")) }
    function test_nothing_data() { return [{ tag: "empty", why: "", says: "Drop files here.\nThey stay where they are." }, { tag: "shared", why: "shared", says: "Hidden while the screen\nis shared or recorded" }, { tag: "meeting", why: "meeting", says: "Hidden while\nMeeting mode is on" }, { tag: "off", why: "off", says: "Hidden: Crest can't tell\nif the screen is shared" }, { tag: "unread", why: "unread", says: "Hidden: Crest can't tell\nif the screen is shared" }] }
    function test_nothing(data) {
        box.why = data.why; make([]); verify(says(data.says)); verify(!page.focusFirst()); apart()
        compare(texts().map(function (t) { return t.text }).sort().join(), [data.says, data.why ? "Other files" : "Any file, up to 12", "Pages", "Pictures", "Videos"].sort().join())
        var t = says(data.says), plus = find(page, function (c) { return c.border !== undefined && c.topLeftRadius === 22 && seen(c) }); compare(plus.length, data.why ? 0 : 1, "nothing is to be dropped while it is hidden")
        if (data.why) { var r = t.mapToItem(page, 0, 0); fuzzyCompare(r.y + t.height / 2, 133, 1); fuzzyCompare(r.x + t.width / 2, 194 + 155, 1) }
    }
    // a disk that does not answer: nothing for a moment, then the places as plates; and gone with the answer
    function test_reading() {
        box.why = "looking"; make([]); compare(texts().length, 0, "no word before the files are looked at")
        tryVerify(function () { return !!says("Reading files") }, 1000); compare(texts().length, 1); places(1)
        var bars = find(page, function (c) { return c.dpr !== undefined && c.height === 8 && seen(c) }).map(function (c) { var v = c.mapToItem(page, 0, 0); return v.x + "," + v.y + " " + c.width })
        compare(bars.join("; "), "24,240 96; 194,240 118; 536,240 74")
        var a = says("Reading files").parent; compare(a.x + "," + a.y + " " + a.width + "x" + a.height, "784,36 112x184")
        box.why = ""; compare(says("Reading files"), undefined); verify(says("Drop files here.\nThey stay where they are."))
        box.why = "looking"; wait(150); box.files = three; box.why = ""; wait(250); compare(says("Reading files"), undefined, "a disk that answers at once shows none of it")
    }
    // a thirteenth file: the words stand at the end of the names, in the warning's colour, and run into nothing
    function test_full() {
        var all = []; for (var i = 0; i < 11; i++) all.push(file("n" + i, "a-rather-long-name-" + i + ".txt", "other"))
        make(all.concat(file("last", "evening-at-the-lake-with-a-very-long-name.jpg", "picture", true))); ready()
        shapes(all.map(function () { return 1 }).concat(310 / 168)); compare(page.spots[11].w, 310)
        stand.dropped = "full"; var t = says("The shelf is full (12 files)"); verify(t); compare(t.y, 236); fuzzyCompare(t.x + t.width, 896, 0.51); compare(t.color, lk.warn); apart(); places(1, true)
        mouseMove(tiles()[11], 200, 90); verify(!button("Convert"), "Convert waits for the words"); apart()
        stand.keyboardUsed = true; page.focusFirst(); keyClick(Qt.Key_Tab); verify(button("Convert") && button("Convert").activeFocus, "but not for the keyboard"); compare(page.said, "")
        stand.dropped = ""; stand.dropped = "full"; var row = find(page, function (c) { return c.spots !== undefined })[0]; row.go(0)
        t = says("The shelf is full (12 files)"); verify(t && t.y > 284, "somewhere else in the row: in the strip's line"); apart()
        row.go(1e6); shapes(all.map(function () { return 1 }).concat(0.8)); t = says("The shelf is full (12 files)"); verify(t && t.y > 284, "no room beside the last name"); apart()
        stand.dropped = ""
    }
    function test_places_data() { return sizes }
    function test_places(data) {
        stand.room = data.room; stand.dpr = data.dpr
        make([file("0", "notes.txt", "other"), three[0], three[1], three[2]]); ready(); shapes([1, 0.7, 1.77, 1.3])
        places(data.dpr, true); mouseMove(tiles()[3], 30, 60); places(data.dpr, true); apart()
        box.files = []; places(data.dpr); apart()
    }
}
