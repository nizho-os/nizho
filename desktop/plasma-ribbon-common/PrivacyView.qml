// Camera, microphone and screen use, small and medium. It states only what the detector reports: with no
// detector it says "Not available", never that nothing is in use. Clicking opens App permissions.
import QtQuick
import org.nizho.widgets as Widgets

Card {
    id: card

    property bool available: false
    // False when the detector is not there at all; true with available false: it runs but can't tell.
    property bool running: false
    // [{ kind, state: "use" | "recent" | "idle", names, reported, since }] with since already as text.
    property var rows: []
    property var tr: function (s, a, b) { return String(s).replace("%1", a).replace("%2", b) }
    signal manageRequested()

    readonly property bool small: size === "S"
    readonly property var used: rows.filter(function (r) { return r.state === "use" })
    readonly property var recent: rows.filter(function (r) { return r.state === "recent" })
    // What the small card names: what is in use, else what was just used.
    readonly property var shown: used.length > 0 ? used : recent

    activeFocusOnTab: true
    Keys.onSpacePressed: manageRequested()
    Keys.onReturnPressed: manageRequested()
    Keys.onEnterPressed: manageRequested()

    function kindName(kind) { return kind === "camera" ? tr("Camera") : kind === "microphone" ? tr("Microphone") : tr("Screen") }
    function kindIcon(kind) { return kind === "screen" ? "monitor" : kind }
    function first(names) { return names.length && names[0] !== "" ? names[0] : tr("An app") }
    function who(names) {
        return names.length > 1 ? tr("%1 and %2 more", first(names), names.length - 1)
                                : first(names)
    }
    function allNames(list) {
        var out = []
        for (var i = 0; i < list.length; i++)
            for (var j = 0; j < list[i].names.length; j++)
                if (out.indexOf(list[i].names[j]) < 0)
                    out.push(list[i].names[j])
        return out
    }
    // What a screen reader hears.
    readonly property string summary: {
        if (!available)
            return running ? tr("Privacy: unknown, the detector has no reading")
                           : tr("Privacy: not available, the detector is not running")
        if (shown.length === 0)
            return tr("Privacy: no use of camera, microphone or screen detected")
        return shown.map(function (r) {
            var line = r.state === "use" ? tr("%1 in use by %2", kindName(r.kind), who(r.names))
                                         : tr("%1 recently used by %2", kindName(r.kind), who(r.names))
            return r.reported ? line + ", " + tr("named by the app") : line
        }).join(". ")
    }

    Widgets.PressArea {
        width: card.baseW; height: card.baseH
        onClicked: card.manageRequested()
    }
    Label { host: card; x: card.px(16); y: card.px(16); text: card.tr("Privacy") }

    Item {
        visible: card.small
        width: card.baseW; height: card.baseH

        Item {
            visible: !card.available || card.shown.length === 0
            width: card.baseW; height: card.baseH
            Label { host: card; objectName: "headline"; kind: "strong"; x: card.px(16); y: card.px(46)
                    text: card.available ? card.tr("No use detected") : card.running ? card.tr("Unknown") : card.tr("Not available") }
            Label { host: card; kind: "caption"; x: card.px(16); y: card.px(66)
                    text: card.available ? card.tr("Camera, microphone") : card.running ? card.tr("The detector") : card.tr("The detector is") }
            Label { host: card; kind: "caption"; x: card.px(16); y: card.px(82)
                    text: card.available ? card.tr("and screen") : card.running ? card.tr("has no reading") : card.tr("not running") }
        }
        Item {
            id: active
            visible: card.available && card.shown.length > 0
            width: card.baseW; height: card.baseH
            // One dot for each kind in use, so none goes unmarked.
            Repeater {
                model: card.used.length
                PrivacyDot {
                    required property int index
                    host: card
                    kind: card.used[index].kind
                    objectName: "smallDot-" + kind
                    x: card.px(16 + index * 14); y: card.px(50)
                }
            }
            Label { host: card; objectName: "useLine"; y: card.px(46)
                    x: card.px(card.used.length ? 16 + card.used.length * 14 : 16)
                    width: card.baseW - x - 12; elide: Text.ElideRight
                    text: card.used.length === 0 ? card.tr("Recently used")
                        : card.used.length === 1 ? card.tr("%1 in use", card.kindName(card.used[0].kind))
                        : card.tr("%1 in use", card.used.length) }
            Label { host: card; objectName: "who"; kind: "strong"; x: card.px(16); y: card.px(68)
                    width: card.px(128 - (others.visible ? others.implicitWidth + 4 : 0))
                    elide: Text.ElideRight
                    text: card.shown.length ? card.first(card.allNames(card.shown)) : "" }
            // How many more, kept in view when the first name is long.
            Label { id: others; host: card; objectName: "others"; kind: "caption"; y: card.px(70)
                    x: card.px(144 - implicitWidth)
                    readonly property int count: card.shown.length ? card.allNames(card.shown).length - 1 : 0
                    visible: count > 0
                    text: "+" + count }
            Label { host: card; objectName: "how"; kind: "caption"; x: card.px(16); y: card.px(88); width: 128
                    elide: Text.ElideRight
                    text: {
                        if (card.shown.length === 0)
                            return ""
                        if (card.shown.some(function (r) { return r.reported }))
                            return card.tr("Named by the app")
                        if (card.used.length === 0)
                            return card.shown.map(function (r) { return card.kindName(r.kind) }).join(", ")
                        var at = card.used[0].since
                        return at !== "" ? card.tr("Since %1", at) : ""
                    } }
        }
        Repeater {
            model: ["camera", "microphone", "screen"]
            Icon {
                required property string modelData
                required property int index
                host: card
                objectName: "kindIcon-" + modelData
                name: card.kindIcon(modelData)
                size: 20
                tint: card.used.some(function (r) { return r.kind === modelData }) ? card.t.hi : card.t.lo
                x: card.px(16 + index * 32); y: card.px(120)
            }
        }
    }

    Item {
        visible: !card.small
        width: card.baseW; height: card.baseH

        Label { host: card; objectName: "count"; kind: "caption"; y: card.px(16); x: card.px(card.baseW - 16 - implicitWidth)
                text: !card.available ? (card.running ? card.tr("Unknown") : card.tr("Not available")) : card.used.length === 0 ? card.tr("No use detected")
                    : card.tr("%1 in use", card.used.length) }
        Repeater {
            model: ["camera", "microphone", "screen"]
            Item {
                id: row
                required property string modelData
                required property int index
                readonly property var info: {
                    for (var i = 0; i < card.rows.length; i++)
                        if (card.rows[i].kind === modelData)
                            return card.rows[i]
                    return null
                }
                readonly property string phase: card.available && info ? info.state : "idle"
                readonly property string suffixText: {
                    if (phase === "idle")
                        return ""
                    // A recent row with a name the app gave itself has no room for both, so it gives no name.
                    if (phase === "recent")
                        return ""
                    var more = info.names.length > 1 ? " +" + (info.names.length - 1) : ""
                    if (info.reported)
                        return more + ", " + card.tr("named by the app")
                    return more + (info.since !== "" ? " · " + card.tr("since %1", info.since) : "")
                }
                objectName: "row-" + modelData
                y: card.px(44 + index * 36)
                width: card.baseW; height: 36

                Icon { host: card; name: card.kindIcon(row.modelData); size: 20; x: card.px(16); y: card.px(8)
                       tint: row.phase === "use" ? card.t.hi : card.t.lo }
                Label { id: kindLabel; host: card; kind: "body"; x: card.px(46); y: card.px(10); text: card.kindName(row.modelData) }
                // Right aligned: dot, name, then the part that must never be cut off.
                Label {
                    id: suffix
                    objectName: "suffix"
                    host: card
                    kind: "caption"
                    color: row.phase === "use" ? card.t.hi : card.t.lo
                    y: card.px(10)
                    x: card.px(card.baseW - 16 - width)
                    width: text === "" ? 0 : implicitWidth
                    text: row.suffixText
                }
                Label {
                    id: nameLabel
                    objectName: "name"
                    host: card
                    kind: "caption"
                    color: row.phase === "use" ? card.t.hi : card.t.lo
                    y: card.px(10)
                    width: card.px(Math.min(implicitWidth + 1, card.baseW - 16 - suffix.width - (kindLabel.x + kindLabel.implicitWidth) - 22))
                    x: card.px(suffix.x - width)
                    elide: Text.ElideRight
                    text: !card.available ? card.tr("Unknown") : row.phase === "idle" ? card.tr("Not detected")
                        : row.phase === "recent" ? (row.info.reported ? card.tr("Recently used")
                              : card.tr("Recently used by %1", card.who(row.info.names)))
                        : card.first(row.info.names)
                }
                PrivacyDot {
                    host: card
                    objectName: "rowDot"
                    visible: row.phase === "use"
                    kind: row.modelData
                    x: card.px(nameLabel.x - 14); y: card.px(14)
                }
                Rectangle { visible: row.index < 2; x: card.px(46); y: card.px(35); width: 274; height: card.px(1); color: card.t.sep }
            }
        }
    }
}
