// The Dot privacy tile (2 x 1): a caption and five rows: camera, microphone, screen sharing, encrypted DNS and firewall. Display only.
// `info` is what text.js reads (see its header). No row is drawn from a value that was not read: a missing
// reading is UNKNOWN. In use: the kind's icon in its top-bar colour next to the app name. Attention is an inverted chip,
// never red and never the mark colour.
import QtQuick
import QtQuick.Controls
import org.nizho.dot
import "text.js" as Privacy
import "Captures.js" as Captures

DotTile {
    id: tile
    kind: "w"
    property var info: ({ captures: null, nizhod: null, recent: ({}), now: 0 })
    // Plasma's translation functions (i18n, i18np); the tests pass stand-ins.
    required property var tr
    required property var trp

    readonly property var list: Privacy.rows(tile.info, tile.tr, tile.trp)
    readonly property real rowH: 22
    readonly property real rowGap: 4
    // The rows sit at the bottom of the padding (the wall's .sts); the caption is at the top.
    readonly property real firstY: Dot.snap(tile.height - Dot.padding - (5 * rowH + 4 * rowGap), tile.dpr)

    Accessible.role: Accessible.StaticText
    Accessible.name: Privacy.accessibleName(tile.info, tile.tr, tile.trp)

    DotLabel {
        x: Dot.padding
        y: Dot.snap(Dot.capY, tile.dpr)
        width: parent.width - Dot.padding * 2
        text: Privacy.caption(tile.info, tile.tr)
        color: tile.sub
    }

    // A fixed count: the delegates are never rebuilt when a reading changes.
    Repeater {
        model: 5
        Item {
            id: row
            required property int index
            readonly property var entry: tile.list[index]
            readonly property bool chip: entry.kind === "chip"
            readonly property bool use: entry.kind === "use"
            readonly property bool dim: entry.kind === "none" || (use && entry.tint === "sub")
            x: Dot.padding
            y: Dot.snap(tile.firstY + index * (tile.rowH + tile.rowGap), tile.dpr)
            width: tile.width - Dot.padding * 2
            height: tile.rowH

            // The explanation of a name the app gave itself, on hover.
            HoverHandler { id: hover }
            ToolTip.visible: hover.hovered && row.entry.hint !== undefined && row.entry.hint !== ""
            ToolTip.text: row.entry.hint === undefined ? "" : row.entry.hint
            ToolTip.delay: 500

            DotLabel {
                id: name
                text: row.entry.label
                color: tile.fg
            }

            // The value, right-aligned: its drawn width, not its natural one, so an elided name still ends at the edge.
            readonly property real iconW: row.use ? 24 + 10 : 0
            readonly property real avail: row.width - name.implicitWidth - 16 - iconW - (row.chip ? 8 : 0)
            DotLabel {
                id: value
                visible: !row.chip
                text: row.entry.text
                width: row.avail
                maximumLineCount: 1
                elide: Text.ElideRight
                readonly property real drawnW: supported ? (lines.length > 0 ? lines[0].length * DotFont.cols * unit : 0) : implicitWidth
                x: row.width - drawnW
                color: row.dim ? tile.sub : tile.fg
            }
            DotIcon {
                visible: row.use
                name: row.use ? row.entry.icon : ""
                cell: 1
                fg: row.use && row.entry.tint === "kind" ? Captures.colour(row.entry.capture, !tile.dark) : tile.sub
                x: value.x - 10 - width
                y: Dot.snap((row.height - height) / 2, tile.dpr)
            }
            // An inverted chip: the plain text colour as a fill with the tile colour as text, 4 px of padding each side.
            Rectangle {
                visible: row.chip
                antialiasing: false
                color: tile.fg
                height: tile.rowH
                width: chipText.implicitWidth + 8
                x: row.width - width
                DotLabel {
                    id: chipText
                    x: 4
                    text: row.entry.text
                    color: tile.bg
                }
            }
        }
    }
}
