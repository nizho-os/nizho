import QtQuick
import QtTest
import "../qml/Contour.js" as C

TestCase {
    name: "Contour"
    readonly property var look: ({
        tabHalfW: 150, tideDepth: 32, tideShoulder: 34, tideShoulderR: 14, tideCorner: 22, tideCornerR: 15,
        tideHill: 6, tideHillAt: 22, tideHillW: 36,
        openHalfW: 460, openDepth: 352, openShoulder: 14, openCorner: 26, hillMax: 15, hillW: 52, hillFrom: 0.72
    })
    readonly property var dprs: [1, 1.25, 1.5]

    function test_constant_point_count() {
        for (var di = 0; di < dprs.length; di++) {
            var n = C.shape(look, 0, 32, dprs[di], 500).points.length
            for (var p = 0; p <= 1.0001; p += 0.05)
                for (var d = 0; d <= 352; d += 16)
                    compare(C.shape(look, p, d, dprs[di], 500).points.length, n, "dpr " + dprs[di] + " p " + p + " d " + d)
        }
    }

    // Fixed reference points, worked out by hand from the construction. cx = 500.
    // Index map: 0 start (right shoulder foot), 12 right shoulder join (xr, sy), 13 right wall end (xr, bottom - r),
    // 25 bottom-right corner end (xr - r, bottom), 29 end of the straight lower edge, 61 bottom-left corner start
    // (xl + r, bottom + hill), 73 left wall start (xl, bottom - r + hill at the wall), 74 left shoulder join
    // (xl, sy), 86 left shoulder foot (xl - sh, 0).
    // Walls, feet and depth are snapped to whole device pixels: round(v * dpr) / dpr. Curve points are not.
    // p = 0, d = 32: xl 350, xr 650; right: shoulder 14, r 15; left: shoulder 34, the hill's top (6 px) at 350 + 22, the S
    // has its middle at half of 38.
    // p = 1, d = 352: xl 40, xr 960, sh 14, r 26, sy 14, hill H = 15 * bell(15 / 52) = 12.78 at x = 66.
    readonly property var idx: [0, 12, 13, 25, 61, 73, 74, 86]
    readonly property real hillAt66: 15 * C.bell(15 / 52)
    readonly property real hillAt40: 15 * C.bell(41 / 52)
    readonly property var ref: ({
        "0@1":    [[664, 0], [650, 14], [650, 17], [635, 32], [372, 38], [350, 19], [350, 19], [316, 0]],
        "0@1.25": [[664, 0], [650.4, 14], [650.4, 17], [635.4, 32], [372.4, 38], [350.4, 19], [350.4, 19], [316, 0]],
        "1@1":    [[974, 0], [960, 14], [960, 326], [934, 352], [66, 352 + hillAt66], [40, 326 + hillAt40], [40, 14], [26, 0]],
        "1@1.25": [[974.4, 0], [960, 14], [960, 326], [934, 352], [66, 352 + hillAt66], [40, 326 + hillAt40], [40, 14], [26.4, 0]]
    })

    function test_fixed_reference_points() {
        verify(Math.abs(hillAt66 - 12.78) < 0.01, "hill " + hillAt66)
        var cases = [[0, 32, 1], [0, 32, 1.25], [1, 352, 1], [1, 352, 1.25]]
        for (var c = 0; c < cases.length; c++) {
            var pts = C.shape(look, cases[c][0], cases[c][1], cases[c][2], 500).points
            compare(pts.length, 87)
            var want = ref[cases[c][0] + "@" + cases[c][2]]
            for (var k = 0; k < idx.length; k++) {
                var got = pts[idx[k]]
                verify(Math.abs(got.x - want[k][0]) < 1e-6 && Math.abs(got.y - want[k][1]) < 1e-6,
                       "p " + cases[c][0] + " dpr " + cases[c][2] + " point " + idx[k] + ": got " + got.x + "," + got.y + " want " + want[k])
            }
        }
    }

    readonly property var scales: [1, 1.25, 1.5, 1.75, 2]
    function whole(v, dpr) { return Math.abs(v * dpr - Math.round(v * dpr)) < 1e-6 }

    // Every straight run lies on whole device pixels: both walls (one x each), the straight part of
    // the lower edge (one y), the shoulder feet on y = 0. Also in mid-morph, where p and d are any value.
    function test_straight_runs_on_device_pixels() {
        var cases = [[0, 32], [0.37, 141.3], [0.5, 180], [1, 352]]
        for (var di = 0; di < scales.length; di++) {
            var dpr = scales[di]
            for (var c = 0; c < cases.length; c++) {
                var pts = C.shape(look, cases[c][0], cases[c][1], dpr, 474).points
                var tag = "dpr " + dpr + " p " + cases[c][0]
                verify(whole(pts[12].x, dpr) && pts[13].x === pts[12].x, tag + " right wall x " + pts[12].x + " " + pts[13].x)
                verify(whole(pts[73].x, dpr) && pts[74].x === pts[73].x, tag + " left wall x " + pts[73].x + " " + pts[74].x)
                for (var i = 25; i <= 29; i++)
                    verify(whole(pts[i].y, dpr) && pts[i].y === pts[25].y, tag + " lower edge point " + i + " y " + pts[i].y)
                verify(whole(pts[0].x, dpr) && pts[0].y === 0 && whole(pts[86].x, dpr) && pts[86].y === 0, tag + " feet")
            }
        }
    }

    // The hill on the lower edge is a smooth curve: no point of the drawn line is further than a
    // seventh of a device pixel from it. (Before: 32 points 27 px apart, each snapped to a whole
    // pixel, gave straight facets up to 3 px off the curve.)
    function test_hill_is_smooth() {
        for (var di = 0; di < scales.length; di++) {
            var dpr = scales[di]
            var pts = C.shape(look, 1, 352, dpr, 474).points
            var xl = pts[73].x, d = pts[25].y
            var hill = function (x) { return 15 * C.bell(Math.max(0, Math.abs(x - (xl + 44)) - 3) / 52) }
            var worst = 0
            for (var i = 25; i < 61; i++) {
                for (var t = 0; t <= 1; t += 0.25) {
                    var x = pts[i].x + (pts[i + 1].x - pts[i].x) * t, y = pts[i].y + (pts[i + 1].y - pts[i].y) * t
                    worst = Math.max(worst, Math.abs(y - (d + hill(x))) * dpr)
                }
            }
            verify(worst <= 1 / 7, "dpr " + dpr + ": lower edge is " + worst.toFixed(3) + " device px off the hill curve")
        }
    }

    // The edge path lies half a device pixel inside the outline, so a stroke one device pixel wide
    // fills exactly one pixel column on the walls and one pixel row on the lower edge.
    function test_edge_path_is_half_a_device_pixel_inside() {
        for (var di = 0; di < scales.length; di++) {
            var dpr = scales[di], h = 0.5 / dpr
            var pts = C.shape(look, 1, 352, dpr, 474).points
            var e = C.inset(pts, 1 / dpr)
            compare(e.length, pts.length)
            // both ends of each wall: exactly parallel to it
            fuzzyCompare(e[12].x, pts[12].x - h, 1e-9, "dpr " + dpr + " right wall top")
            fuzzyCompare(e[13].x, pts[13].x - h, 1e-9, "dpr " + dpr + " right wall bottom")
            fuzzyCompare(e[73].x, pts[73].x + h, 1e-9, "dpr " + dpr + " left wall bottom")
            fuzzyCompare(e[74].x, pts[74].x + h, 1e-9, "dpr " + dpr + " left wall top")
            for (var i = 26; i <= 28; i++) {
                fuzzyCompare(e[i].y, pts[i].y - h, 1e-9, "dpr " + dpr + " lower edge")
                compare(e[i].x, pts[i].x)
            }
            // everywhere: moved inward by half a device pixel (a little more on a bend, never less)
            for (var k = 0; k < pts.length; k++) {
                var dx = e[k].x - pts[k].x, dy = e[k].y - pts[k].y, move = Math.sqrt(dx * dx + dy * dy)
                verify(move >= h - 1e-9 && move <= h * 1.1, "point " + k + " moved " + move + " (half a device pixel is " + h + ")")
            }
        }
    }

    // Window sizes are a whole number of device pixels at every scale (369 px at 150 % was 553.5),
    // and 100 to 200 % in steps of 25 share one size.
    function test_window_sizes_fit_device_pixels() {
        var b = C.bounds(look)
        var all = scales.concat([1.1, 1.05, 1.2, 2.5, 3])
        for (var di = 0; di < all.length; di++) {
            var f = C.fit(b, all[di])
            var list = [f.compact.w, f.compact.h, f.open.w, f.open.h], min = [b.compact.w, b.compact.h, b.open.w, b.open.h]
            for (var i = 0; i < 4; i++) {
                verify(whole(list[i], all[di]), "scale " + all[di] + ": " + list[i] + " px is " + list[i] * all[di] + " device px")
                verify(list[i] >= min[i] && Math.round(list[i]) === list[i], "scale " + all[di] + ": " + list[i])
            }
        }
        for (var s = 0; s < scales.length; s++) {
            var g = C.fit(b, scales[s])
            compare(g.compact.w, 368); compare(g.compact.h, 40); compare(g.open.w, 948); compare(g.open.h, 372)
        }
    }

    // The direction change between neighbouring segments, in degrees, from the right wall down and
    // along the lower edge and up the left wall. Positive bends the way a corner bends.
    function turns(pts) {
        var out = [], last = null
        for (var i = 12; i < 74; i++) {
            var dx = pts[i + 1].x - pts[i].x, dy = pts[i + 1].y - pts[i].y
            if (Math.sqrt(dx * dx + dy * dy) < 1e-6) continue
            var a = Math.atan2(dy, dx) * 180 / Math.PI
            if (last !== null) {
                var t = a - last
                while (t > 180) t -= 360
                while (t < -180) t += 360
                out.push({ t: t, x: pts[i].x })
            }
            last = a
        }
        return out
    }

    // Corner and hill are one smooth curve wherever the hill is: under the first tab, the last one,
    // anywhere between (the hill on its way from tab to tab), and in mid-morph. No step turns
    // sharply, and no step bends back harder than the hill's own foot does.
    // (Before: the corner ended level and the hill began inside it, a turn of -20 degrees.)
    function test_corner_and_hill_are_one_curve() {
        var sharp = 0, back = 0
        for (var di = 0; di < dprs.length; di++)
            for (var p = 0; p <= 1.001; p += 0.1)
                for (var at = 44; at <= 876; at += 4) {
                    var list = turns(C.shape(look, p, 32 + 320 * p, dprs[di], 500, false, at).points)
                    for (var i = 0; i < list.length; i++) {
                        sharp = Math.max(sharp, list[i].t)
                        back = Math.min(back, list[i].t)
                    }
                }
        console.log("sharpest step " + sharp.toFixed(2) + " deg, hardest back bend " + back.toFixed(2) + " deg")
        verify(sharp <= 14, "a step turns " + sharp)
        verify(back >= -8, "a step bends back " + back)
    }

    // Under the first and the last tab the outline from wall to hill top never bends back at all.
    function test_end_tabs_have_no_bump() {
        for (var di = 0; di < dprs.length; di++) {
            var first = C.shape(look, 1, 352, dprs[di], 500, false, 44).points
            var last = C.shape(look, 1, 352, dprs[di], 500, false, 876).points
            var a = turns(first), b = turns(last), xl = first[73].x, xr = first[12].x
            for (var i = 0; i < a.length; i++)
                if (a[i].x < xl + 44) verify(a[i].t > -0.05, "first tab, dpr " + dprs[di] + " at x " + a[i].x + ": " + a[i].t)
            for (var j = 0; j < b.length; j++)
                if (b[j].x > xr - 44) verify(b[j].t > -0.05, "last tab, dpr " + dprs[di] + " at x " + b[j].x + ": " + b[j].t)
        }
    }

    function test_bounds() {
        var b = C.bounds(look)
        compare(b.compact.w, 368)
        compare(b.compact.h, 40)
        compare(b.open.w, 948)
        compare(b.open.h, 369)
    }

    // The tab as it comes out: never deeper than asked for, its left side comes down in one S without a kink, and the
    // outline never crosses itself.
    function test_the_tab() {
        for (var d = 1; d <= 35; d++) {
            var pts = C.shape(look, 0, d, 2, 500).points
            for (var i = 1; i < pts.length; i++) verify(pts[i].x <= pts[i - 1].x + 1e-9 || i > 61, "from right to left, d " + d + " point " + i)
            verify(C.shape(look, 0, d, 2, 500).bottom <= d + 6 * Math.min(1, d / 32) + 1e-9)
            for (i = 62; i < pts.length; i++) verify(pts[i].y <= pts[i - 1].y + 1e-9, "the left side only rises, d " + d + " point " + i)
        }
        compare(C.shape(look, 0, 0, 2, 500).bottom, 0)
    }
    // On its way to the panel's plain wall the left side has no corner in it, wherever it is.
    function test_the_left_side_on_its_way() {
        var worst = 0
        for (var p = 0; p <= 0.2; p += 0.005) {
            var pts = C.shape(look, p, 32 + 320 * p, 2, 500).points
            for (var i = 62; i < 84; i++) {
                // steps shorter than half a pixel have no direction anyone could see
                var b = pts[i], j = i - 1, l = i + 1
                while (Math.hypot(b.x - pts[j].x, b.y - pts[j].y) < 0.5) j--
                while (l < 86 && Math.hypot(pts[l].x - b.x, pts[l].y - b.y) < 0.5) l++
                var a = pts[j], c = pts[l]
                var t = Math.atan2(c.y - b.y, c.x - b.x) - Math.atan2(b.y - a.y, b.x - a.x)
                t = Math.abs(((t * 180 / Math.PI) + 540) % 360 - 180)
                worst = Math.max(worst, t)
            }
        }
        verify(worst <= 20, "sharpest step of the left side: " + worst)
    }
}
