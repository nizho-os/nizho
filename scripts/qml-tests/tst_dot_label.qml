import QtQuick
import QtTest
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotLabel"
    when: windowShown

    function test_label_size_is_whole_device_pixels() {
        compare(Dot.labelPx(1), 22)
        compare(Dot.labelPx(1.5), 22)
        fuzzyCompare(Dot.labelPx(1.25), 26.4, 0.0001)
        compare(Dot.labelPx(2), 22)
        for (var d = 1; d <= 3; d += 0.25)
            fuzzyCompare(Dot.labelPx(d) * d, Math.round(Dot.labelPx(d) * d), 0.0001, "dpr " + d)
    }

    function test_cell_size_is_whole_device_pixels() {
        compare(Dot.cellPx(2, 1), 2)
        compare(Dot.cellPx(2, 1.5), 2)
        compare(Dot.cellPx(1, 1.25), 0.8)
        compare(Dot.cellPx(1, 0.5), 2)
        for (var d = 1; d <= 3; d += 0.25)
            fuzzyCompare(Dot.cellPx(2, d) * d, Math.round(Dot.cellPx(2, d) * d), 0.0001, "dpr " + d)
    }

    function test_label_component_uses_the_wall_font_and_grey_scale_rendering() {
        var l = createTemporaryObject(Qt.createComponent("../../desktop/plasma-dot-common/DotLabel.qml"), this, { text: "Hello" })
        verify(l)
        compare(l.font.family, "Departure Mono")
        compare(l.font.capitalization, Font.AllUppercase)
        compare(l.font.hintingPreference, Font.PreferFullHinting)
        compare(l.renderType, Text.CurveRendering)
        compare(l.font.pixelSize, Math.round(Dot.labelPx(Screen.devicePixelRatio)))
    }
}
