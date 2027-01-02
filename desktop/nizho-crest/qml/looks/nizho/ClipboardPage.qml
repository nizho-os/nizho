import QtQuick
import "Icons.js" as Icons

// What was copied, newest first and largest: pictures, links, colours, files, text and code stand on one line.
// A click on one puts it into the window below. clips.cpp reads the history while this page is there.
Page {
    id: page
    readonly property var clips: shell.clips
    readonly property var items: clips ? clips.items : []
    readonly property string why: clips ? clips.why : "none"
    Component.onCompleted: if (clips) clips.active = true
    Component.onDestruction: if (clips) clips.active = false
    Connections {
        target: page.clips
        function onPicked() { page.shell.closePanel() }
    }
    function focusFirst() {
        if (items.length === 0) return false
        row.current = 0; row.show(0)
        tiles.itemAt(0).focusTile()
        return true
    }

    property double now: Date.now()
    onItemsChanged: now = Date.now()
    Timer { interval: 20000; repeat: true; running: page.showing && page.items.length > 0; onTriggered: page.now = Date.now() }
    function age(when) {
        var m = Math.floor(Math.max(0, now - when) / 60000)
        return m < 1 ? "just now" : m < 60 ? m + " min" : m < 1440 ? Math.floor(m / 60) + " h" : m < 2880 ? "1 day" : Math.floor(m / 1440) + " days"
    }
    function caption(it) {
        return it.kind === "colour" ? it.text : it.kind === "files" ? (it.count > 1 ? it.count + " files" : it.text) : it.when ? age(it.when) : "On the clipboard"
    }
    function spoken(it) {
        var what = { image: "Picture", link: "Link, " + it.text + (it.path || ""), colour: "Colour " + it.text, files: it.count > 1 ? it.count + " files, " + it.text : "File, " + it.text, text: it.text }[it.kind] || ""
        return "Paste. " + what + (it.when ? ", copied " + age(it.when) + (/min|h|day/.test(age(it.when)) ? " ago" : "") : "")
    }
    // how large each one stands
    function sizeOf(it, first) {
        var h = first ? 204 : 132, most = first ? 310 : 210
        switch (it.kind) {
        case "image": return [Math.max(96, Math.min(most, Math.round(h * it.width / Math.max(1, it.height)))), h]
        case "link": return [most, h]
        case "colour": return first ? [most, h] : [96, 96]
        case "files": return first ? [153, h] : [96, 128]
        }
        return [first ? most : 160, h]
    }
    readonly property var spots: {
        var x = 24
        return items.map(function (it, i) {
            var least = i === 0 ? 210 : it.when === 0 ? 144 : 0      // room for the caption, and for Paste
            var z = sizeOf(it, i === 0), a = { x: x, w: z[0], h: z[1], slot: Math.max(z[0], least) }
            x += a.slot + 32
            return a
        })
    }

    Shelves {
        id: row
        visible: page.items.length > 0
        shell: page.shell
        width: page.width; height: page.height
        spots: page.spots
        contentWidth: page.spots.length ? page.spots[page.spots.length - 1].x + page.spots[page.spots.length - 1].slot + 24 : 0
        onMoved: (i) => tiles.itemAt(i).focusTile()
        Repeater {
            id: tiles
            model: row.places
            Item {
                id: slot
                required property int index
                readonly property var it: page.items[index] || ({ kind: "" })
                readonly property var spot: page.spots[index] || ({ x: 0, w: 0, h: 0, slot: 0 })
                readonly property bool first: index === 0
                function focusTile() { tile.forceActiveFocus(Qt.TabFocusReason) }
                x: page.s(spot.x); width: page.s(spot.slot); height: page.height
                Tile {
                    id: tile
                    shell: page.shell
                    floor: 228
                    width: page.s(slot.spot.w); height: page.s(slot.spot.h)
                    label: page.spoken(slot.it)
                    chosen: row.current === slot.index
                    onActiveFocusChanged: if (activeFocus) row.current = slot.index
                    onStepped: (by) => row.step(by)
                    onActivated: page.clips.paste(slot.it.id)
                    Loader {
                        anchors.fill: parent
                        sourceComponent: ({ image: picture, link: link, colour: colour, files: file, text: words })[slot.it.kind] || null
                    }
                    Component {
                        id: picture
                        Plate {
                            shell: page.shell
                            Image {
                                anchors.fill: parent
                                // as large as it is drawn, with what the tile cuts off
                                readonly property real k: Math.max(width / Math.max(1, slot.it.width), height / Math.max(1, slot.it.height)) * page.shell.dpr
                                sourceSize: Qt.size(Math.ceil(slot.it.width * k), Math.ceil(slot.it.height * k))
                                source: slot.it.picture || ""
                                cache: false
                                asynchronous: true
                                fillMode: Image.PreserveAspectCrop
                                clip: true
                            }
                        }
                    }
                    Component {
                        id: link
                        Plate {
                            id: linkPlate
                            shell: page.shell
                            readonly property real siteY: slot.first ? 74 : 38
                            Text {
                                x: page.s(16); y: page.s(linkPlate.siteY); width: parent.width - page.s(32)
                                textFormat: Text.PlainText
                                elide: Text.ElideLeft            // its end says whose site it is
                                text: slot.it.text
                                color: page.look.ink
                                font.family: page.look.serif; font.pixelSize: slot.first ? 24 : 20
                            }
                            Text {
                                x: page.s(16); y: page.s(linkPlate.siteY + (slot.first ? 40 : 34)); width: parent.width - page.s(32)
                                textFormat: Text.PlainText
                                elide: Text.ElideRight
                                text: slot.it.path || ""
                                color: page.look.ink2
                                font.pixelSize: 13
                            }
                        }
                    }
                    Component { id: colour; Plate { shell: page.shell; fill: slot.it.colour || "transparent"; edge: Qt.tint(fill, Qt.alpha(page.look.ink, 0.12)) } }
                    Component {
                        id: file
                        Plate {
                            shell: page.shell
                            readonly property string end: slot.it.count > 1 ? "" : slot.it.ending || ""
                            Text {
                                visible: parent.end !== ""
                                x: 4; width: parent.width - 8; y: page.s((parent.height - height) / 2)
                                horizontalAlignment: Text.AlignHCenter
                                fontSizeMode: Text.HorizontalFit; minimumPixelSize: 12
                                textFormat: Text.PlainText
                                text: parent.end
                                color: page.look.ink
                                font.family: page.look.serif; font.pixelSize: slot.first ? 32 : 24
                            }
                            Icon { shell: page.shell; visible: parent.end === ""; size: 28; x: page.s((parent.width - size) / 2); y: page.s((parent.height - size) / 2); path: Icons.things.files; color: page.look.ink2 }
                        }
                    }
                    Component {
                        id: words
                        Item {
                            id: text
                            // short words are set large; longer ones and code as they are read
                            readonly property bool code: slot.it.code === true
                            readonly property bool large: !code && !slot.it.more && probe.lineCount <= 3 && !probe.truncated
                            readonly property real room: slot.first ? width - page.s(32) : width
                            Text { id: probe; visible: false; width: text.room; textFormat: Text.PlainText; wrapMode: Text.Wrap; maximumLineCount: 4; text: slot.it.body || slot.it.text; font.family: page.look.serif; font.pixelSize: 20; Accessible.ignored: true }
                            Plate { visible: slot.first; anchors.fill: parent; shell: page.shell }
                            Text {
                                x: slot.first ? page.s(16) : 0
                                // three large lines of a small one start 18 px down; fewer end where those end
                                y: page.s(slot.first ? (text.large ? (text.height - height) / 2 : 14) : text.large ? 97.5 - height : 0)
                                width: text.room
                                textFormat: Text.PlainText
                                wrapMode: text.code ? Text.WrapAnywhere : Text.Wrap
                                elide: Text.ElideRight
                                maximumLineCount: text.large ? 3 : slot.first ? 8 : 6
                                text: slot.it.body || slot.it.text
                                color: page.look.ink
                                font.family: text.large ? page.look.serif : text.code ? page.look.mono : Qt.application.font.family
                                font.pixelSize: text.large ? 20 : text.code ? (slot.first ? 13 : 12) : 14
                                lineHeightMode: text.large ? Text.ProportionalHeight : Text.FixedHeight
                                lineHeight: text.large ? 0.92 : 22
                            }
                        }
                    }
                }
                Icon { shell: page.shell; id: sign; x: 0; y: page.s(244); size: 18; path: Icons.things[slot.it.kind] || ""; color: page.look.ink2 }
                Text {
                    x: page.s(26); y: page.s(244 + 9 - height / 2)
                    width: Math.min(implicitWidth, parent.width - x - (slot.first ? paste.width + 12 : 0))
                    textFormat: Text.PlainText
                    elide: slot.it.kind === "files" ? Text.ElideMiddle : Text.ElideRight
                    text: slot.it.kind === "" ? "" : page.caption(slot.it)
                    color: page.look.ink2
                    font.pixelSize: 13
                    font.features: slot.it.kind === "files" ? ({}) : ({ "tnum": 1 })
                    Accessible.ignored: true
                }
                Button {
                    id: paste
                    visible: slot.first
                    shell: page.shell
                    current: true
                    text: "Paste"
                    weight: Font.DemiBold
                    label: "Paste the newest"
                    x: parent.width - width; y: page.s(238); width: page.s(implicitTextWidth + 28); height: page.s(32)
                    onActivated: tile.activated()
                }
            }
        }
    }

    // nothing to show: the places wait
    readonly property string note: items.length > 0 ? "" : why === "shared" ? "Hidden while the screen\nis shared or recorded" : why === "meeting" ? "Hidden while\nMeeting mode is on"
        : why === "off" || why === "unread" ? "Hidden: Crest can't tell\nif the screen is shared"
        : why === "none" ? "Crest cannot read the\nclipboard history." : "Copy something and\nit shows up here."
    // and beside one or two things, places for the other kinds, as many as there is room for
    readonly property var waiting: {
        var x = spots.length ? spots[spots.length - 1].x + spots[spots.length - 1].slot + 32 : 24, out = []
        ;[["text", "Text", 310, 204], ["link", "Link", 210, 132], ["colour", "Colour", 96, 96], ["files", "File", 160, 128]].forEach(function (k) {
            if (items.some(function (it) { return it.kind === k[0] })) return
            var small = k[0] === "text" && items.length > 0, w = small ? 160 : k[2], h = small ? 132 : k[3]
            if (x + w > width - 24) return
            out.push([x, w, h, k[0], k[1]]); x += w + 32
        })
        return out
    }
    Repeater {
        model: page.waiting
        Place {
            required property var modelData
            required property int index
            shell: page.shell
            x: page.s(modelData[0]); width: page.s(modelData[1]); height: page.s(modelData[2]); y: page.s(228) - height
            icon: Icons.things[modelData[3]]
            words: index === 0 && page.items.length === 0 ? page.note : ""
            name: modelData[4]
        }
    }
}
