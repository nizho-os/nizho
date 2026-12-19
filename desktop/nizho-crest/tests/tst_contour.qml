import QtQuick
import QtTest
import "../qml/Contour.js" as C

TestCase {
    name: "Contour"
    readonly property var look: ({
        tabHalfW: 150, tideDepth: 32, tideShoulder: 34, tideCorner: 12,
        openHalfW: 460, openDepth: 352, openShoulder: 14, openCorner: 26, hillMax: 15
    })
    readonly property var dprs: [1, 1.25, 1.5]

    // distance from point q to the polyline pts
    function distToLine(q, pts) {
        var best = 1e9
        for (var i = 0; i + 1 < pts.length; i++) {
            var a = pts[i], b = pts[i + 1], dx = b.x - a.x, dy = b.y - a.y
            var l2 = dx * dx + dy * dy, t = l2 > 0 ? ((q.x - a.x) * dx + (q.y - a.y) * dy) / l2 : 0
            t = Math.max(0, Math.min(1, t))
            var ex = a.x + t * dx - q.x, ey = a.y + t * dy - q.y
            best = Math.min(best, Math.sqrt(ex * ex + ey * ey))
        }
        return best
    }

    function test_constant_point_count() {
        for (var di = 0; di < dprs.length; di++) {
            var n = C.shape(look, 0, 32, dprs[di], 500).points.length
            for (var p = 0; p <= 1.0001; p += 0.05)
                for (var d = 0; d <= 352; d += 16)
                    compare(C.shape(look, p, d, dprs[di], 500).points.length, n, "dpr " + dprs[di] + " p " + p + " d " + d)
        }
    }

    function test_p0_matches_tide_within_half_device_pixel() {
        var worst = 0
        for (var di = 0; di < dprs.length; di++) {
            var dpr = dprs[di]
            for (var d = 12; d <= 32.01; d += 4) {
                var t = C.tide(look.tabHalfW, d, look.tideShoulder, dpr, 500, true).points
                var s = C.shape(look, 0, d, dpr, 500, true).points
                for (var i = 0; i < t.length; i++) worst = Math.max(worst, distToLine(t[i], s) * dpr)
                for (var j = 0; j < s.length; j++) worst = Math.max(worst, distToLine(s[j], t) * dpr)
            }
        }
        console.log("max gap shape(p=0) vs tide, device px: " + worst.toFixed(4))
        verify(worst <= 0.5, "gap " + worst)
    }

    // Fixed reference points, worked out by hand from the construction (not from tide()). cx = 500.
    // Index map: 0 start (right shoulder foot), 12 right shoulder join (xr, sy), 13 right wall end (xr, bottom - r),
    // 21 bottom-right corner end (xr - r, bottom), 53 bottom-left corner start (xl + r, bottom), 61 left wall start,
    // 62 left shoulder join (xl, sy), 74 left shoulder foot (xl - sh, 0). Whole-pixel snap = round(v * dpr) / dpr.
    // p = 0, d = 32: xl 350, xr 650, sh 34, r 12, sy 16.
    // p = 1, d = 352: xl 40, xr 960, sh 14, r 26, sy 14, hill 15 * bell(15 / 52) = 12.7777 at x = 66.
    readonly property var idx: [0, 12, 13, 21, 53, 61, 62, 74]
    readonly property var ref: ({
        "0@1":    [[684, 0], [650, 16], [650, 20], [638, 32], [362, 32], [350, 20], [350, 16], [316, 0]],
        "0@1.25": [[684, 0], [650.4, 16], [650.4, 20], [638.4, 32], [362.4, 32], [350.4, 20], [350.4, 16], [316, 0]],
        "1@1":    [[974, 0], [960, 14], [960, 326], [934, 352], [66, 365], [40, 339], [40, 14], [26, 0]],
        "1@1.25": [[974.4, 0], [960, 14.4], [960, 326.4], [934.4, 352], [66.4, 364.8], [40, 338.4], [40, 14.4], [26.4, 0]]
    })

    function test_fixed_reference_points() {
        var cases = [[0, 32, 1], [0, 32, 1.25], [1, 352, 1], [1, 352, 1.25]]
        for (var c = 0; c < cases.length; c++) {
            var pts = C.shape(look, cases[c][0], cases[c][1], cases[c][2], 500).points
            compare(pts.length, 75)
            var want = ref[cases[c][0] + "@" + cases[c][2]]
            for (var k = 0; k < idx.length; k++) {
                var got = pts[idx[k]]
                verify(Math.abs(got.x - want[k][0]) < 1e-6 && Math.abs(got.y - want[k][1]) < 1e-6,
                       "p " + cases[c][0] + " dpr " + cases[c][2] + " point " + idx[k] + ": got " + got.x + "," + got.y + " want " + want[k])
            }
        }
    }

    function test_snapped_to_device_pixels() {
        for (var di = 0; di < dprs.length; di++) {
            var pts = C.shape(look, 0.5, 180, dprs[di], 500).points
            for (var i = 0; i < pts.length; i++) {
                var fx = pts[i].x * dprs[di], fy = pts[i].y * dprs[di]
                verify(Math.abs(fx - Math.round(fx)) < 1e-6 && Math.abs(fy - Math.round(fy)) < 1e-6, "point " + i)
            }
        }
    }

    function test_bounds() {
        var b = C.bounds(look)
        compare(b.compact.w, 368)
        compare(b.compact.h, 34)
        compare(b.open.w, 948)
        compare(b.open.h, 369)
    }

    function test_flat_tide_has_no_points() {
        compare(C.tide(150, 0, 34, 1, 500).points.length, 0)
    }
}
