// Calendar, small (day), medium (day and month) and large (month). It shows dates only, no events.
import QtQuick
import org.nizho.widgets as Widgets

Card {
    id: card

    property var date: new Date()
    // Locale used for names; firstDay is the weekday of the first column (0 = Sunday).
    property var names: Qt.locale()
    property int firstDay: names.firstDayOfWeek % 7

    readonly property var grid: Widgets.TimeMath.monthGrid(date, firstDay)
    readonly property string weekday: names.dayName(date.getDay(), Locale.LongFormat)
    readonly property string monthYear: names.standaloneMonthName(date.getMonth(), Locale.LongFormat) + " " + date.getFullYear()
    readonly property bool large: size === "L"
    // Cell geometry of the stills; a month that needs six weeks takes slightly lower rows so it still fits.
    readonly property int gridX: large ? 14 : 138
    readonly property int gridY: large ? 50 : 22
    readonly property int cellW: large ? 44 : 26
    readonly property int cellH: large ? (grid.rows > 5 ? 42 : 48) : (grid.rows > 5 ? 18 : 20)
    readonly property int circle: large ? 36 : (grid.rows > 5 ? 18 : 20)

    Label { host: card; visible: !card.large; x: card.px(16); y: card.px(16); color: card.t.acct; text: card.weekday }
    Label { host: card; visible: !card.large; kind: "n64"; x: card.px(16); y: card.px(38); text: card.date.getDate() }
    Label { host: card; visible: !card.large; kind: "caption"; x: card.px(16); y: card.px(128)
            width: card.size === "S" ? 128 : 118; elide: Text.ElideRight; text: card.monthYear }

    Label { host: card; visible: card.large; x: card.px(16); y: card.px(16); text: card.monthYear }
    Label { host: card; visible: card.large; kind: "caption"; color: card.t.acct; y: card.px(16)
            x: card.px(card.baseW - 16 - implicitWidth); text: card.weekday + " " + card.date.getDate() }

    Item {
        objectName: "month"
        visible: card.size !== "S"
        x: card.px(card.gridX); y: card.px(card.gridY)
        width: card.cellW * 7; height: 22 + card.cellH * card.grid.rows

        Repeater {
            model: 7
            Label {
                required property int index
                host: card
                kind: "caption"
                x: card.px(index * card.cellW); width: card.cellW
                horizontalAlignment: Text.AlignHCenter
                font.pixelSize: card.large ? 12 : 11
                font.weight: Font.DemiBold
                text: card.names.dayName((card.firstDay + index) % 7, Locale.NarrowFormat)
            }
        }
        Repeater {
            model: card.grid.days
            Item {
                id: cell
                required property int index
                readonly property int at: card.grid.lead + index
                readonly property bool today: index + 1 === card.date.getDate()
                readonly property int weekdayNumber: (card.firstDay + at % 7) % 7
                objectName: today ? "today" : "day" + (index + 1)
                x: card.px((at % 7) * card.cellW)
                y: card.px(22 + Math.floor(at / 7) * card.cellH)
                width: card.cellW; height: card.cellH

                Rectangle {
                    objectName: "todayMark"
                    visible: cell.today
                    x: card.px((card.cellW - card.circle) / 2); y: card.px((card.cellH - card.circle) / 2)
                    width: card.circle; height: card.circle; radius: width / 2
                    color: card.t.today
                }
                Label {
                    host: card
                    kind: "caption"
                    anchors.fill: parent
                    horizontalAlignment: Text.AlignHCenter
                    font.pixelSize: card.large ? 15 : 11
                    font.weight: cell.today ? Font.Bold : Font.Medium
                    color: cell.today ? card.t.onacc
                         : (cell.weekdayNumber === 0 || cell.weekdayNumber === 6) ? card.t.lo : card.t.hi
                    text: cell.index + 1
                }
            }
        }
    }
}
