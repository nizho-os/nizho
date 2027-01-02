// Geometry tests for Ribbon.js.
//
// Run (offscreen):
//   cd desktop/nizho-ribbon-dock
//   QT_QPA_PLATFORM=offscreen /usr/lib/qt6/bin/qmltestrunner -input tests/tst_ribbon.qml
//
// expected.js holds the points of the approved still for each size, with the full palettes (screen 1440 x 900, dpr 1),
// every point of every shape. The hand-checked tests below do not read those files: their numbers
// were worked out from the measured reference points on paper, so a wrong port cannot pass by
// matching its own output.
import QtQuick
import QtTest
import "../qml/Ribbon.js" as Ribbon
import "../qml/looks/nizho/geometry.js" as Geo
import "../qml/looks/nizho/palette.js" as Palette
import "expected.js" as Expected

TestCase {
    id: tc
    name: "ribbon"
    readonly property real tol: 0.01 + 1e-9
    // the sizes the dock can have (icons of 32 to 42 px), and the two other sizes of the stills
    readonly property var sizes: [0.8, 1.15].concat([32, 34, 36, 38, 40, 42].map(function (i) { return i / Geo.ICON_DRAWN }))
    readonly property var shapes: ["outline", "lobe", "fold", "pillShape", "pillRim"]

    function near(a, b) { return Math.abs(a - b) <= tol }

    // Every number of every command within 0.01 px; the command letters equal.
    function rowsMatch(actual, expected, label) {
        compare(actual.length, expected.length, label + ": command count")
        for (var i = 0; i < expected.length; i++) {
            compare(actual[i].length, expected[i].length, label + " #" + i + ": arity")
            compare(actual[i][0], expected[i][0], label + " #" + i + ": command")
            for (var k = 1; k < expected[i].length; k++)
                verify(near(actual[i][k], expected[i][k]),
                       label + " #" + i + " " + expected[i][0] + "[" + k + "]: " + actual[i][k] + " vs " + expected[i][k])
        }
    }

    function flat(o, out) {
        out = out || []
        if (typeof o === "number") out.push(o)
        else if (Array.isArray(o)) o.forEach(function (v) { flat(v, out) })
        else if (o && typeof o === "object") Object.keys(o).forEach(function (k) { flat(o[k], out) })
        return out
    }

    function shapeData() {
        var rows = []
        ;["0.8", "1.0", "1.15", "1.0_n2", "1.0_n7", "1.0_n9", "0.8_n8"].forEach(function (z) {
            tc.shapes.forEach(function (s) { rows.push({ tag: z + " " + s, z: z, shape: s }) })
        })
        return rows
    }

    function test_shape_matches_still_data() { return shapeData() }
    function test_shape_matches_still(d) {
        var e = Expected.E[d.z]
        var b = Ribbon.build(e.z, e.dpr, e.width, e.bottom, 0, e.n)
        rowsMatch(Ribbon.rows(b[d.shape]), e[d.shape], d.tag)
    }

    function layoutData() {
        return ["0.8", "1.0", "1.15", "1.0_n2", "1.0_n7", "1.0_n9", "0.8_n8"].map(function (z) { return { tag: z, z: z } })
    }
    function test_layout_matches_still_data() { return layoutData() }
    function test_layout_matches_still(d) {
        var e = Expected.E[d.z]
        var got = Ribbon.build(e.z, e.dpr, e.width, e.bottom, 0, e.n).layout
        var want = e.layout
        // the build has a few more values that the stills do not name; only the stills' keys are compared
        Object.keys(want).forEach(function (k) { verify(got[k] !== undefined, "layout has " + k) })
        compare(Object.keys(got).filter(function (k) { return want[k] === undefined }).sort().join(), "cellGap,crown,drawn,gridPlate,gridW", "extra layout keys")
        Object.keys(want).forEach(function (k) {
            var a = flat(got[k]), b = flat(want[k])
            compare(a.length, b.length, k + ": length")
            for (var i = 0; i < b.length; i++)
                verify(near(a[i], b[i]), k + "[" + i + "]: " + a[i] + " vs " + b[i])
        })
    }

    // Hand-checked, size 1.0 on a 1440 x 900 screen. S = 1440 / 866 = 1.662818.
    // X(r) = 720 + (r - 861.5) * S, Y(r) = 900 - (473.5 - r) * S, worked out from the reference points.
    function test_hand_checked_points() {
        var c = Ribbon.context(1.0, 1, 1440, 900, 0)
        // 548 is the left foot's first point: 720 - 313.5 * 1.662818 = 198.71, then 1 px left: the drawn edge (548 .. 1176 -> 199 .. 1243) is centred on 720 (1.0 and 5 apps)
        var o = Ribbon.outline(c)
        compare(o[0].t, "M"); verify(near(o[0].p[0], 197.71), "outline start x " + o[0].p[0])
        compare(o[0].p[1], 904)                                  // below the screen edge by 4 px
        // 566 on the foot: 720 - 295.5 * 1.662818 = 228.64, 473.2 is 0.3 above the edge: 900 - 0.5 = 899.5
        verify(near(o[1].p[0], 227.64) && near(o[1].p[1], 899.5), "outline second point " + o[1].p)
        // the straight top is ref row 414: 900 - 59.5 * 1.662818 = 801.06, a whole pixel: 801
        compare(c.top, 801)
        compare(c.cy, 848)                                       // ref row 442.5: 900 - 31 * 1.662818 = 848.45
        var l = Ribbon.lobe(c)
        // lobe start: ref x 500, ref y 476 (2.5 below the edge): x 118.89, y 904.16
        verify(near(l[0].p[0], 117.89) && near(l[0].p[1], 904.16), "lobe start " + l[0].p)
        var f = Ribbon.fold(c)
        // fold starts at the flank's first point, ref (656, 407.4): x 378.29, y 790.09
        verify(near(f[0].p[0], 377.29) && near(f[0].p[1], 790.09), "fold start " + f[0].p)
        var p = Ribbon.pill(c)
        // pill rim starts on the fold curve at ref x 666.8 (396.25), on the pill's top row ref 422 -> 814.36 -> 814
        verify(near(p.rim[0].p[0], 395.25), "pill rim start x " + p.rim[0].p[0])
        compare(p.rim[0].p[1], 814)
        // pill right end: ref x 946 -> 860.51 -> 861; radius 24 px
        compare(p.rim[1].x, 860 - 24)
        compare(p.shape[p.shape.length - 1].t, "Z")
        var lay = Ribbon.layout(c)
        compare(lay.appCx[0], 480)                               // ref x 718: 720 - 143.5 * 1.662818 = 481.39, less the 1 px centring move
        compare(lay.gridCx, 1125)                                // ref x 1105.5: 720 + 244 * 1.662818 = 1125.73 -> 1126, less the 1 px move
    }

    // Size factor changes the size and nothing else: the dock stays centred and on the bottom edge.
    function test_sizes_are_79_99_114() {
        var h = [0.8, 1.0, 1.15].map(function (z) {
            var c = Ribbon.context(z, 1, 1440, 900, 0)
            return 900 - c.top
        })
        compare(h.join(), "79,99,114")
    }

    // The size follows the screen: icons of 2.8 % of the logical height, even, 32 to 42 px. The heights are what a window
    // sees at that scale; the wanted icons are worked out by hand (1200 x 0.028 = 33.6 -> 34).
    function test_the_size_follows_the_screen_data() {
        return [
            { tag: "1366x768", h: 768, icon: 32, top: 75 },               { tag: "1920x1080", h: 1080, icon: 32, top: 75 },
            { tag: "1920x1200", h: 1200, icon: 34, top: 80 },             { tag: "1920x1200 at 150 %", h: 800, icon: 32, top: 75 },
            { tag: "2880x1800 at 150 %", h: 1200, icon: 34, top: 80 },    { tag: "2880x1800 at 175 %", h: 1029, icon: 32, top: 75 },
            { tag: "2560x1600 at 125 %", h: 1280, icon: 36, top: 85 },    { tag: "3840x2160 at 200 %", h: 1080, icon: 32, top: 75 },
            { tag: "2560x1440", h: 1440, icon: 40, top: 94 },             { tag: "3840x2160", h: 2160, icon: 42, top: 99 },
        ]
    }
    function test_the_size_follows_the_screen(d) {
        compare(Ribbon.iconFor(d.h), d.icon)
        var z = Ribbon.sizeFor(d.h), l = Ribbon.build(z, 1, 1440, 900, 0).layout
        verify(near(l.drawn, d.icon), "drawn " + l.drawn)
        verify(Math.abs(900 - l.top - d.top) <= 1, "reaches up " + (900 - l.top))
    }
    function test_the_size_never_jumps_or_leaves_its_range() {
        var last = 32
        for (var h = 400; h <= 4400; h++) {
            var i = Ribbon.iconFor(h)
            verify(i % 2 === 0 && i >= 32 && i <= 42, "icon " + i + " at " + h)
            verify(i === last || i === last + 2, "from " + last + " to " + i + " at " + h)
            last = i
        }
        compare(last, 42)
    }

    function test_dock_follows_width_and_bottom() {
        var a = Ribbon.build(1.0, 1, 1440, 900, 0)
        var b = Ribbon.build(1.0, 1, 1920, 1080, 0)
        var dx = 240, dy = 180
        // in each row, odd columns are x and even columns are y (after the command letter)
        var ra = Ribbon.rows(a.outline), rb = Ribbon.rows(b.outline)
        for (var i = 0; i < ra.length; i++)
            for (var k = 1; k < ra[i].length; k++)
                verify(near(rb[i][k] - ra[i][k], (k % 2 === 1) ? dx : dy), "row " + i + " col " + k)
    }

    // Whole device pixels on a scaled screen: straight edges and sizes land on the device grid.
    function test_whole_device_pixels_at_125_and_150() {
        [1.25, 1.5, 2].forEach(function (dpr) {
            tc.sizes.forEach(function (z) {
                var c = Ribbon.context(z, dpr, 1440, 900, 0)
                function whole(v, what) {
                    verify(Math.abs(v * dpr - Math.round(v * dpr)) < 1e-6, what + " " + v + " at dpr " + dpr + ", size " + z)
                }
                var lay = Ribbon.layout(c)
                whole(lay.top, "top"); whole(lay.cy, "cy"); whole(lay.ic, "ic"); whole(lay.plate, "plate")
                lay.appCx.forEach(function (v) { whole(v, "appCx") })
                lay.cells.forEach(function (r) { r.forEach(function (v) { whole(v, "cell") }) })
                lay.gridDots.forEach(function (r) { r.forEach(function (v) { whole(v, "gridDot") }) })
                var o = Ribbon.outline(c)
                var topRun = o.filter(function (k) { return k.t === "L" })[1]   // the straight top, left end to right end
                compare(topRun.p[1], c.top); whole(topRun.p[1], "outline top run")
                var p = Ribbon.pill(c)
                whole(p.rim[0].p[1], "pill top"); whole(p.rim[1].x, "pill right-radius")
            })
        })
    }

    // At dpr 1 the snapped values are whole logical pixels, as in the still.
    function test_dpr1_is_whole_pixels() {
        var c = Ribbon.context(1.15, 1, 1440, 900, 0)
        var lay = Ribbon.layout(c)
        compare(lay.top, Math.round(lay.top))
        compare(lay.plate, 60)
    }

    function test_palettes() {
        var extra = ["bar", "baredge", "barink", "tray", "wall"]   // the still's top bar, tray icons and wallpaper: not dock colours
        ;["D", "L"].forEach(function (k) {
            var want = Expected.P[k], got = Palette[k]
            Object.keys(got).forEach(function (key) { compare(got[key], want[key], k + "." + key) })
            var missing = Object.keys(want).filter(function (key) { return !(key in got) })
            compare(missing.sort().join(), extra.slice().sort().join(), k + ": keys not in palette.js")
        })
        compare(Palette.D.mark, "dark"); compare(Palette.L.mark, "light")
    }

    function test_edge_is_one_device_pixel() {
        function edge(dpr) { return Ribbon.layout(Ribbon.context(1.0, dpr, 1440, 900, 0)) }
        compare(edge(1).edge, 1); compare(edge(2).edge, 1)
        verify(near(edge(1.25).edge, 1 / 1.25) && near(edge(1.5).edge, 1 / 1.5))
        compare(edge(1.25).stroke, 2 * edge(1.25).edge)
    }

    function test_painter_rows_arcs() {
        var c = Ribbon.context(1.0, 1, 1440, 900, 0)
        var p = Ribbon.pill(c)
        var rows = Ribbon.painterRows(p.rim)
        compare(rows.map(function (r) { return r[0] }).join(""), "MLCLCL")   // H, V -> L; each arc -> one C
        var x1 = 860, y0 = c.Y(422), y1 = c.Y(464), r = 24
        // first arc: (x1 - r, y0) to (x1, y0 + r), centre (x1 - r, y0 + r)
        var a = rows[2]
        compare(a[5], x1); compare(a[6], y0 + r)                 // end exact
        compare(rows[1][1], x1 - r); compare(rows[1][2], y0)     // start exact (the L before it)
        function mid(p0, row) {
            return [(p0[0] + 3 * row[1] + 3 * row[3] + row[5]) / 8, (p0[1] + 3 * row[2] + 3 * row[4] + row[6]) / 8]
        }
        var m = mid([x1 - r, y0], a), cx = x1 - r, cy = y0 + r
        verify(near(Math.hypot(m[0] - cx, m[1] - cy), r), "arc 1 midpoint radius " + Math.hypot(m[0] - cx, m[1] - cy))
        // second arc: (x1, y1 - r) to (x1 - r, y1), centre (x1 - r, y1 - r)
        var b = rows[4]
        compare(b[5], x1 - r); compare(b[6], y1)
        m = mid([x1, y1 - r], b)
        verify(near(Math.hypot(m[0] - (x1 - r), m[1] - (y1 - r)), r), "arc 2 midpoint radius")
    }

    // Shapes made only of M, L, C and Z come through painterRows unchanged; none of the five may lose a command.
    function test_painter_rows_keeps_curves() {
        var b = Ribbon.build(1.0, 1, 1440, 900, 0)
        ;["outline", "lobe", "fold"].forEach(function (s) {
            compare(JSON.stringify(Ribbon.painterRows(b[s])), JSON.stringify(Ribbon.rows(b[s])), s)
        })
        ;["pillShape", "pillRim"].forEach(function (s) {
            var kinds = Ribbon.painterRows(b[s]).map(function (r) { return r[0] }).join("")
            verify(/^[MLCZ]+$/.test(kinds), s + ": " + kinds)
        })
        var pr = Ribbon.painterRows(b.pillShape).filter(function (r) { return r[0] === "C" }).length
        compare(pr, Ribbon.rows(b.pillShape).filter(function (r) { return r[0] === "C" }).length + 2, "pill: two arcs plus the fold curve")
    }

    // The window height holds the crown plus its edge and is whole in device pixels at every scale Wayland can give (n/120).
    function test_dock_height() {
        tc.sizes.forEach(function (z) {
            var h = Ribbon.dockHeight(z)
            verify(h >= (473.5 - 404.2) * (1440 / 866) * z + 2, "height " + h + " holds the crown at " + z)
            for (var n = 60; n <= 360; n++) compare((h * n) % 120, 0, "whole at scale " + n / 120)
        })
        compare(Ribbon.dockHeight(0.8), 120); compare(Ribbon.dockHeight(1.0), 120)
    }

    // Every x of the four shapes that reach the dock's ends (the lobe is clipped to the outline).
    function xRange(b) {
        var xs = []
        ;["outline", "fold", "pillShape", "pillRim"].forEach(function (s) {
            Ribbon.rows(b[s]).forEach(function (r) { for (var k = 1; k < r.length; k += 2) if (r[0] !== "A" && r[0] !== "V" && r[0] !== "H") xs.push(r[k]) })
        })
        return [Math.min.apply(null, xs), Math.max.apply(null, xs)]
    }

    // How the apps fit (overflow B). The counts are the approved overflow sheet's table, which has no Trash.
    function test_plan_matches_the_sheet_data() {
        return [
            { tag: "1366 at 0.8", w: 1366, z: 0.8, fits: 13, drawn10: 34 }, { tag: "1366 at 1.0", w: 1366, z: 1.0, fits: 10, drawn10: 35 },
            { tag: "1366 at 1.15", w: 1366, z: 1.15, fits: 9, drawn10: 32 }, { tag: "1440 at 1.0", w: 1440, z: 1.0, fits: 12, drawn10: 40 },
            { tag: "1440 at 1.15", w: 1440, z: 1.15, fits: 10, drawn10: 33 }, { tag: "1920 at 1.0", w: 1920, z: 1.0, fits: 20, drawn10: 42 },
        ]
    }
    function test_plan_matches_the_sheet(d) {
        compare(Ribbon.plan(d.z, d.w, d.fits, false, false).scroll, false, d.fits + " apps fit")
        compare(Ribbon.plan(d.z, d.w, d.fits + 1, false, false).scroll, true, (d.fits + 1) + " apps scroll")
        var p = Ribbon.plan(d.z, d.w, 10, false, false)
        compare(p.z, d.z, "the hill, cells and grid keep their size")
        compare(Math.round(Geo.ICON_DRAWN * p.z * p.k), d.drawn10)
    }

    // At any count, on any screen, in both positions: the dock keeps 24 px free at each side and the icons their floor.
    function test_plan_keeps_the_side_gap() {
        ;[683, 720, 960, 1152, 1280, 1366, 1440, 1920].forEach(function (w) {
            tc.sizes.forEach(function (want) {
                ;[false, true].forEach(function (left) {
                    ;[false, true].forEach(function (trash) {
                        ;[0, 2, 5, 7, 10, 14, 25, 60].forEach(function (n) {
                            var p = Ribbon.plan(want, w, n, left, trash), b = Ribbon.build(p.z, 1, w, 900, 0, n, left, trash, 3, p), x = xRange(b)
                            var tag = [w, want, left, trash, n].join(" ") + ": " + x
                            verify(x[1] <= w - 24 + 1.01, tag)
                            verify(x[0] >= (left ? 24 - (Geo.FOOT_X - Geo.EDGE_X[0]) * Geo.S * p.z : 24) - 1.01, tag)
                            verify(Math.round(Geo.ICON_DRAWN * p.z * p.k) >= (p.z < 0.76 ? 28 : 32), tag + " drawn " + Geo.ICON_DRAWN * p.z * p.k)
                            verify(p.z <= want && p.z > 0)
                        })
                    })
                })
            })
        })
    }

    // The scrolled strip: whole apps only, a caret only where apps are hidden, and every app can be reached.
    function test_scroll_view() {
        ;[[1366, 1.15, 10], [1440, 1.0, 20], [720, 1.0, 7], [1152, 0.8, 40]].forEach(function (a) {
            var p = Ribbon.plan(a[1], a[0], a[2], false, true), b = Ribbon.build(p.z, 1, a[0], 900, 0, a[2], false, true, 3, p)
            compare(p.scroll, true)
            var max = Ribbon.scrollMax(b.c, p), seen = {}, h = Math.floor(b.layout.plate / 2)
            verify(max > 0)
            for (var j = 0; j <= max; j++) {
                var v = Ribbon.scrollView(b.c, p, b.layout, j, 24), tag = a + " at " + j + ": " + JSON.stringify(v)
                compare(v.moreLeft, j > 0, tag); compare(v.moreRight, j < max, tag)
                verify(v.last - v.first >= 1, "at least two apps show, " + tag)
                if (j > 0) compare(v.first, j < max ? j : v.first, "position j starts at app j, " + tag)
                for (var i = v.first; i <= v.last; i++) {
                    seen[i] = true
                    var x = b.layout.appCx[i] - v.off
                    verify(x - h >= b.layout.pill[0] && x + h <= b.layout.pill[2], "app " + i + " is whole in the pill, " + tag)
                }
            }
            compare(Object.keys(seen).length, a[2], "every app shows at some position")
        })
        var fit = Ribbon.plan(1.0, 1440, 7, false, false), fb = Ribbon.build(1.0, 1, 1440, 900, 0, 7, false, false, 3, fit)
        var fv = Ribbon.scrollView(fb.c, fit, fb.layout, 0, 24)
        compare(Ribbon.scrollMax(fb.c, fit), 0); compare([fv.first, fv.last, fv.moreLeft, fv.moreRight, fv.off].join(), "0,6,false,false,0")
        compare(JSON.stringify(Ribbon.rows(fb.outline)), JSON.stringify(Ribbon.rows(Ribbon.build(1.0, 1, 1440, 900, 0, 7).outline)), "a plan that fits draws the approved dock")
    }

    // Fewer than three workspace cells: no empty stretch where they were, and the rest keeps its shape and spacing.
    function test_fewer_cells_leave_no_gap() {
        var three = Ribbon.build(1.0, 1, 1440, 900, 0, 7), same = Ribbon.build(1.0, 1, 1440, 900, 0, 7, false, false, 3)
        compare(JSON.stringify(same.layout), JSON.stringify(three.layout))
        var gap3 = three.layout.gridCx - (three.layout.cells[2][0] + three.layout.cells[2][2])
        var two = Ribbon.build(1.0, 1, 1440, 900, 0, 7, false, false, 2).layout, none = Ribbon.build(1.0, 1, 1440, 900, 0, 7, false, false, 0).layout
        verify(Math.abs(two.gridCx - (two.cells[1][0] + two.cells[1][2]) - gap3) <= 1.01, "two cells: the grid keeps its distance from the last one")
        verify(Math.abs(none.gridCx - none.pill[2] - gap3) <= 4, "no cells: about that distance from the pill (three rounded cells add up to 3 px)")
        ;[two, none].forEach(function (l) { verify(Math.abs((l.bounds[0] + l.bounds[1]) / 2 - 720) <= 1, "still centred") })
    }

    // The marks on a slot match the approved still at every size; one is also worked out by hand below.
    function test_indicators_match_still_data() { return ["0.8", "1.0", "1.15", "1.0_n2", "1.0_n7", "1.0_n9", "0.8_n8"].map(function (z) { return { tag: z, z: z } }) }
    function test_indicators_match_still(d) {
        var e = Expected.E[d.z], c = Ribbon.context(e.z, 1, 1440, 900, 0, e.n)
        var cx = Ribbon.layout(c).appCx[0]
        compare(cx, e.ind.cx)
        var got = Ribbon.indicators(c, cx)
        ;[["dot", "dot"], ["bar", "bar"], ["ring", "ring"], ["badge", "badge"], ["dot", "attnDot"]].forEach(function (k) {
            var a = got[k[0]], b = e.ind[k[1]]
            compare(a.length, b.length)
            for (var i = 0; i < b.length; i++) verify(near(a[i], b[i]), k[1] + "[" + i + "]: " + a[i] + " vs " + b[i])
        })
        compare(Ribbon.layout(c).badgeSize, e.layout.badgeSize)
    }

    // Hand-worked, size 1.0 at dpr 1 on slot 0 (centre x 481, icon box 40, content line y 848):
    // indicator row y = 848 + 20 + 9 = 877; dot 5 px: x 481 - 2 = 479, y 877 - 2 = 875; bar 12 x 5: x 481 - 6 = 475;
    // badge 10 px at x 481 + 20 - 10 + 3 = 494, y 848 - 20 - 3 = 825, ring 2 px: 492, 823, 14 px.
    function test_indicators_hand_checked() {
        var c = Ribbon.context(1.0, 1, 1440, 900, 0), i = Ribbon.indicators(c, 481)
        compare(i.dot.join(), "479,875,5,5,2.5"); compare(i.bar.join(), "475,875,12,5,2.5")
        compare(i.badge.join(), "494,825,10,10,5"); compare(i.ring.join(), "492,823,14,14,7")
    }

    // Growth (approved): one pitch per app past five, a floor of two apps, the dock re-centred on its drawn edge.
    // The N = 2, 7, 9 and 8 shapes and layouts are compared with the still's generator above; these check the rule.
    function test_slot_shift() {
        compare(Ribbon.slotShift(5), 0); compare(Ribbon.slotShift(7), 93); compare(Ribbon.slotShift(2), -139.5)
        compare(Ribbon.slotShift(1), Ribbon.slotShift(2)); compare(Ribbon.slotShift(0), Ribbon.slotShift(2))   // floor of two
        compare(Ribbon.slotShift(undefined), 0)
        var a = Ribbon.build(1.0, 1, 1440, 900, 0, 5), b = Ribbon.build(1.0, 1, 1440, 900, 0, 7)
        var one = Ribbon.build(1.0, 1, 1440, 900, 0, 1), two = Ribbon.build(1.0, 1, 1440, 900, 0, 2)
        compare(JSON.stringify(Ribbon.rows(one.outline)), JSON.stringify(Ribbon.rows(two.outline)), "one app draws as two")
        compare(b.layout.appCx.length, 7); compare(a.layout.appCx.length, 5); compare(one.layout.appCx.length, 2)
        var pitch = 46.5 * (1440 / 866)
        verify(Math.abs(b.layout.appCx[6] - b.layout.appCx[4] - 2 * pitch) < 1.01, "slots sit one pitch apart")
        verify(Math.abs(b.layout.gridCx - a.layout.gridCx - pitch) < 1.01, "the grid moves right by half the added length (centred)")
        verify(Math.abs(b.layout.pill[2] - a.layout.pill[2] - pitch) < 1.01, "the pill's right end moves right by half")
        verify(Math.abs(b.layout.pill[0] - a.layout.pill[0] + pitch) < 1.01, "the mark side moves left by half")
        // centred on the drawn edge at every count
        ;[2, 3, 5, 7, 9, 12].forEach(function (n) {
            var l = Ribbon.build(1.0, 1, 1440, 900, 0, n).layout
            verify(Math.abs((l.bounds[0] + l.bounds[1]) / 2 - 720) <= 1, "centred, n=" + n + ": " + l.bounds)
        })
    }

    // Left position: the mark end at the 24 px side gap, the dock grows to the right, not centred.
    function test_left_position() {
                ;[2, 5, 9].forEach(function (n) {
            var l = Ribbon.build(1.0, 1, 1440, 900, 0, n, true).layout
            var foot = l.bounds[0] + (Geo.FOOT_X - Geo.EDGE_X[0]) * Geo.S
            verify(Math.abs(foot - 24) <= 1, "the drawn foot is at the side gap, n=" + n + " got " + foot)
            var mc = l.markBox[0] + l.markBox[2] / 2
            verify(Math.abs(mc - 150) <= 1, "mark centre at 150 for every n (the still, make_v2_slots ldock), n=" + n + " got " + mc)
        })
        var a = Ribbon.build(1.0, 1, 1440, 900, 0, 5, true), b = Ribbon.build(1.0, 1, 1440, 900, 0, 7, true)
        compare(b.layout.markBox.join(), a.layout.markBox.join())            // the mark does not move when apps are added
        verify(Math.abs(b.layout.gridCx - a.layout.gridCx - 2 * 46.5 * (1440 / 866)) < 1.01, "the grid moves by two pitches")
        var c = Ribbon.build(1.0, 1, 1440, 900, 0, 5)
        verify(Math.abs((a.layout.pill[0] - c.layout.pill[0]) - (a.layout.bounds[0] - c.layout.bounds[0])) <= 1, "the same shape, moved")
    }

    // hide shifts the whole dock down: every y moves by hide, no x moves.
    function test_hide_shifts_every_y() {
        var a = Ribbon.build(1.0, 1, 1440, 900, 0), b = Ribbon.build(1.0, 1, 1440, 900, 37)
        ;["outline", "lobe", "fold", "pillShape", "pillRim"].forEach(function (s) {
            var ra = Ribbon.painterRows(a[s]), rb = Ribbon.painterRows(b[s])
            compare(rb.length, ra.length, s)
            for (var i = 0; i < ra.length; i++)
                for (var k = 1; k < ra[i].length; k++)
                    verify(near(rb[i][k] - ra[i][k], (k % 2 === 0) ? 37 : 0), s + " row " + i + " col " + k)
        })
        compare(b.layout.top - a.layout.top, 37)
    }

    // The label is plain text on one line, so a name with a line break or a very long one cannot stretch it.
    function test_the_trash_says_what_stayed() {
        compare(Ribbon.trashNote([]), "")
        compare(Ribbon.trashNote(["letter.txt"]), "Couldn't move letter.txt to the Trash")
        compare(Ribbon.trashNote(["a\nb \"c\".txt"]), "Couldn't move a b \"c\".txt to the Trash")
        compare(Ribbon.trashNote(["a", "b", "c"]), "Couldn't move 3 files to the Trash")
        var long = Ribbon.trashNote(["a-very-long-file-name-that-goes-on-and-on-2026.tar.zst"])
        compare(long, "Couldn't move a-very-long-file-n\u2026-2026.tar.zst to the Trash")
    }

    function test_catmull_rom_straight_line() {
        var seg = Ribbon.catmullRom([[0, 0], [10, 0], [20, 0], [30, 0]])
        compare(seg.length, 1)
        compare(seg[0].p[0], 20)
        verify(near(seg[0].c1[0], 10 + 20 / 6) && near(seg[0].c2[0], 20 - 20 / 6))
        compare(Ribbon.toSvg([{ t: "M", p: [1, 2] }, { t: "H", x: 5 }, { t: "Z" }]), "M1,2 H5 Z")
    }
}
