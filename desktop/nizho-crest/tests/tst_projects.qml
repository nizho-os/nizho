import QtQuick
import QtTest
import "../qml/looks/nizho"

// The Projects page: a dot for each day with commits, which are still to push, files to commit, what the words say,
// rows that cannot be read, more than three, fewer, and none.
PageCase {
    id: tc
    name: "ProjectsPage"
    Look { id: lk }
    QtObject {
        id: box
        property bool active: true
        property var rows: []
        property var days: { var o = []; for (var i = 13; i >= 0; i--) o.push(new Date(2026, 11, 13 - i)); return o }     // 30 Nov .. 13 Dec
        property string why: ""
        property var calls: []
        signal handedOver()
        function open(id) { calls = calls.concat("open " + id) }
        function remove(id) { calls = calls.concat("remove " + id); rows = rows.filter(function (r) { return r.id !== id }) }
    }
    stand: Stand { inside: true; look: lk; projects: box }
    Component { id: pageC; ProjectsPage { shell: tc.stand } }
    function init() { reset(); box.rows = []; box.why = ""; box.calls = [] }
    function make(rows) { box.rows = rows; page = createTemporaryObject(pageC, tc) }
    readonly property var none14: [0,0,0,0,0,0,0,0,0,0,0,0,0,0]
    function row(name, more) { return Object.assign({ id: "/x/" + name, name: name, state: "ok", branch: "main", files: 0, more: false, push: 0, pull: 0, days: [0,2,5,1,0,0,3,4,2,0,0,6,3,2], fresh: none14 }, more || {}) }
    function dots() { return find(page, function (c) { return c.fresh === true || c.fresh === false && c.n !== undefined }).filter(seen) }
    function bars() { return find(page, function (c) { return c.dpr !== undefined && c.path === undefined && seen(c) && Qt.colorEqual(c.color, lk.track) }).map(function (c) { var v = c.mapToItem(page, 0, 0); return v.x + "," + v.y + " " + c.width + "x" + c.height }) }
    function rings() { return find(page, function (c) { return c.dash !== undefined && seen(c) }) }

    function test_as_drawn() {
        make([row("portfolio", { files: 2 }), row("college-notes", { push: 3, days: [0,0,0,0,0,0,0,0,0,0,0,0,0,3], fresh: [0,0,0,0,0,0,0,0,0,0,0,0,0,3] }), row("weather-app", { branch: "fix-search" })])
        compare(page.step, 37); compare(page.todayX, 717)
        ;["portfolio", "college-notes", "weather-app", "fix-search", "2 files to commit", "3 commits to push", "Nothing to push", "Today", "30 Nov", "3 Dec", "6", "9", "12"].forEach(function (t) { verify(says(t), t) })
        compare(says("2 files to commit").x, 770); compare(says("Today").color, lk.ink)
        compare(says("3 commits to push").color.toString(), lk.accent.toString()); compare(says("Nothing to push").color.toString(), lk.ink2.toString())
        compare(dots().length, 9 + 1 + 9); compare(dots().filter(function (d) { return Qt.colorEqual(d.color, lk.accent) }).length, 1, "only days that are still to push have the accent")
        var d = dots()[0], v = d.mapToItem(page, d.width / 2, d.height / 2); compare(v.x, 236 + 37); compare(v.y, 58)
        compare(rings().length, 1); compare(rings()[0].mapToItem(page, rings()[0].width / 2, 0).x, 741)
        verify(!says("Add a folder") && !button("Choose folders")); apart()
    }
    function test_words() {
        make([])
        compare([{ files: 1 }, { files: 999, more: true }, { push: 1 }, { push: 4, pull: 2 }, { pull: 1 }, { pull: 2 }, { push: -1 }, {}, { state: "reading" }].map(function (m) { return page.todo(row("a", m)) }).join("|"),
            "1 file to commit|999+ files to commit|1 commit to push|4 commits to push|1 commit to pull|2 commits to pull|No remote branch|Nothing to push|")
    }
    function test_cannot_be_read() {
        make([row("old-site", { state: "missing", branch: "", days: [] }), row("photos", { state: "no-project", branch: "", days: [] }), row("detached", { branch: "", push: -1 })])
        verify(says("Folder not found") && says("No Git project here") && says("no branch") && says("No remote branch"))
        verify(!says("Nothing to push")); compare(find(page, function (c) { return c.text === "Remove from list" && c.implicitTextWidth !== undefined && seen(c) }).length, 2); compare(says("Folder not found").color, lk.warn); compare(says("No Git project here").color.toString(), lk.ink2.toString()); compare(says("Folder not found").mapToItem(page, 0, 0).x, 43); apart()
        mouseClick(page, 300, 60); compare(box.calls.length, 0, "a row that cannot be read opens nothing")
        mouseClick(button("Remove old-site from Crest")); compare(box.calls.join(), "remove /x/old-site"); compare(box.rows.length, 2)
        ;["network", "other-account", "too-big", "unreadable"].forEach(function (s) { box.rows = [row("a", { state: s })]; verify(says(page.failures[s]), s); verify(!says(page.failures[s]).truncated, s); compare(dots().length, 0) })
        verify(!/network/i.test(page.failures.network), "a Windows disk opened by ntfs-3g and a vault get this state too: " + page.failures.network)
        box.rows = [row("a", { state: "reading", branch: "", days: [] })]; compare(dots().length, 0); verify(says("a")); verify(!says("no branch"))
        verify(!says("Reading"), "most answers come at once"); tryVerify(function () { return !!says("Reading") }, 1000); compare(bars().join("; "), "24,61 58x8"); places(1); apart()
        box.rows = [row("a")]; compare(bars().length, 0); compare(page.slow, false); verify(!says("Reading"))
    }
    function test_more_than_three() {
        make([1, 2, 3, 4, 5, 6, 7].map(function (i) { return row("p" + i) })); stand.keyboardUsed = true
        verify(says("1-3 of 7") && says("p3") && !says("p4")); apart()
        page.focusFirst(); for (var i = 0; i < 3; i++) keyClick(Qt.Key_Down)
        verify(says("2-4 of 7") && says("p4") && !says("p1")); keyClick(Qt.Key_Return); compare(box.calls.join(), "open /x/p4")
        mouseWheel(page, 400, 100, 0, -120); verify(says("3-5 of 7")); mouseWheel(page, 400, 100, 0, -12000); verify(says("5-7 of 7")); mouseWheel(page, 400, 100, 0, 1200000); verify(says("1-3 of 7"))
        mouseMove(page, 300, 60 + 78); compare(page.over, 1); mouseMove(page, 300, 60 + 156); compare(page.over, 2); mouseMove(page, 300, 275); compare(page.over, -1)
        mouseClick(page, 300, 60 + 78); compare(box.calls[1], "open /x/p2"); box.handedOver(); compare(stand.calls.join(), "close")
        box.rows = box.rows.slice(0, 2); verify(says("p1") && says("p2")); compare(page.upper, 0)
    }
    // Crest does not ask the server, so the words say from when the number is
    function test_to_pull() {
        make([row("a", { pull: 2 }), row("b", { pull: 2, push: 1 }), row("c", { pull: 1, files: 1 })])
        var t = texts().filter(function (c) { return c.text === "at the last fetch" }); compare(t.length, 1, "only where the pull is what the row says"); compare(t[0].mapToItem(page, 0, 0).y, 28 + 29); compare(says("2 commits to pull").mapToItem(page, 0, 0).y, 28 + 11); apart(); places(1)
    }
    function test_fewer() {
        make([row("a")]); var b = button("Add a folder"); verify(b); verify(!button("Choose folders")); apart()
        mouseClick(b); compare(stand.calls.join(), "open settings,close")
        box.rows = [row("a"), row("b")]; verify(button("Add a folder")); apart()
    }
    function test_none() {
        make([]); verify(says("Choose the folders you work in")); verify(page.focusFirst()); keyClick(Qt.Key_Return); compare(stand.calls.join(), "open settings,close")
        verify(says("Today")); apart(); places(1)
        compare(texts().filter(function (t) { return t.text === "Folder" || t.text === "Branch" }).length, 4); verify(says("Files to commit") && says("Commits to push"))
        compare(find(page, function (c) { return c.blank === true && seen(c) }).length, 28, "empty days"); compare(dots().length, 0, "none of them a day with commits")
        box.rows = [row("a")]; verify(!says("Folder")); box.rows = []
        ;[["shared", "Hidden while the screen is shared or recorded"], ["meeting", "Hidden while Meeting mode is on"], ["off", "Hidden: the camera and microphone dots aren't running"], ["unread", "Hidden: Crest can't tell if the screen is shared"]].forEach(function (w) {
            box.why = w[0]; verify(says(w[1]), w[1]); verify(!button("Choose folders")); verify(!page.focusFirst())
            compare(bars().join("; "), [106, 184].map(function (y) { return [[52, 6, 104, 10], [52, 31, 58, 8], [222, 29, 521, 2], [770, 25, 126, 8]].map(function (b) { return b[0] + "," + (b[1] + y) + " " + b[2] + "x" + b[3] }).join("; ") }).join("; "))
            compare(texts().map(function (t) { return t.text }).sort().join(), [w[1], "12", "3 Dec", "30 Nov", "6", "9", "Today"].sort().join(), "nothing else is said"); places(1); apart()
        })
    }
    function test_long_names() {
        make([row("a-very-long-name-for-a-project-that-has-no-end", { branch: "feature/with-a-very-long-name-indeed", files: 999, more: true })])
        ;[2560, 640].forEach(function (r) { stand.room = r; wait(0); apart(); var n = texts().filter(function (t) { return /^a-very/.test(t.text) })[0]; verify(n.truncated); compare(n.elide, Text.ElideMiddle)
            var b = texts().filter(function (t) { return /^feature/.test(t.text) })[0]; verify(b.truncated); compare(b.elide, Text.ElideRight); if (r === 1920) { compare(n.width, 186); compare(b.width, 167) } })
    }
    function test_places_data() { return sizes }
    function test_places(data) {
        stand.room = data.room; stand.dpr = data.dpr
        make([row("portfolio", { files: 2 }), row("college-notes", { push: 3 }), row("gone", { state: "missing", days: [] }), row("weather-app")])
        places(data.dpr); apart(); mouseMove(page, 300, 60 + 156); places(data.dpr)
        box.rows = [row("a")]; places(data.dpr); apart(); box.rows = []; places(data.dpr); apart()
        dots().forEach(function (d) { var v = d.mapToItem(page, d.width / 2, d.height / 2), k = data.dpr; verify(Math.abs(v.y * k - Math.round(v.y * k)) < 1e-6) })
    }
}
