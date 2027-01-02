// Ribbon Dock geometry: pure functions, no QML types. Input: size factor z, device pixel ratio dpr,
// dock width (the screen's logical width; the dock is centred on it) and bottom (the y of the
// screen's bottom edge in the caller's coordinates). Output: plain arrays and objects of logical px.
//
// Whole device pixels: straight edges, sizes and anchors are rounded to the device grid
// (round(v * dpr) / dpr). Points on curves are not, as in the approved still.
//
// A shape is an array of path commands:
//   {t: "M" | "L", p: [x, y]}   {t: "C", c1: [x, y], c2: [x, y], p: [x, y]}
//   {t: "H", x}  {t: "V", y}    {t: "A", r, p: [x, y]}  (circular arc, sweep 1, small)   {t: "Z"}
// The 2 px edge strokes are drawn with the shape as their clip, so 1 px shows inside the edge.
.pragma library
.import "looks/nizho/geometry.js" as Geo

// The size of the dock on a screen `height` logical px high: the icon's drawn width, and the factor for everything else.
function iconFor(height) {
    return Math.max(Geo.ICON_RANGE[0], Math.min(Geo.ICON_RANGE[1], 2 * Math.round(Geo.ICON_SHARE * height / 2)));
}
function sizeFor(height) { return iconFor(height) / Geo.ICON_DRAWN; }

// Slot growth (approved 19 Dec, slots still): each app adds one pitch (46.5 reference px, 77.3 px at size 1.0).
// The apps pill's right end, the straight top run, the cells, grid, corner, wall and foot move right by
// (N - 5) pitches; the whole dock is re-centred, so everything on the left moves left by half of that.
// With fewer than two apps the pill keeps its two-app length (floor of 2).
var SIDE_GAP = 24;   // logical px kept free between each side of the screen and the dock

function slotShift(n) {
    return (Math.max(2, n === undefined || n === null ? Geo.BASE_SLOTS : n) - Geo.BASE_SLOTS) * Geo.PITCH;
}

// The approved stills show three workspace cells (new accounts have three desktops). With fewer cells everything right of
// them moves left by the room they leave, so there is no empty stretch; with none, the grid sits as far from the pill
// as it otherwise sits from the last cell. `cells` left out means the approved three.
function cellShift(cells) {
    var k = cells === undefined || cells === null ? Geo.CELLS.count : Math.max(0, Math.min(Geo.CELLS.count, cells));
    if (k === 0) return -(Geo.CELLS.x - Geo.PILL[2] + Geo.CELLS.count * (Geo.CELLS.w + Geo.CELLS.gap) - Geo.CELLS.gap);
    return -(Geo.CELLS.count - k) * (Geo.CELLS.w + Geo.CELLS.gap);
}

