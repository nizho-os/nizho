.pragma library
.import "EditGrid.js" as Grid
// Where the widgets stand on each screen size. A place is kept as the distance from the corner its group is nearest to:
//   { sizes: { "1440x900": { at: 3, cards: { "12": [corner, dx, dy, width, height] } } } }
// corner: 1 = right, 2 = bottom, 3 = both; "12" is Plasma's number of the widget; at: a higher number is a later change.
// dock: 1 once the distances from the lower edge are counted from the dock whose size follows the screen.
// missed: true from when the Dot style's tiles are there, in which time no place is written down, until they are gone.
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
    var out = {}, all, s
    try { all = JSON.parse(text); s = all.sizes } catch (e) { }
    if (s && typeof s === "object" && !Array.isArray(s))
        Object.keys(s).forEach(function (k) {
            var from = s[k] && s[k].cards, cards = {}
            if (!/^\d+x\d+$/.test(k) || !from || typeof from !== "object")
                return
            // Up to December 2026 the dock was 79 px high on screens up to 800 px and 99 px on the others. The distances
            // from then get the difference added, so nothing moves when the dock becomes another size.
            var h = Number(k.split("x")[1]), more = all.dock === 1 ? 0 : (h <= 800 ? 79 : 99) - Grid.dockTop(h)
            Object.keys(from).forEach(function (id) {
                var p = from[id]
                if (good(p)) cards[id] = p[0] & 2 ? [p[0], p[1], p[2] + more, p[3], p[4]] : p
            })
            out[k] = { at: Number.isSafeInteger(s[k].at) ? s[k].at : 0, cards: cards }
        })
    return all && all.missed === true ? { sizes: out, missed: true } : { sizes: out }
}
// The text that is saved for a state.
function text(state) { return JSON.stringify({ dock: 1, sizes: state.sizes, missed: state.missed }) }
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

// The state after a time in which nothing was written down (the Dot style), with the places of the cards that a person
// moved meanwhile, or null when none was. where: what arrange() gives for the state as it is; the rest as there.
function caughtUp(state, key, cards, where, area, height) {
    var screen = { width: area.width, height: height }, bar = Number(key.split("x")[1]) - height
    // Plasma rounds a place to its own cells, so a few pixels are no move.
    function far(a, b) { return Math.abs(a.x - b.x) > 8 || Math.abs(a.y - b.y) > 8 }
    // On a size that is new Plasma takes the places of another one, from the top left, and moves in what is outside.
    function plasmas(c) {
        return !state.sizes[key] && latest(state).some(function (k) {
            var p = state.sizes[k].cards[c.id], w = Number(k.split("x")[0]), h = Number(k.split("x")[1])
            if (!good(p))
                return false
            var x = p[0] & 1 ? w - p[1] - c.width : p[1]
            var y = p[0] & 2 ? h - bar - Grid.dockTop(h) - p[2] - c.height : p[2]
            return !far(c, { x: Math.max(0, Math.min(x, area.width - c.width)), y: Math.max(0, Math.min(y, height - c.height)) })
        })
    }
    var moved = cards.filter(function (c) {
        return where[c.id] && far(c, where[c.id]) && !plasmas(c) && Grid.free(c, screen, cards.filter(function (o) { return o !== c }))
    })
    if (moved.length === 0)
        return null
    var stand = cards.filter(function (c) { return where[c.id] }).map(function (c) {
        var r = where[c.id]
        return moved.indexOf(c) >= 0 || !Grid.free(r, screen, moved) ? c : { id: c.id, x: r.x, y: r.y, width: r.width, height: r.height }
    })
    return remember(state, key, stand, cards.filter(function (c) { return !where[c.id] }).map(function (c) { return c.id }), area)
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
