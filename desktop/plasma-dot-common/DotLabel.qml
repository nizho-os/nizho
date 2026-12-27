// A Dot label drawn as Departure Mono's own pixel cells: each lit cell is a square Rectangle on whole device
// pixels, so every stem is exactly one cell wide. Upper case. One glyph is 7 x 14 cells (DotFont.js); a cell is
// Dot.cellPx(2, dpr) = 2 px at 1x and 2x. The line box is the still's `22px/1`: 11 cells tall, the 14-cell grid
// sits 1.5 cells above the line top (caps start 3 px below it, the baseline is 19 px below it at 1x), so
// descenders may overflow the box; nothing is clipped. Text with a character the font has no cells for (for example Tamil) is
// drawn by an ordinary Text with native rendering instead.
import QtQuick

Item {
    id: label

    property string text
    property color color: "#0A0A0A"
    // Same names as Text, so a label can stand in for one.
    property int wrapMode: Text.NoWrap
    property int maximumLineCount: 0
    property int elide: Text.ElideNone

    // The scale of the window: Screen.devicePixelRatio is a whole number on Wayland (2 on a screen at 125 %).
    readonly property real dpr: Window.window ? Window.window.devicePixelRatio : 1
    readonly property int unitDevice: Math.max(1, Math.round(2 * dpr))
    readonly property real unit: unitDevice / dpr
    readonly property int lineCells: 11
    // The glyph grid's offset from its line top, on a whole device pixel.
    readonly property int gridOffsetDevice: Math.round(-1.5 * unitDevice)
    readonly property real gridOffset: gridOffsetDevice / dpr
    readonly property string upper: text.toUpperCase()
    readonly property var chars: Array.from(upper)
    readonly property bool supported: {
        for (var i = 0; i < chars.length; i++)
            if (DotFont.glyphs[chars[i]] === undefined)
                return false
        return true
    }
    readonly property int naturalCols: chars.length * DotFont.cols
    // How many characters fit the width (the epsilon keeps an exactly fitting width from rounding down).
    readonly property int maxChars: Math.max(1, Math.floor(width / (DotFont.cols * unit) + 0.000001))
    readonly property var lines: supported ? layout() : []

    implicitWidth: supported ? naturalCols * unit : fallback.implicitWidth
    implicitHeight: supported ? Math.max(1, lines.length) * lineCells * unit : fallback.implicitHeight
    width: implicitWidth
    height: implicitHeight

    Accessible.role: Accessible.StaticText
    Accessible.name: text

    // Lines of at most maxChars characters, wrapped at spaces, cut at maximumLineCount, elided with "…".
    function layout() {
        var per = label.maxChars
        var wrap = label.wrapMode !== Text.NoWrap
        var out = []
        if (!wrap) {
            out = [chars.slice()]
        } else {
            var words = upper.split(" "), cur = []
            for (var w = 0; w < words.length; w++) {
                var word = Array.from(words[w])
                var need = cur.length === 0 ? word.length : cur.length + 1 + word.length
                if (need <= per) {
                    cur = cur.length === 0 ? word : cur.concat([" "], word)
                    continue
                }
                if (cur.length > 0)
                    out.push(cur)
                while (word.length > per) {
                    out.push(word.slice(0, per))
                    word = word.slice(per)
                }
                cur = word
            }
            if (cur.length > 0 || out.length === 0)
                out.push(cur)
        }
        var cut = label.maximumLineCount > 0 && out.length > label.maximumLineCount
        if (cut)
            out = out.slice(0, label.maximumLineCount)
        if (label.elide !== Text.ElideNone && (cut || (!wrap && out[0].length > per))) {
            var last = out[out.length - 1]
            while (last.length >= per)
                last = last.slice(0, per - 1)
            out[out.length - 1] = last.concat(["\u2026"])
        }
        return out
    }

    // Every lit run of every line, in cells: [x, y, width].
    readonly property var runs: {
        var all = []
        for (var l = 0; l < lines.length; l++) {
            for (var c = 0; c < lines[l].length; c++) {
                var g = DotFont.glyphs[lines[l][c]]
                if (g === undefined)
                    continue
                for (var r = 0; r < g.length; r++)
                    all.push([c * DotFont.cols + g[r][0], l * label.lineCells + g[r][1], g[r][2]])
            }
        }
        return all
    }

    // The cells live in a canvas of whole device pixels (scale is exactly 1 / devicePixelRatio, so a canvas pixel is
    // a device pixel). Qt snaps a Rectangle's edges to whole units of the item it sits in; in logical units that
    // draws some cells one device pixel too wide at 125 % and 150 %.
    Item {
        id: canvas
        visible: label.supported
        scale: 1 / label.dpr
        transformOrigin: Item.TopLeft
        Repeater {
            model: label.supported ? label.runs : []
            Rectangle {
                required property var modelData
                x: modelData[0] * label.unitDevice
                y: modelData[1] * label.unitDevice + label.gridOffsetDevice
                width: modelData[2] * label.unitDevice
                height: label.unitDevice
                color: label.color
                antialiasing: false
            }
        }
    }

    Text {
        id: fallback
        visible: !label.supported
        text: label.supported ? "" : label.upper
        width: label.supported ? implicitWidth : label.width
        color: label.color
        font.family: Dot.labelFont
        font.pixelSize: 22
        font.hintingPreference: Font.PreferFullHinting
        renderType: Text.NativeRendering
        // Plain text always: a name from outside (an app, a network) must never be read as markup.
        textFormat: Text.PlainText
        wrapMode: label.wrapMode
        maximumLineCount: label.maximumLineCount > 0 ? label.maximumLineCount : 2147483647
        elide: label.elide
    }
}
