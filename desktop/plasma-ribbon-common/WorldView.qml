// World clock: one city (small) or up to three (medium). With no city chosen the card is a button that opens
// the settings.
import QtQuick

Card {
    id: card

    // [{ name, time, ampm, day, difference, line }] in the order chosen.
    property var cities: []
    property var tr: function (s, a, b) { return String(s).replace("%1", a).replace("%2", b) }
    signal chooseRequested()

    readonly property bool small: size === "S"
    readonly property bool empty: cities.length === 0
    readonly property var first: empty ? null : cities[0]

    activeFocusOnTab: empty
    Keys.onSpacePressed: if (empty) chooseRequested()
    Keys.onReturnPressed: if (empty) chooseRequested()
    Keys.onEnterPressed: if (empty) chooseRequested()

    MouseArea {
        width: card.baseW; height: card.baseH
        enabled: card.empty
        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: { card.forceActiveFocus(); card.chooseRequested() }
    }
    Blank { host: card; objectName: "choose"; visible: card.empty; icon: "globe-hemisphere-west"
            title: card.tr("World clock"); line: card.tr("Choose a city"); hint: card.tr("Up to three cities show here") }

    Item {
        visible: card.small && !card.empty
        width: card.baseW; height: card.baseH
        Label { host: card; x: card.px(16); y: card.px(16); width: 128; elide: Text.ElideRight
                text: card.first ? card.first.name : "" }
        Label { host: card; kind: "caption"; x: card.px(16); y: card.px(34); width: 128; elide: Text.ElideRight
                text: !card.first ? "" : card.longHalf(card.first.ampm) ? card.first.day + ", " + card.first.ampm : card.first.day }
        Label { id: time; objectName: "time"; host: card; kind: card.first && card.wideTime(card.first.time, card.first.ampm) ? "n36" : "n46"; x: card.px(16); y: card.px(66)
                text: card.first ? card.first.time : "" }
        Suffix { host: card; after: time; text: card.first && !card.longHalf(card.first.ampm) ? card.first.ampm : "" }
        Label { host: card; kind: "caption"; x: card.px(16); y: card.px(128); width: 128; elide: Text.ElideRight
                text: card.first ? card.first.difference : "" }
    }

    Repeater {
        model: card.small ? 0 : Math.min(3, card.cities.length)
        Item {
            id: row
            required property int index
            readonly property var city: card.cities[index]
            objectName: "city" + index
            y: card.px(16 + index * 46)
            width: card.baseW; height: 40

            Label { host: card; x: card.px(16); y: card.px(3); width: 180; elide: Text.ElideRight; text: row.city.name }
            Label { host: card; kind: "caption"; x: card.px(16); y: card.px(21); width: 200; elide: Text.ElideRight
                    text: row.city.line }
            Label { id: clockTime; host: card; kind: "time"; y: card.px(4)
                    x: card.px((row.city.ampm !== "" ? card.baseW - 16 - half.implicitWidth - 3 : card.baseW - 16) - implicitWidth)
                    text: row.city.time }
            Suffix { id: half; host: card; after: clockTime; size: 12; text: row.city.ampm
                     x: card.px(card.baseW - 16 - implicitWidth) }
            Rectangle {
                visible: row.index < Math.min(3, card.cities.length) - 1
                x: card.px(16); y: card.px(42)
                width: 304; height: card.px(1)
                color: card.t.sep
            }
        }
    }
}
