import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-worldclock/contents/ui"
import "../../desktop/plasma-dot-worldclock/contents/ui/zones.js" as Zones
import "../../desktop/plasma-dot-common"

// The real WorldClockTile (option B: one row per city) with fixed values: Tokyo a day ahead of UTC, as
// 00:30 against 15:30. Run at every display scale by scripts/run-qml-tests.sh; each check is on whole device pixels.
TestCase {
    id: testCase
    name: "DotWorldClockTile"
    width: 900
    height: 500
    when: windowShown
    visible: true

    function tr(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (x, n) { return args[n - 1] })
    }
    readonly property var tokyo: ({ name: "Tokyo", caption: "Tokyo", timeText: "00:30", days: 1, shown: "00:30" })
    readonly property var utc: ({ name: "UTC", caption: "UTC", timeText: "15:30", days: 0, shown: "15:30" })

    Component {
        id: stageC
        Item {
            id: stage
            property bool darkMode: false
            property var cities: [testCase.tokyo, testCase.utc]
            property alias tile: t
            width: Math.ceil(400 * Screen.devicePixelRatio); height: Math.ceil(192 * Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotFrame {
                cols: 2; rows: 1
                width: 400; height: 192
                WorldClockTile { id: t; anchors.fill: parent; cities: stage.cities; tr: testCase.tr }
            }
        }
    }
    function stage(dark, cities) {
        var s = createTemporaryObject(stageC, this, cities ? { darkMode: dark, cities: cities } : { darkMode: dark })
        verify(s)
        waitForRendering(s)
        return s
    }
    function find(s, name) {
        var out = []
        function walk(it) {
            for (var i = 0; i < it.children.length; i++) {
                if (it.children[i].objectName === name) out.push(it.children[i])
                walk(it.children[i])
            }
        }
        walk(s.tile)
        return out
    }
    function pos(item, s) { return item.mapToItem(s.tile, 0, 0) }

    function check(dark) {
        var s = stage(dark), d = Screen.devicePixelRatio, tag = dark ? "dark" : "light"
        var img = grabImage(s)
        var want = dark ? "#161616" : "#FFFFFF"
        compare(String(s.tile.bg).toUpperCase(), want, tag + " tile colour")
        verify(DotPx.same(DotPx.px(img, 200, 6, d), want), tag + " tile colour on the picture")
        verify(DotPx.same(DotPx.px(img, 0, 0, d), "#ff00ff"), tag + " the stepped corner is cut")
        var nums = find(s, "number"), names = find(s, "name"), days = find(s, "day")
        compare(nums.length, 2)
        // Pitch: the same whole device pixel pitch for both, at most 8 logical px, 56 px tall at 1x.
        compare(nums[0].pitchDevice, nums[1].pitchDevice)
        verify(nums[0].pitchDevice <= Math.round(8 * d) + 1, "pitch " + nums[0].pitchDevice)
        verify(nums[0].implicitHeight > 40, "number height " + nums[0].implicitHeight)
        verify(nums[0].implicitWidth <= 200 + 0.0001)
        // Right aligned inside the padding, on whole device pixels.
        for (var i = 0; i < 2; i++) {
            var p = pos(nums[i], s)
            verify(p.x + nums[i].implicitWidth <= 400 - Dot.padding + 0.0001, tag + " right edge " + (p.x + nums[i].implicitWidth))
            verify(p.x + nums[i].implicitWidth >= 400 - Dot.padding - 1.5, tag + " flush right")
            fuzzyCompare(p.y * d, Math.round(p.y * d), 0.0001)
            fuzzyCompare(p.x * d, Math.round(p.x * d), 0.0001)
        }
        // The first lit dot of each number is the tile's text colour at its centre.
        for (var j = 0; j < 2; j++) {
            var q = pos(nums[j], s), first = nums[j].dots[0]
            verify(DotPx.same(DotPx.px(img, q.x + first.x, q.y + first.y, d), s.tile.fg), tag + " dot " + j + " is lit")
        }
        // Names in the text colour, day lines in the secondary colour, left of the numbers.
        compare(names[0].text, "Tokyo")
        compare(days[0].text, "+1 DAY")
        compare(days[1].text, "SAME DAY")
        verify(names[0].width <= nums[0].x - Dot.padding - 12 + 0.0001)
        verify(names[0].x + names[0].implicitWidth < pos(nums[0], s).x, tag + " name clear of the number")
        verify(days[1].x + days[1].implicitWidth < pos(nums[1], s).x, tag + " day clear of the number")
        compare(String(names[0].color).toUpperCase(), String(s.tile.fg).toUpperCase())
        compare(String(days[0].color).toUpperCase(), String(s.tile.sub).toUpperCase())
    }
    function test_light() { check(false) }
    function test_dark() { check(true) }

    // No empty band taller than a text row (22 px): the gap between the rows and the margins above and below.
    function test_no_empty_band_taller_than_a_text_row() {
        var s = stage(false), nums = find(s, "number")
        var top = pos(nums[0], s).y, bottom = pos(nums[1], s).y + nums[1].implicitHeight
        var between = pos(nums[1], s).y - (top + nums[0].implicitHeight)
        verify(top <= 36, "top margin " + top)
        verify(192 - bottom <= 36, "bottom margin " + (192 - bottom))
        verify(between <= 22, "between " + between)
        verify(Math.abs(top - (192 - bottom)) <= 1.5, "centred")
    }
    function test_a_long_city_is_cut_inside_its_space_and_never_reaches_the_time() {
        var long = { name: "Port-au-Prince Nova Scotia", caption: "Port-au-Prince Nova Scotia", timeText: "07:05", days: -1, shown: "07:05" }
        var s = stage(false, [long, testCase.utc])
        var n = find(s, "name")[0], t = find(s, "number")[0]
        verify(n.lines.length === 1)
        verify(n.lines[0][n.lines[0].length - 1] === "\u2026")
        verify(n.x + Array.from(n.lines[0]).length * 7 * n.unit <= pos(t, s).x, "name stops before the time")
        compare(find(s, "day")[0].text, "\u22121 DAY")
    }
    function test_twelve_hour_caption_keeps_the_meridiem_in_the_name() {
        var c = { name: "Tokyo", caption: "Tokyo AM", timeText: "12:30", days: 1, shown: "12:30 AM" }
        var s = stage(false, [c, testCase.utc])
        compare(find(s, "name")[0].text, "Tokyo AM")
    }
    function test_accessible_name_is_spoken_per_city() {
        var s = stage(false)
        compare(s.tile.Accessible.name, "World clock, Tokyo, UTC")
        compare(Zones.spoken("Tokyo", "00:30", 1, testCase.tr), "Tokyo, 00:30, tomorrow")
    }

    function test_a_one_digit_hour_keeps_the_dots_of_the_other_row() {
        var s = stage(false, [{ name: "Kolkata", caption: "Kolkata PM", timeText: "8:11", days: 0, shown: "8:11 PM" }, utc])
        var nums = find(s, "number")
        compare(nums[0].pitchDevice, nums[1].pitchDevice)
        compare(nums[0].implicitHeight, nums[1].implicitHeight)
        verify(nums[0].implicitWidth < nums[1].implicitWidth)
        // Centred as a block: the same space above the first row as below the second.
        var top = pos(nums[0], s).y, below = 192 - pos(nums[1], s).y - nums[1].implicitHeight
        verify(Math.abs(top - below) <= 1.001, top + " above, " + below + " below")
    }
}
