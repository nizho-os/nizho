import QtQuick
import QtTest
import "../../desktop/plasma-statuspill/contents/ui/Plate.js" as Plate

// The plate behind the search button and the privacy pill follows the bar: on a light bar it is light, and what stands
// on it can be read (WCAG 1.4.3 for the words, 1.4.11 for the dot).
TestCase {
    name: "BarPlate"

    // The bar's background and text, the disabled text and the dot that says "all in place", from the schemes.
    readonly property var light: ({ bar: "#f6f7f9", ink: "#111111", dot: "#2c6c58" })
    readonly property var dark: ({ bar: "#17191d", ink: "#f1f1f1", dot: "#4db491" })

    function lum(c) {
        const f = v => v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4)
        return 0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }
    function contrast(a, b) { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05) }
    function over(top, under) { return Qt.tint(under, top) }

    function test_words_and_dot_can_be_read_data() { return [{ tag: "light", look: light }, { tag: "dark", look: dark }] }
    function test_words_and_dot_can_be_read(row) {
        const bar = Qt.color(row.look.bar), ink = Qt.color(row.look.ink)
        for (const busy of [false, true]) {
            const plate = over(Plate.fill(ink, busy, 0.36, 0.14), bar)
            verify(contrast(ink, plate) >= 7, "words " + contrast(ink, plate))
            verify(contrast(Qt.color(row.look.dot), plate) >= 3, "dot " + contrast(Qt.color(row.look.dot), plate))
        }
    }
    function test_a_light_bar_has_no_dark_plate() {
        const plate = over(Plate.fill(Qt.color(light.ink), false, 0.36, 0.14), Qt.color(light.bar))
        verify(plate.hslLightness > 0.85, plate)
    }
    function test_the_pointer_shows_on_both() {
        for (const look of [light, dark]) {
            const bar = Qt.color(look.bar), ink = Qt.color(look.ink)
            verify(contrast(over(Plate.fill(ink, false, 0.36, 0.14), bar), over(Plate.fill(ink, true, 0.36, 0.14), bar)) > 1.1)
        }
    }
    function test_the_dark_bar_keeps_its_plate() {
        compare(Plate.fill(Qt.color(dark.ink), false, 0.36, 0.14), Qt.rgba(0.05, 0.07, 0.12, 0.36))
        compare(Plate.fill(Qt.color(dark.ink), true, 0.36, 0.14), Qt.rgba(1, 1, 1, 0.14))
        compare(Plate.edge(Qt.color(dark.ink)), Qt.rgba(1, 1, 1, 0.18))
    }
}
