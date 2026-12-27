// The 8 px dot of one kind of capture. Its colour never changes when the card recedes; where the colour has
// less than 3:1 against the card it gets a 2 px ring in the text colour.
import QtQuick
import "Ribbon.js" as Ribbon

Item {
    id: dot

    required property var host
    // "camera", "microphone" or "screen".
    property string kind
    readonly property string colour: kind === "camera" ? host.t.cam : kind === "microphone" ? host.t.mic : host.t.scr
    readonly property bool ringed: Ribbon.contrast(colour, host.t.sf) < 3

    width: 8
    height: 8

    Rectangle {
        objectName: "dotRing"
        visible: dot.ringed
        x: -dot.host.px(2); y: -dot.host.px(2)
        width: dot.width + dot.host.px(4); height: width; radius: width / 2
        color: dot.host.t.hi
    }
    Rectangle {
        objectName: "dot"
        anchors.fill: parent
        radius: 4
        color: dot.colour
    }
}