// left: the "Left" dock position: the mark end sits at the 24 px side gap and the dock grows to the right.
// strip: how the apps fit (see plan); left out, they have their full size and the pill is as long as they need.
function context(z, dpr, width, bottom, hide, n, left, trash, cells, strip) {
    var d = dpr || 1;
    var c = { z: z, dpr: d, width: width, bottom: bottom, hide: hide || 0, n: Math.max(2, n === undefined || n === null ? Geo.BASE_SLOTS : n) };
    c.k = strip ? strip.k : 1;                       // size of the icons and their pitch against the full size
    c.shift = strip ? strip.end - Geo.PILL[2] : slotShift(c.n);
    c.tshift = trash ? Geo.TRASH_W : 0;   // the Trash end: added right of the grid, so only the right wall and foot move
    c.gshift = c.shift + cellShift(cells);   // the grid, and all that follows it
    c.cx = width / 2;
    c.snap = function (v) { return Math.round(v * d) / d; };
    // x of a reference point left of the pill's right end, with the dock re-centred on the growth
    // (Left: no re-centring, so everything left of the pill's right end is where it is for every app count)
    c.left = !!left;
    var base = function (x) { return c.cx + (x - Geo.RCX - (c.left ? 0 : (c.gshift + c.tshift) / 2)) * Geo.S * z; };
    // The dock is also centred on its drawn extent (left foot to right foot): one whole-device-pixel move
    c.dx = c.left ? c.snap(SIDE_GAP - Math.round(base(Geo.FOOT_X)))   // Left: the DRAWN foot sits at the side gap
                  : c.snap(width / 2 - (Math.round(base(Geo.EDGE_X[0])) + Math.round(base(Geo.EDGE_X[1] + c.gshift + c.tshift))) / 2);
    c.X = function (x) { return Math.round((base(x) + c.dx) * 100) / 100; };
    c.XS = function (x) { return c.X(x + c.shift); };   // for anything right of the pill's right end
    c.XG = function (x) { return c.X(x + c.gshift); };  // for the grid and the Trash: right of the workspace cells
    c.XT = function (x) { return c.X(x + c.gshift + c.tshift); };   // right of the grid: the wall and the right foot
    var yraw = function (y) { return bottom - (Geo.RBOT - y) * Geo.S * z + c.hide; };
    c.Y = function (y) { return c.snap(yraw(y)); };
    // the pill's bottom row (reference y 464) lands on the same whole pixel as the edge, so the pill's left contour and
    // the fold end flat on it instead of hooking past it
    c.Yf = function (y) { return (y === 464.0 || y === 463.4) ? c.Y(464) : yraw(y); };   // 463.4: the curve's last point before the flat bottom
    c.floorHalf = function (v) { return Math.floor(v * d / 2) / d; };   // v // 2 on the device grid
    c.top = c.Y(Geo.TOP_Y);
    c.cy = c.Y(Geo.CENTER_Y);
    c.ic = c.snap(Geo.ICON * z);
    c.bot = bottom + 4 + c.hide;          // below the screen edge, so no edge line runs along the bottom
    return c;
}

function pt(c, ref) { return [c.X(ref[0]), c.Yf(ref[1])]; }
function pts(c, list) { return list.map(function (r) { return pt(c, r); }); }

// Catmull-Rom through p as cubic Beziers; the first and last points only set the end tangents.
function catmullRom(p) {
    var out = [];
    for (var i = 1; i < p.length - 2; i++) {
        var p0 = p[i - 1], p1 = p[i], p2 = p[i + 1], p3 = p[i + 2];
        out.push({ t: "C",
                   c1: [p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6],
                   c2: [p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6],
                   p: [p2[0], p2[1]] });
    }
    return out;
}

function M(p) { return { t: "M", p: [p[0], p[1]] }; }
function L(p) { return { t: "L", p: [p[0], p[1]] }; }

// The dock's outline: left foot, rise, crown, shoulder, straight top, corner, wall, right foot.
function outline(c) {
    var left = pts(c, Geo.LEFT), right = Geo.RIGHT.map(function (r) { return [c.XT(r[0]), c.Yf(r[1])]; }), n = left.length;
    left[n - 2] = [left[n - 2][0], c.top]; left[n - 1] = [left[n - 1][0], c.top];   // straight runs on whole pixels
    right[0] = [right[0][0], c.top]; right[1] = [right[1][0], c.top];
    var wx = c.snap(right[5][0]);
    right[5] = [wx, right[5][1]]; right[6] = [wx, right[6][1]];
    var m = right.length;
    var d = [M([left[0][0], c.bot]), L(left[1])];
    d = d.concat(catmullRom(left));
    d.push(L([right[1][0], c.top]));
    d = d.concat(catmullRom(right.slice(0, 7)));          // corner down to the wall
    d.push(L([wx, right[6][1]]));                          // the wall: a straight whole-pixel run
    d = d.concat(catmullRom(right.slice(5)));              // wall into the foot
    d.push(L([right[m - 2][0], c.bot]));
    d.push({ t: "Z" });
    return d;
}

