import QtQuick
import QtQuick.Shapes
import "Icons.js" as Icons

// Which program used microphone, camera or screen, as bars along the day. It is what the privacy dots
// (org.nizho.PrivacyIndicator) saw and still have in memory; Crest itself looks at no microphone and no camera.
Page {
    id: page
    readonly property var told: shell.media.uses
    readonly property bool known: told !== undefined && told.since > 0
    readonly property var list: told && told.uses ? told.uses : []
    // Do the dots look right now? Not when they are gone, have no reading, or say themselves that nobody looks since then.
    readonly property bool looking: known && ["off", "unread"].indexOf(shell.media.hiddenWhy) < 0 && !(told.unchecked || []).some(function (g) { return !(g.to > 0) })
    readonly property bool gone: !known && ["", "unread", "shared"].indexOf(shell.media.hiddenWhy) < 0
    property double now: Date.now() / 1000
    Timer { interval: 30000; repeat: true; triggeredOnStart: true; running: page.showing; onTriggered: page.now = Date.now() / 1000 }
    onToldChanged: now = Date.now() / 1000

    Tones { id: tones; shell: page.shell }
    function tone(kind) { return tones.tone(kind) }

    readonly property var lanes: [{ kind: "microphone", name: "Microphone" }, { kind: "camera", name: "Camera" }, { kind: "screen", name: "Screen" }]
    readonly property real laneY: 84
    readonly property real laneH: 54
    readonly property real x0: width < 800 ? 148 : 176
    readonly property real x1: width - 24

    // The axis: the last eight hours, longer when something was used before, never from before the dots looked, and
    // never less than ten minutes.
    readonly property double from: {
        if (!known) return now - 3600
        var first = now - 8 * 3600
        list.forEach(function (u) { if (u.from - 300 < first) first = u.from - 300 })
        return Math.min(Math.max(first, told.since || 0), now - 600)
    }
    function px(t) { return x0 + (x1 - x0) * Math.max(0, Math.min(1, (t - from) / (now - from))) }
    function clockAt(t) { return new Date(t * 1000).toLocaleTimeString(Qt.locale(), Locale.ShortFormat) }

    // Two programs at the same time share the height of the lane: `row` of `rows`.
    readonly property var bars: {
        var out = []
        if (!known) return out
        lanes.forEach(function (lane, n) {
            var here = list.filter(function (u) { return u.kind === lane.kind }).sort(function (a, b) { return a.from - b.from }), group = [], end = 0
            function close() { var rows = group.reduce(function (m, b) { return Math.max(m, b.row + 1) }, 0); group.forEach(function (b) { b.rows = rows; out.push(b) }); group = [] }
            here.forEach(function (u) {
                var to = u.to > 0 ? u.to : now, ends = []
                if (u.from >= end) close()
                group.forEach(function (b) { ends[b.row] = Math.max(ends[b.row] || 0, b.to) })
                for (var row = 0; row < ends.length && ends[row] > u.from; row++) ;
                group.push({ lane: n, row: row, rows: 1, from: u.from, to: to, live: u.to === 0, name: u.name, icon: u.icon, own: u.own })
                end = Math.max(end, to)
            })
            close()
        })
        return out.sort(function (a, b) { return a.from - b.from || a.lane - b.lane })
    }
    readonly property var marks: {
        var span = (now - from) / 3600, step = [0.25, 0.5, 1, 2, 3, 6].filter(function (h) { return span / h <= 5 })[0] || 6, d = new Date(from * 1000), out = []
        d.setHours(0, 0, 0, 0)
        for (var t = d.getTime() / 1000; t < now; t += step * 3600)
            if (t > from && px(t) > x0 + 130 && px(t) < x1 - 60) out.push(t)
        return out
    }

    // the bar that is told in words: under the pointer, or chosen with the arrow keys
    property int picked: -1
    onBarsChanged: if (picked >= bars.length) picked = -1
    // A use that was there when the dots began to look, or looked again, may have begun long before: no start is told.
    function startKnown(b) { return b.from > told.since + 1 && !(told.unchecked || []).some(function (g) { return g.to > 0 && Math.abs(g.to - b.from) <= 1 }) }
    function tell(b) {
        var who = b.name === "" ? "A program" : b.own ? b.name + " (name given by the app)" : b.name
        var day = dayOf(b.from)
        return who + ", " + lanes[b.lane].name.toLowerCase() + ", " + (!startKnown(b) ? (b.live ? "in use" : "until " + clockAt(b.to)) : b.live ? "since " + day + clockAt(b.from) : day + clockAt(b.from) + " to " + clockAt(b.to))
    }
    // ---- what is in use now, in words ----
    readonly property var here: looking ? list.filter(function (u) { return u.to === 0 }).sort(function (a, b) { return b.from - a.from }) : []
    readonly property var newest: here.length > 0 ? here[0] : null
    // with what the same program uses besides
    readonly property var kinds: newest ? lanes.map(function (l) { return l.kind }).filter(function (k) { return here.some(function (u) { return u.kind === k && u.name === newest.name && u.icon === newest.icon }) }) : []
    // one thing used by several programs: from the first of them on it was never free
    readonly property var together: newest ? (kinds.length === 1 ? [newest].concat(besides) : [newest]) : []
    readonly property double begin: together.reduce(function (m, u) { return Math.min(m, u.from) }, newest ? newest.from : 0)     // in use since then, or longer
    readonly property double start: together.length && together.every(startKnown) ? begin : 0
    // while nothing is in use: the one that ended last
    readonly property var last: looking && !newest ? list.reduce(function (m, u) { return !m || u.to > m.to ? u : m }, null) : null
    property double second: Date.now() / 1000
    readonly property int lasted: Math.max(0, second - begin)
    Timer { interval: page.lasted < 60 ? 1000 : 5000; repeat: true; triggeredOnStart: true; running: page.showing && page.begin > 0; onTriggered: page.second = Date.now() / 1000 }
    onBeginChanged: second = Date.now() / 1000
    readonly property string length: begin <= 0 ? "" : lasted < 60 ? lasted + " s" : lasted < 3600 ? Math.floor(lasted / 60) + " min"
        : Math.floor(lasted / 3600) + " h " + Math.floor(lasted % 3600 / 60) + " min"
    function joined(words) { return words.length < 2 ? words.join("") : words.slice(0, -1).join(", ") + " and " + words[words.length - 1] }
    readonly property var besides: newest ? here.filter(function (u) { return u.kind === newest.kind && (u.name !== newest.name || u.icon !== newest.icon) }) : []
    readonly property string who: newest ? newest.name || "A program" : ""
    // what follows the name; it is never cut, a long name is, in its middle
    readonly property string what: besides.length && kinds.length === 1 ? " and " + besides.length + " more are using the " + joined(kinds) : " is using the " + joined(kinds)
    readonly property bool shared: !!newest && !!shell.media.hidden && kinds.length === 1 && kinds[0] === "screen" && newest.name === ""
    TextMetrics { id: whatRuler; font.family: page.look.serif; font.pixelSize: 22; text: page.what }
    TextMetrics { id: whoRuler; font: whatRuler.font; text: page.who; elide: Text.ElideMiddle; elideWidth: Math.max(60, words.width - whatRuler.advanceWidth - 2) }
    readonly property string title: !looking ? (gone ? "The camera and microphone dots aren't running" : known ? "The camera and microphone dots have no reading right now" : "The camera and microphone dots have no reading yet")
        : !newest ? "No use detected" : shared ? "The screen is shared or recorded" : who + what
    readonly property string note: {
        if (!looking) return known ? (list.length ? "What they saw before is below." : "Nizho cannot tell what is in use at this moment.") : "This page shows what they see. Without them there is nothing to show."
        var hidden = shell.media.hidden ? shared ? " Program names are hidden until it ends." : " Program names are hidden while the screen is shared." : ""
        if (!newest) return "Microphone, camera and screen sharing, " + (list.length || told.unchecked && told.unchecked.length ? "right now." : "since " + dayOf(from) + clockAt(from) + ".") + hidden
        var out = [start > 0 ? "Since " + dayOf(start) + clockAt(start) + "." : "Already in use when the dots " + (begin > told.since + 1 ? "looked again." : "started.")], none = []
        if (together.length === 2 && start > 0 && together.every(function (u) { return u.name !== "" }))
            out = [[together[1], together[0]].map(function (u) { return u.name + " since " + dayOf(u.from) + clockAt(u.from) }).join(", ") + "."]
        if (newest.own && newest.name !== "") out.push("The app gave this name itself.")    // early: the end is cut where there is no room
        lanes.forEach(function (l) {
            var other = here.filter(function (u) { return u.kind === l.kind })
            if (!other.length) none.push(l.kind === "screen" ? "screen sharing" : l.kind)
            else if (kinds.indexOf(l.kind) < 0)
                out.push((other[0].name || "A program") + (other.length > 1 ? " and " + (other.length - 1) + " more are" : " is") + " using the " + l.kind + ".")
        })
        if (none.length) { var t = joined(none); out.push(t[0].toUpperCase() + t.slice(1) + ": no use detected.") }
        return out.join(" ") + hidden
    }
    function dayOf(t) { return t < new Date(now * 1000).setHours(0, 0, 0, 0) / 1000 ? "yesterday " : "" }

    function focusFirst() { chart.forceActiveFocus(Qt.TabFocusReason); return true }

    component Words: Text { textFormat: Text.PlainText; color: page.look.ink2; font.pixelSize: 12; font.features: { "tnum": 1 } }
    component Hair: Rect { shell: page.shell; width: page.width; height: 1 / page.shell.dpr; color: page.look.hair }

    Item {
        id: head
        width: page.width; height: page.s(78)
        Image {
            id: face
            visible: status === Image.Ready && implicitWidth > 1
            x: page.newest ? page.s(24) : sign.x + page.s(sign.width - 44); y: page.s(16); width: page.s(44); height: width
            sourceSize: Qt.size(Math.round(44 * page.shell.dpr), Math.round(44 * page.shell.dpr))
            source: of && of.icon !== "" ? "image://app-icon/" + of.icon : ""
            readonly property var of: page.newest || page.last
        }
        // no icon of a program: a window for it, or the shield of this page while there is nothing to see
        Icon {
            shell: page.shell
            readonly property bool stands: !page.newest && page.bars.length === 0
            visible: page.newest && !face.visible || stands
            x: page.s(26); y: page.s(18); size: 40
            path: page.newest ? Icons.appWindow : page.looking ? Icons.shieldCheckLine : Icons.shieldSlashLine
            color: page.look.ink
        }
        readonly property real textX: page.newest || page.bars.length === 0 ? 84 : 24
        readonly property real textEnd: settings.visible ? settings.x : time.visible ? sign.x : page.x1 + 24
        Text {
            id: words
            x: page.s(head.textX); y: page.s(10); width: page.s(head.textEnd - 24 - head.textX)
            textFormat: Text.PlainText
            elide: Text.ElideRight
            text: page.looking && page.newest && !page.shared ? whoRuler.elidedText + page.what : page.title
            color: page.look.ink
            font.family: page.look.serif
            font.pixelSize: 22
        }
        Words {
            id: line
            x: page.s(head.textX); y: page.s(45); font.pixelSize: 13; width: words.width
            elide: Text.ElideRight
            text: page.picked >= 0 ? page.tell(page.bars[page.picked]) : page.note
        }
        // what is in use, the newest beside the time; after a use the program that ended last has this place
        Row {
            id: sign
            visible: time.visible
            readonly property var those: page.newest ? page.kinds.filter(function (k) { return k !== page.newest.kind }).concat(page.newest.kind) : []
            width: page.newest ? page.s(38 * those.length - 8) : 44
            x: page.s(Math.min(time.x, under.x) - (page.newest ? 10 : 12) - width); y: page.s(13)
            spacing: page.s(8)
            Repeater { model: sign.those; Icon { shell: page.shell; required property string modelData; size: 30; path: Icons.kinds[modelData]; color: page.tone(modelData) } }
        }
        Icon { shell: page.shell; visible: !page.newest && !!page.last && !face.visible; x: sign.x + page.s(2); y: page.s(18); size: 40; path: Icons.appWindow; color: page.look.ink2 }
        Button {
            id: settings
            shell: page.shell
            visible: page.gone && !!page.shell.host && !!page.shell.host.open
            x: page.s(page.x1 - width); y: page.s(23); width: page.s(implicitTextWidth + 28); height: page.s(32); radius: 8
            weight: Font.DemiBold
            current: true
            text: "Open settings"
            label: "Open settings, Desktop page"
            onActivated: { page.shell.host.open("settings"); page.shell.closePanel() }
        }
        Text {
            id: time
            visible: text !== ""
            x: page.s(page.x1 - Math.max(width, under.width)); y: page.s(6)
            textFormat: Text.PlainText
            text: page.newest ? page.length : page.last ? page.clockAt(page.last.to) : ""
            color: page.look.ink
            font.family: page.look.serif
            font.pixelSize: page.width < 800 ? 24 : 30
            font.features: { "tnum": 1 }
        }
        Words { id: under; visible: time.visible; x: page.s(page.x1 - width); y: page.s(45); font.pixelSize: 13; text: page.newest ? (page.start <= 0 ? "at least" : page.together.length > 1 ? "in all" : "this time") : page.last && page.dayOf(page.last.to) ? "last use, yesterday" : "last use" }
    }
    Hair { y: page.s(78) }
    Rect { shell: page.shell; x: page.s(page.x0); y: page.s(page.laneY); width: 1 / page.shell.dpr; height: page.s(3 * page.laneH); color: page.look.hair }
    Repeater {
        model: page.lanes
        Item {
            id: lane
            required property int index
            required property var modelData
            readonly property bool live: page.bars.some(function (b) { return b.live && b.lane === lane.index })
            y: page.s(page.laneY + page.laneH * index); width: page.width; height: page.s(page.laneH)
            Icon { shell: page.shell; x: page.s(24); y: page.s(17); size: 20; path: Icons.kinds[lane.modelData.kind]; color: lane.live ? page.tone(lane.modelData.kind) : page.look.ink2 }
            Words { x: page.s(56); y: page.s((page.laneH - height) / 2); text: lane.modelData.name; font.pixelSize: 13; color: lane.live ? page.look.ink : page.look.ink2 }
            Hair { y: parent.height - height }
        }
    }
    // when nobody looked: a read that failed, or the computer was asleep
    Repeater {
        model: page.known && page.told.unchecked ? page.told.unchecked : []
        Rect {
            shell: page.shell
            required property var modelData
            readonly property real a: page.s(page.px(modelData.from))
            readonly property real b: page.s(page.px(modelData.to > 0 ? modelData.to : page.now))
            visible: b - a >= 2
            x: a; y: page.s(page.laneY); width: b - a; height: page.s(3 * page.laneH)
            color: page.look.blend(0.05)
            Words { visible: parent.width > implicitWidth + 16; x: page.s((parent.width - width) / 2); y: page.s((parent.height - height) / 2); text: "Not checked" }
        }
    }

    // nothing at all, or nobody who looks: the lanes say so
    readonly property bool clean: known && list.length === 0 && !(told.unchecked && told.unchecked.length)
    Repeater {
        model: page.clean || !page.known ? 3 : 0
        Item {
            id: empty
            required property int index
            x: page.s(page.x0 + 16); y: page.s(page.laneY + page.laneH * index); width: page.s(page.x1 - page.x0 - 16); height: page.s(page.laneH)
            Words { id: says; y: page.s((parent.height - height) / 2); text: page.looking ? "None detected" : page.known ? "No reading now" : "Not checked"; font.pixelSize: 13 }
            Shape {
                visible: !page.known
                x: page.s(says.width + 14); y: page.s(parent.height / 2) + 0.5 / page.shell.dpr; width: parent.width - x
                ShapePath {
                    strokeWidth: 1 / page.shell.dpr; strokeColor: page.look.rail; fillColor: "transparent"; capStyle: ShapePath.FlatCap
                    strokeStyle: ShapePath.DashLine; dashPattern: [5 * page.shell.dpr, 4 * page.shell.dpr]
                    PathPolyline { path: [Qt.point(0, 0), Qt.point(empty.width - page.s(says.width + 14), 0)] }
                }
            }
        }
    }

    Item {
        id: chart
        x: 0; y: page.s(page.laneY); width: page.width; height: page.s(3 * page.laneH)
        activeFocusOnTab: true
        Accessible.role: Accessible.List
        Accessible.focusable: true
        Accessible.name: page.title + ". " + (time.text !== "" ? time.text + " " + under.text + ". " : "") + line.text
        Keys.onPressed: (e) => {
            var by = e.key === Qt.Key_Right ? 1 : e.key === Qt.Key_Left ? -1 : 0
            if (!by || page.bars.length === 0) return
            page.shell.keyboardUsed = true
            page.picked = page.picked < 0 ? (by > 0 ? 0 : page.bars.length - 1) : Math.max(0, Math.min(page.bars.length - 1, page.picked + by))
            e.accepted = true
        }
        onActiveFocusChanged: if (!activeFocus) page.picked = -1
        Repeater {
            model: page.bars
            Rect {
                shell: page.shell
                id: bar
                required property int index
                required property var modelData
                readonly property real high: (40 - 2 * (modelData.rows - 1)) / modelData.rows
                readonly property real end: page.s(page.px(modelData.to))
                x: Math.min(page.s(page.px(modelData.from)), end - page.s(4)); width: end - x
                y: page.s(page.laneH * modelData.lane + 7 + modelData.row * (high + 2)); height: page.s(high)
                color: page.picked === index ? page.look.blend(0.3) : modelData.live ? page.look.mix(page.tone(page.lanes[modelData.lane].kind), 0.28) : page.look.track
                Rect { shell: page.shell; visible: page.startKnown(bar.modelData); width: page.s(2); height: parent.height; color: bar.modelData.live ? page.tone(page.lanes[bar.modelData.lane].kind) : page.look.rail }
                Rect { shell: page.shell; visible: chart.activeFocus && page.shell.keyboardUsed && page.picked === bar.index; anchors.fill: parent; anchors.margins: -3; color: "transparent"; rim: 2; rimColor: page.look.accent }
                Image {
                    id: picture
                    readonly property real side: page.s(Math.min(24, bar.high - 2))
                    x: page.s(10); y: page.s((bar.height - side) / 2); width: side; height: side
                    visible: status === Image.Ready && implicitWidth > 1 && bar.width >= side + 18
                    sourceSize: Qt.size(Math.round(side * page.shell.dpr), Math.round(side * page.shell.dpr))
                    source: bar.modelData.icon !== "" ? "image://app-icon/" + bar.modelData.icon : ""
                }
                Icon {
                    shell: page.shell
                    id: stand
                    visible: !picture.visible && !called.fits && bar.width >= size + 16
                    x: page.s(10); y: page.s((bar.height - size) / 2); size: Math.min(20, bar.high - 3)
                    path: Icons.appWindow; color: page.look.ink
                }
                Words {
                    id: called
                    readonly property real start: 10
                    readonly property bool fits: text !== "" && bar.high >= 14 && bar.width - start - 6 >= Math.min(implicitWidth, 120)
                    visible: !picture.visible && fits
                    x: page.s(start); y: page.s((bar.height - height) / 2); width: Math.min(implicitWidth, bar.width - start - 6)
                    elide: Text.ElideRight
                    text: bar.modelData.name; color: page.look.ink
                }
                MouseArea { anchors.fill: parent; hoverEnabled: true; onEntered: page.picked = bar.index; onExited: if (page.picked === bar.index) page.picked = -1 }
            }
        }
    }
    Rect { shell: page.shell; visible: page.known; x: page.s(page.x1 - 1); y: page.s(page.laneY); width: 1 / page.shell.dpr; height: page.s(3 * page.laneH); color: page.look.ink2 }

    Words { visible: page.known; x: page.s(page.x0); y: page.s(254); text: "Since " + page.clockAt(page.from) }
    Repeater { model: page.known ? page.marks : []; Words { required property double modelData; x: page.s(page.px(modelData) - width / 2); y: page.s(254); text: page.clockAt(modelData) } }
    Words { visible: page.known; x: page.s(page.x1 - width); y: page.s(254); text: "Now"; color: page.look.ink }
}
