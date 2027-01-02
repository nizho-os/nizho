import QtQuick
import "Icons.js" as Icons

// The shelf: files that were dropped here stand on one line as their own pictures, the newest beside the place where
// more can be dropped. A click opens one, Convert hands it to the wheel. shelf.cpp keeps only where the files are.
Page {
    id: page
    readonly property var shelf: shell.shelf
    readonly property var files: shelf ? shelf.files : []
    readonly property string why: shelf ? shelf.why : ""
    readonly property bool hidden: why !== "" && why !== "looking"
    Component.onCompleted: if (shelf) shelf.active = true
    Component.onDestruction: if (shelf) shelf.active = false
    Connections {
        target: page.shelf
        function onHandedOver() { page.shell.closePanel() }
        function onNotHandedOver() { page.say("Convert did not answer") }
    }
    function focusFirst() {
        if (files.length === 0) return false
        row.current = files.length - 1; row.show(row.current)
        tiles.itemAt(row.current).focusTile()
        return true
    }

    // one line of words in the strip's row, for a moment
    property string said
    function say(what) { said = what; quiet.restart() }
    Timer { id: quiet; interval: 6000; running: false; onTriggered: page.said = "" }
    readonly property var refusals: ({ full: "The shelf is full (12 files)", folder: "Folders do not fit here, only files", network: "Files on network drives do not work here",
        missing: "The file is gone", unreadable: "This file cannot be read",
        unsaved: "Not saved yet: save it first", saved: "Saved in your Screenshots folder" })
    readonly property string dropped: shell.dropped || ""
    onDroppedChanged: if (refusals[dropped]) { if (dropped === "full") row.show(files.length - 1); say(refusals[dropped]) }
    // that the shelf is full stands at the end of the names while the last file is wide enough to have room for it
    readonly property bool atNames: said === refusals.full && spots.length > 0 && spots[spots.length - 1].w >= fullWords.implicitWidth + 100 && row.contentX >= row.contentWidth - row.width - 1
    function open(id) { var no = shelf.open(id); if (refusals[no]) say(refusals[no]) }

    // The shape of each picture is known when it is there; until then a place of the usual width.
    property var shapes: ({})
    function shaped(id, w, h) { if (w > 1 && h > 1 && shapes[id] !== w / h) { var n = Object.assign({}, shapes); n[id] = w / h; shapes = n } }
    function sizeOf(f) {
        if (!f.preview) return [138, 168]
        var r = shapes[f.id]
        if (f.kind === "page") return !r || r < 1 ? [138, 184] : [Math.min(310, Math.round(168 * r)), 168]
        var h = f.kind === "video" ? 174 : 168
        return [r ? Math.max(84, Math.min(310, Math.round(h * r))) : f.kind === "video" ? 310 : 220, h]
    }
    readonly property var spots: {
        var x = 24
        var all = files.map(function (f) { var z = sizeOf(f); return { x: 0, w: z[0], h: z[1] } })
        // a little too much for the panel: wide pictures, then videos, show a little less of their sides
        var over = all.reduce(function (sum, a) { return sum + a.w + 32 }, 24) - 32 + (files.length < 12 ? 28 + 112 : 0) + 24 - width
        ;[false, true].forEach(function (video) {
            var slack = all.map(function (a, i) { return files[i].preview && files[i].kind !== "page" && (files[i].kind === "video") === video ? Math.max(0, a.w - Math.round(1.25 * a.h)) : 0 })
            var sum = slack.reduce(function (s, r) { return s + r }, 0)
            if (over > 0 && over <= sum) { all.forEach(function (a, i) { a.w -= Math.ceil(over * slack[i] / sum) }); over = 0 }
        })
        all.forEach(function (a) { a.x = x; x += a.w + 32 })
        return all
    }
    readonly property real after: spots.length ? spots[spots.length - 1].x + spots[spots.length - 1].w : -4     // where the last one ends
    readonly property bool full: !!shelf && shelf.full
    readonly property bool longer: full ? after + 24 > width : after + 28 + 112 + 24 > width

    Box { y: page.s(220); width: page.width; height: 1 / page.shell.dpr; dpr: page.shell.dpr; small: page.shell.small; color: page.look.hair }
    Shelves {
        id: row
        visible: page.files.length > 0
        shell: page.shell
        width: page.width; height: page.height
        spots: page.spots
        atEnd: true
        contentWidth: !page.longer ? width : page.after + (page.full ? 24 : 32 + 112 + 24)
        onMoved: (i) => tiles.itemAt(i).focusTile()
        Repeater {
            id: tiles
            model: row.places
            Item {
                id: slot
                required property int index
                readonly property var it: page.files[index] || ({ id: "", name: "", kind: "", ending: "", icon: "", preview: false, picture: "" })
                readonly property var spot: page.spots[index] || ({ x: 0, w: 0, h: 0 })
                readonly property bool lit: tile.lit
                readonly property bool told: page.atNames && index === page.files.length - 1     // its Convert waits for those words
                function focusTile() { tile.forceActiveFocus(Qt.TabFocusReason) }
                x: page.s(spot.x); width: page.s(spot.w); height: page.height
                // the name and Convert under a tile that the panel's left edge cuts stay in the panel
                readonly property real inset: Math.max(0, Math.min(page.s(row.contentX + 24) - x, width))
                Tile {
                    id: tile
                    shell: page.shell
                    floor: 220
                    width: page.s(slot.spot.w); height: page.s(slot.spot.h)
                    label: "Open " + slot.it.name
                    chosen: row.current === slot.index
                    also: convert.over || convert.activeFocus || gone.over || gone.activeFocus
                    onActiveFocusChanged: if (activeFocus) { row.current = slot.index; row.show(slot.index) }
                    onStepped: (by) => row.step(by)
                    onActivated: page.open(slot.it.id)
                    onRemoved: { page.shelf.remove(slot.it.id); Qt.callLater(function () { var t = tiles.itemAt(row.current); if (t) t.focusTile() }) }
                    readonly property bool pictured: picture.status === Image.Ready && picture.implicitWidth > 1
                    Plate {
                        anchors.fill: parent
                        visible: !tile.pictured || slot.it.kind === "page"
                        shell: page.shell
                        fill: tile.pictured ? "#ffffff" : page.look.blend(0.05)
                    }
                    Image {
                        id: picture
                        readonly property real rim: slot.it.kind === "page" ? 1 / page.shell.dpr : 0
                        anchors.fill: parent; anchors.margins: rim
                        // twice as wide as the widest tile, so that a wide picture fills its height
                        sourceSize: Qt.size(Math.round(620 * page.shell.dpr), Math.round((slot.it.kind === "page" ? 196 : slot.spot.h) * page.shell.dpr))
                        source: slot.it.preview ? slot.it.picture : ""
                        cache: false
                        asynchronous: true
                        fillMode: Image.PreserveAspectCrop
                        verticalAlignment: slot.it.kind === "page" ? Image.AlignTop : Image.AlignVCenter
                        clip: true
                        onStatusChanged: {
                            if (status === Image.Ready) page.shaped(slot.it.id, implicitWidth, implicitHeight)
                            else if (status === Image.Error) page.shelf.noPicture(slot.it.id)
                        }
                    }
                    Text {
                        visible: !slot.it.preview && slot.it.ending !== ""
                        x: 8; width: parent.width - 16; y: page.s((parent.height - height) / 2)
                        horizontalAlignment: Text.AlignHCenter
                        fontSizeMode: Text.HorizontalFit; minimumPixelSize: 14
                        textFormat: Text.PlainText
                        text: slot.it.ending
                        color: page.look.ink
                        font.family: page.look.serif; font.pixelSize: 32
                    }
                    Image {
                        id: themed
                        visible: !slot.it.preview && slot.it.ending === "" && status === Image.Ready && implicitWidth > 1
                        width: page.s(48); height: width; x: page.s((parent.width - width) / 2); y: page.s((parent.height - height) / 2)
                        sourceSize: Qt.size(Math.round(48 * page.shell.dpr), Math.round(48 * page.shell.dpr))
                        // the icon theme is read on the drawing thread: not while Crest still moves
                        readonly property bool asks: !slot.it.preview && slot.it.ending === "" && slot.it.icon !== "" && !!page.shell.unfolded
                        source: asks ? "image://app-icon/" + slot.it.icon : ""
                    }
                    Icon {
                        shell: page.shell
                        visible: !slot.it.preview && slot.it.ending === "" && !themed.visible
                        size: 48; x: page.s((parent.width - size) / 2); y: page.s((parent.height - size) / 2)
                        path: Icons.things.files; color: page.look.ink2
                    }
                    Icon { shell: page.shell; visible: slot.it.kind === "video" && tile.pictured; x: page.s(14); y: page.s(136); size: 24; path: Icons.play; color: "#ffffff" }
                }
                Text {
                    x: slot.inset; y: page.s(236)
                    visible: width > 24
                    width: Math.min(implicitWidth, parent.width - x - (slot.told ? fullWords.width + 12 : convert.shown ? convert.width + 8 : 0))
                    textFormat: Text.PlainText
                    elide: Text.ElideMiddle
                    text: slot.it.name
                    color: page.look.ink
                    font.pixelSize: 13
                    Accessible.ignored: true
                }
                Button {
                    id: convert
                    readonly property bool shown: slot.lit && !slot.told
                    onActiveFocusChanged: if (activeFocus && slot.told) page.said = ""
                    opacity: shown ? 1 : 0            // it can be reached by the keyboard before it is seen
                    enabled: shown || row.current === slot.index
                    activeFocusOnTab: row.current === slot.index || activeFocus
                    shell: page.shell
                    current: true
                    text: "Convert"
                    weight: Font.DemiBold
                    label: "Convert " + slot.it.name
                    x: parent.width - width; y: page.s(230); width: page.s(implicitTextWidth + 28); height: page.s(32)
                    onActivated: page.shelf.convert(slot.it.id)
                }
                Button {
                    id: gone
                    visible: tile.lit
                    activeFocusOnTab: false           // Delete does it for the keyboard
                    shell: page.shell
                    current: true
                    radius: 12; iconSize: 12
                    path: Icons.x
                    iconColor: page.look.face
                    label: "Take " + slot.it.name + " off the shelf"
                    x: parent.width - width - page.s(8); y: tile.y + page.s(8); width: page.s(24); height: page.s(24)
                    onActivated: page.shelf.remove(slot.it.id)
                }
            }
        }
        // the place for more: as wide as what is left of the panel
        Item {
            id: more
            visible: !page.full
            readonly property bool over: !!page.shell.dragged
            x: page.longer ? page.s(page.after + 32) : page.s(page.after + 28); y: page.s(36)
            width: page.longer ? page.s(112) : page.s(page.width - 24) - x; height: page.s(184)
            Dashes { visible: !more.over; anchors.fill: parent; shell: page.shell; radius: 16; line: 1.5; dash: 7.5; gap: 6; color: page.look.rail }
            Rect { shell: page.shell; visible: more.over; anchors.fill: parent; radius: 16; color: "transparent"; rim: 2; rimColor: page.look.accent }
            Rect {
                shell: page.shell
                x: page.s((parent.width - width) / 2); y: page.s(52); width: page.s(48); height: width; radius: width / 2
                color: page.look.track
                Icon { shell: page.shell; size: 22; x: page.s((parent.width - size) / 2); y: x; path: Icons.plus; color: page.look.ink }
            }
            Text {
                x: page.s(8); y: page.s(116); width: parent.width - 2 * x
                horizontalAlignment: Text.AlignHCenter
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
                text: more.over ? "Add " + page.shell.dragged : "Drop files here"
                color: page.look.ink2
                font.pixelSize: 12
            }
        }
    }

    // no files, or none that may be seen: the places wait
    readonly property string note: why === "shared" ? "Hidden while the screen\nis shared or recorded" : why === "meeting" ? "Hidden while\nMeeting mode is on"
        : why === "off" || why === "unread" ? "Hidden: Crest can't tell\nif the screen is shared" : "Drop files here.\nThey stay where they are."
    Repeater {
        model: page.files.length > 0 || page.why === "looking" ? [] : [[24, 138, 184, "page", "Pages"], [194, 310, 174, "", page.hidden ? "Other files" : "Any file, up to 12"], [536, 220, 168, "picture", "Pictures"], [788, 108, 184, "video", "Videos"]]
        Place {
            id: place
            required property var modelData
            required property int index
            shell: page.shell
            visible: modelData[0] + modelData[1] <= page.width - 24
            x: page.s(modelData[0]); width: page.s(modelData[1]); height: page.s(modelData[2]); y: page.s(220) - height
            adds: index === 1 && !page.hidden
            icon: Icons.things[modelData[3]] || ""
            words: index === 1 ? page.note : ""
            name: modelData[4]
            Rect { shell: page.shell; visible: place.adds && !!page.shell.dragged; anchors.fill: parent; color: "transparent"; rim: 2; rimColor: page.look.accent }
        }
    }
    // files on a disk that has not answered yet: their places as plates, not dashed. Nothing for the first moment,
    // because most disks answer at once.
    readonly property bool waiting: why === "looking" && files.length === 0
    property bool slow: false
    onWaitingChanged: if (!waiting) slow = false
    Timer { interval: 300; running: page.waiting; onTriggered: page.slow = true }
    Repeater {
        model: page.slow ? [[24, 138, 184, "page", 96], [194, 310, 174, "video", 118], [536, 220, 168, "picture", 74]] : []
        Plate {
            required property var modelData
            shell: page.shell
            visible: modelData[0] + modelData[1] <= reads.x
            x: page.s(modelData[0]); width: page.s(modelData[1]); height: page.s(modelData[2]); y: page.s(220) - height
            Icon { shell: page.shell; size: 28; x: page.s((parent.width - size) / 2); y: page.s((parent.height - size) / 2); path: Icons.things[modelData[3]]; color: page.look.ink2 }
            Box { dpr: page.shell.dpr; small: page.shell.small; y: page.s(240) - parent.y; width: page.s(modelData[4]); height: page.s(8); color: page.look.track }
        }
    }
    Rect {
        shell: page.shell
        id: reads
        visible: page.slow
        x: page.s(page.width - 24) - width; y: page.s(36); width: page.s(112); height: page.s(184); radius: 16
        color: page.look.blend(0.05); rim: 1; rimColor: page.look.hair
        Accessible.role: Accessible.StaticText
        Accessible.name: "Reading files"
        Icon { shell: page.shell; size: 32; x: page.s((parent.width - size) / 2); y: page.s(60); path: Icons.hourglassLine; color: page.look.ink2 }
        Text {
            y: page.s(116); width: parent.width
            horizontalAlignment: Text.AlignHCenter
            textFormat: Text.PlainText
            text: "Reading files"
            color: page.look.ink2
            font.pixelSize: 12
            Accessible.ignored: true
        }
    }
    Text {
        id: fullWords
        visible: page.atNames
        x: page.s(page.width - 24 - width); y: page.s(236)
        textFormat: Text.PlainText
        text: page.refusals.full
        color: page.look.warn
        font.pixelSize: 13; font.weight: Font.Medium
        Accessible.role: Accessible.AlertMessage
        Accessible.name: text
    }
    Text {
        visible: page.said !== "" && !page.atNames
        x: page.s(page.stripFrom); y: page.s(297 + 15 - height / 2); width: page.stripTo - x - 8
        textFormat: Text.PlainText
        elide: Text.ElideRight
        text: page.said
        color: page.said === page.refusals.full ? page.look.warn : page.look.ink
        font.pixelSize: 13
        Accessible.role: Accessible.AlertMessage
        Accessible.name: text
    }
}