// The fold line's points: it leaves the outline at the shoulder, curls down, ends under the pill.
function foldPoints(c) {
    return pts(c, [Geo.FOLD_HEAD].concat(Geo.FLANK, [Geo.FOLD_TAIL]));
}

// The fold as an open path (stroked, 2 px, clipped to the outline and to the outside of the lobe).
function fold(c) {
    var f = foldPoints(c);
    return [M(f[1])].concat(catmullRom(f));
}

// The hill lobe: everything left of the flank, one step greener than the dock surface.
function lobe(c) {
    var f = foldPoints(c), lb = Geo.LOBE;
    var d = [M([c.X(lb.x0), c.Yf(lb.yBottom)]),
             L([c.X(lb.x0), c.Y(lb.yTop)]),
             L([f[1][0], c.Y(lb.yTop)]),
             L(f[1])];
    d = d.concat(catmullRom(f));
    d.push({ t: "C", c1: pt(c, lb.ctrl1), c2: pt(c, lb.ctrl2), p: pt(c, lb.end) });
    d.push(L([c.X(lb.x0), c.Yf(lb.yBottom)]));
    d.push({ t: "Z" });
    return d;
}

// (No lit band under the pill: make_v2 drew one, but alone it read as an unfinished rectangle; the still dropped it, 19 Dec.)

// The apps pill. rim: left side to the right end and back along the bottom (stroked, 2 px, clipped
// to the shape). shape: the rim closed along the fold curve (filled).
function pill(c) {
    var x1 = c.snap(c.XS(Geo.PILL[2])), y0 = c.Y(Geo.PILL[1]), y1 = c.Y(Geo.PILL[3]);
    var r = c.snap(Geo.PILL_RADIUS * c.z);
    var side = pts(c, Geo.PILL_SIDE_HEAD.concat(Geo.FLANK.slice(4), [Geo.FOLD_TAIL]));
    var n = side.length;
    side[1] = [side[1][0], y0];
    side[n - 2] = [side[n - 2][0], y1];
    var rim = [M([side[1][0], y0]), { t: "H", x: x1 - r }, { t: "A", r: r, p: [x1, y0 + r] },
               { t: "V", y: y1 - r }, { t: "A", r: r, p: [x1 - r, y1] }, { t: "H", x: side[n - 2][0] }];
    var shape = rim.concat(catmullRom(side.slice().reverse()), [{ t: "Z" }]);
    return { rim: rim, shape: shape };
}

// Reference x of the pill's right end when n apps are shown at strip size k.
function pillEnd(n, k) {
    return Geo.APP_X[0] + (Math.max(2, n) - 1) * Geo.PITCH * k + Geo.PILL[2] - Geo.APP_X[Geo.BASE_SLOTS - 1];
}

// How n apps fit on a screen `width` wide (approved: overflow B with the slots still's amendments).
//  - Size z: the wanted size, or less when even the five-app dock would come closer than 24 px to a side.
//  - The hill, the cells, the grid and the Trash keep that size. Only the icons and their pitch shrink (factor k), down to
//    32 px drawn width; 28 px when the screen itself forces a size under 0.76.
//  - Past that floor the strip scrolls, and the pill keeps the longest length that fits.
// Left is measured from the drawn foot, Centre from the outline's ends.
function plan(wanted, width, n, left, trash, cells) {
    var base = Geo.EDGE_X[1] - (left ? Geo.FOOT_X : Geo.EDGE_X[0]) + (trash ? Geo.TRASH_W : 0) + cellShift(cells);
    var avail = width - 2 * SIDE_GAP;
    var z = Math.max(0.1, Math.min(wanted, Math.floor(1000 * avail / (Geo.S * base)) / 1000));
    var room = avail / (Geo.S * z) - base;                    // pill length to spare beyond the five-app pill, reference px
    var floorPx = z < 0.76 ? 28 : 32, kmin = floorPx / (Geo.ICON_DRAWN * z);
    var k = Math.round(Geo.ICON_DRAWN * z) >= floorPx ? 1 : kmin, scroll = false;
    if (pillEnd(n, k) - Geo.PILL[2] > room + 1e-6) {
        k = (room + (Geo.BASE_SLOTS - 1) * Geo.PITCH) / ((n - 1) * Geo.PITCH);
        if (k < kmin) { k = kmin; scroll = true; }
    }
    return { z: z, k: k, scroll: scroll, end: scroll ? Geo.PILL[2] + room : pillEnd(n, k) };
}

