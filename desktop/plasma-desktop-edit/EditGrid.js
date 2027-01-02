.pragma library
// The grid of the desktop's edit mode: cards of 160 or 336 px, 16 px apart. The cells count from the corner of the
// desktop that a card is nearest to, so a group on the right or at the bottom keeps the same distance as one at the top
// left; where the cells from two sides meet in the middle the space between them differs with the screen. Rectangles are
// { x, y, width, height } in logical pixels, an area is { width, height } without the dock.

// The margin on all four sides: below the top bar, above the dock, left and right. The same as between two cards.
var edge = 16
var gap = 16
var pitch = 176

// How far the Ribbon Dock reaches up, to its straight top edge. Its size follows the screen: the rule of Ribbon.sizeFor
// (nizho-ribbon-dock), 99 px high with icons of 42 px.
function dockTop(screenHeight) {
    var icon = Math.max(32, Math.min(42, 2 * Math.round(0.028 * screenHeight / 2)))
    return Math.round(99 * icon / 42)
}

function dims(size) { return { width: size === "S" ? 160 : 336, height: size === "L" ? 336 : 160 } }

function overlaps(a, b) {
    return a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

// Whether a rectangle lies inside the area and touches none of the others.
function free(r, area, others) {
    return r.x >= 0 && r.y >= 0 && r.x + r.width <= area.width && r.y + r.height <= area.height
        && !others.some(function (o) { return overlaps(r, o) })
}

// Whether it can stand there: inside the margins, and with the usual gap to the others.
function fits(r, area, others) {
    var m = gap - 0.5
    return r.x >= edge && r.y >= edge && r.x + r.width <= area.width - edge && r.y + r.height <= area.height - edge
        && !others.some(function (o) { return overlaps({ x: r.x - m, y: r.y - m, width: r.width + 2 * m, height: r.height + 2 * m }, o) })
}

// Where a card of this length can start along one side of the desktop, counted from the nearer end.
function starts(length, size) {
    var out = [], p
    for (p = edge; p + size <= length - edge && p + size / 2 <= length / 2; p += pitch)
        out.push(p)
    for (p = length - edge - size; p >= edge && p + size / 2 > length / 2; p -= pitch)
        out.push(p)
    return out.sort(function (a, b) { return a - b })
}

// The places beside the cards that are there, so a group can grow past the middle, and one that stands off the grid
// (made before this grid, or by hand) can grow too.
function beside(size, others) {
    var out = [], w = size.width, h = size.height
    others.forEach(function (o) {
        var right = o.x + o.width, bottom = o.y + o.height
        ;[o.x, right - w].forEach(function (x) { out.push({ x: x, y: bottom + gap }, { x: x, y: o.y - gap - h }) })
        ;[o.y, bottom - h].forEach(function (y) { out.push({ x: right + gap, y: y }, { x: o.x - gap - w, y: y }) })
    })
    return out.map(function (c) { return { x: c.x, y: c.y, width: w, height: h, joined: true } })
}

// Whether it lies on one of the blocked rectangles: one, a list of them, or none.
function on(r, blocked) { return [].concat(blocked || []).some(function (b) { return overlaps(r, b) }) }

// Every free cell for a card of this size. blocked: where nothing is put, as the files and the panel.
function cells(size, area, others, blocked) {
    var out = beside(size, others), ys = starts(area.height, size.height)
    starts(area.width, size.width).forEach(function (x) {
        ys.forEach(function (y) { out.push({ x: x, y: y, width: size.width, height: size.height }) })
    })
    return out.filter(function (c) { return fits(c, area, others) && !on(c, blocked) })
}
function least(list, cost) {
    var best = null, far = Infinity
    list.forEach(function (c) { var d = cost(c); if (d < far) { far = d; best = c } })
    return best ? { x: best.x, y: best.y, width: best.width, height: best.height } : null
}

// The free cell nearest to a rectangle, or null when no cell is free. A place beside another card wins over a cell that
// is a little nearer (less than a third of a card). inRows: for a place that nobody chose, one in line with the rows and
// columns that are there wins over one a few pixels beside them.
function nearest(r, area, others, blocked, inRows) {
    function crooked(a, b) { var d = Math.abs(a - b); return d > 0.5 && d < gap }
    return least(cells(r, area, others, blocked), function (c) {
        var dx = Math.abs(c.x - r.x), dy = Math.abs(c.y - r.y)
        var off = inRows && others.some(function (o) { return crooked(c.x, o.x) || crooked(c.y, o.y) })
        return Math.sqrt(dx * dx + dy * dy) - (c.joined ? 48 : 0) + (off ? area.width + area.height : 0)
    })
}

// The cards that stand together with one of them, and the corner of the area they belong to.
function group(rects, first, area) {
    var near = gap / 2 + 4, inside = [first], all = rects.filter(function (r) { return r !== first })
    function grow(r) { return { x: r.x - near, y: r.y - near, width: r.width + 2 * near, height: r.height + 2 * near } }
    for (var i = 0; i < inside.length; i++)
        all = all.filter(function (r) {
            if (!overlaps(grow(r), grow(inside[i]))) return true
            inside.push(r)
            return false
        })
    var left = Math.min.apply(null, inside.map(function (r) { return r.x })), top = Math.min.apply(null, inside.map(function (r) { return r.y }))
    return { rects: inside, x: left, y: top,
             right: Math.min.apply(null, inside.map(function (r) { return area.width - r.x - r.width })) < left,
             bottom: Math.min.apply(null, inside.map(function (r) { return area.height - r.y - r.height })) < top }
}

// Where a card goes that is added without a place: beside the group of the last one, first further along its column (down,
// or up for a group at the bottom), then in the columns towards the middle; else the free cell nearest to it. Without
// other cards: the top left corner. null when nothing is free.
function next(size, area, others, last, blocked) {
    var free = cells(size, area, others, blocked)
    if (!last)
        return least(free, function (c) { return c.x * 100 + c.y })
    var g = group(others, last, area)
    function side(c) { return g.right ? last.x + last.width - c.x - c.width : c.x - last.x }     // towards the middle
    function on(c) { return g.bottom ? last.y + last.height - c.y - c.height : c.y - last.y }    // along the column
    var beside = free.filter(function (c) { return c.joined && group(g.rects.concat([c]), c, area).rects.length > 1 })
    return least(beside.filter(function (c) { return Math.abs(side(c)) < 1 && on(c) > 0 }), on)
        || least(beside.filter(function (c) { return side(c) >= 1 && (g.bottom || c.y >= g.y) }), function (c) { return side(c) * 100 + (g.bottom ? -c.y : c.y) })
        || least(free, function (c) { return Math.abs(c.x - last.x) + Math.abs(c.y - last.y) })
}

// The next free cell in one direction (dx, dy: -1, 0 or 1), or null: in the same row or column when there is one, else
// in the one beside it.
function step(r, dx, dy, area, others, blocked) {
    function along(c) { return dx !== 0 ? (c.x - r.x) * dx : (c.y - r.y) * dy }
    function aside(c) { return Math.abs(dx !== 0 ? c.y - r.y : c.x - r.x) }
    var ahead = cells(r, area, others, blocked).filter(function (c) { return along(c) > gap && aside(c) < pitch })
    var straight = ahead.filter(function (c) { return aside(c) < pitch / 2 })
    return least(straight.length > 0 ? straight : ahead, function (c) { return along(c) + 2 * aside(c) })
}

// A card with another size: it keeps the sides that are nearest to a corner when there is room, else the other sides,
// else it goes to the nearest place that has room.
function sized(r, size, area, others, blocked) {
    var xs = [r.x, r.x + r.width - size.width], ys = [r.y, r.y + r.height - size.height]
    if (r.x + r.width / 2 > area.width / 2) xs.reverse()
    if (r.y + r.height / 2 > area.height / 2) ys.reverse()
    for (var j = 0; j < 2; j++)
        for (var i = 0; i < 2; i++) {
            var c = { x: xs[i], y: ys[j], width: size.width, height: size.height }
            if (free(c, area, others) && !on(c, blocked))
                return c
        }
    return nearest({ x: r.x, y: r.y, width: size.width, height: size.height }, area, others, blocked)
}

// The next size of a widget when it grows or shrinks along one side, or "" when there is none.
function sizeStep(sizes, size, dx, dy) {
    var now = dims(size), best = "", far = Infinity
    sizes.forEach(function (s) {
        var d = dims(s), w = d.width - now.width, h = d.height - now.height
        var along = dx !== 0 ? w * dx : h * dy
        if (s === size || along <= 0)
            return
        var cost = Math.abs(w) + Math.abs(h)
        if (cost < far) { far = cost; best = s }
    })
    return best
}

// The approved size nearest to a dragged corner.
function sizeFor(sizes, width, height) {
    var best = "", far = Infinity
    sizes.forEach(function (s) {
        var d = dims(s), dx = d.width - width, dy = d.height - height
        if (dx * dx + dy * dy < far) { far = dx * dx + dy * dy; best = s }
    })
    return best
}

// Where the crosses of the grid stand: in the middle of the gaps between the small cards.
function crosses(area) {
    function middles(length) {
        var at = starts(length, 160), out = []
        for (var i = 1; i < at.length; i++) {
            var space = at[i] - at[i - 1] - 160
            if (space >= gap && space < 96)
                out.push(at[i] - space / 2)
        }
        return out
    }
    var ys = middles(area.height), out = []
    middles(area.width).forEach(function (x) { ys.forEach(function (y) { out.push({ x: x, y: y }) }) })
    return out
}
