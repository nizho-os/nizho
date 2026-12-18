// A Dot label: Departure Mono, upper case, on whole device pixels. The size is 22 px at 1x and 2x and is
// rounded to whole device pixels at other screen scales (Dot.labelPx). CurveRendering draws grey-scale
// edges with no colour fringes.
import QtQuick

Text {
    font.family: Dot.labelFont
    font.capitalization: Font.AllUppercase
    font.hintingPreference: Font.PreferFullHinting
    font.pixelSize: Math.round(Dot.labelPx(Screen.devicePixelRatio))
    renderType: Text.CurveRendering
    color: "#0A0A0A"
}