// The scrolled strip, in whole apps. Position j has the first j apps behind the left caret: its divider falls half a pitch
// before app j. The last position puts the last app where it sits in a pill that fits. Offsets are reference px.
function scrollEnd(c, strip) { return strip.scroll ? pillEnd(c.n, c.k) - strip.end : 0; }
function scrollMax(c, strip) { return strip.scroll ? Math.ceil(scrollEnd(c, strip) / (Geo.PITCH * c.k) + 0.5 - 1e-6) : 0; }
function scrollOffset(c, strip, j) { return j <= 0 ? 0 : Math.min((j - 0.5) * Geo.PITCH * c.k, scrollEnd(c, strip)); }

// What shows at position j: the offset in px, whether apps are hidden at each side, the strip's bounds between the caret
// ends (cap px wide), and the first and last app whose plate is whole. An app is shown whole or not at all.
function scrollView(c, strip, lay, j, cap) {
    var ref = scrollOffset(c, strip, j), off = c.snap(ref * Geo.S * c.z), half = c.floorHalf(lay.plate);
    var v = { off: off, moreLeft: ref > 1e-6, moreRight: ref < scrollEnd(c, strip) - 1e-6, first: -1, last: -1 };
    v.left = v.moreLeft ? c.snap(c.X(Geo.PILL_CAP_X)) + cap : -1e5;
    v.right = v.moreRight ? lay.pill[2] - cap : 1e5;
    for (var i = 0; i < c.n; i++) {
        var x = lay.appCx[i] - off;
        if (x - half >= v.left && x + half <= v.right) { if (v.first < 0) v.first = i; v.last = i; }
    }
    return v;
}

// One visible edge line, in logical px: floor(dpr) device pixels.
function edgeOf(dpr) {
    return Math.max(1, Math.floor(dpr)) / dpr;
}

// The window height. Wayland gives scales in steps of 1/120, so a multiple of 120 is a whole number of device pixels at every
// scale. The height then never changes with the scale: a resize could cross with an older size from the compositor and leave
// the window at a height that does not fit the pixels. The part above the crown is transparent and takes no clicks.
function dockHeight(z) {
    var crown = (Geo.RBOT - Geo.CROWN_Y) * Geo.S * z;
    return 120 * Math.ceil((crown + 2) / 120);
}

