import QtQuick
import QtTest

// What the tests of a page share: a look, a stand, and rules for places that hold on every page.
TestCase {
    id: tc
    visible: true
    when: windowShown
    width: 948; height: 372
    property Stand stand
    property var page
    readonly property var sizes: { var out = []; [1920, 640].forEach(function (r) { [1, 1.25, 1.5, 1.75, 2].forEach(function (d) { out.push({ tag: r + " at " + d, room: r, dpr: d }) }) }); return out }

    function reset() { stand.dpr = 1; stand.room = 1920; stand.keyboardUsed = false; stand.wantOpen = true; stand.reduced = true; stand.calls = []; stand.dropped = ""; stand.dragged = "" }
    function find(item, test, out) {
        out = out || []
        for (var i = 0; i < item.children.length; i++) { var c = item.children[i]; if (test(c)) out.push(c); find(c, test, out) }
        return out
    }
    // seen: visible with everything around it, and not faded out
    function seen(c) { for (var o = 1; c && c !== page.parent; c = c.parent) { if (!c.visible) return false; o *= c.opacity } return o > 0.01 }
    function texts() { return find(page, function (c) { return c.textFormat !== undefined && c.text !== "" && seen(c) }) }
    function says(t) { return texts().filter(function (c) { return c.text === t })[0] }
    function button(t) { return find(page, function (c) { return c.implicitTextWidth !== undefined && (c.text === t || c.label === t) && seen(c) })[0] }
    // everything lies on whole device pixels, nothing sticks out, and text from outside is plain
    function places(k, side) {
        find(page, function (c) { return seen(c) && c.width > 0 && c.height > 0 && (c.textFormat !== undefined || c.dpr !== undefined || c.border !== undefined && c.border.width !== 1) }).forEach(function (c) {
            var v = c.mapToItem(page, 0, 0), what = c + " " + (c.text || "") + v + " " + c.width + "x" + c.height
            verify(Math.abs(v.y * k - Math.round(v.y * k)) < 1e-6, what)
            if (c.textFormat === undefined || c.horizontalAlignment !== Text.AlignHCenter) verify(Math.abs(v.x * k - Math.round(v.x * k)) < 1e-6, what)
            verify(v.y >= -0.01 && v.y + c.height <= 330, what + " sticks out")
            if (!side) verify(v.x >= -0.01 && v.x + c.width <= page.width + 0.01, what + " sticks out")
            if (c.textFormat !== undefined) compare(c.textFormat, Text.PlainText)
        })
    }
    // texts that are seen do not run into each other
    function apart() {
        var t = texts().map(function (c) { var v = c.mapToItem(page, 0, 0), w = Math.min(c.width, c.contentWidth || c.width), x = c.horizontalAlignment === Text.AlignHCenter ? v.x + (c.width - w) / 2 : v.x; return { t: c.text, x: x, y: v.y, r: x + w, b: v.y + c.height } })
        for (var i = 0; i < t.length; i++) for (var j = i + 1; j < t.length; j++) {
            var a = t[i], b = t[j]
            verify(a.r <= b.x + 0.5 || b.r <= a.x + 0.5 || a.b <= b.y + 3 || b.b <= a.y + 3, "\"" + a.t + "\" runs into \"" + b.t + "\"")
        }
    }
}
