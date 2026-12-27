// A line of text in one of the Ribbon text styles (Inter). The box is as tall as the style's line height and
// the text is centred in it, so positions match the approved stills.
import QtQuick

Text {
    id: label

    // The Card this sits on. Named so a delegate's "host: card" reaches the card's id, not its own property.
    required property var host
    // "title" 13/600, "body" 13/500, "strong" 15/600, "time" 24/600, "caption" 12/500, or a large number:
    // "n46", "n64", "n72". "n36" stands on the same line as "n46" and is for a time that would not fit beside AM or PM.
    property string kind: "title"

    readonly property var styles: ({
        title: [13, 16, Font.DemiBold, 0], body: [13, 16, Font.Medium, 0], strong: [15, 20, Font.DemiBold, 0],
        time: [24, 28, Font.DemiBold, -0.01], caption: [12, 16, Font.Medium, 0], n36: [36, 60, Font.DemiBold, -0.02], n46: [46, 52, Font.DemiBold, -0.02],
        n64: [64, 72, Font.DemiBold, -0.03], n72: [72, 72, Font.DemiBold, -0.03]
    })
    readonly property var st: styles[kind]

    color: kind === "caption" ? host.t.lo : host.t.hi
    font.family: "Inter"
    font.pixelSize: st[0]
    font.weight: st[2]
    font.letterSpacing: st[3] * st[0]
    font.features: ({ "tnum": 1 })
    height: st[1]
    verticalAlignment: Text.AlignVCenter
    // The cards are not mirrored, so a line in Arabic or Hebrew starts at the left as well.
    horizontalAlignment: Text.AlignLeft
    textFormat: Text.PlainText
    // Native rendering is sharpest at 1x card scale; a scaled card needs the scalable renderer.
    renderType: host.s > 1 ? Text.QtRendering : Text.NativeRendering
}
