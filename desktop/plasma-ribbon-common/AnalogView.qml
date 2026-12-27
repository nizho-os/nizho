// Analog clock, small (dial only) and large (dial with minute ticks, city and date). No seconds hand.
import QtQuick
import "Dial.js" as Dial

Card {
    id: card

    property int hours
    property int minutes
    property string city
    property string longDate

    readonly property bool small: size === "S"
    readonly property int dial: small ? 128 : 240

    Image {
        objectName: "dial"
        retainWhileLoading: true
        x: card.px(card.small ? 16 : 48); y: card.px(16)
        width: card.dial; height: card.dial
        sourceSize: Qt.size(Math.round(card.dial * card.dpr * card.s), Math.round(card.dial * card.dpr * card.s))
        source: "data:image/svg+xml;utf8," + encodeURIComponent(Dial.svg(card.dial, card.hours, card.minutes, card.t))
    }
    Label { host: card; visible: !card.small; x: card.px(16); width: card.baseW - 32; y: card.px(272)
            horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: card.city }
    Label { host: card; kind: "caption"; visible: !card.small; x: card.px(16); width: card.baseW - 32; y: card.px(292)
            horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: card.longDate }
}
