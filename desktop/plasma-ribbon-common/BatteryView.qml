// Battery, small; medium adds up to two other devices when any are reported.
import QtQuick

Card {
    id: card

    property bool hasBattery: true
    property int percent: 0
    property bool low: false
    // Name of the icon beside the title, "" for none.
    property string icon: ""
    property string caption
    // [{ name, percent }]
    property var devices: []
    property var tr: function (s, a, b) { return String(s).replace("%1", a).replace("%2", b) }
    // Medium with no other battery reported: the computer's battery takes the whole card.
    readonly property bool wide: size === "M" && devices.length === 0
    readonly property bool none: !hasBattery

    Blank { host: card; visible: card.none; small: !card.wide; icon: "plug"; title: card.tr("Battery"); line: card.caption
            hint: card.tr("Other devices with a battery show here") }

    Label { host: card; visible: !card.none; x: card.px(16); y: card.px(16); text: card.tr("Battery") }
    Icon { host: card; objectName: "stateIcon"; visible: name !== "" && !card.none; name: card.icon; x: card.px(card.wide ? 304 : 128); y: card.px(16) }
    Label {
        id: number
        objectName: "number"
        visible: !card.none
        host: card
        kind: card.wide ? "n72" : "n46"
        x: card.px(16); y: card.px(card.wide ? 34 : 46)
        color: card.low ? card.t.warn : card.t.hi
        text: card.percent
    }
    Suffix { host: card; visible: !card.none; after: number; gap: card.wide ? 4 : 2; size: card.wide ? 30 : 22; text: "%" }
    Bar {
        host: card
        objectName: "meter"
        visible: !card.none
        x: card.px(16); y: card.px(110); width: card.wide ? 304 : 128; thickness: 6
        frac: card.percent / 100
        fill: card.low ? card.t.warn : card.t.mark
    }
    Label { host: card; objectName: "caption"; visible: !card.none; kind: "caption"; x: card.px(16); y: card.px(128)
            width: card.wide ? 304 : 128; elide: Text.ElideRight
            color: card.low ? card.t.warn : card.t.lo; text: card.caption }

    Item {
        visible: card.size === "M" && !card.wide
        width: card.baseW; height: card.baseH

        Rectangle { x: card.px(176); y: card.px(16); width: card.px(1); height: 128; color: card.t.sep }
        Repeater {
            model: Math.min(2, card.devices.length)
            Item {
                id: device
                required property int index
                objectName: "device" + index
                y: card.px(16 + index * 64)
                width: card.baseW; height: 40

                Label { host: card; x: card.px(193); width: 127 - value.implicitWidth - 8; elide: Text.ElideRight
                        text: card.devices[device.index].name }
                Label { id: value; host: card; kind: "caption"; x: card.px(card.baseW - 16 - implicitWidth)
                        text: card.devices[device.index].percent + "%" }
                Bar { host: card; x: card.px(193); y: card.px(26); width: 127
                      frac: card.devices[device.index].percent / 100 }
            }
        }
    }
}
