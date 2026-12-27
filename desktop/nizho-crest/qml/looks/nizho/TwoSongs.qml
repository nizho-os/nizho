import QtQuick
import "../../Motion.js" as Motion

// One text of the song in the tab, for the song now and the one before: the old one goes first, the new one
// comes from the side the hand asked for.
Item {
    id: two
    property var song
    property var look
    property string now
    property string before
    property real far: 6
    property bool still: false
    Repeater {
        model: 2
        Text {
            required property int index
            readonly property bool old: index === 0
            readonly property real k: two.song ? two.song.turn.at : 1
            visible: old ? opacity > 0.003 : true
            x: two.still ? 0 : old ? -two.song.dir * two.far * 0.6 * k : two.song.dir * two.far * (1 - k)
            width: two.width; height: two.height
            verticalAlignment: Text.AlignVCenter
            horizontalAlignment: Text.AlignLeft
            textFormat: Text.PlainText
            elide: Text.ElideRight
            maximumLineCount: 1
            clip: true
            text: old ? two.before : two.now
            color: two.look.ink
            font.pixelSize: 13
            opacity: old ? 1 - Motion.ramp(k, 0, 0.35) : Motion.ramp(k, 0.30, 0.80)
        }
    }
}