// Anchors and sizes of everything that sits on the dock.
function layout(c) {
    var z = c.z, sn = c.snap, i, j;
    var l = {};
    l.top = c.top; l.cy = c.cy; l.ic = c.ic;
    l.pill = [c.X(Geo.PILL[0]), c.Y(Geo.PILL[1]), c.XS(Geo.PILL[2]), c.Y(Geo.PILL[3])];
    l.appCx = [];
    for (i = 0; i < c.n; i++)
        l.appCx.push(sn(c.X(Geo.APP_X[0] + i * Geo.PITCH * c.k)));
    // the hit area of one app is its whole slot (one pitch wide) over the pill's full height
    l.crown = c.Y(Geo.CROWN_Y);            // the top of the hill, where the mark's label sits above
    l.slotW = sn(Geo.PITCH * c.k * Geo.S * z);
    l.gridW = sn(Geo.PITCH * Geo.S * z);
    l.appBox = Geo.APP_SHARE.map(function (s) { return sn(Geo.ICON_DRAWN * z / s); });
    // badge geometry, relative to a slot's centre x: see indicators()
    l.badgeSize = sn(10 * z);
    l.badgeRing = 2 * edgeOf(c.dpr);
    var cw = sn(Geo.CELLS.w * Geo.S * z), cg = sn(Geo.CELLS.gap * Geo.S * z), ch = sn(Geo.CELLS.h * Geo.S * z);
    var cx0 = sn(c.XS(Geo.CELLS.x));
    l.cells = [];
    for (i = 0; i < Geo.CELLS.count; i++)
        l.cells.push([cx0 + i * (cw + cg), c.cy - c.floorHalf(ch), cw, ch]);
    l.cellRadius = sn(Geo.CELL_RADIUS * z);
    l.cellGap = sn(3.5 * Geo.S * z);   // the gap between two cells
    l.gridCx = sn(c.XG(Geo.GRID_X));
    if (c.tshift > 0) {   // the Trash: its centre, a 52 px plate, and a 1 px divider halfway between the grid's right dots and the icon
        var tspan = 2 * sn(Geo.GRID_PITCH * z) + sn(Geo.GRID_DOT * z);
        l.trashCx = sn(c.XG(Geo.GRID_X) + Geo.TRASH_C * Geo.S * z);
        l.trashPlate = sn(52 * z);
        var gRight = l.gridCx - c.floorHalf(tspan) + tspan, tIcon = Math.round(42 * z);
        l.trashDiv = Math.round((gRight + (l.trashCx - Math.floor(tIcon / 2))) / 2);
        l.trashDivH = Math.round(36 * z);
    }
    var dd = sn(Geo.GRID_DOT * z), gp = sn(Geo.GRID_PITCH * z), span = 2 * gp + dd;
    l.gridDots = [];
    for (i = 0; i < 3; i++)
        for (j = 0; j < 3; j++)
            l.gridDots.push([l.gridCx - c.floorHalf(span) + j * gp, c.cy - c.floorHalf(span) + i * gp, dd, dd]);
    var mw = sn(Geo.MARK_SIZE[0] * z), mh = sn(Geo.MARK_SIZE[1] * z);
    l.markBox = [sn(c.X(Geo.MARK.x)) - c.floorHalf(mw), c.Y(Geo.MARK.y) - c.floorHalf(mh), mw, mh];
    l.plate = sn(Geo.PLATE * z * c.k);    // behind an app icon
    l.gridPlate = sn(Geo.PLATE * z);      // behind the grid dots: they do not shrink with the strip
    l.drawn = Geo.ICON_DRAWN * z * c.k;   // drawn width of every icon
    l.plateRadius = sn(12 * z);
    l.pillRadius = sn(Geo.PILL_RADIUS * z);
    l.dot = Math.max(4, sn(Geo.DOT * z));
    l.bar = [sn(Geo.BAR[0] * z), Math.max(4, sn(Geo.BAR[1] * z))];
    l.indicatorY = c.cy + c.floorHalf(c.ic) + sn(Geo.INDICATOR_DROP * z);
    // A 1 px line is one device pixel at any scale; strokes are 2 * edge, clipped to their shape so edge shows,
    // and the 1 px insets of cells and rings are edge.
    l.edge = edgeOf(c.dpr);
    l.stroke = 2 * l.edge;
    l.bounds = [sn(c.X(Geo.EDGE_X[0])), sn(c.XT(Geo.EDGE_X[1]))];
    return l;
}

