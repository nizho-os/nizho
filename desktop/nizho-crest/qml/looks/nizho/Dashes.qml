import QtQuick

// A dashed outline, for a place that waits for something. Every line begins and ends with a dash, and straight
// ones lie on whole device pixels. One filled path, not a Shape: Qt's software renderer draws a Shape that lies
// outside its clip as if there were none, and these can be scrolled out of the panel.
Painted {
    id: dashes
    readonly property real dpr: shell.dpr
    property real line: 1          // how thick, in logical px
    property real radius: 0
    property real dash: 5
    property real gap: 4
    path: width > 0 && height > 0 ? (radius > 0 ? round() : square()) : ""

    // The picture is 256 x 256 whatever the size of the item is, so a place in it is a share of the size.
    function at(x, y) { return (x / width * 256).toFixed(3) + "," + (y / height * 256).toFixed(3) }
    function px(v) { return Math.round(v * dpr) / dpr }
    function bar(x0, y0, x1, y1) { return "M" + at(x0, y0) + "L" + at(x1, y0) + "L" + at(x1, y1) + "L" + at(x0, y1) + "Z" }
    function square() {
        var w = Math.max(1, Math.round(line * dpr)) / dpr, d = ""
        ;[[width, true], [height, false]].forEach(function (e) {
            var n = Math.max(1, Math.round((e[0] - dash) / (dash + gap))), step = (e[0] - dash) / n
            for (var i = 0; i <= n; i++) {
                var a = px(i * step), b = px(i * step + dash)
                d += e[1] ? bar(a, 0, b, w) + bar(a, height - w, b, height) : bar(0, a, w, b) + bar(width - w, a, width, b)
            }
        })
        return d
    }
    // along the middle of the line, clockwise from the upper left end of the top edge: the place and the way out
    function point(s) {
        var m = line / 2, r = Math.min(radius, width / 2, height / 2) - m, W = width - 2 * m, H = height - 2 * m, q = Math.PI / 2 * r
        var parts = [[W - 2 * r, 0], [q, 1], [H - 2 * r, 2], [q, 3], [W - 2 * r, 4], [q, 5], [H - 2 * r, 6], [q, 7]]
        for (var i = 0; i < 7 && s > parts[i][0]; i++) s -= parts[i][0]
        function arc(cx, cy, from) { var t = from + s / r; return [cx + r * Math.cos(t), cy + r * Math.sin(t), Math.cos(t), Math.sin(t)] }
        switch (i) {
        case 0: return [m + r + s, m, 0, -1]
        case 1: return arc(m + W - r, m + r, -Math.PI / 2)
        case 2: return [m + W, m + r + s, 1, 0]
        case 3: return arc(m + W - r, m + H - r, 0)
        case 4: return [m + W - r - s, m + H, 0, 1]
        case 5: return arc(m + r, m + H - r, Math.PI / 2)
        case 6: return [m, m + H - r - s, -1, 0]
        }
        return arc(m + r, m + r, Math.PI)
    }
    function round() {
        var m = line / 2, r = Math.min(radius, width / 2, height / 2) - m
        var all = 2 * (width + height - 4 * m - 4 * r) + 2 * Math.PI * r, n = Math.max(3, Math.round(all / (dash + gap))), step = all / n, d = ""
        for (var i = 0; i < n; i++) {
            var out = [], back = []
            for (var k = 0; k <= 4; k++) {
                var p = point((i * step + k / 4 * step * dash / (dash + gap)) % all)
                out.push(at(p[0] + p[2] * m, p[1] + p[3] * m)); back.unshift(at(p[0] - p[2] * m, p[1] - p[3] * m))
            }
            d += "M" + out.concat(back).join("L") + "Z"
        }
        return d
    }
}
