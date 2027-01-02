import QtQuick
import "Icons.js" as Icons

// The user's projects on one calendar: a dot for each day with commits, in the accent while the remote branch does not
// have them, and a dashed ring after today for files that are not committed. projects.cpp reads them when Crest opens.
Page {
    id: page
    readonly property var projects: shell.projects
    readonly property var rows: projects ? projects.rows : []
    readonly property var days: projects ? projects.days : []
    readonly property string why: projects ? projects.why : ""
    Connections {
        target: page.projects
        ignoreUnknownSignals: true
        function onHandedOver() { page.shell.closePanel() }
    }
    function focusFirst() {
        if (rows.length > 0) { list.forceActiveFocus(Qt.TabFocusReason); return true }
        if (choose.visible) { choose.forceActiveFocus(Qt.TabFocusReason); return true }
        return false
    }

    readonly property bool narrow: width < 800
    readonly property real x0: narrow ? 176 : 236                     // the first day
    readonly property real wordsX: width - 150
    readonly property real step: (wordsX - 53 - x0) / 13               // 37 where the panel has its full width
    readonly property real todayX: x0 + 13 * step
    function rowY(n) { return 28 + 78 * n }
    readonly property int shownRows: 3
    property int upper: 0                                               // the first row that is seen
    readonly property int highest: Math.max(0, rows.length - shownRows)
    onHighestChanged: if (upper > highest) upper = highest
    property int current: 0
    // Git answers in a moment as a rule; only a slow one is told about
    readonly property bool waiting: rows.some(function (r) { return r.state === "reading" })
    property bool slow: false
    onWaitingChanged: if (!waiting) slow = false
    Timer { interval: 300; running: page.waiting; onTriggered: page.slow = true }
    onRowsChanged: if (current >= rows.length) current = Math.max(0, rows.length - 1)
    function pick(n) {
        current = Math.max(0, Math.min(rows.length - 1, n))
        if (current < upper) upper = current
        else if (current >= upper + shownRows) upper = current - shownRows + 1
    }

    readonly property var failures: ({ missing: "Folder not found", "no-project": "No Git project here", network: "Crest skips this drive",
        "other-account": "Belongs to another account", "too-big": "Too big to read here", unreadable: "Git could not read it" })
    function count(n, one, many, more) { return n + (more ? "+ " : " ") + (n === 1 && !more ? one : many) }
    // the first of these that is true
    function todo(r) {
        return r.state !== "ok" ? "" : r.files > 0 ? count(r.files, "file to commit", "files to commit", r.more) : r.push > 0 ? count(r.push, "commit to push", "commits to push")
            : r.pull > 0 ? count(r.pull, "commit to pull", "commits to pull") : r.push < 0 ? "No remote branch" : "Nothing to push"
    }
    function spoken(r) {
        return r.name + ", " + (failures[r.state] || (r.state === "reading" ? "being read" : (r.branch ? "branch " + r.branch : "no branch") + ", " + todo(r)
            + ", commits on " + r.days.filter(function (n) { return n > 0 }).length + " of 14 days"))
    }

    component Words: Text { textFormat: Text.PlainText; color: page.look.ink2; font.pixelSize: 13; Accessible.ignored: true }
    component Hair: Box { dpr: page.shell.dpr; small: page.shell.small; color: page.look.hair }
    component Bar: Box { dpr: page.shell.dpr; small: page.shell.small; height: page.s(8); color: page.look.track }
    // the line of a row that has nothing to tell
    component DashLine: Row {
        id: dashes
        readonly property real end: page.s(page.todayX + 26)
        property real line: 1.5
        x: page.s(page.x0 - 14); spacing: page.s(4)
        Repeater { model: dashes.visible ? Math.floor((dashes.end - dashes.x + 4) / 9) : 0; Box { dpr: page.shell.dpr; small: page.shell.small; width: page.s(5); height: page.s(dashes.line); color: page.look.rail } }
    }

    // the row under the pointer: from line to line, under everything else
    property int over: -1
    Box {
        readonly property var it: page.rows[page.upper + page.over]
        visible: page.over >= 0 && !!it && !page.failures[it.state]
        dpr: page.shell.dpr; small: page.shell.small
        x: 1 / dpr; width: page.width - 2 / dpr
        y: page.over > 0 ? page.s(page.rowY(page.over - 1) + 56) + 1 / dpr : 0; height: page.s(page.rowY(Math.max(0, page.over)) + 56) - y
        color: page.look.blend(0.04)
    }
    Repeater { model: page.shownRows; Hair { required property int index; y: page.s(page.rowY(index) + 56); width: page.width; height: 1 / dpr } }
    Hair { x: page.s(page.todayX); y: page.s(20); width: 1 / dpr; height: page.s(226) }

    Item {
        id: list
        width: page.width; height: page.s(page.rowY(2) + 56)
        activeFocusOnTab: page.rows.length > 0
        Accessible.role: Accessible.List
        Accessible.focusable: true
        Accessible.name: "Projects. " + (page.rows[page.current] ? page.spoken(page.rows[page.current]) : "")
        onActiveFocusChanged: if (activeFocus) page.pick(page.current)
        Keys.onPressed: (e) => {
            var by = e.key === Qt.Key_Down ? 1 : e.key === Qt.Key_Up ? -1 : 0, r = page.rows[page.current]
            if (by) { page.shell.keyboardUsed = true; page.pick(page.current + by) }
            else if (r && !page.failures[r.state] && [Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space].indexOf(e.key) >= 0) page.projects.open(r.id)
            else if (r && page.failures[r.state] && e.key === Qt.Key_Delete) page.projects.remove(r.id)
            else return
            e.accepted = true
        }
        WheelHandler {
            enabled: page.highest > 0
            property real turned: 0
            onWheel: (e) => {
                turned += e.angleDelta.y
                while (Math.abs(turned) >= 120) { page.upper = Math.max(0, Math.min(page.highest, page.upper - (turned > 0 ? 1 : -1))); turned -= turned > 0 ? 120 : -120 }
            }
        }
        Repeater {
            model: Math.min(page.shownRows, page.rows.length)
            Item {
                id: one
                required property int index
                readonly property int n: page.upper + index
                readonly property var it: page.rows[n] || ({ id: "", name: "", state: "reading", branch: "", files: 0, more: false, push: 0, pull: 0, days: [], fresh: [] })
                readonly property bool waiting: it.state === "reading" && page.slow
                readonly property string failed: page.failures[it.state] || ""
                readonly property bool ringed: list.activeFocus && page.shell.keyboardUsed && page.current === n
                y: page.s(page.rowY(index)); width: page.width; height: page.s(56)
                MouseArea {
                    id: area
                    y: page.s(-21); width: parent.width; height: page.s(77)
                    hoverEnabled: true
                    onContainsMouseChanged: if (containsMouse) page.over = one.index; else if (page.over === one.index) page.over = -1
                    onClicked: { page.shell.keyboardUsed = false; page.current = one.n; if (one.failed === "") page.projects.open(one.it.id) }
                }
                Rect {
                    shell: page.shell
                    visible: one.ringed
                    x: page.s(14); y: page.s(-8); width: page.s(page.width - 28); height: page.s(58)
                    color: "transparent"; rim: 2; rimColor: page.look.ink
                }
                Text {
                    x: page.s(24); y: 0
                    width: page.s(page.x0 - 14 - 12) - x
                    textFormat: Text.PlainText
                    elide: Text.ElideMiddle
                    text: one.it.name
                    color: one.failed === "" ? page.look.ink : page.look.ink2
                    font.family: page.look.serif; font.pixelSize: 18
                    Accessible.ignored: true
                }
                Icon { shell: page.shell; visible: branch.visible; x: page.s(24); y: page.s(27); size: 14; path: Icons.gitBranchLine; color: page.look.ink2 }
                Words {
                    id: branch
                    visible: one.it.state === "ok"
                    x: page.s(43); y: page.s(27 + 7 - height / 2); width: page.s(page.x0 - 14 - 12) - x
                    elide: Text.ElideRight
                    text: one.it.branch || "no branch"
                    font.pixelSize: 12
                }
                // why it cannot be read, where its branch would be; on a narrow screen it needs the line's room too
                Icon { shell: page.shell; readonly property bool warns: ["missing", "unreadable"].indexOf(one.it.state) >= 0; visible: one.failed !== ""; x: page.s(24); y: page.s(27); size: 14; path: warns ? Icons.warningFill : Icons.folderLine; color: warns ? page.look.warn : page.look.ink2 }
                Words {
                    visible: one.failed !== ""
                    x: page.s(43); y: page.s(27 + 7 - height / 2); width: (page.narrow ? remove.x : page.s(page.x0 - 14)) - 12 - x
                    elide: Text.ElideRight
                    text: one.failed
                    color: ["missing", "unreadable"].indexOf(one.it.state) >= 0 ? page.look.warn : page.look.ink2
                    font.pixelSize: 12
                }
                DashLine { visible: one.failed !== "" && !page.narrow; line: 1; y: page.s(30) }

                // still being read
                Bar { visible: one.waiting; x: page.s(24); y: page.s(33); width: page.s(58) }
                DashLine { visible: one.waiting; line: 1; y: page.s(30) }
                Icon { shell: page.shell; visible: one.waiting; x: page.s(page.wordsX); y: page.s(20); size: 16; path: Icons.hourglassLine; color: page.look.ink2 }
                Words { visible: one.waiting; x: page.s(page.wordsX + 22); y: page.s(20); text: "Reading" }

                Item {
                    visible: one.failed === "" && !one.waiting
                    readonly property bool waits: one.it.files > 0          // files to commit: the line ends at their ring
                    Box { dpr: page.shell.dpr; small: page.shell.small; x: page.s(page.x0 - 14); y: page.s(29); height: page.s(2); width: page.s(page.todayX + (parent.waits ? 17 : 26)) - x; color: page.look.blend(0.33); topLeftRadius: 1; bottomLeftRadius: 1; topRightRadius: 1; bottomRightRadius: 1 }
                    Repeater {
                        model: 14
                        Painted {
                            shell: page.shell
                            required property int index
                            readonly property int n: one.it.days[index] || 0
                            readonly property bool fresh: (one.it.fresh[index] || 0) > 0
                            visible: n > 0
                            // its middle lies on the line's and on the day's; so its size takes even steps
                            width: 2 * page.s(3 + Math.min(n, 6) * 0.45); height: width
                            path: "M128,0a128,128,0,1,0,.01,0Z"       // Qt draws so small a Rectangle with corners
                            x: page.s(page.x0 + index * page.step) - width / 2; y: page.s(30) - height / 2
                            color: fresh ? page.look.accent : page.look.ink2
                        }
                    }
                    Dashes { visible: parent.waits; shell: page.shell; x: page.s(page.todayX + 24) - width / 2; y: page.s(30) - height / 2; width: 2 * page.s(6.75); height: width; radius: width / 2; line: 1.5; dash: 4.4; gap: 2.8; color: page.look.ink }
                }
                Words {
                    id: todo
                    visible: one.failed === "" && text !== ""
                    readonly property bool pulls: one.it.state === "ok" && !(one.it.files > 0) && !(one.it.push > 0) && one.it.pull > 0
                    x: page.s(page.wordsX); y: page.s(pulls ? 11 : 20)
                    text: page.todo(one.it)
                    color: one.it.state === "ok" && !(one.it.files > 0) && one.it.push > 0 ? page.look.accent : page.look.ink2
                    font.features: ({ "tnum": 1 })
                }
                // Crest asks no server: the number is as old as the last fetch
                Words { visible: todo.pulls; x: todo.x; y: page.s(29); text: "at the last fetch"; font.pixelSize: 12 }
                Button {
                    id: remove
                    visible: one.failed !== ""
                    shell: page.shell
                    text: page.narrow ? "Remove" : "Remove from list"
                    weight: Font.DemiBold
                    fill: page.look.track
                    label: "Remove " + one.it.name + " from Crest"
                    x: page.s(page.width - 24) - width; y: page.s(12); width: page.s(implicitTextWidth + 28); height: page.s(32)
                    onActivated: page.projects.remove(one.it.id)
                }
            }
        }
    }

    // rows that are free: no folder is chosen yet, or fewer than three
    readonly property int free: Math.max(0, shownRows - rows.length)
    readonly property bool none: rows.length === 0
    readonly property bool hidden: none && why !== ""
    readonly property string note: why === "shared" ? "Hidden while the screen is shared or recorded" : why === "meeting" ? "Hidden while Meeting mode is on" : why === "off" ? "Hidden: the camera and microphone dots aren't running"
        : why === "unread" ? "Hidden: Crest can't tell if the screen is shared" : none ? "Choose the folders you work in" : ""
    Text {
        visible: page.none
        x: page.s(24); y: page.s(40); width: (choose.visible ? choose.x : page.width - (page.hidden ? 44 : 24)) - x - 12
        textFormat: Text.PlainText
        elide: Text.ElideRight
        text: page.note
        color: page.look.ink
        font.family: page.look.serif; font.pixelSize: page.narrow ? 18 : 22
    }
    Button {
        id: choose
        visible: page.free > 0 && page.why === ""
        shell: page.shell
        current: page.none
        fill: page.look.track
        text: page.none ? "Choose folders" : "Add a folder"
        weight: Font.DemiBold
        label: text + " in Settings"
        x: page.s(page.width - 24) - width; y: page.s(page.none ? 38 : page.rowY(page.rows.length) + 12); width: page.s(implicitTextWidth + 28); height: page.s(32)
        onActivated: { page.shell.host.open("settings"); page.shell.closePanel() }
    }
    Repeater {
        model: page.shownRows
        DashLine {
            required property int index
            // the button stands at the end of the first free row; its line would run into it
            visible: index >= page.rows.length && !page.none
            y: page.s(page.rowY(index) + 30)
        }
    }
    // no folder chosen yet: what a row will say, in its own places, with empty days
    Repeater {
        model: page.none && !page.hidden ? [1, 2] : []
        Item {
            id: blank
            required property int modelData
            readonly property bool waits: modelData === 1
            y: page.s(page.rowY(modelData)); width: page.width
            Icon { shell: page.shell; x: page.s(24); y: page.s(1); size: 20; path: Icons.folderLine; color: page.look.ink2 }
            Words { x: page.s(52); y: page.s(2); text: "Folder" }
            Icon { shell: page.shell; x: page.s(27); y: page.s(28); size: 14; path: Icons.gitBranchLine; color: page.look.ink2 }
            Words { x: page.s(52); y: page.s(27); text: "Branch"; font.pixelSize: 12 }
            Box { dpr: page.shell.dpr; small: page.shell.small; x: page.s(page.x0 - 14); y: page.s(29); height: page.s(2); width: page.s(page.todayX + (blank.waits ? 17 : 26)) - x; color: page.look.blend(0.33) }
            Repeater {
                model: 14
                Painted {
                    shell: page.shell
                    required property int index
                    readonly property bool blank: true
                    width: 2 * page.s(4.75); height: width
                    path: "M128,0a128,128,0,1,0,.01,0Z"
                    x: page.s(page.x0 + index * page.step) - width / 2; y: page.s(30) - height / 2
                    color: page.look.ink2
                    Painted { shell: page.shell; width: 2 * page.s(3.25); height: width; x: (parent.width - width) / 2; y: x; path: parent.path; color: page.look.face }
                }
            }
            Dashes { visible: blank.waits; shell: page.shell; x: page.s(page.todayX + 24) - width / 2; y: page.s(30) - height / 2; width: 2 * page.s(6.75); height: width; radius: width / 2; line: 1.5; dash: 3; gap: 3; color: page.look.ink2 }
            Words { x: page.s(page.wordsX); y: page.s(20); text: blank.waits ? "Files to commit" : "Commits to push" }
        }
    }
    // hidden: the page's own shape as bars, and nothing of the projects, not even how many there are
    Icon { shell: page.shell; visible: page.hidden; size: 20; x: page.s(page.width - 24) - size; y: page.s(46); path: Icons.eyeSlashLine; color: page.look.ink2 }
    Repeater {
        model: page.hidden ? [1, 2] : []
        Item {
            required property int modelData
            y: page.s(page.rowY(modelData)); width: page.width
            Icon { shell: page.shell; x: page.s(24); y: page.s(1); size: 20; path: Icons.folderLine; color: page.look.ink2 }
            Bar { x: page.s(52); y: page.s(6); width: page.s(Math.min(104, page.x0 - 14 - 12 - 52)); height: page.s(10) }
            Icon { shell: page.shell; x: page.s(27); y: page.s(28); size: 14; path: Icons.gitBranchLine; color: page.look.ink2 }
            Bar { x: page.s(52); y: page.s(31); width: page.s(58) }
            Bar { x: page.s(page.x0 - 14); y: page.s(29); width: page.s(page.todayX + 26) - x; height: page.s(2) }
            Bar { x: page.s(page.wordsX); y: page.s(25); width: page.s(page.width - 24) - x }
        }
    }

    // ---- the calendar under them ----
    Repeater { model: 14; Hair { required property int index; x: page.s(page.x0 + index * page.step); y: page.s(246); width: 1 / dpr; height: page.s(4) } }
    Repeater {
        model: page.days.length === 14 ? 14 : 0
        Words {
            required property int index
            readonly property date day: page.days[index]
            readonly property bool today: index === 13
            readonly property bool month: index === 0 || day.getMonth() !== new Date(page.days[Math.max(0, index - 3)]).getMonth()
            visible: today || (index % 3 === 0 && page.todayX - page.x0 - index * page.step > 34)
            x: page.s(page.x0 + index * page.step - width / 2); y: page.s(264 - baselineOffset)
            text: today ? "Today" : day.toLocaleDateString(Qt.locale(), month ? "d MMM" : "d")
            color: today ? page.look.ink : page.look.ink2
            font.pixelSize: 12
        }
    }
    Words { visible: page.highest > 0; x: page.s(24); y: page.s(264 - baselineOffset); text: (page.upper + 1) + "-" + (page.upper + page.shownRows) + " of " + page.rows.length; font.pixelSize: 12 }
}
