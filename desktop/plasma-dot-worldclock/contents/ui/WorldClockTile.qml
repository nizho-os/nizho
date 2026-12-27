// The Dot world clock's tile (2 x 1): one row per city. The name and, under it, SAME DAY or +1 DAY on the left; the time as a
// 5 x 7 dot matrix on the right (pitch 8 at most). `cities` holds two { caption, timeText, days, name, shown } (the
// City items; the tests pass plain objects). Two rows of 56 px with an 18 px gap are centred, so no empty band is taller
// than a text row.
import QtQuick
import org.nizho.dot
import "zones.js" as Zones

DotTile {
    id: tile
    kind: "w"
    property var cities: []
    // Plasma's i18n; the tests pass a stand-in.
    required property var tr

    // Every time has the same width, so one hidden number gives the row height.
    DotNumberFit { id: ref; visible: false; maxWidth: 200; value: "00:00" }
    readonly property real numH: ref.implicitHeight
    readonly property real rowGap: 18
    readonly property real blockH: Dot.snap(2 * numH + rowGap, tile.dpr)
    readonly property real topY: Dot.snap((tile.height - blockH) / 2, tile.dpr)

    Accessible.role: Accessible.StaticText
    Accessible.name: cities.length > 1 ? tr("World clock, %1, %2", cities[0].name, cities[1].name) : tr("World clock")

    Repeater {
        model: 2
        Item {
            id: row
            required property int index
            readonly property var city: tile.cities[index]
            readonly property real rowY: Dot.snap(tile.topY + index * (num.implicitHeight + tile.rowGap), tile.dpr)
            visible: city !== undefined
            x: 0; y: rowY; width: tile.width; height: num.implicitHeight

            Accessible.role: Accessible.StaticText
            Accessible.name: city ? Zones.spoken(city.name, city.shown, city.days, tile.tr) : ""

            DotNumberFit {
                id: num
                objectName: "number"
                Accessible.ignored: true
                // A one-digit hour is narrower; it keeps the same dots as the other row.
                maxWidth: Math.min(200, 8 * columns)
                value: row.city ? row.city.timeText : "00:00"
                fg: tile.fg
                x: Dot.snap(tile.width - Dot.padding - implicitWidth, tile.dpr)
            }
            DotLabel {
                objectName: "name"
                Accessible.ignored: true
                x: Dot.padding
                y: Dot.snap((num.implicitHeight - 2 * 22) / 2, tile.dpr)
                width: num.x - Dot.padding - 12
                text: row.city ? row.city.caption : ""
                color: tile.fg
                elide: Text.ElideRight
            }
            DotLabel {
                objectName: "day"
                Accessible.ignored: true
                x: Dot.padding
                y: Dot.snap((num.implicitHeight - 2 * 22) / 2 + 22, tile.dpr)
                width: num.x - Dot.padding - 12
                text: row.city ? Zones.dayLabel(row.city.days, tile.tr) : ""
                color: tile.sub
                elide: Text.ElideRight
            }
        }
    }
}
