import QtQuick
import QtTest
import "../../desktop/plasma-launcher/contents/ui/Look.js" as Look

// The launcher's own colours and the two rules of its layout, against the approved pictures
// (design-sources/ribbon-icons/nizho-launcher-v2-day.png and -night.png).
TestCase {
    name: "LauncherLook"

    function test_colours_are_those_of_the_approved_pictures() {
        var day = Look.colours(false), night = Look.colours(true)
        compare(day.panel, "#f6f7f9")
        compare(day.field, "#ffffff")
        compare(day.plate, "#ffffff")
        compare(day.edge, "#c9ced3")
        compare(night.panel, "#1e2225")
        compare(night.field, "#262b2e")
        compare(night.plate, "#30373a")
        compare(night.edge, "#3a4145")
    }

    function luminance(hex) {
        var l = 0, w = [0.2126, 0.7152, 0.0722]
        for (var i = 0; i < 3; i++) {
            var v = parseInt(hex.substr(1 + i * 2, 2), 16) / 255
            l += w[i] * (v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4))
        }
        return l
    }
    function contrast(a, b) {
        var x = luminance(a), y = luminance(b)
        return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
    }
    function test_the_quiet_text_can_be_read_on_every_ground_data() { return [{ tag: "day", dark: false }, { tag: "night", dark: true }] }
    function test_the_quiet_text_can_be_read_on_every_ground(data) {
        var c = Look.colours(data.dark)
        var grounds = [c.panel, c.field, c.hover, c.plate]
        for (var i = 0; i < grounds.length; i++)
            verify(contrast(c.quiet, grounds[i]) >= 4.5, c.quiet + " on " + grounds[i] + ": " + contrast(c.quiet, grounds[i]).toFixed(2))
    }

    function test_the_name_under_a_pinned_icon_data() {
        return [
            { tag: "Writer", name: "LibreOffice Writer", want: "Writer" },
            { tag: "Calc", name: "LibreOffice Calc", want: "Calc" },
            { tag: "the suite itself", name: "LibreOffice", want: "LibreOffice" },
            { tag: "nothing after it", name: "LibreOffice ", want: "LibreOffice " },
            { tag: "another app", name: "System Monitor", want: "System Monitor" },
            { tag: "not at the start", name: "My LibreOffice Writer", want: "My LibreOffice Writer" },
            { tag: "empty", name: "", want: "" },
            { tag: "no name", name: undefined, want: "" },
            { tag: "a version is no name", name: "LibreOffice 26.2", want: "LibreOffice 26.2" }
        ]
    }
    function test_the_name_under_a_pinned_icon(data) {
        compare(Look.tileName(data.name), data.want)
    }

    // Row heights at the usual text size (18 px a unit: rows of 44) and at large text.
    function test_pinned_apps_stay_only_while_the_list_keeps_three_rows_data() {
        return [
            { tag: "1080 high", room: 357, row: 44, want: true },
            { tag: "768 high", room: 300, row: 44, want: true },
            { tag: "exactly three rows", room: 132, row: 44, want: true },
            { tag: "a pixel less", room: 131, row: 44, want: false },
            { tag: "768 high, large text", room: 90, row: 64, want: false },
            { tag: "many pins, no room", room: -40, row: 44, want: false },
            { tag: "before the first layout", room: 0, row: 0, want: false }
        ]
    }
    function test_pinned_apps_stay_only_while_the_list_keeps_three_rows(data) {
        compare(Look.pinnedStays(data.room, data.row, 3), data.want)
    }
}
