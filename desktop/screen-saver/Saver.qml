import QtQuick
import QtQuick.Window

// The picture: colour passes drawn small in linear light (RGBA16F), then one full-size pass that
// scales them up, puts the four faces of the mark through their masks and dithers. main.cpp gives
// the time, the screen size and the mark box in real pixels, and paints the masks.
Window {
    id: win
    width: 1280
    height: 800
    title: "Nizho screen saver"
    // Transparent, so that it can fade in and out over the desktop; a still is opaque.
    color: saver.still ? "#040916" : "transparent"

    readonly property real period: 28
    // A still (--shot) shows the moment asked for: no fade in, no drift, no dimming, no dither.
    readonly property real sec: saver.still ? saver.time : saver.time % period
    readonly property real dimAfter: 4 * 60

    function ease(a, b, x) {
        x = Math.min(Math.max((x - a) / (b - a), 0), 1)
        return x * x * x * (x * (6 * x - 15) + 10)
    }
    // i = order of the face: each leaves and returns a little after the last.
    function shownFace(s, i) {
        const d = 0.5 * i
        return 1 - ease(8 + d, 12.5 + d, s) + ease(20 + d, 26 + d, s)
    }

    readonly property vector4d shown: Qt.vector4d(shownFace(sec, 0), shownFace(sec, 1), shownFace(sec, 2), shownFace(sec, 3))
    // OLED care: the mark moves up to 12 px in whole pixels (periods 5 and 7 minutes) ...
    readonly property point drift: saver.still ? Qt.point(0, 0)
        : Qt.point(Math.round(12 * Math.sin(2 * Math.PI * saver.time / 300)),
                   Math.round(12 * Math.sin(2 * Math.PI * saver.time / 420)))
    // ... and after 4 minutes the light falls to 70 % over 10 s.
    readonly property real brightness: saver.still ? 1 : 1 - 0.3 * Math.min(Math.max((saver.time - dimAfter) / 10, 0), 1)
    readonly property real rise: saver.still ? 1 : saver.alpha

    readonly property size bgGrid: Qt.size(Math.floor(saver.screenSize.width / 8), Math.floor(saver.screenSize.height / 8))
    readonly property size faceGrid: Qt.size(Math.floor(saver.boxSize.width / 4), Math.floor(saver.boxSize.height / 4))

    // A colour pass: a shader drawn into a half-float texture of exactly `grid` pixels.
    component Pass: ShaderEffectSource {
        property alias shader: effect.fragmentShader
        property alias t: effect.t
        property alias face: effect.face
        property alias screen: effect.screen
        property alias grid: effect.grid
        width: grid.width
        height: grid.height
        textureSize: grid
        format: ShaderEffectSource.RGBA16F
        smooth: false
        visible: false
        sourceItem: effect
        ShaderEffect {
            id: effect
            property real t
            property real face
            property size screen
            property size grid
            width: grid.width
            height: grid.height
            visible: false
            blending: false
        }
    }
    component FacePass: Pass {
        shader: "qrc:/faces.frag.qsb"
    }

    Pass {
        id: bgPass
        shader: "qrc:/field.frag.qsb"
        t: win.sec / win.period
        screen: saver.screenSize
        grid: win.bgGrid
    }
    FacePass { id: rightPass; face: 0; t: win.sec / win.period; grid: win.faceGrid }
    FacePass { id: leftPass; face: 1; t: win.sec / win.period; grid: win.faceGrid }
    FacePass { id: underPass; face: 2; t: win.sec / win.period; grid: win.faceGrid }
    FacePass { id: topPass; face: 3; t: win.sec / win.period; grid: win.faceGrid }

    // Painted in real pixels by main.cpp; one face per channel.
    Image { id: fillImage; visible: false; smooth: false; source: "image://mask/fill/" + saver.maskKey }
    Image { id: lineImage; visible: false; smooth: false; source: "image://mask/line/" + saver.maskKey }

    ShaderEffect {
        anchors.fill: parent
        blending: false
        fragmentShader: "qrc:/final.frag.qsb"

        property size screen: saver.screenSize
        property point boxOrigin: Qt.point(saver.boxOrigin.x + win.drift.x, saver.boxOrigin.y + win.drift.y)
        property size boxSize: saver.boxSize
        property size bgGrid: win.bgGrid
        property size faceGrid: win.faceGrid
        property vector4d shown: win.shown
        property real rise: win.rise
        property real brightness: win.brightness
        property real dither: saver.still ? 0 : 1
        // A new place for the noise every frame.
        property point seed: Qt.point(Math.floor(saver.time * 977) % 1024, Math.floor(saver.time * 1361) % 1024)

        property var background: bgPass
        property var faceRight: rightPass
        property var faceLeft: leftPass
        property var faceUnder: underPass
        property var faceTop: topPass
        property var fillMask: fillImage
        property var lineMask: lineImage
    }
}
