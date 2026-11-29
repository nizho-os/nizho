// The user's accent colour, read from kdeglobals [General] AccentColor (what nizho-apply-look
// writes). Exposes `accent` (marks) and `accentText` (darker, for text on light looks).
// Falls back to Nizho green. Set `poll` for always-visible marks; otherwise call refresh() when a
// popup opens.
import QtQuick
import org.kde.plasma.plasma5support as P5Support
import "accent.js" as A

Item {
    id: acc
    visible: false
    width: 0
    height: 0

    property bool poll: false
    property color accent: A.FALLBACK
    property color accentText: A.GREEN_TEXT

    readonly property string command: "kreadconfig6 --file kdeglobals --group General --key AccentColor"

    function refresh() {
        src.disconnectSource(acc.command)
        src.connectSource(acc.command)
    }

    P5Support.DataSource {
        id: src
        engine: "executable"
        connectedSources: [acc.command]
        interval: acc.poll ? 5000 : 0
        onNewData: (source, data) => {
            var out = String(data["stdout"]).trim()
            acc.accent = A.accentOf(out)
            acc.accentText = A.accentTextOf(out)
        }
    }
}
