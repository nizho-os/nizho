// The user's accent colour, taken from the Plasma colour scheme's highlight (nizho-apply-look sets
// the scheme's accent, and Plasma applies it live). Exposes `accent` (marks) and `accentText`
// (darker, for text on light looks). Falls back to Nizho green. No process is started and nothing
// is polled: the bindings follow Kirigami.Theme.highlightColor on their own.
import QtQuick
import org.kde.kirigami as Kirigami
import "accent.js" as A

Item {
    id: acc
    visible: false
    width: 0
    height: 0

    readonly property string rgb: Math.round(Kirigami.Theme.highlightColor.r * 255) + ","
                                  + Math.round(Kirigami.Theme.highlightColor.g * 255) + ","
                                  + Math.round(Kirigami.Theme.highlightColor.b * 255)
    readonly property color accent: A.accentOf(rgb)
    readonly property color accentText: A.accentTextOf(rgb)

    // Kept so existing callers still compile; the colour is always current, so there is nothing to re-read.
    function refresh() {}
}