// The marks under or on one app slot, as [x, y, w, h, radius] on the device grid: a running dot, the in-use
// bar, and the needs-you badge with its ring (cx is the slot's centre x from layout.appCx).
function indicators(c, cx) {
    var z = c.z, sn = c.snap, dy = c.cy + c.floorHalf(c.ic) + sn(9 * z);
    var d = Math.max(4, sn(5 * z)), bw = sn(12 * z), bh = Math.max(4, sn(5 * z));
    var b = sn(10 * z), ring = 2 * edgeOf(c.dpr);
    var half = c.floorHalf(sn(Geo.ICON * z * c.k));        // the badge sits on the icon's corner; the row keeps its place
    var bx = cx + half - b + sn(3 * z), by = c.cy - half - sn(3 * z);
    return {
        dot: [cx - c.floorHalf(d), dy - c.floorHalf(d), d, d, d / 2],
        bar: [cx - c.floorHalf(bw), dy - c.floorHalf(bh), bw, bh, bh / 2],
        ring: [bx - ring, by - ring, b + 2 * ring, b + 2 * ring, b / 2 + ring],
        badge: [bx, by, b, b, b / 2]
    };
}

// All shapes and anchors for one size, in one call (n is the number of app slots).
function build(z, dpr, width, bottom, hide, n, left, trash, cells, strip) {
    var c = context(z, dpr, width, bottom, hide, n, left, trash, cells, strip);
    var p = pill(c);
    return { outline: outline(c), lobe: lobe(c), fold: fold(c),
             pillShape: p.shape, pillRim: p.rim, layout: layout(c), c: c };
}

// Flatten commands to [letter, numbers...] rows: the form the tests compare.
function rows(cmds) {
    return cmds.map(function (k) {
        switch (k.t) {
        case "M": case "L": return [k.t, k.p[0], k.p[1]];
        case "C": return ["C", k.c1[0], k.c1[1], k.c2[0], k.c2[1], k.p[0], k.p[1]];
        case "H": return ["H", k.x];
        case "V": return ["V", k.y];
        case "A": return ["A", k.r, k.r, 0, 0, 1, k.p[0], k.p[1]];
        default: return ["Z"];
        }
    });
}

// Rows for a painter that has only lines and cubics (QML Canvas, QPainterPath): H and V become L and each
// quarter-arc becomes one cubic (k = 0.5523). The arc's centre is (x0, y1) or (x1, y0), whichever turns
// clockwise in y-down coordinates.
function painterRows(cmds) {
    var K = 0.5523, out = [], cur = [0, 0];
    cmds.forEach(function (k) {
        switch (k.t) {
        case "M": case "L": out.push([k.t, k.p[0], k.p[1]]); cur = k.p; break;
        case "C": out.push(["C", k.c1[0], k.c1[1], k.c2[0], k.c2[1], k.p[0], k.p[1]]); cur = k.p; break;
        case "H": out.push(["L", k.x, cur[1]]); cur = [k.x, cur[1]]; break;
        case "V": out.push(["L", cur[0], k.y]); cur = [cur[0], k.y]; break;
        case "A":
            var x0 = cur[0], y0 = cur[1], x1 = k.p[0], y1 = k.p[1];
            var c = [x0, y1];
            if ((x0 - c[0]) * (y1 - c[1]) - (y0 - c[1]) * (x1 - c[0]) <= 0)
                c = [x1, y0];
            var ax = x0 - c[0], ay = y0 - c[1], bx = x1 - c[0], by = y1 - c[1];
            out.push(["C", x0 + K * bx, y0 + K * by, x1 + K * ax, y1 + K * ay, x1, y1]);
            cur = k.p; break;
        default: out.push(["Z"]);
        }
    });
    return out;
}

// SVG path data, for drawing in a Shape's PathSvg or for checking by eye.
function toSvg(cmds) {
    return rows(cmds).map(function (r) {
        return r[0] + r.slice(1).map(function (v) { return Math.round(v * 100) / 100; }).join(",");
    }).join(" ");
}

// The line over the Trash when files stayed where they were; "" when all of them moved. A long name keeps its start and end.
function trashNote(names) {
    if (!names || !names.length) return ""
    if (names.length > 1) return qsTr("Couldn't move %1 files to the Trash").arg(names.length)
    var n = String(names[0]).replace(/\s+/g, " ")
    return qsTr("Couldn't move %1 to the Trash").arg(n.length > 32 ? n.slice(0, 18) + "\u2026" + n.slice(-13) : n)
}
