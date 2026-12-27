.pragma library
.import "EditGrid.js" as Grid
// Where the widgets stand on each screen size. A place is kept as the distance from the corner its group is nearest to:
//   { sizes: { "1440x900": { at: 3, cards: { "12": [corner, dx, dy, width, height] } } } }
// corner: 1 = right, 2 = bottom, 3 = both; "12" is Plasma's number of the widget; at: a higher number is a later change.
// Only a change made by a person is written down. For a size without an entry the latest one is worked out anew each
// time, so going back to a screen gives back what was made there.

var MOST_SIZES = 12

// A place that can be used: five plain numbers, no further away than any screen is wide.
function good(p) {
    return Array.isArray(p) && p.length === 5 && [0, 1, 2, 3].indexOf(p[0]) >= 0
        && p.every(function (v) { return typeof v === "number" && Math.abs(v) < 100000 })
}
// The saved text as a state. Whatever is damaged in it is left out, and the rest is kept.
function parse(text) {
    var out = {}, s
    try { s = JSON.parse(text).sizes } catch (e) { }
    if (s && typeof s === "object" && !Array.isArray(s))
        Object.keys(s).forEach(function (k) {
            var from = s[k] && s[k].cards, cards = {}
            if (!/^\d+x\d+$/.test(k) || !from || typeof from !== "object")
                return
            Object.keys(from).forEach(function (id) { if (good(from[id])) cards[id] = from[id] })
            out[k] = { at: Number.isSafeInteger(s[k].at) ? s[k].at : 0, cards: cards }
        })
    return { sizes: out }
}
// The sizes, the latest change first.
function latest(state) {
    return Object.keys(state.sizes).sort(function (a, b) { return state.sizes[b].at - state.sizes[a].at })
}

// The corner of each rectangle: cards next to each other are one group, and a group has one corner.
function corners(rects, area) {
    var near = Grid.gap / 2 + 4, group = rects.map(function () { return -1 }), out = []
    function grow(r) { return { x: r.x - near, y: r.y - near, width: r.width + 2 * near, height: r.height + 2 * near } }
    rects.forEach(function (first, i) {
        if (group[i] >= 0)
            return
        var todo = [i], left = Infinity, top = Infinity, right = Infinity, bottom = Infinity, k
        group[i] = i
        while (todo.length > 0) {
            var r = rects[todo.pop()]
            left = Math.min(left, r.x); right = Math.min(right, area.width - r.x - r.width)
            top = Math.min(top, r.y); bottom = Math.min(bottom, area.height - r.y - r.height)
            for (k = 0; k < rects.length; k++)
                if (group[k] < 0 && Grid.overlaps(grow(r), grow(rects[k]))) { group[k] = i; todo.push(k) }
        }
        out[i] = (right < left ? 1 : 0) + (bottom < top ? 2 : 0)
    })
    return group.map(function (g) { return out[g] })
}

// The state with the present places written down for one size. cards: [{ id, x, y, width, height }], away: ids that
// have no room on this size and keep what they had.
function remember(state, key, cards, away, area) {
    var at = corners(cards, area), entry = {}, ids = {}, order = latest(state), sizes = {}
    function tidy(v) { return Math.round(v * 100) / 100 }
    cards.forEach(function (c, i) {
        entry[c.id] = [at[i], tidy(at[i] & 1 ? area.width - c.x - c.width : c.x), tidy(at[i] & 2 ? area.height - c.y - c.height : c.y), c.width, c.height]
        ids[c.id] = true
    })
    away.forEach(function (id) { ids[id] = true })
    order.filter(function (k) { return k !== key }).slice(0, MOST_SIZES - 1).forEach(function (k) {
        // Widgets that are gone leave the other sizes too.
        var old = state.sizes[k], cards = {}
        Object.keys(old.cards).forEach(function (id) { if (ids[id]) cards[id] = old.cards[id] })
        sizes[k] = { at: old.at || 0, cards: cards }
    })
    sizes[key] = { at: order.length > 0 ? (state.sizes[order[0]].at || 0) + 1 : 1, cards: entry }
    return { sizes: sizes }
}

// Where each card goes on this size: { id: rectangle, or null when there is no room for it }. cards as above; a card
// that no size knows stays where it is. area: without the dock, height: with it. files: rectangles that a card which has
// to go somewhere else keeps clear of, as long as there is another place.
function arrange(state, key, cards, area, height, files) {
    var order = latest(state), out = {}, taken = []
    if (state.sizes[key])
        order = [key].concat(order.filter(function (k) { return k !== key }))
    var wishes = cards.map(function (c) {
        var from = order.findIndex(function (k) { return good(state.sizes[k].cards[c.id]) })
        var r = { x: c.x, y: c.y, width: c.width, height: c.height }
        if (from >= 0) {
            var p = state.sizes[order[from]].cards[c.id]
            r.x = p[0] & 1 ? area.width - p[1] - r.width : p[1]
            r.y = p[0] & 2 ? area.height - p[2] - r.height : p[2]
        }
        return { id: c.id, rank: from < 0 ? order.length : from, r: r }
    }).sort(function (a, b) { return a.rank - b.rank || a.id - b.id })
    // First every card that can stand where it should, then the others beside them.
    var late = wishes.filter(function (w) {
        if (!Grid.free(w.r, { width: area.width, height: height }, taken))
            return true
        out[w.id] = w.r; taken.push(w.r)
        return false
    })
    late.forEach(function (w) {
        out[w.id] = Grid.nearest(w.r, area, taken, files, true) || Grid.nearest(w.r, area, taken, null, true)
        if (out[w.id])
            taken.push(out[w.id])
    })
    return out
}
