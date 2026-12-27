// Clock, small and medium.
import QtQuick

Card {
    id: card

    property string dayName
    property string dateText
    property string longDate
    property string city
    property string timeText
    // "AM", "PM", or "" on a 24-hour clock.
    property string ampm

    readonly property bool small: size === "S"

    Label { host: card; x: card.px(16); y: card.px(16); width: card.baseW - 32; elide: Text.ElideRight
            text: card.small ? card.dayName : card.longDate; objectName: "head" }
    Label { host: card; kind: "caption"; x: card.px(16); y: card.px(34); width: card.baseW - 32; elide: Text.ElideRight
            text: card.small ? card.dateText : card.city; objectName: "sub" }
    Label {
        id: time
        objectName: "time"
        host: card
        kind: !card.small ? "n72" : card.wideTime(card.timeText, card.ampm) ? "n36" : "n46"
        x: card.px(16); y: card.px(card.small ? 92 : 72)
        text: card.timeText
    }
    Suffix { host: card; objectName: "ampm"; after: time; gap: card.small ? 4 : 6; size: card.small ? 15 : 20
             text: card.small && card.longHalf(card.ampm) ? "" : card.ampm }
    Label { host: card; objectName: "longHalf"; visible: card.small && card.longHalf(card.ampm); kind: "caption"
            x: card.px(16); y: card.px(76); width: 128; elide: Text.ElideRight; text: card.ampm }
}
