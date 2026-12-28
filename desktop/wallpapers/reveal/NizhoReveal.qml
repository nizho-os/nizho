// The picture of the reveal: the wallpaper item redrawn by reveal.frag at a given time. No state, no
// session bus, so it renders the same in the desktop and in the preview renderer.
import QtQuick
import QtQuick.Window
import "wanted.js" as Wanted

Item {
    id: reveal

    property Item sourceItem
    property string style: "expand"     // "expand": from the middle outwards; "wave": left to right
    property bool emerald: false        // the picture is Emerald Waves
    property real time: 0               // seconds since it began to open
    property real dim: 0.45             // darkens the resting picture, clears while it opens

    property real length: Wanted.REVEAL_SECONDS

    // As shares of the length: stagger between strands, growth of one strand, run across the screen.
    // For four strands 3 x stagger + grow + spread is 1, so the last one settles as the time ends.
    readonly property var timing: style === "wave" ? { stagger: 0.03, grow: 0.66, spread: 0.25, outward: 0 }
                                                   : { stagger: 0.08, grow: 0.68, spread: 0.08, outward: 1 }
    readonly property real total: length
    readonly property bool broken: effect.status === ShaderEffect.Error
    readonly property bool ready: edgeTable.status === Image.Ready && !broken

    // The part of the 16:9 artwork that "scaled and cropped" puts on this screen.
    readonly property real aspect: height > 0 ? (width / height) / (16 / 9) : 1
    readonly property vector4d crop: aspect > 1 ? Qt.vector4d(0, (1 - 1 / aspect) / 2, 1, 1 / aspect)
                                                : Qt.vector4d((1 - aspect) / 2, 0, aspect, 1)

    ShaderEffectSource {
        id: picture
        sourceItem: reveal.sourceItem
        hideSource: false
        visible: false
    }

    Image {
        id: edgeTable
        source: Qt.resolvedUrl("edges.png")
        smooth: false
        asynchronous: false
        visible: false
    }

    ShaderEffect {
        id: effect
        anchors.fill: parent
        visible: reveal.ready
        blending: false

        property var source: picture
        property var edges: edgeTable
        property real time: reveal.time
        property real stagger: reveal.timing.stagger * reveal.length
        property real grow: reveal.timing.grow * reveal.length
        property real spread: reveal.timing.spread * reveal.length
        property real fade: 0.8 * reveal.length     // the darkening clears slowly, with the movement
        property real outward: reveal.timing.outward
        property vector4d crop: reveal.crop
        // The window's scale: the screen's is a whole number on Wayland (2 on a screen at 125 %).
        property real pixel: 1 / Math.max(1, height * (Window.window ? Window.window.devicePixelRatio : 1))
        property real dim: reveal.dim
        property real emerald: reveal.emerald ? 1 : 0

        fragmentShader: Qt.resolvedUrl("reveal.frag.qsb")
    }
}
